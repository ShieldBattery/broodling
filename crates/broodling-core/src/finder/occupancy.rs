//! A coarse count of the finder's units by owner and area, which can prove that no unit of some
//! owners is in a border query's result without walking the arrays.
//!
//! Each unit in the finder is counted once, under its key (its owner, as the caller gives it
//! with [`Finder::set_key`]) in the cell holding the top-left corner `(L, T)` of its stored box.
//! The counts change wherever that corner or the key does: insertion, removal, a move that
//! crosses a cell edge, a key change of a unit in the finder, and import.

use super::{Finder, FinderBox, NOT_IN, Rect, X};
use crate::list::Slot;

/// Cells are 256 pixels square. Coordinates are offset so that a box reaching a little past the
/// map's top or left edge has a cell of its own; anything past the grid is counted in its edge
/// cells, and queries clamp the same way.
const CELL_SHIFT: u32 = 8;
const OFFSET: i32 = 512;
/// Cells per side: enough for a 256-tile map (8192 pixels) and the offset.
const SIDE: usize = 40;
/// Keys are owners, below 16; a larger key is counted as 15.
const KEYS: usize = 16;

#[derive(Clone, Debug)]
pub(crate) struct Occupancy {
    /// Per unit slot, the key it was last given.
    keys: Vec<u8>,
    /// Per cell, a count of the units of each key.
    counts: Vec<[u16; KEYS]>,
    /// Per cell, the keys whose count is not zero.
    present: Vec<u16>,
    /// The least and greatest `R - L` of any box ever counted, zero included.
    pub(super) widths: (i32, i32),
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
            counts: vec![[0; KEYS]; SIDE * SIDE],
            present: vec![0; SIDE * SIDE],
            widths: (0, 0),
            height: 0,
        }
    }

    fn add(&mut self, key: u8, at: usize) {
        let k = usize::from(key);
        self.counts[at][k] += 1;
        self.present[at] |= 1 << k;
    }

    fn sub(&mut self, key: u8, at: usize) {
        let k = usize::from(key);
        self.counts[at][k] -= 1;
        if self.counts[at][k] == 0 {
            self.present[at] &= !(1 << k);
        }
    }

    pub(super) fn key(&self, unit: Slot) -> u8 {
        self.keys[unit.index()]
    }

    pub(super) fn inserted(&mut self, unit: Slot, b: FinderBox) {
        let w = b.right.saturating_sub(b.left);
        self.widths = (self.widths.0.min(w), self.widths.1.max(w));
        self.height = self.height.max(b.bottom.saturating_sub(b.top));
        self.add(self.key(unit), cell(b.left, b.top));
    }

    pub(super) fn removed(&mut self, unit: Slot, l: i32, t: i32) {
        self.sub(self.key(unit), cell(l, t));
    }

    /// The unit's corner moved from `old` to `new`.
    pub(super) fn moved(&mut self, unit: Slot, old: (i32, i32), new: (i32, i32)) {
        let (a, b) = (cell(old.0, old.1), cell(new.0, new.1));
        if a != b {
            let k = self.key(unit);
            self.sub(k, a);
            self.add(k, b);
        }
    }

    pub(super) fn rekey(&mut self, unit: Slot, key: u8, corner: Option<(i32, i32)>) {
        let key = key.min(KEYS as u8 - 1);
        if let Some((l, t)) = corner {
            let at = cell(l, t);
            self.sub(self.key(unit), at);
            self.add(key, at);
        }
        self.keys[unit.index()] = key;
    }

    /// The keys of units whose corner lies in `l0..l1` by `t0..t1`, and perhaps of others near.
    fn keys_near(&self, l0: i32, l1: i32, t0: i32, t1: i32) -> u16 {
        let (x0, x1) = (cell_axis(l0), cell_axis(l1 - 1));
        let (y0, y1) = (cell_axis(t0), cell_axis(t1 - 1));
        let mut keys = 0;
        for y in y0..=y1 {
            for &p in &self.present[y * SIDE + x0..=y * SIDE + x1] {
                keys |= p;
            }
        }
        keys
    }
}

impl Finder {
    /// Give `unit` the key the finder counts it under (its owner). A unit in the finder moves
    /// between counts; one outside is counted under the key when inserted.
    pub fn set_key(&mut self, unit: Slot, key: u8) {
        let corner = self.corner(unit);
        self.occupancy.rekey(unit, key, corner);
    }

    /// Each unit in the finder with its key.
    pub fn keys(&self) -> impl Iterator<Item = (Slot, u8)> + '_ {
        (0..self.pos.len())
            .map(Slot::new)
            .filter(|&u| self.contains(u))
            .map(|u| (u, self.occupancy.key(u)))
    }

    /// The stored `(L, T)` of a unit in the finder.
    pub(super) fn corner(&self, unit: Slot) -> Option<(i32, i32)> {
        let p = self.pos[unit.index()][0];
        (p != NOT_IN).then(|| {
            let e = self.axes[X][p as usize];
            (e.coord, e.across[0])
        })
    }

    /// False only if a border query over `rect` (spec 4.1) would return no unit whose key is in
    /// `keys` (bit `k` for key `k`; keys above 15 are bit 15).
    ///
    /// A unit the border query returns has an x edge in `left..right`, its `T` below `bottom`
    /// and its `B` at least `top`. With `w` the least and `W` the greatest `R - L` of the boxes
    /// counted and `H` the greatest `B - T`, its `L` is in `left - W..right - w` and its `T` in
    /// `top - H..bottom`.
    pub fn may_hold(&self, rect: Rect, keys: u16) -> bool {
        let (left, top) = (i32::from(rect.left), i32::from(rect.top));
        let (right, bottom) = (i32::from(rect.right), i32::from(rect.bottom));
        if left >= right || top >= bottom {
            // The walk or the y range is empty.
            return false;
        }
        let o = &self.occupancy;
        let near = o.keys_near(
            left.saturating_sub(o.widths.1),
            right.saturating_sub(o.widths.0),
            top.saturating_sub(o.height),
            bottom,
        );
        near & keys != 0
    }

    /// The units of [`Self::border_query`] over `rect` whose key is in `keys`, in its order,
    /// into `out` (cleared first). Only once the generation window is closed (spec 4.6), when
    /// the query reads and writes no marks.
    pub fn border_query_keyed(&self, rect: Rect, keys: u16, out: &mut Vec<Slot>) {
        debug_assert!(!self.generation_window_open());
        out.clear();
        if !self.may_hold(rect, keys) {
            return;
        }
        let o = &self.occupancy;
        self.border_late(rect, |u| {
            if keys >> o.key(u) & 1 != 0 {
                out.push(u);
            }
        });
    }
}

impl crate::recopy::Recopy for Occupancy {
    fn recopy(&mut self, src: &Self) {
        let Self {
            keys,
            counts,
            present,
            widths,
            height,
        } = self;
        keys.recopy(&src.keys);
        counts.recopy(&src.counts);
        present.recopy(&src.present);
        *widths = src.widths;
        *height = src.height;
    }
}

#[cfg(test)]
impl Finder {
    /// Assert the counts are those of the units in the finder, recounted from their boxes.
    pub(super) fn assert_occupancy(&self) {
        let mut fresh = Occupancy::new(self.pos.len());
        fresh.keys.clone_from(&self.occupancy.keys);
        for u in 0..self.pos.len() {
            if let Some(b) = self.stored_box(Slot::new(u)) {
                fresh.inserted(Slot::new(u), b);
            }
        }
        assert_eq!(fresh.counts, self.occupancy.counts, "counts");
        assert_eq!(fresh.present, self.occupancy.present, "present");
    }
}
