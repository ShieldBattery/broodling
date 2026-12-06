//! The unit finder (unit-finder spec): two sorted arrays of unit edges and the queries over them.
//!
//! The arrays are the order authority. Every query returns units in the order the arrays fix, and
//! that order depends on how entries with equal coordinates were arranged by earlier inserts,
//! removals and moves (spec 3), so the arrangement is carried exactly as state.
//!
//! Everything is allocated in [`Finder::new`] from the unit capacity. Queries write into a
//! caller-provided `Vec<Slot>`; callers reserve `capacity + 1` entries up front (spec 6) and the
//! queries never grow it beyond that, except the movement sweep, which keeps duplicates (spec 4.3)
//! and may need up to four entries per unit.

mod among;
mod bands;
mod extent;
mod import;
mod member;
mod nearest;
mod occupancy;
mod query;

#[cfg(test)]
mod among_tests;
#[cfg(test)]
mod model;
#[cfg(test)]
mod nearest_tests;
#[cfg(test)]
mod query_tests;
#[cfg(test)]
mod tests;

pub use extent::max_extents;
pub use import::ImportError;
pub use nearest::Origin;

use crate::list::Slot;
use std::sync::atomic::{AtomicU8, Ordering};

/// The border-query generation from the fourth query on: no stale mark can equal it any more.
const LATE: u8 = 4;

/// A rectangle `{left, top, right, bottom}` of signed 16-bit values, as every query takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i16,
    pub top: i16,
    pub right: i16,
    pub bottom: i16,
}

impl Rect {
    pub const fn new(left: i16, top: i16, right: i16, bottom: i16) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }
}

/// A unit's finder box (spec 1): the four stored coordinates, both edges inclusive.
///
/// `left = x - collision left`, `right = x + collision right`, and likewise for `top` and
/// `bottom`, in 32 bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FinderBox {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// One sorted-array entry. `high` says whether it is the unit's `R`/`B` edge rather than `L`/`T`.
///
/// `across` repeats the unit's two stored coordinates on the other axis (`T` and `B` in an x
/// entry, `L` and `R` in a y entry), so that a walk along one array tests the other axis without
/// leaving it. Every write of a stored coordinate writes its copies too: insertion, [`Finder::shift`]
/// and import set them, and nothing else changes a coordinate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    coord: i32,
    unit: Slot,
    high: bool,
    across: [i32; 2],
}

/// Indices of the x and y arrays in [`Finder::axes`].
const X: usize = 0;
const Y: usize = 1;
/// A back-index value for "this edge is not in an array".
const NOT_IN: u32 = u32::MAX;

/// A byte the queries read and write through a shared reference. A relaxed atomic rather than
/// a cell, so that a game stays `Sync`; a relaxed load or store of a byte is a plain move.
#[derive(Debug, Default)]
pub(crate) struct Mark(AtomicU8);

impl Mark {
    pub(crate) const fn new(v: u8) -> Self {
        Self(AtomicU8::new(v))
    }

    pub(crate) fn get(&self) -> u8 {
        self.0.load(Ordering::Relaxed)
    }

    pub(crate) fn set(&self, v: u8) {
        self.0.store(v, Ordering::Relaxed);
    }
}

impl Clone for Mark {
    fn clone(&self) -> Self {
        Self::new(self.get())
    }
}

/// The unit finder: the x and y arrays, the per-unit back-indices and the query scratch marks.
#[derive(Clone, Debug)]
pub struct Finder {
    /// The x array (`L`, `R` entries) and the y array (`T`, `B` entries), sorted ascending.
    axes: [Vec<Entry>; 2],
    /// Per array, where each band of coordinates begins: a lower bound without a full search.
    bands: [bands::Bands; 2],
    /// Per unit, the array positions of its `L`, `R`, `T`, `B` entries, or [`NOT_IN`].
    pos: Vec<[u32; 4]>,
    /// Per unit, the queries' shared scratch mark (spec 4.5): zero between queries but for the
    /// stale generations the first border queries leave (spec 4.6). Written through `&self`, so
    /// that a border query can run inside another search's predicate.
    marks: Vec<Mark>,
    /// The border-query generation while it is 1 to 3, then [`LATE`] (spec 4.6).
    generation: Mark,
    max_width: i16,
    max_height: i16,
    /// The units counted by key and area, to rule out border queries without a walk.
    occupancy: occupancy::Occupancy,
    /// The farthest any unit's position has been from each stored edge when its box was given,
    /// `[left, top, right, bottom]`: what the caller reported with [`Finder::widen_extent`].
    extent: [i32; 4],
}

impl Finder {
    /// An empty finder for `unit_capacity` units. `max_width` and `max_height` are the largest
    /// collision extents over all unit types ([`max_extents`], spec 5).
    pub fn new(unit_capacity: usize, max_width: i16, max_height: i16) -> Self {
        Self {
            axes: [
                Vec::with_capacity(2 * unit_capacity),
                Vec::with_capacity(2 * unit_capacity),
            ],
            bands: [bands::Bands::new(), bands::Bands::new()],
            pos: vec![[NOT_IN; 4]; unit_capacity],
            marks: vec![Mark::new(0); unit_capacity],
            generation: Mark::new(0),
            max_width,
            max_height,
            occupancy: occupancy::Occupancy::new(unit_capacity),
            extent: [0; 4],
        }
    }

    /// Note that a box was given whose unit's position is this far inside each of its edges
    /// (`[left, top, right, bottom]`). A box keeps its distances as it moves.
    pub fn widen_extent(&mut self, extent: [i32; 4]) {
        for (m, e) in self.extent.iter_mut().zip(extent) {
            *m = (*m).max(e);
        }
    }

    /// The largest distances noted with [`Self::widen_extent`]: a bound on how far any unit's
    /// position is from each of its stored edges, if the caller noted every box it gave.
    pub fn extent(&self) -> [i32; 4] {
        self.extent
    }

    /// The number of units in the finder.
    pub fn unit_count(&self) -> usize {
        self.axes[X].len() / 2
    }

    /// Entries in the x (`axis` 0) or y (`axis` 1) array.
    pub fn axis_len(&self, axis: usize) -> usize {
        self.axes[axis].len()
    }

    /// Entry `index` of the x (`axis` 0) or y (`axis` 1) array: its unit, its stored coordinate
    /// and whether it is the unit's high edge (`R` or `B`), that is, whether the unit's `R` or `B`
    /// back-index names it.
    pub fn axis_entry(&self, axis: usize, index: usize) -> (Slot, i32, bool) {
        let e = self.axes[axis][index];
        (e.unit, e.coord, e.high)
    }

    /// The other array's stored coordinates of entry `index`'s unit: its `T` and `B` for an x
    /// entry, its `L` and `R` for a y entry.
    pub fn axis_across(&self, axis: usize, index: usize) -> [i32; 2] {
        self.axes[axis][index].across
    }

    /// Whether `unit` is in the finder.
    pub fn contains(&self, unit: Slot) -> bool {
        self.pos[unit.index()][0] != NOT_IN
    }

    /// The four stored coordinates of `unit`, or `None` if it is not in the finder.
    pub fn stored_box(&self, unit: Slot) -> Option<FinderBox> {
        let p = self.pos[unit.index()];
        if p[0] == NOT_IN {
            return None;
        }
        let l = self.axes[X][p[0] as usize];
        Some(FinderBox {
            left: l.coord,
            right: self.axes[X][p[1] as usize].coord,
            top: l.across[0],
            bottom: l.across[1],
        })
    }

    /// Spec 3.1, `add_to_position_search`: `L` into x, `T` into y, then `R` into x and `B` into
    /// y, each at `lower_bound` so a new edge lands before every equal one.
    ///
    /// The unit must not already be in the finder.
    pub fn insert(&mut self, unit: Slot, b: FinderBox) {
        debug_assert!(!self.contains(unit), "unit is already in the finder");
        let (xs, ys) = ([b.left, b.right], [b.top, b.bottom]);
        // The two arrays are independent, so each takes its pair in one pass.
        self.insert_pair(X, unit, xs, ys);
        self.insert_pair(Y, unit, ys, xs);
        self.occupancy.inserted(unit, b);
    }

    /// Spec 3.2: erase `R` and `B`, then `L` and `T`. Does nothing for a unit not in the finder.
    /// The relative order of the remaining entries never changes.
    pub fn remove(&mut self, unit: Slot) {
        let Some((l, t)) = self.corner(unit) else {
            return;
        };
        self.occupancy.removed(unit, l, t);
        self.remove_pair(X, unit);
        self.remove_pair(Y, unit);
    }

    /// Spec 3.3, `update_unit_position_search`: move `unit`'s box by `(dx, dy)`.
    ///
    /// All four stored coordinates change first, then each axis's edges bubble, leading edge
    /// first, past strictly smaller (moving up) or strictly greater (moving down) neighbors: an
    /// edge moving up lands before equal coordinates, one moving down lands after them.
    pub fn shift(&mut self, unit: Slot, dx: i32, dy: i32) {
        if !self.contains(unit) || (dx == 0 && dy == 0) {
            return;
        }
        let p = self.pos[unit.index()];
        for (slot, &at) in p.iter().enumerate() {
            let (d, cross) = if slot < 2 { (dx, dy) } else { (dy, dx) };
            let e = &mut self.axes[slot / 2][at as usize];
            let old = e.coord;
            e.coord = e.coord.wrapping_add(d);
            e.across = e.across.map(|c| c.wrapping_add(cross));
            self.bands[slot / 2].moved(old, e.coord);
        }
        // The `L` entry holds the corner `(L, T)`.
        let l = self.axes[X][p[0] as usize];
        let new = (l.coord, l.across[0]);
        let old = (new.0.wrapping_sub(dx), new.1.wrapping_sub(dy));
        self.occupancy.moved(unit, old, new);
        for (axis, d) in [(X, dx), (Y, dy)] {
            if d > 0 {
                self.bubble_up(axis, unit, true);
                self.bubble_up(axis, unit, false);
            } else if d < 0 {
                self.bubble_down(axis, unit, false);
                self.bubble_down(axis, unit, true);
            }
        }
    }

    /// Insert the low edge at `lower_bound(low)`, then the high edge at `lower_bound(high)`
    /// (which lands before the low edge if they are equal), with one shift of the entries
    /// after and one renumbering.
    fn insert_pair(&mut self, axis: usize, unit: Slot, [low, high]: [i32; 2], across: [i32; 2]) {
        let (i, j) = (self.lower_bound(axis, low), self.lower_bound(axis, high));
        self.bands[axis].inserted(low);
        self.bands[axis].inserted(high);
        let a = &mut self.axes[axis];
        let entry = |coord, high| Entry {
            coord,
            unit,
            high,
            across,
        };
        let (first, second) = if low < high {
            ((i, entry(low, false)), (j + 1, entry(high, true)))
        } else {
            ((j, entry(high, true)), (i + 1, entry(low, false)))
        };
        let n = a.len();
        a.extend([first.1, second.1]);
        a.copy_within(second.0 - 1..n, second.0 + 1);
        a.copy_within(first.0..second.0 - 1, first.0 + 1);
        a[first.0] = first.1;
        a[second.0] = second.1;
        self.renumber(axis, first.0);
    }

    /// Erase both of the unit's entries on `axis`, keeping the order of the rest, with one shift
    /// and one renumbering of the entries moved down.
    fn remove_pair(&mut self, axis: usize, unit: Slot) {
        let p = &mut self.pos[unit.index()][axis * 2..axis * 2 + 2];
        let (lo, hi) = (p[0].min(p[1]) as usize, p[0].max(p[1]) as usize);
        p.fill(NOT_IN);
        let a = &mut self.axes[axis];
        for at in [lo, hi] {
            self.bands[axis].removed(a[at].coord);
        }
        let n = a.len();
        a.copy_within(lo + 1..hi, lo);
        a.copy_within(hi + 1..n, hi - 1);
        a.truncate(n - 2);
        self.renumber(axis, lo);
    }

    /// Point the back-indices of every entry from `from` on at their current positions.
    fn renumber(&mut self, axis: usize, from: usize) {
        for (i, e) in self.axes[axis].iter().enumerate().skip(from) {
            self.pos[e.unit.index()][axis * 2 + usize::from(e.high)] = i as u32;
        }
    }

    /// Move the unit's edge toward higher indices past every following entry strictly smaller
    /// than it: the game's adjacent swaps, with each passed entry moved and renumbered once.
    #[inline]
    fn bubble_up(&mut self, axis: usize, unit: Slot, high: bool) {
        let slot = axis * 2 + usize::from(high);
        let i = self.pos[unit.index()][slot] as usize;
        let a = &self.axes[axis];
        // Most moves pass no neighbor.
        if a.get(i + 1).is_some_and(|n| n.coord < a[i].coord) {
            self.bubble_up_from(axis, slot, i);
        }
    }

    fn bubble_up_from(&mut self, axis: usize, slot: usize, mut i: usize) {
        let a = &mut self.axes[axis];
        let e = a[i];
        while let Some(&n) = a.get(i + 1).filter(|n| n.coord < e.coord) {
            a[i] = n;
            self.pos[n.unit.index()][axis * 2 + usize::from(n.high)] = i as u32;
            i += 1;
        }
        a[i] = e;
        self.pos[e.unit.index()][slot] = i as u32;
    }

    /// Move the unit's edge toward lower indices past every preceding entry strictly greater
    /// than it, each passed entry moved and renumbered once.
    #[inline]
    fn bubble_down(&mut self, axis: usize, unit: Slot, high: bool) {
        let slot = axis * 2 + usize::from(high);
        let i = self.pos[unit.index()][slot] as usize;
        let a = &self.axes[axis];
        if i > 0 && a[i - 1].coord > a[i].coord {
            self.bubble_down_from(axis, slot, i);
        }
    }

    fn bubble_down_from(&mut self, axis: usize, slot: usize, mut i: usize) {
        let a = &mut self.axes[axis];
        let e = a[i];
        while i > 0 && a[i - 1].coord > e.coord {
            let n = a[i - 1];
            a[i] = n;
            self.pos[n.unit.index()][axis * 2 + usize::from(n.high)] = i as u32;
            i -= 1;
        }
        a[i] = e;
        self.pos[e.unit.index()][slot] = i as u32;
    }
}

impl crate::recopy::Recopy for Finder {
    fn recopy(&mut self, src: &Self) {
        let Self {
            axes,
            bands,
            pos,
            marks,
            generation,
            max_width,
            max_height,
            occupancy,
            extent,
        } = self;
        for (a, s) in axes.iter_mut().zip(&src.axes) {
            a.recopy(s);
        }
        for (b, s) in bands.iter_mut().zip(&src.bands) {
            b.recopy(s);
        }
        pos.recopy(&src.pos);
        marks.recopy(&src.marks);
        generation.clone_from(&src.generation);
        max_width.clone_from(&src.max_width);
        max_height.clone_from(&src.max_height);
        occupancy.recopy(&src.occupancy);
        extent.clone_from(&src.extent);
    }

    fn reserve_like(&mut self, src: &Self) {
        for (a, s) in self.axes.iter_mut().zip(&src.axes) {
            a.reserve_like(s);
        }
        self.pos.reserve_like(&src.pos);
        self.marks.reserve_like(&src.marks);
    }
}
