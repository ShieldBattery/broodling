//! A coarse count of the finder's units by owner and area, which can prove that no unit of some
//! owners is in a border query's result without walking the arrays.
//!
//! Each unit in the finder is counted once, under its key and domain (its owner and whether it
//! flies, as the caller gives them with [`Finder::set_key_with_domain`]) in the cell holding the
//! top-left corner `(L, T)` of its stored box.
//! The counts change wherever that corner or the key does: insertion, removal, a move that
//! crosses a cell edge, a key change of a unit in the finder, and import.

use super::{Finder, FinderBox, Rect, Storage};
use crate::list::Slot;

/// Cells are 256 pixels square. Coordinates are offset so that a box reaching a little past the
/// map's top or left edge has a cell of its own; anything past the grid is counted in its edge
/// cells, and queries clamp the same way.
pub(super) const CELL_SHIFT: u32 = 8;
const OFFSET: i32 = 512;
/// Cells per side: enough for a 256-tile map (8192 pixels) and the offset.
const SIDE: usize = 40;
/// Keys are owners, below 16; a larger key is counted as 15. Bit 4 (`0x10`) separates flying
/// units (`16..32`) from ground units (`0..16`) so acquisition skips scans when only the wrong
/// domain occupies the area.
const KEYS: usize = 16;
const DOMAIN_KEYS: usize = KEYS * 2;
const KEY_MASK: u8 = 0x0f;
const FLYING_BIT: u8 = 0x10;

#[derive(Clone, Debug)]
pub(crate) struct Occupancy {
    /// Per unit slot, `(u8::from(flying) << 4) | (key & 0x0f)`.
    keys: Vec<u8>,
    /// Per cell, a count of the units of each `(domain, key)`.
    counts: Vec<[u16; DOMAIN_KEYS]>,
    /// Per cell, the `(domain, key)` bits whose count is not zero (row-major `[y][x]`):
    /// bits `0..16` for ground keys, bits `16..32` for flying keys.
    present: Box<[[u32; SIDE]; SIDE]>,
    /// The least and greatest `R - L` of any box ever counted, zero included.
    pub(super) widths: (i32, i32),
    /// The least and greatest `B - T` of any box ever counted, zero included.
    pub(super) heights: (i32, i32),
    /// The greatest `B - T` of any box ever counted, zero included.
    pub(super) height: i32,
}

fn cell_axis(c: i32) -> usize {
    (c.saturating_add(OFFSET) >> CELL_SHIFT).clamp(0, SIDE as i32 - 1) as usize
}

fn cell(l: i32, t: i32) -> usize {
    cell_axis(t) * SIDE + cell_axis(l)
}

impl Occupancy {
    pub(super) fn new(unit_capacity: usize) -> Self {
        Self {
            keys: vec![0; unit_capacity],
            counts: vec![[0; DOMAIN_KEYS]; SIDE * SIDE],
            present: Box::new([[0; SIDE]; SIDE]),
            widths: (0, 0),
            heights: (0, 0),
            height: 0,
        }
    }

    fn add(&mut self, slot: u8, at: usize) {
        let k = usize::from(slot);
        self.counts[at][k] += 1;
        self.present[at / SIDE][at % SIDE] |= 1u32 << k;
    }

    fn sub(&mut self, slot: u8, at: usize) {
        let k = usize::from(slot);
        self.counts[at][k] -= 1;
        if self.counts[at][k] == 0 {
            self.present[at / SIDE][at % SIDE] &= !(1u32 << k);
        }
    }

    pub(super) fn key(&self, unit: Slot) -> u8 {
        self.keys[unit.index()] & KEY_MASK
    }

    pub(super) fn flying(&self, unit: Slot) -> bool {
        self.keys[unit.index()] & FLYING_BIT != 0
    }

    fn raw_key(&self, unit: Slot) -> u8 {
        self.keys[unit.index()]
    }

    pub(super) fn inserted(&mut self, unit: Slot, b: FinderBox) {
        let w = b.right.saturating_sub(b.left);
        self.widths = (self.widths.0.min(w), self.widths.1.max(w));
        let h = b.bottom.saturating_sub(b.top);
        self.heights = (self.heights.0.min(h), self.heights.1.max(h));
        self.height = self.heights.1;
        self.add(self.raw_key(unit), cell(b.left, b.top));
    }

    pub(super) fn removed(&mut self, unit: Slot, l: i32, t: i32) {
        self.sub(self.raw_key(unit), cell(l, t));
    }

    /// The unit's corner moved from `old` to `new`.
    #[inline]
    pub(super) fn moved(&mut self, unit: Slot, old: (i32, i32), new: (i32, i32)) {
        // `OFFSET` is a multiple of the cell width, so two coordinates in one cell agree above
        // the cell bits; most moves stay in their cell.
        if ((old.0 ^ new.0) | (old.1 ^ new.1)) >> CELL_SHIFT != 0 {
            self.crossed(unit, old, new);
        } else {
            debug_assert_eq!(cell(old.0, old.1), cell(new.0, new.1));
        }
    }

    #[cold]
    #[inline(never)]
    fn crossed(&mut self, unit: Slot, old: (i32, i32), new: (i32, i32)) {
        let (a, b) = (cell(old.0, old.1), cell(new.0, new.1));
        if a != b {
            let k = self.raw_key(unit);
            self.sub(k, a);
            self.add(k, b);
        }
    }

    pub(super) fn rekey(&mut self, unit: Slot, key: u8, flying: bool, corner: Option<(i32, i32)>) {
        let raw = key.min(KEYS as u8 - 1) | if flying { FLYING_BIT } else { 0 };
        let old = self.keys[unit.index()];
        if raw == old {
            return;
        }
        if let Some((l, t)) = corner {
            let at = cell(l, t);
            self.sub(old, at);
            self.add(raw, at);
        }
        self.keys[unit.index()] = raw;
    }

    /// The `(domain, key)` bits of units whose corner lies in `l0..l1` by `t0..t1`, and perhaps
    /// of others near.
    #[inline]
    pub(super) fn keys_near_domain(&self, l0: i32, l1: i32, t0: i32, t1: i32) -> u32 {
        let (x0, x1) = (cell_axis(l0), cell_axis(l1 - 1));
        let (y0, y1) = (cell_axis(t0), cell_axis(t1 - 1));
        let mut keys = 0u32;
        for row in &self.present[y0..=y1] {
            for &p in &row[x0..=x1] {
                keys |= p;
            }
        }
        keys
    }
}

impl Finder {
    /// Give `unit` the key the finder counts it under (its owner), recording it as ground.
    /// Production callers must use [`Self::set_key_with_domain`].
    #[cfg(test)]
    pub fn set_key(&mut self, unit: Slot, key: u8) {
        self.set_key_with_domain(unit, key, false);
    }

    /// Give `unit` the key the finder counts it under (its owner; a key above 15 counts as 15),
    /// and record whether it is flying for the domain-split counts.
    pub fn set_key_with_domain(&mut self, unit: Slot, key: u8, flying: bool) {
        let corner = self.corner(unit);
        self.occupancy.rekey(unit, key, flying, corner);
        let clamped = self.occupancy.key(unit);
        match &mut self.storage {
            Storage::Narrow(c) => c.set_unit_key(unit, clamped),
            Storage::Wide(c) => c.set_unit_key(unit, clamped),
        }
    }

    /// Whether `unit` was last recorded as flying via [`Self::set_key_with_domain`].
    pub fn key_flying(&self, unit: Slot) -> bool {
        self.occupancy.flying(unit)
    }

    /// The key `unit` is counted under, the one a keyed query filters it by.
    pub fn key(&self, unit: Slot) -> u8 {
        self.occupancy.key(unit)
    }

    /// Each unit in the finder with its key.
    pub fn keys(&self) -> impl Iterator<Item = (Slot, u8)> + '_ {
        (0..self.capacity())
            .map(Slot::new)
            .filter(|&u| self.contains(u))
            .map(|u| (u, self.key(u)))
    }

    /// The stored `(L, T)` of a unit in the finder.
    pub(super) fn corner(&self, unit: Slot) -> Option<(i32, i32)> {
        match &self.storage {
            Storage::Narrow(c) => c.corner(unit),
            Storage::Wide(c) => c.corner(unit),
        }
    }

    /// False only if a border query over `rect` (spec 4.1) would return no unit whose key is in
    /// `keys` (bit `k` for key `k`; keys above 15 are bit 15).
    ///
    /// A unit the border query returns has an x edge in `left..right`, its `T` below `bottom`
    /// and its `B` at least `top`. With `w` the least and `W` the greatest `R - L` of the boxes
    /// counted and `H` the greatest `B - T`, its `L` is in `left - W..right - w` and its `T` in
    /// `top - H..bottom`.
    pub fn may_hold(&self, rect: Rect, keys: u16) -> bool {
        self.may_hold_mask_domain(rect, keys, true, true) != 0
    }

    /// Subset of `keys` whose occupancy cells intersect the candidate region of `rect`.
    /// Zero iff [`Self::may_hold`] is false.
    #[inline]
    pub fn may_hold_mask(&self, rect: Rect, keys: u16) -> u16 {
        self.may_hold_mask_domain(rect, keys, true, true)
    }

    /// Like [`Self::may_hold_mask`], restricting to ground units (`want_ground`), flying units
    /// (`want_air`), or both.
    #[inline]
    pub fn may_hold_mask_domain(
        &self,
        rect: Rect,
        keys: u16,
        want_ground: bool,
        want_air: bool,
    ) -> u16 {
        let (left, top) = (i32::from(rect.left), i32::from(rect.top));
        let (right, bottom) = (i32::from(rect.right), i32::from(rect.bottom));
        if left >= right || top >= bottom || (!want_ground && !want_air) {
            return 0;
        }
        let o = &self.occupancy;
        let near = o.keys_near_domain(
            left.saturating_sub(o.widths.1),
            right.saturating_sub(o.widths.0),
            top.saturating_sub(o.height),
            bottom,
        );
        let mut present = 0u16;
        if want_ground {
            present |= near as u16;
        }
        if want_air {
            present |= (near >> 16) as u16;
        }
        present & keys
    }

    /// The units of [`Self::border_query`] over `rect` whose key is in `keys`, in its order,
    /// into `out` (cleared first). Only once the generation window is closed (spec 4.6), when
    /// the query reads and writes no marks.
    pub fn border_query_keyed(&self, rect: Rect, keys: u16, out: &mut Vec<Slot>) {
        out.clear();
        self.border_each_keyed_while(rect, keys, |u| {
            out.push(u);
            true
        });
    }

    /// Stream the units of [`Self::border_query_keyed`] to `f` in exact order without a buffer,
    /// stopping early as soon as `f` returns `false`.
    #[inline]
    pub fn border_each_keyed_while(&self, rect: Rect, keys: u16, f: impl FnMut(Slot) -> bool) {
        debug_assert!(!self.generation_window_open());
        let active = self.may_hold_mask(rect, keys);
        if active == 0 {
            return;
        }
        self.border_each_active_while(rect, active, f);
    }

    /// Like [`Self::border_each_keyed_while`] when the caller already obtained a nonzero `active`
    /// key mask from [`Self::may_hold_mask`].
    #[inline]
    pub fn border_each_active_while(
        &self,
        rect: Rect,
        active: u16,
        mut f: impl FnMut(Slot) -> bool,
    ) {
        debug_assert!(!self.generation_window_open());
        debug_assert_ne!(active, 0);
        let o = &self.occupancy;
        match &self.storage {
            Storage::Narrow(c) => c.border_late_keyed(rect, active, |u| o.key(u), f),
            Storage::Wide(c) => Self::border_late_keyed_wide(c, o, rect, active, &mut f),
        }
    }

    #[cold]
    #[inline(never)]
    fn border_late_keyed_wide(
        c: &super::Core<super::entry::WideEdge, u32>,
        o: &Occupancy,
        rect: Rect,
        keys: u16,
        f: &mut dyn FnMut(Slot) -> bool,
    ) {
        c.border_late_keyed(rect, keys, |u| o.key(u), f);
    }
}

impl crate::recopy::Recopy for Occupancy {
    fn recopy(&mut self, src: &Self) {
        let Self {
            keys,
            counts,
            present,
            widths,
            heights,
            height,
        } = self;
        keys.recopy(&src.keys);
        counts.recopy(&src.counts);
        present.copy_from_slice(&src.present[..]);
        *widths = src.widths;
        *heights = src.heights;
        *height = src.height;
    }
}

#[cfg(test)]
impl Finder {
    /// Assert the counts are those of the units in the finder, recounted from their boxes.
    pub(super) fn assert_occupancy(&self) {
        let mut fresh = Occupancy::new(self.capacity());
        fresh.keys.clone_from(&self.occupancy.keys);
        for u in 0..self.capacity() {
            if let Some(b) = self.stored_box(Slot::new(u)) {
                fresh.inserted(Slot::new(u), b);
            }
        }
        assert_eq!(fresh.counts, self.occupancy.counts, "counts");
        assert_eq!(fresh.present, self.occupancy.present, "present");
    }
}
