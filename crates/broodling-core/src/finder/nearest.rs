//! The nearest-unit search (spec 4.4, `find_nearest_unit_from_search_cursors`).

use super::entry::{Edge, Idx};
use super::{Core, Finder, Rect, Storage};
use crate::geom::approximate_distance;
use crate::list::Slot;

/// Where a nearest-unit search measures from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Origin {
    /// The origin's position: the unit's sprite position, or the point.
    pub x: i16,
    pub y: i16,
    /// The unit searching, which is excluded from the result. `None` for a point search.
    ///
    /// A unit in the finder starts its cursors at its own entries; a hidden one (not in the
    /// finder) searches from its position like a point, but is still excluded.
    pub unit: Option<Slot>,
}

impl<E: Edge, I: Idx> Core<E, I> {
    fn nearest(
        &self,
        origin: Origin,
        area: Rect,
        position_of: impl Fn(Slot) -> (i16, i16),
        mut predicate: impl FnMut(Slot) -> bool,
    ) -> Option<Slot> {
        let o = [i32::from(origin.x), i32::from(origin.y)];
        let mut lo = [i32::from(area.left), i32::from(area.top)];
        let mut hi = [i32::from(area.right), i32::from(area.bottom)];

        // Cursors in round order: x backward, x forward, y backward, y forward. `None` is dead.
        let mut cursors: [Option<usize>; 4] = [None; 4];
        let tracked = origin.unit.filter(|&u| self.contains(u));
        for axis in 0..2 {
            let a = &self.axes[axis];
            let (back, fwd) = match tracked {
                Some(u) => {
                    let p = self.pos[u.index()];
                    (
                        p[axis * 2 + 1].as_usize().checked_sub(1),
                        Some(p[axis * 2].as_usize() + 1),
                    )
                }
                None => {
                    let at = self.lower_bound(axis, o[axis]);
                    (at.checked_sub(1), Some(at))
                }
            };
            cursors[axis * 2] = back;
            cursors[axis * 2 + 1] = fwd.filter(|&i| i < a.len());
        }

        let mut best = approximate_distance(
            (hi[0] - o[0]).max(o[0] - lo[0]),
            (hi[1] - o[1]).max(o[1] - lo[1]),
        );
        let mut best_unit = None;
        loop {
            if cursors.iter().all(Option::is_none) {
                return best_unit;
            }
            let mut improved = false;
            for (k, slot) in cursors.iter_mut().enumerate() {
                let Some(i) = *slot else { continue };
                let (axis, forward) = (k / 2, k % 2 == 1);
                let unit = self.axes[axis][i].unit();
                let (ux, uy) = position_of(unit);
                let p = [i32::from(ux), i32::from(uy)];
                let (along, across) = (p[axis], p[1 - axis]);
                let kill = if forward {
                    along >= hi[axis]
                } else {
                    along < lo[axis]
                };
                if kill {
                    *slot = None;
                    continue;
                }
                if across >= lo[1 - axis]
                    && across < hi[1 - axis]
                    && origin.unit != Some(unit)
                    && predicate(unit)
                {
                    let d = approximate_distance(p[0] - o[0], p[1] - o[1]);
                    if d < best {
                        best = d;
                        best_unit = Some(unit);
                        improved = true;
                    }
                }
                let len = self.axes[axis].len();
                *slot = if forward {
                    Some(i + 1).filter(|&n| n < len)
                } else {
                    i.checked_sub(1)
                };
            }
            if improved {
                for axis in 0..2 {
                    lo[axis] = lo[axis].max(o[axis] - best);
                    hi[axis] = hi[axis].min(o[axis] + best);
                }
            }
        }
    }
}

impl Finder {
    /// Spec 4.4: the unit nearest `origin` whose position is inside `area`, ties to the unit found
    /// first in the interleaved cursor order (x backward, x forward, y backward, y forward).
    ///
    /// `position_of` gives a unit's sprite position. `predicate` is called once per in-area edge
    /// (so up to four times per unit) before the distance test; it is not called for the excluded
    /// unit or for positions outside the area on the other axis.
    pub fn nearest(
        &self,
        origin: Origin,
        area: Rect,
        position_of: impl Fn(Slot) -> (i16, i16),
        predicate: impl FnMut(Slot) -> bool,
    ) -> Option<Slot> {
        match &self.storage {
            Storage::Narrow(c) => c.nearest(origin, area, position_of, predicate),
            Storage::Wide(c) => c.nearest(origin, area, position_of, predicate),
        }
    }
}
