//! Pathfinding (`docs/spec/pathfinding.md`): the path pool, the region search, the waypoint search
//! inside the local area, the terrain step tests, the slide directions, the legal-position search
//! and FixCollision's ranking.
//!
//! Everything here works on plain inputs: the terrain, the mover's extents and points, and the
//! [`Units`] seam for the few questions only the engine's unit state can answer. Movement calls in
//! from its states; nothing here reads or writes a `Game`.
//!
//! Scratch (node arrays, heaps, edge buffers, the coverage map, region marks) lives in
//! [`Searcher`], allocated once per map; a search allocates nothing.

pub mod adjust;
pub mod collision;
mod coverage;
mod heap;
pub mod legal;
pub mod make;
pub mod record;
pub mod region_search;
pub mod short;
pub mod slide;
pub mod step;
pub mod waypoints;

#[cfg(test)]
mod testmap;

pub use record::{PathId, PathPool, PathRecord};
pub use region_search::{RegionRoute, RegionSearch};
pub use short::ShortSearch;
pub use waypoints::{RouteSearch, Searcher};

use crate::finder::{FinderBox, Rect};
use crate::geom::{Point, approximate_distance};
use crate::list::Slot;
use crate::terrain::Terrain;

/// A unit type's collision extents (`units.dat` dimensions): pixels from the position to each
/// edge of its box. The box is `x - left ..= x + right` by `y - top ..= y + bottom`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Extents {
    pub left: i16,
    pub top: i16,
    pub right: i16,
    pub bottom: i16,
}

impl Extents {
    pub const fn new(left: i16, top: i16, right: i16, bottom: i16) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    /// The inner offsets `o = [top, -right, -bottom, left]` by side (spec 1.6.2, 1.8).
    pub const fn inner(self) -> [i32; 4] {
        [
            self.top as i32,
            -(self.right as i32),
            -(self.bottom as i32),
            self.left as i32,
        ]
    }

    /// The outer offsets `O = [top + 1, -right - 1, -bottom - 1, left + 1]`.
    pub const fn outer(self) -> [i32; 4] {
        let o = self.inner();
        [o[0] + 1, o[1] - 1, o[2] - 1, o[3] + 1]
    }

    /// `[left, top, right, bottom]`, the order [`crate::terrain::Contours::box_is_clear`] takes.
    pub const fn as_array(self) -> [i16; 4] {
        [self.left, self.top, self.right, self.bottom]
    }

    /// The box at `p`, both edges inclusive, in 32 bits.
    pub fn box_at(self, p: Point) -> FinderBox {
        let (x, y) = (i32::from(p.x), i32::from(p.y));
        FinderBox {
            left: x - i32::from(self.left),
            top: y - i32::from(self.top),
            right: x + i32::from(self.right),
            bottom: y + i32::from(self.bottom),
        }
    }
}

/// The map size in pixels, `W` and `H` of the spec.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapSize {
    pub width: i32,
    pub height: i32,
}

impl MapSize {
    pub fn of(terrain: &Terrain) -> Self {
        Self {
            width: i32::from(terrain.width()) * 32,
            height: i32::from(terrain.height()) * 32,
        }
    }

    /// Unsigned 16-bit `x < W` and `y < H`: the point is on the map.
    pub fn contains(self, p: Point) -> bool {
        i32::from(p.x as u16) < self.width && i32::from(p.y as u16) < self.height
    }
}

/// The unit finder's arrays (unit-finder.md 2.1): 0 is the x array, 1 the y array.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X = 0,
    Y = 1,
}

/// **Seam**: what pathfinding asks of the engine's units. The engine implements it as a view for
/// one mover (it knows the mover, the exempt unit and the "include unreached units" flag of spec
/// 1.6.3, so the predicates take only the other unit).
///
/// The short search walks the finder's sorted arrays directly (unit-finder.md 4.2 note), so the
/// trait exposes them by index.
pub trait Units {
    /// Entries in one finder array.
    fn finder_len(&self, axis: Axis) -> usize;
    /// Entry `index` of a finder array: the unit, its stored coordinate, and whether it is the
    /// unit's high edge (`R` or `B`), that is, whether the unit's `R` or `B` index names it.
    fn finder_entry(&self, axis: Axis, index: usize) -> (Slot, i32, bool);
    /// The first index of a finder array whose coordinate is at least `coord`
    /// (`find_position_search_coordinate_bound`).
    fn finder_lower_bound(&self, axis: Axis, coord: i32) -> usize {
        let (mut lo, mut hi) = (0, self.finder_len(axis));
        while lo < hi {
            let mid = (lo + hi) / 2;
            if self.finder_entry(axis, mid).1 < coord {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    }
    /// The other array's stored coordinates of entry `index`'s unit: its `T` and `B` for an x
    /// entry, its `L` and `R` for a y entry (read in the game through the unit's array indices,
    /// unit +0x1d4 in 64-bit).
    fn finder_across(&self, axis: Axis, index: usize) -> [i32; 2];
    /// Collect unit obstacle edges for all four sides of a short-search expansion window
    /// `[minx, miny, maxx, maxy]` around `(x, y)` with inner offsets `o`, emitting `(side, pos,
    /// from, to)` in exact finder array order per side for accepted units. Returns `false` to fall
    /// back to the 1D strip walk.
    fn copy_unit_edges(
        &self,
        _area: [i32; 4],
        _pos: (i32, i32),
        _o: [i32; 4],
        _accept: impl FnMut(Slot) -> bool,
        _emit: impl FnMut(usize, i16, i16, i16),
    ) -> bool {
        false
    }
    /// The unit's stored finder box.
    fn finder_box(&self, unit: Slot) -> FinderBox;
    /// `unit_collision_rect`: the unit's position less and plus its type's
    /// extents, in 16 bits. Unlike [`Self::finder_box`] it is defined for a unit outside the
    /// finder, such as one loaded into a transport.
    fn collision_rect(&self, unit: Slot) -> FinderBox;
    /// `unit_blocks_pathing_for_unit(candidate, mover)` (spec 1.6.3): (at its move target, or the
    /// exempt unit, or the include flag set) and not a map door and
    /// `unit_blocks_movement_of_unit(candidate, mover)`.
    fn blocks_pathing(&self, candidate: Slot) -> bool;
    /// Spec 1.5 step 4: the first unit of `find_unit_collision_candidates_at_position(mover, at)`
    /// (unit-finder.md 4.1) that [`Self::blocks_pathing`] accepts.
    fn collision_candidate(&mut self, at: Point) -> Option<Slot>;
    /// Whether the unit is a beacon (spec 1.5 step 4 drops one as target unit).
    fn is_beacon(&self, unit: Slot) -> bool;
    /// Spec 1.8.1: the area query (unit-finder.md 4.2) on `rect`, calling `f` in query order on
    /// each unit with `unit_blocks_movement_of_unit(unit, mover)` (movement.md 6), with its stored
    /// finder box and its type's collision extents.
    fn area_blockers(&mut self, rect: Rect, f: &mut dyn FnMut(Slot, FinderBox, Extents));
    /// Spec 1.10: `find_units_overlapping_rect_for_pathing`, the border query
    /// (unit-finder.md 4.1) on `rect` keeping units that are not doors and block the mover,
    /// moving or not, in query order, with their stored boxes. The engine clears
    /// `pathing_include_unreached_units` afterwards, as the game does.
    fn pathing_overlaps(&mut self, rect: Rect, f: &mut dyn FnMut(Slot, FinderBox));
    /// Spec 1.10: the state of a unit the legal-position search reads.
    fn blocker_state(&self, unit: Slot) -> legal::BlockerState;
}

/// `approximate_distance` between two pixel points.
pub(crate) fn distance(a: Point, b: Point) -> i32 {
    approximate_distance(
        i32::from(b.x) - i32::from(a.x),
        i32::from(b.y) - i32::from(a.y),
    )
}

/// A pixel point in 24.8.
pub(crate) fn fp8(p: Point) -> (i32, i32) {
    (i32::from(p.x) << 8, i32::from(p.y) << 8)
}

/// `approximate_distance` between two 24.8 points.
pub(crate) fn distance_fp8(a: (i32, i32), b: (i32, i32)) -> i32 {
    approximate_distance(b.0.wrapping_sub(a.0), b.1.wrapping_sub(a.1))
}
