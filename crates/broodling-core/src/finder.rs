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
mod entry;
mod extent;
mod grid;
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
use entry::{Edge, Idx, NARROW_MAX_UNITS, NarrowEdge, PosTable, WideEdge};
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

/// Indices of the x and y arrays in [`Core::axes`].
const X: usize = 0;
const Y: usize = 1;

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

/// The sorted arrays, band tables and per-unit back-indices, parameterized by entry and index
/// width.
#[derive(Clone, Debug)]
struct Core<E, I: Idx> {
    /// The x array (`L`, `R` entries) and the y array (`T`, `B` entries), sorted ascending.
    axes: [Vec<E>; 2],
    /// Per array, where each band of coordinates begins: a lower bound without a full search.
    bands: [bands::Bands<I>; 2],
    /// Per unit, the array positions of its `L`, `R`, `T`, `B` entries, or `I::NOT_IN`.
    pos: I::Pos,
}

/// Compact 8-byte storage for normal games, or 16-byte storage if any coordinate overflows `i16`
/// or the unit capacity exceeds [`NARROW_MAX_UNITS`].
#[derive(Clone, Debug)]
enum Storage {
    Narrow(Core<NarrowEdge, u16>),
    Wide(Box<Core<WideEdge, u32>>),
}

impl<E: Edge, I: Idx> Core<E, I> {
    fn new(unit_capacity: usize) -> Self {
        Self {
            axes: [
                Vec::with_capacity(2 * unit_capacity),
                Vec::with_capacity(2 * unit_capacity),
            ],
            bands: [bands::Bands::new(), bands::Bands::new()],
            pos: I::Pos::new(unit_capacity, I::NOT_IN),
        }
    }

    #[inline]
    pub(super) fn contains(&self, unit: Slot) -> bool {
        self.pos[unit.index()][0] != I::NOT_IN
    }

    #[inline]
    pub(super) fn stored_box(&self, unit: Slot) -> Option<FinderBox> {
        let p = self.pos[unit.index()];
        if p[0] == I::NOT_IN {
            return None;
        }
        let l = self.axes[X][p[0].as_usize()];
        let [top, bottom] = l.across();
        Some(FinderBox {
            left: l.coord(),
            right: self.axes[X][p[1].as_usize()].coord(),
            top,
            bottom,
        })
    }

    #[inline]
    pub(super) fn corner(&self, unit: Slot) -> Option<(i32, i32)> {
        let p = self.pos[unit.index()][0];
        (p != I::NOT_IN).then(|| {
            let e = self.axes[X][p.as_usize()];
            (e.coord(), e.across()[0])
        })
    }

    pub(super) fn lower_bound(&self, axis: usize, coord: i32) -> usize {
        self.bands[axis].lower_bound(&self.axes[axis], coord)
    }

    /// Insert the low edge at `lower_bound(low)`, then the high edge at `lower_bound(high)`
    /// (which lands before the low edge if they are equal), with one shift of the entries
    /// after and one renumbering.
    fn insert_pair<const AXIS: usize>(
        &mut self,
        unit: Slot,
        [low, high]: [i32; 2],
        across: [i32; 2],
        key: u8,
    ) {
        let (i, j) = (self.lower_bound(AXIS, low), self.lower_bound(AXIS, high));
        self.bands[AXIS].inserted(low);
        self.bands[AXIS].inserted(high);
        let a = &mut self.axes[AXIS];
        let entry = |coord, high| E::new(coord, unit, high, across, key);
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
        self.renumber::<AXIS>(first.0);
    }

    /// Erase both of the unit's entries on `AXIS`, keeping the order of the rest, with one shift
    /// and one renumbering of the entries moved down.
    fn remove_pair<const AXIS: usize>(&mut self, unit: Slot) {
        let p = &mut self.pos[unit.index()][AXIS * 2..AXIS * 2 + 2];
        let (lo, hi) = (p[0].min(p[1]).as_usize(), p[0].max(p[1]).as_usize());
        p.fill(I::NOT_IN);
        let a = &mut self.axes[AXIS];
        for at in [lo, hi] {
            self.bands[AXIS].removed(a[at].coord());
        }
        let n = a.len();
        a.copy_within(lo + 1..hi, lo);
        a.copy_within(hi + 1..n, hi - 1);
        a.truncate(n - 2);
        self.renumber::<AXIS>(lo);
    }

    /// Point the back-indices of every entry from `from` on at their current positions.
    fn renumber<const AXIS: usize>(&mut self, from: usize) {
        let base = AXIS * 2;
        for (i, e) in (from..).zip(self.axes[AXIS][from..].iter()) {
            self.pos[e.unit().index()][base + usize::from(e.high())] = I::from_usize(i);
        }
    }

    /// Update the inline key stored on both of `unit`'s edges in each axis, if present.
    pub(super) fn set_unit_key(&mut self, unit: Slot, key: u8) {
        let p = self.pos[unit.index()];
        if p[0] == I::NOT_IN {
            return;
        }
        self.axes[X][p[0].as_usize()].set_key(key);
        self.axes[X][p[1].as_usize()].set_key(key);
        self.axes[Y][p[2].as_usize()].set_key(key);
        self.axes[Y][p[3].as_usize()].set_key(key);
    }

    /// Apply a shift once the caller has verified that the new coordinates fit in `E`.
    #[allow(clippy::too_many_arguments)]
    // Unpacked coordinates avoid re-reading entries already loaded for the range check.
    fn shift_coords(
        &mut self,
        [lx, rx, ty, by]: [usize; 4],
        dx: i32,
        dy: i32,
        old_l: i32,
        old_r: i32,
        old_t: i32,
        old_b: i32,
        new_l: i32,
        new_r: i32,
        new_t: i32,
        new_b: i32,
    ) {
        if dy != 0 {
            let xs = &mut self.axes[X];
            xs[lx].set_across([new_t, new_b]);
            xs[rx].set_across([new_t, new_b]);
        }
        if dx != 0 {
            let ys = &mut self.axes[Y];
            ys[ty].set_across([new_l, new_r]);
            ys[by].set_across([new_l, new_r]);
            let xs = &mut self.axes[X];
            xs[lx].set_coord(new_l);
            xs[rx].set_coord(new_r);
            self.bands[X].moved_pair(old_l, new_l, old_r, new_r);
            if dx > 0 {
                self.bubble_up::<X>(1, rx, new_r);
                self.bubble_up::<X>(0, lx, new_l);
            } else {
                self.bubble_down::<X>(0, lx, new_l);
                self.bubble_down::<X>(1, rx, new_r);
            }
        }
        if dy != 0 {
            let ys = &mut self.axes[Y];
            ys[ty].set_coord(new_t);
            ys[by].set_coord(new_b);
            self.bands[Y].moved_pair(old_t, new_t, old_b, new_b);
            if dy > 0 {
                self.bubble_up::<Y>(3, by, new_b);
                self.bubble_up::<Y>(2, ty, new_t);
            } else {
                self.bubble_down::<Y>(2, ty, new_t);
                self.bubble_down::<Y>(3, by, new_b);
            }
        }
    }

    /// Move the unit's edge toward higher indices past every following entry strictly smaller
    /// than it: the game's adjacent swaps, with each passed entry moved and renumbered once.
    #[inline(always)]
    fn bubble_up<const AXIS: usize>(&mut self, slot: usize, i: usize, ec: i32) {
        let a = &mut self.axes[AXIS];
        let len = a.len();
        // Most moves pass 0 neighbors; a single-neighbor swap is handled inline.
        if i + 1 < len && a[i + 1].coord() < ec {
            if i + 2 >= len || a[i + 2].coord() >= ec {
                let n = a[i + 1];
                let e = a[i];
                a[i] = n;
                a[i + 1] = e;
                self.pos[n.unit().index()][AXIS * 2 + usize::from(n.high())] = I::from_usize(i);
                self.pos[e.unit().index()][slot] = I::from_usize(i + 1);
            } else {
                self.bubble_up_from::<AXIS>(slot, i);
            }
        }
    }

    #[inline(never)]
    fn bubble_up_from<const AXIS: usize>(&mut self, slot: usize, mut i: usize) {
        let mut slice = &mut self.axes[AXIS][i..];
        let e = slice[0];
        let ec = e.coord();
        debug_assert_eq!(self.pos[e.unit().index()][slot].as_usize(), i);
        while let Some((dst, rest)) = slice.split_first_mut() {
            let Some(&n) = rest.first() else {
                *dst = e;
                break;
            };
            if n.coord() >= ec {
                *dst = e;
                break;
            }
            *dst = n;
            self.pos[n.unit().index()][AXIS * 2 + usize::from(n.high())] = I::from_usize(i);
            i += 1;
            slice = rest;
        }
        self.pos[e.unit().index()][slot] = I::from_usize(i);
    }

    /// Move the unit's edge toward lower indices past every preceding entry strictly greater
    /// than it, each passed entry moved and renumbered once.
    #[inline(always)]
    fn bubble_down<const AXIS: usize>(&mut self, slot: usize, i: usize, ec: i32) {
        let a = &mut self.axes[AXIS];
        if i > 0 && a[i - 1].coord() > ec {
            if i == 1 || a[i - 2].coord() <= ec {
                let n = a[i - 1];
                let e = a[i];
                a[i] = n;
                a[i - 1] = e;
                self.pos[n.unit().index()][AXIS * 2 + usize::from(n.high())] = I::from_usize(i);
                self.pos[e.unit().index()][slot] = I::from_usize(i - 1);
            } else {
                self.bubble_down_from::<AXIS>(slot, i);
            }
        }
    }

    #[inline(never)]
    fn bubble_down_from<const AXIS: usize>(&mut self, slot: usize, mut i: usize) {
        let mut slice = &mut self.axes[AXIS][..=i];
        let Some(e) = slice.last().copied() else {
            return;
        };
        let ec = e.coord();
        debug_assert_eq!(self.pos[e.unit().index()][slot].as_usize(), i);
        while let Some((dst, rest)) = slice.split_last_mut() {
            let Some(&n) = rest.last() else {
                *dst = e;
                break;
            };
            if n.coord() <= ec {
                *dst = e;
                break;
            }
            *dst = n;
            self.pos[n.unit().index()][AXIS * 2 + usize::from(n.high())] = I::from_usize(i);
            i -= 1;
            slice = rest;
        }
        self.pos[e.unit().index()][slot] = I::from_usize(i);
    }
}

impl Core<NarrowEdge, u16> {
    fn widen(&self, unit_capacity: usize, key_of: impl Fn(Slot) -> u8) -> Core<WideEdge, u32> {
        let widen_axis = |a: &Vec<NarrowEdge>| {
            let mut out = Vec::with_capacity(a.capacity());
            out.extend(a.iter().map(|e| {
                WideEdge::new(e.coord(), e.unit(), e.high(), e.across(), key_of(e.unit()))
            }));
            out
        };
        let pos = self
            .pos
            .slice(unit_capacity)
            .iter()
            .map(|p| {
                p.map(|v| {
                    if v == u16::NOT_IN {
                        u32::NOT_IN
                    } else {
                        u32::from(v)
                    }
                })
            })
            .collect();
        Core {
            axes: [widen_axis(&self.axes[X]), widen_axis(&self.axes[Y])],
            bands: [self.bands[X].widen(), self.bands[Y].widen()],
            pos,
        }
    }
}

/// The unit finder: the x and y arrays, the per-unit back-indices and the query scratch marks.
#[derive(Clone, Debug)]
pub struct Finder {
    storage: Storage,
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
    /// Fixed-allocation flat-block 2D cell grid for bounded queries in narrow storage.
    grid: grid::Grid,
    /// The farthest any unit's position has been from each stored edge when its box was given,
    /// `[left, top, right, bottom]`: what the caller reported with [`Finder::widen_extent`].
    extent: [i32; 4],
}

impl Finder {
    /// An empty finder for `unit_capacity` units. `max_width` and `max_height` are the largest
    /// collision extents over all unit types ([`max_extents`], spec 5).
    pub fn new(unit_capacity: usize, max_width: i16, max_height: i16) -> Self {
        let narrow = unit_capacity <= NARROW_MAX_UNITS;
        let storage = if narrow {
            Storage::Narrow(Core::new(unit_capacity))
        } else {
            Storage::Wide(Box::new(Core::new(unit_capacity)))
        };
        Self {
            storage,
            marks: vec![Mark::new(0); unit_capacity],
            generation: Mark::new(0),
            max_width,
            max_height,
            occupancy: occupancy::Occupancy::new(unit_capacity),
            grid: grid::Grid::new(if narrow { unit_capacity } else { 0 }),
            extent: [0; 4],
        }
    }

    /// Promote narrow (`i16`) storage to wide (`i32`) storage when a coordinate exceeds `i16`
    /// (a unit capacity above [`NARROW_MAX_UNITS`] is wide from [`Self::new`]). A game the engine
    /// starts never reaches it: its unit capacity is at most 3400, and its positions stay inside
    /// the map, at most 8192 pixels on a side, so its boxes fit in `i16`. [`Self::from_arrays`]
    /// calls it, at import time, for an imported state whose coordinates do not fit; insertion
    /// and moves call it for a box that does not fit.
    #[cold]
    #[inline(never)]
    fn widen(&mut self) {
        if let Storage::Narrow(c) = &self.storage {
            let occ = &self.occupancy;
            let cap = self.marks.len();
            self.storage = Storage::Wide(Box::new(c.widen(cap, |u| occ.key(u))));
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
        self.axis_len(X) / 2
    }

    /// Entries in the x (`axis` 0) or y (`axis` 1) array.
    #[inline]
    pub fn axis_len(&self, axis: usize) -> usize {
        match &self.storage {
            Storage::Narrow(c) => c.axes[axis].len(),
            Storage::Wide(c) => c.axes[axis].len(),
        }
    }

    /// Entry `index` of the x (`axis` 0) or y (`axis` 1) array: its unit, its stored coordinate
    /// and whether it is the unit's high edge (`R` or `B`), that is, whether the unit's `R` or `B`
    /// back-index names it.
    #[inline]
    pub fn axis_entry(&self, axis: usize, index: usize) -> (Slot, i32, bool) {
        match &self.storage {
            Storage::Narrow(c) => {
                let e = c.axes[axis][index];
                (e.unit(), e.coord(), e.high())
            }
            Storage::Wide(c) => {
                let e = c.axes[axis][index];
                (e.unit(), e.coord(), e.high())
            }
        }
    }

    /// The other array's stored coordinates of entry `index`'s unit: its `T` and `B` for an x
    /// entry, its `L` and `R` for a y entry.
    #[inline]
    pub fn axis_across(&self, axis: usize, index: usize) -> [i32; 2] {
        match &self.storage {
            Storage::Narrow(c) => c.axes[axis][index].across(),
            Storage::Wide(c) => c.axes[axis][index].across(),
        }
    }

    /// Whether `unit` is in the finder.
    #[inline]
    pub fn contains(&self, unit: Slot) -> bool {
        match &self.storage {
            Storage::Narrow(c) => c.contains(unit),
            Storage::Wide(c) => c.contains(unit),
        }
    }

    /// The four stored coordinates of `unit`, or `None` if it is not in the finder.
    #[inline]
    pub fn stored_box(&self, unit: Slot) -> Option<FinderBox> {
        match &self.storage {
            Storage::Narrow(c) => c.stored_box(unit),
            Storage::Wide(c) => c.stored_box(unit),
        }
    }

    /// Spec 3.1, `add_to_position_search`: `L` into x, `T` into y, then `R` into x and `B` into
    /// y, each at `lower_bound` so a new edge lands before every equal one.
    ///
    /// The unit must not already be in the finder.
    pub fn insert(&mut self, unit: Slot, b: FinderBox) {
        debug_assert!(!self.contains(unit), "unit is already in the finder");
        if matches!(self.storage, Storage::Narrow(_)) && !NarrowEdge::fits_box(b) {
            self.widen();
        }
        let (xs, ys) = ([b.left, b.right], [b.top, b.bottom]);
        let key = self.occupancy.key(unit);
        // The two arrays are independent, so each takes its pair in one pass.
        match &mut self.storage {
            Storage::Narrow(c) => {
                c.insert_pair::<X>(unit, xs, ys, key);
                c.insert_pair::<Y>(unit, ys, xs, key);
                self.grid.inserted(unit, b);
            }
            Storage::Wide(c) => {
                c.insert_pair::<X>(unit, xs, ys, key);
                c.insert_pair::<Y>(unit, ys, xs, key);
            }
        }
        self.occupancy.inserted(unit, b);
    }

    /// Spec 3.2: erase `R` and `B`, then `L` and `T`. Does nothing for a unit not in the finder.
    /// The relative order of the remaining entries never changes.
    pub fn remove(&mut self, unit: Slot) {
        let Some((l, t)) = self.corner(unit) else {
            return;
        };
        self.occupancy.removed(unit, l, t);
        match &mut self.storage {
            Storage::Narrow(c) => {
                self.grid.removed(unit, l, t);
                c.remove_pair::<X>(unit);
                c.remove_pair::<Y>(unit);
            }
            Storage::Wide(c) => {
                c.remove_pair::<X>(unit);
                c.remove_pair::<Y>(unit);
            }
        }
    }

    /// Spec 3.3, `update_unit_position_search`: move `unit`'s box by `(dx, dy)`.
    ///
    /// All four stored coordinates change first, then each axis's edges bubble, leading edge
    /// first, past strictly smaller (moving up) or strictly greater (moving down) neighbors: an
    /// edge moving up lands before equal coordinates, one moving down lands after them.
    pub fn shift(&mut self, unit: Slot, dx: i32, dy: i32) {
        if dx == 0 && dy == 0 {
            return;
        }
        match &mut self.storage {
            Storage::Narrow(c) => {
                let p = c.pos[unit.index()];
                if p[0] == u16::NOT_IN {
                    return;
                }
                let idx = p.map(Idx::as_usize);
                let el = c.axes[X][idx[0]];
                let old_l = el.coord();
                let [old_t, old_b] = el.across();
                let old_r = c.axes[X][idx[1]].coord();
                let (new_l, new_r) = (old_l.wrapping_add(dx), old_r.wrapping_add(dx));
                let (new_t, new_b) = (old_t.wrapping_add(dy), old_b.wrapping_add(dy));
                if !NarrowEdge::fits_all4(new_l, new_r, new_t, new_b) {
                    self.widen();
                    self.shift_wide(unit, dx, dy);
                    return;
                }
                c.shift_coords(
                    idx, dx, dy, old_l, old_r, old_t, old_b, new_l, new_r, new_t, new_b,
                );
                self.grid.set_box(
                    unit.index(),
                    [new_l as i16, new_r as i16, new_t as i16, new_b as i16],
                );
                // Grid cells are 128px and occupancy cells are 256px (2x2 grid cells), so a move
                // staying inside its grid cell cannot cross an occupancy cell boundary either.
                if ((old_l ^ new_l) | (old_t ^ new_t)) >> grid::CELL_SHIFT != 0 {
                    self.grid_or_occupancy_crossed(unit, (old_l, old_t), (new_l, new_t));
                } else {
                    debug_assert_eq!(
                        ((old_l ^ new_l) | (old_t ^ new_t)) >> occupancy::CELL_SHIFT,
                        0
                    );
                }
            }
            Storage::Wide(_) => self.shift_wide(unit, dx, dy),
        }
    }

    #[cold]
    #[inline(never)]
    fn grid_or_occupancy_crossed(&mut self, unit: Slot, old: (i32, i32), new: (i32, i32)) {
        self.grid
            .crossed_cell(unit.index(), old.0, old.1, new.0, new.1);
        self.occupancy.moved(unit, old, new);
    }

    #[cold]
    #[inline(never)]
    fn shift_wide(&mut self, unit: Slot, dx: i32, dy: i32) {
        let Storage::Wide(c) = &mut self.storage else {
            return;
        };
        let p = c.pos[unit.index()];
        if p[0] == u32::NOT_IN {
            return;
        }
        let idx = p.map(Idx::as_usize);
        let el = c.axes[X][idx[0]];
        let old_l = el.coord();
        let [old_t, old_b] = el.across();
        let old_r = c.axes[X][idx[1]].coord();
        let (new_l, new_r) = (old_l.wrapping_add(dx), old_r.wrapping_add(dx));
        let (new_t, new_b) = (old_t.wrapping_add(dy), old_b.wrapping_add(dy));
        c.shift_coords(
            idx, dx, dy, old_l, old_r, old_t, old_b, new_l, new_r, new_t, new_b,
        );
        self.occupancy.moved(unit, (old_l, old_t), (new_l, new_t));
    }

    pub(super) fn capacity(&self) -> usize {
        self.marks.len()
    }

    #[cfg(test)]
    pub(super) fn assert_pos_consistent(&self) {
        let cap = self.capacity();
        match &self.storage {
            Storage::Narrow(c) => {
                for u in 0..cap {
                    let p = c.pos[u];
                    let absent = p.iter().filter(|&&v| v == u16::NOT_IN).count();
                    assert!(
                        absent == 0 || absent == 4,
                        "unit {u} has partial back-indices {p:?}"
                    );
                }
            }
            Storage::Wide(c) => {
                for (u, p) in c.pos.iter().enumerate().take(cap) {
                    let absent = p.iter().filter(|&&v| v == u32::NOT_IN).count();
                    assert!(
                        absent == 0 || absent == 4,
                        "unit {u} has partial back-indices {p:?}"
                    );
                }
            }
        }
    }
}

impl<E: Copy, I: Idx> crate::recopy::Recopy for Core<E, I> {
    fn recopy(&mut self, src: &Self) {
        let Self { axes, bands, pos } = self;
        for (a, s) in axes.iter_mut().zip(&src.axes) {
            a.recopy(s);
        }
        for (b, s) in bands.iter_mut().zip(&src.bands) {
            b.recopy(s);
        }
        pos.recopy_from(&src.pos);
    }

    fn reserve_like(&mut self, src: &Self) {
        for (a, s) in self.axes.iter_mut().zip(&src.axes) {
            a.reserve_like(s);
        }
        self.pos.reserve_like_from(&src.pos);
    }
}

impl crate::recopy::Recopy for Finder {
    fn recopy(&mut self, src: &Self) {
        let Self {
            storage,
            marks,
            generation,
            max_width,
            max_height,
            occupancy,
            grid,
            extent,
        } = self;
        match (storage, &src.storage) {
            (Storage::Narrow(dst), Storage::Narrow(s)) => dst.recopy(s),
            (Storage::Wide(dst), Storage::Wide(s)) => dst.recopy(s),
            (dst, s) => *dst = s.clone(),
        }
        marks.recopy(&src.marks);
        generation.clone_from(&src.generation);
        max_width.clone_from(&src.max_width);
        max_height.clone_from(&src.max_height);
        occupancy.recopy(&src.occupancy);
        grid.recopy(&src.grid);
        extent.clone_from(&src.extent);
    }

    fn reserve_like(&mut self, src: &Self) {
        match (&mut self.storage, &src.storage) {
            (Storage::Narrow(dst), Storage::Narrow(s)) => dst.reserve_like(s),
            (Storage::Wide(dst), Storage::Wide(s)) => dst.reserve_like(s),
            _ => {}
        }
        self.marks.reserve_like(&src.marks);
    }
}
