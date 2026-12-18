//! A flat-block 2D spatial grid indexing each unit in the finder by the top-left corner `(L, T)`
//! of its stored box, used to accelerate bounded queries while returning the exact order of the
//! sorted arrays.
//!
//! Each 128-pixel cell holds a linked list of 32-byte blocks storing up to 13 unit slot indices
//! contiguously, eliminating per-unit pointer chasing. Every live block holds at least one unit,
//! so a pre-allocated pool of `unit_capacity` blocks never overflows and allocates nothing while
//! stepping.

use super::FinderBox;
use crate::list::Slot;

pub(super) const CELL_SHIFT: u32 = 7;
const OFFSET: i32 = 512;
/// Cells per side: covers `-512..8704` pixels (a 256-tile map with margin), clamping outside.
const SIDE: usize = 72;
const CELLS: usize = SIDE * SIDE;
const NONE: u16 = u16::MAX;
const BLOCK_CAP: usize = 13;

/// Maximum number of grid cells `copy_unit_edges` walks before falling back to 1D strip scans.
pub(super) const MAX_EXPAND_CELLS: usize = 36;
/// Per-side stack buffer capacity for `copy_unit_edges`.
pub(super) const MAX_EXPAND_HITS: usize = 64;

#[inline(always)]
fn cell_axis(c: i32) -> usize {
    (c.saturating_add(OFFSET) >> CELL_SHIFT).clamp(0, SIDE as i32 - 1) as usize
}

#[inline(always)]
fn cell_of(l: i32, t: i32) -> usize {
    cell_axis(t) * SIDE + cell_axis(l)
}

/// One 32-byte contiguous block of unit indices belonging to a single cell.
#[derive(Clone, Copy, Debug)]
struct Block {
    units: [u16; BLOCK_CAP],
    next: u16,
    prev: u16,
    len: u8,
    _pad: u8,
}

const _: () = assert!(size_of::<Block>() == 32);

impl Default for Block {
    fn default() -> Self {
        Self {
            units: [0; BLOCK_CAP],
            next: NONE,
            prev: NONE,
            len: 0,
            _pad: 0,
        }
    }
}

/// Per-unit location inside [`Grid`]: its block and index within that block.
#[derive(Clone, Copy, Debug)]
struct Loc {
    block: u16,
    slot: u8,
}

impl Default for Loc {
    fn default() -> Self {
        Self {
            block: NONE,
            slot: 0,
        }
    }
}

/// 8-byte aligned box coordinates `[left, right, top, bottom]` so `shift` writes one 64-bit word.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C, align(8))]
struct Box4([i16; 4]);

/// Fixed-allocation flat-block 2D cell grid of units in the finder (narrow storage only).
#[derive(Clone, Debug)]
pub(super) struct Grid {
    /// Per-row bitmask of non-empty cells (`bit x` set iff `head[y * SIDE + x] != NONE`).
    row_bits: [u128; SIDE],
    /// Head block index of each cell, or [`NONE`].
    head: Box<[u16; CELLS]>,
    /// Pre-allocated pool of blocks (at most `unit_capacity` live at once).
    blocks: Vec<Block>,
    /// Head of the singly-linked free block list (chained through `Block::next`).
    free_head: u16,
    /// Per unit slot, its cached `[left, right, top, bottom]` in 16-bit coordinates.
    boxes: Box<[Box4]>,
    /// Per unit slot, its block location.
    loc: Vec<Loc>,
}

impl Grid {
    pub(super) fn new(unit_capacity: usize) -> Self {
        let mut blocks = vec![Block::default(); unit_capacity];
        for (i, blk) in blocks.iter_mut().enumerate() {
            blk.next = if i + 1 < unit_capacity {
                (i + 1) as u16
            } else {
                NONE
            };
        }
        Self {
            row_bits: [0; SIDE],
            head: Box::new([NONE; CELLS]),
            blocks,
            free_head: if unit_capacity > 0 { 0 } else { NONE },
            boxes: vec![Box4::default(); unit_capacity].into_boxed_slice(),
            loc: vec![Loc::default(); unit_capacity],
        }
    }

    #[inline]
    fn alloc_block(&mut self) -> u16 {
        let b = self.free_head;
        debug_assert_ne!(b, NONE, "grid block pool exhausted");
        let blk = &mut self.blocks[usize::from(b)];
        self.free_head = blk.next;
        blk.len = 0;
        blk.prev = NONE;
        blk.next = NONE;
        b
    }

    #[inline]
    fn free_block(&mut self, b: u16) {
        let blk = &mut self.blocks[usize::from(b)];
        blk.next = self.free_head;
        blk.prev = NONE;
        blk.len = 0;
        self.free_head = b;
    }

    #[inline(always)]
    pub(super) fn set_box(&mut self, u: usize, b: [i16; 4]) {
        self.boxes[u] = Box4(b);
    }

    #[inline(always)]
    fn get_box(&self, u: usize) -> [i16; 4] {
        self.boxes[u].0
    }

    pub(super) fn inserted(&mut self, unit: Slot, b: FinderBox) {
        let u = unit.index();
        let c = cell_of(b.left, b.top);
        self.set_box(
            u,
            [b.left as i16, b.right as i16, b.top as i16, b.bottom as i16],
        );
        self.link(u, c);
    }

    pub(super) fn removed(&mut self, unit: Slot, l: i32, t: i32) {
        let u = unit.index();
        debug_assert_ne!(self.loc[u].block, NONE, "grid unit missing on remove");
        if self.loc[u].block == NONE {
            return;
        }
        self.unlink(u, cell_of(l, t));
    }

    /// Move `unit` between cells after `(L, T)` crossed a cell boundary.
    pub(super) fn crossed_cell(
        &mut self,
        u: usize,
        old_l: i32,
        old_t: i32,
        new_l: i32,
        new_t: i32,
    ) {
        let old_c = cell_of(old_l, old_t);
        let new_c = cell_of(new_l, new_t);
        if old_c != new_c {
            self.unlink(u, old_c);
            self.link(u, new_c);
        }
    }

    #[inline]
    fn link(&mut self, u: usize, c: usize) {
        let h = self.head[c];
        if h != NONE && usize::from(self.blocks[usize::from(h)].len) < BLOCK_CAP {
            let blk = &mut self.blocks[usize::from(h)];
            let slot = blk.len;
            blk.units[usize::from(slot)] = u as u16;
            blk.len = slot + 1;
            self.loc[u] = Loc { block: h, slot };
        } else {
            let nb = self.alloc_block();
            let blk = &mut self.blocks[usize::from(nb)];
            blk.units[0] = u as u16;
            blk.len = 1;
            blk.next = h;
            if h != NONE {
                self.blocks[usize::from(h)].prev = nb;
            } else {
                self.row_bits[c / SIDE] |= 1u128 << (c % SIDE);
            }
            self.head[c] = nb;
            self.loc[u] = Loc { block: nb, slot: 0 };
        }
    }

    fn unlink(&mut self, u: usize, c: usize) {
        let loc = self.loc[u];
        let b = usize::from(loc.block);
        let slot = usize::from(loc.slot);
        self.loc[u].block = NONE;
        let last = usize::from(self.blocks[b].len) - 1;
        if slot != last {
            let moved = self.blocks[b].units[last];
            self.blocks[b].units[slot] = moved;
            self.loc[usize::from(moved)].slot = slot as u8;
        }
        self.blocks[b].len = last as u8;
        if last == 0 {
            let prev = self.blocks[b].prev;
            let next = self.blocks[b].next;
            if prev != NONE {
                self.blocks[usize::from(prev)].next = next;
            } else {
                self.head[c] = next;
                if next == NONE {
                    self.row_bits[c / SIDE] &= !(1u128 << (c % SIDE));
                }
            }
            if next != NONE {
                self.blocks[usize::from(next)].prev = prev;
            }
            self.free_block(b as u16);
        }
    }

    /// The inclusive `(x0, x1, y0, y1)` cell bounds for corners in `l0..=l1` by `t0..=t1`, or
    /// `None` if the cell count exceeds `max_cells`.
    #[inline]
    pub(super) fn cell_range(
        &self,
        l0: i32,
        l1: i32,
        t0: i32,
        t1: i32,
        max_cells: usize,
    ) -> Option<(usize, usize, usize, usize)> {
        if l0 > l1 || t0 > t1 {
            return Some((1, 0, 1, 0));
        }
        let (x0, x1) = (cell_axis(l0), cell_axis(l1));
        let (y0, y1) = (cell_axis(t0), cell_axis(t1));
        let count = (x1 - x0 + 1) * (y1 - y0 + 1);
        (count <= max_cells).then_some((x0, x1, y0, y1))
    }

    /// Visit every unit in `x0..=x1` by `y0..=y1`. Stops early and returns `false` if `f` returns
    /// `false`.
    #[inline]
    pub(super) fn for_each_in_cells(
        &self,
        (x0, x1, y0, y1): (usize, usize, usize, usize),
        mut f: impl FnMut(usize, [i16; 4]) -> bool,
    ) -> bool {
        if x0 > x1 {
            return true;
        }
        let x_mask = ((1u128 << (x1 - x0 + 1)) - 1) << x0;
        for y in y0..=y1 {
            let mut bits = self.row_bits[y] & x_mask;
            #[cfg(debug_assertions)]
            for x in x0..=x1 {
                debug_assert_eq!(
                    (bits >> x) & 1 != 0,
                    self.head[y * SIDE + x] != NONE,
                    "grid row_bits out of sync at ({x}, {y})"
                );
            }
            if bits == 0 {
                continue;
            }
            let row = y * SIDE;
            while bits != 0 {
                let x = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                let mut b = self.head[row + x];
                while b != NONE {
                    let blk = &self.blocks[usize::from(b)];
                    for &u in &blk.units[..usize::from(blk.len)] {
                        let u = usize::from(u);
                        if !f(u, self.get_box(u)) {
                            return false;
                        }
                    }
                    b = blk.next;
                }
            }
        }
        true
    }
}

/// Insertion-sort a small slice of packed `(order_key << 16) | unit_index` entries in place.
#[inline]
pub(super) fn sort_packed(buf: &mut [u32]) {
    for i in 1..buf.len() {
        let v = buf[i];
        let mut j = i;
        while j > 0 && buf[j - 1] > v {
            buf[j] = buf[j - 1];
            j -= 1;
        }
        buf[j] = v;
    }
}

impl crate::recopy::Recopy for Grid {
    fn recopy(&mut self, src: &Self) {
        let Self {
            row_bits,
            head,
            blocks,
            free_head,
            boxes,
            loc,
        } = self;
        *row_bits = src.row_bits;
        head.copy_from_slice(&src.head[..]);
        blocks.recopy(&src.blocks);
        *free_head = src.free_head;
        boxes.recopy(&src.boxes);
        loc.recopy(&src.loc);
    }
}

impl super::Finder {
    /// Collect unit obstacle edges for all four sides of a short-search expansion window
    /// `[minx, miny, maxx, maxy]` around `(x, y)` with inner offsets `o`, emitting each accepted
    /// unit's matching edges in exact finder array order per side.
    ///
    /// Returns `false` (emitting nothing) when the window spans too many cells, holds more than
    /// `MAX_EXPAND_HITS` (64) edges on a side, or uses wide storage, so the caller falls back to
    /// the 1D strip walk.
    #[inline]
    pub fn copy_unit_edges(
        &self,
        area: [i32; 4],
        pos: (i32, i32),
        o: [i32; 4],
        mut accept: impl FnMut(Slot) -> bool,
        mut emit: impl FnMut(usize, i16, i16, i16),
    ) -> bool {
        let super::Storage::Narrow(c) = &self.storage else {
            return false;
        };
        let [minx, miny, maxx, maxy] = area;
        let (x, y) = pos;
        let s0_lo = miny - o[0] - 1;
        let s0_hi = y - o[0] - 1;
        let s1_lo = x - o[1];
        let s1_hi = maxx - o[1] + 1;
        let s2_lo = y - o[2];
        let s2_hi = maxy - o[2] + 1;
        let s3_lo = minx - o[3] - 1;
        let s3_hi = x - o[3] - 1;
        let mx_hi = maxx - o[1];
        let mx_lo = minx - o[3];
        let my_hi = maxy - o[2];
        let my_lo = miny - o[0];

        let occ = &self.occupancy;
        let l0 = s3_lo.min(s1_lo).saturating_sub(occ.widths.1);
        let l1 = s1_hi.max(s3_hi) - occ.widths.0.min(0);
        let t0 = s0_lo.min(s2_lo).saturating_sub(occ.height);
        let t1 = s2_hi.max(s0_hi);
        let Some(cells) = self.grid.cell_range(l0, l1, t0, t1, MAX_EXPAND_CELLS) else {
            return false;
        };

        let mut bufs = [[0u32; MAX_EXPAND_HITS]; 4];
        let mut lens = [0usize; 4];
        let ok = self.grid.for_each_in_cells(cells, |u, b| {
            let [l, r, t, bo] = b.map(i32::from);
            let meets_x = (l <= mx_hi) & (r >= mx_lo);
            let meets_y = (t <= my_hi) & (bo >= my_lo);
            let m0 = meets_x & (bo >= s0_lo) & (bo <= s0_hi);
            let m1 = meets_y & (l >= s1_lo) & (l <= s1_hi);
            let m2 = meets_x & (t >= s2_lo) & (t <= s2_hi);
            let m3 = meets_y & (r >= s3_lo) & (r <= s3_hi);
            if !(m0 | m1 | m2 | m3) {
                return true;
            }
            if !accept(Slot::new(u)) {
                return true;
            }
            let p = c.pos[u];
            let push = |buf: &mut [u32; MAX_EXPAND_HITS], len: &mut usize, ord: u16| -> bool {
                if *len == MAX_EXPAND_HITS {
                    return false;
                }
                buf[*len] = (u32::from(ord) << 16) | (u as u32);
                *len += 1;
                true
            };
            if m0 && !push(&mut bufs[0], &mut lens[0], p[3]) {
                return false;
            }
            if m1 && !push(&mut bufs[1], &mut lens[1], p[0]) {
                return false;
            }
            if m2 && !push(&mut bufs[2], &mut lens[2], p[2]) {
                return false;
            }
            if m3 && !push(&mut bufs[3], &mut lens[3], p[1]) {
                return false;
            }
            true
        });
        if !ok {
            return false;
        }
        for s in 0..4 {
            let n = lens[s];
            if n > 1 {
                sort_packed(&mut bufs[s][..n]);
            }
            #[cfg(debug_assertions)]
            {
                use super::entry::Edge;
                let (axis, key, last, want_high) = match s {
                    0 => (super::Y, s0_lo, s0_hi, true),
                    1 => (super::X, s1_lo, s1_hi, false),
                    2 => (super::Y, s2_lo, s2_hi, false),
                    _ => (super::X, s3_lo, s3_hi, true),
                };
                let (a_lo, a_hi) = if s % 2 == 0 {
                    (mx_lo, mx_hi)
                } else {
                    (my_lo, my_hi)
                };
                let start = c.lower_bound(axis, key);
                let end = c.lower_bound(axis, last.saturating_add(1)).max(start);
                let mut idx = 0usize;
                for e in &c.axes[axis][start..end] {
                    if e.high() != want_high {
                        continue;
                    }
                    let [a0, a1] = e.across();
                    if a0 <= a_hi && a1 >= a_lo && accept(e.unit()) {
                        assert!(
                            idx < n,
                            "grid copy_unit_edges missed side {s} {:?}",
                            e.unit()
                        );
                        assert_eq!(
                            (bufs[s][idx] & 0xffff) as usize,
                            e.unit().index(),
                            "grid copy_unit_edges order mismatch on side {s}"
                        );
                        idx += 1;
                    }
                }
                assert_eq!(idx, n, "grid copy_unit_edges extra edge on side {s}");
            }
            for &packed in &bufs[s][..n] {
                let u = (packed & 0xffff) as usize;
                let [l, r, t, bo] = self.grid.get_box(u);
                let (ep, from, to) = match s {
                    0 => (bo, l, r),
                    1 => (l, t, bo),
                    2 => (t, l, r),
                    _ => (r, t, bo),
                };
                emit(s, ep, from, to);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finder::{Finder, FinderBox, X, Y};

    fn bx(left: i32, top: i32, right: i32, bottom: i32) -> FinderBox {
        FinderBox {
            left,
            top,
            right,
            bottom,
        }
    }

    fn strip_edges(
        f: &Finder,
        area: [i32; 4],
        pos: (i32, i32),
        o: [i32; 4],
        mut accept: impl FnMut(Slot) -> bool,
    ) -> [Vec<(i16, i16, i16)>; 4] {
        let [minx, miny, maxx, maxy] = area;
        let (x, y) = pos;
        let sides = [
            (
                Y,
                miny - o[0] - 1,
                y - o[0] - 1,
                true,
                minx - o[3],
                maxx - o[1],
            ),
            (
                X,
                x - o[1],
                maxx - o[1] + 1,
                false,
                miny - o[0],
                maxy - o[2],
            ),
            (
                Y,
                y - o[2],
                maxy - o[2] + 1,
                false,
                minx - o[3],
                maxx - o[1],
            ),
            (
                X,
                minx - o[3] - 1,
                x - o[3] - 1,
                true,
                miny - o[0],
                maxy - o[2],
            ),
        ];
        let mut out: [Vec<(i16, i16, i16)>; 4] = Default::default();
        for (s, (axis, lo, hi, want_high, a_lo, a_hi)) in sides.into_iter().enumerate() {
            let start = f.lower_bound(axis, lo);
            let end = f.lower_bound(axis, hi + 1).max(start);
            for i in start..end {
                let (u, ep, high) = f.axis_entry(axis, i);
                if high != want_high {
                    continue;
                }
                let [a0, a1] = f.axis_across(axis, i);
                if a0 <= a_hi && a1 >= a_lo && accept(u) {
                    out[s].push((ep as i16, a0 as i16, a1 as i16));
                }
            }
        }
        out
    }

    #[test]
    fn grid_handles_multi_block_cells_crossings_and_removals() {
        // Put 30 units in one 128px cell (> 2 blocks of 13), move some across cell boundaries,
        // remove half, and verify copy_unit_edges matches the 1D strip walk exactly.
        let mut f = Finder::new(40, 256, 160);
        for u in 0..30 {
            let x = 200 + (u as i32 % 5) * 8;
            let y = 200 + (u as i32 / 5) * 8;
            f.insert(Slot::new(u), bx(x, y, x + 16, y + 16));
        }
        // Cross 128px cell boundaries in both directions.
        for u in (0..30).step_by(3) {
            f.shift(Slot::new(u), 140, -100);
        }
        for u in (1..30).step_by(2) {
            f.remove(Slot::new(u));
        }
        // Reinsert into freed slots to exercise block reuse.
        for u in (1..15).step_by(2) {
            f.insert(Slot::new(u), bx(210, 210, 230, 230));
        }
        let area = [100, 80, 420, 340];
        let pos = (250, 210);
        let o = [10, 10, 10, 10];
        let accept = |u: Slot| !u.index().is_multiple_of(4);
        let mut got: [Vec<(i16, i16, i16)>; 4] = Default::default();
        assert!(f.copy_unit_edges(area, pos, o, accept, |s, ep, from, to| {
            got[s].push((ep, from, to));
        }));
        assert_eq!(got, strip_edges(&f, area, pos, o, accept));
    }

    #[test]
    fn copy_unit_edges_falls_back_on_overflow_or_wide_window() {
        let mut f = Finder::new(80, 256, 160);
        for u in 0..70 {
            f.insert(Slot::new(u), bx(200, 200, 210, 210));
        }
        let mut emitted = 0usize;
        // More than MAX_EXPAND_HITS (64) on one side -> falls back cleanly emitting nothing.
        assert!(!f.copy_unit_edges(
            [100, 100, 300, 300],
            (150, 150),
            [0; 4],
            |_| true,
            |_, _, _, _| {
                emitted += 1;
            }
        ));
        assert_eq!(emitted, 0);
        // Window spanning more than MAX_EXPAND_CELLS -> falls back cleanly.
        assert!(!f.copy_unit_edges(
            [0, 0, 2000, 2000],
            (1000, 1000),
            [0; 4],
            |_| true,
            |_, _, _, _| {
                emitted += 1;
            }
        ));
        assert_eq!(emitted, 0);
    }
}
