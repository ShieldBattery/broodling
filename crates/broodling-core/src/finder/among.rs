//! The nearest-unit search (spec 4.4) replayed from a known candidate list instead of a walk,
//! where that provably gives the walk's answer.

use super::{Finder, Origin, Rect, X, Y};
use crate::geom::approximate_distance;
use crate::list::Slot;
#[cfg(test)]
use broodling_rules::generated::units::BOUNDS;

/// The largest collision extent on each side over all unit types: `[left, top, right, bottom]`.
#[cfg(test)]
pub(super) const MAX_EXTENT: [i32; 4] = {
    let mut m = [0; 4];
    let mut i = 0;
    while i < BOUNDS.len() {
        let mut s = 0;
        while s < 4 {
            assert!(BOUNDS[i][s] >= 0, "a negative collision extent");
            if BOUNDS[i][s] as i32 > m[s] {
                m[s] = BOUNDS[i][s] as i32;
            }
            s += 1;
        }
        i += 1;
    }
    m
};

/// The most candidate entries replayed; a longer list runs the walk.
const MAX_EVENTS: usize = 128;

/// A candidate entry some cursor reaches: when, where, and what the walk would test there.
#[derive(Clone, Copy, Default)]
struct Event {
    /// `(round, cursor)`: the walk's visiting order. The cursor is 0 x backward, 1 x forward,
    /// 2 y backward, 3 y forward.
    key: (u32, u8),
    /// The entry's stored coordinate.
    coord: i32,
    unit: Slot,
    pos: [i32; 2],
    distance: i32,
}

impl Finder {
    /// Every unit the nearest search (spec 4.4) from `origin` over `area` can accept, and perhaps
    /// others, handed to `f` in x-array order: a list [`Self::nearest_among`] takes. False, with
    /// nothing handed over, when the units cannot be listed this way. Only once the generation
    /// window is closed (spec 4.6).
    ///
    /// A unit is accepted only at a position inside the area on the axis across its cursor and
    /// short of the area's far side along it, so its box meets the area there. Along the
    /// cursor's axis its box also reaches where the cursor starts: a forward x cursor starts
    /// past the searching unit's `L` (at a point's `x`) and passes only edges at or past that
    /// coordinate; likewise the other three. So the box of every unit the search can accept
    /// meets the rectangle bounding the area and those starts, and the walk of a border query
    /// (spec 4.1) lists every such unit when none is as wide or as tall as the rectangle.
    pub fn nearest_candidates(&self, origin: Origin, area: Rect, f: impl FnMut(Slot)) -> bool {
        debug_assert!(!self.generation_window_open());
        let o = [i32::from(origin.x), i32::from(origin.y)];
        // Per axis, the least coordinate a forward cursor's edges have and the greatest a
        // backward cursor's do.
        let (low, high) = match origin.unit.and_then(|u| self.stored_box(u)) {
            Some(b) => ([b.left, b.top], [b.right, b.bottom]),
            None => (o, o),
        };
        let lo = [i32::from(area.left), i32::from(area.top)];
        let hi = [i32::from(area.right), i32::from(area.bottom)];
        let mut rect = [0; 4];
        for axis in [X, Y] {
            rect[axis] = lo[axis].min(low[axis]);
            rect[axis + 2] = hi[axis].max(high[axis] + 1);
        }
        let [left, top, right, bottom] = rect.map(|v| i16::try_from(v).ok());
        let (Some(left), Some(top), Some(right), Some(bottom)) = (left, top, right, bottom) else {
            return false;
        };
        let o = &self.occupancy;
        if o.widths.1 >= i32::from(right) - i32::from(left)
            || o.height >= i32::from(bottom) - i32::from(top)
        {
            return false;
        }
        self.border_late(Rect::new(left, top, right, bottom), f);
        true
    }

    /// [`nearest`](Self::nearest), given a list holding every unit the walk can accept (every
    /// unit `predicate` can accept, or the units [`Self::nearest_candidates`] lists; it may hold
    /// others, and repeats). `predicate` must be pure, and every unit's position must
    /// lie within its type's extents of its stored edges (spec 1), each extent at most the
    /// matching side of `extent` (`[left, top, right, bottom]`).
    ///
    /// Only candidate entries can change the walk's best, so the walk is replayed over them
    /// alone, in its own order: cursor `k` reaches entry `j` at round `|j - start_k|` unless an
    /// entry on the way killed it. Entries are sorted by edge, so none that a forward cursor
    /// passes before `j` has a position at or beyond `coord_j` plus the low-side bound in `extent`
    /// (mirrored for a backward cursor); the area only shrinks, so when that bound is inside the
    /// current area the cursor provably arrives. A candidate entry that could improve the best
    /// but cannot be shown to be reached runs the walk instead. One that cannot improve it does
    /// not matter: a kill there would also break the bound of every later entry on its cursor.
    pub fn nearest_among(
        &self,
        origin: Origin,
        area: Rect,
        position_of: impl Fn(Slot) -> (i16, i16),
        candidates: impl IntoIterator<Item = Slot>,
        extent: [i32; 4],
        mut predicate: impl FnMut(Slot) -> bool,
    ) -> Option<Slot> {
        let o = [i32::from(origin.x), i32::from(origin.y)];
        let mut lo = [i32::from(area.left), i32::from(area.top)];
        let mut hi = [i32::from(area.right), i32::from(area.bottom)];
        let tracked = origin.unit.filter(|&u| self.contains(u));
        // Per axis, the backward and forward cursors' starting indices, as `nearest` sets them.
        let mut start: [[Option<usize>; 2]; 2] = [[None; 2]; 2];
        for axis in [X, Y] {
            let (back, fwd) = match tracked {
                Some(u) => {
                    let p = self.pos[u.index()];
                    (
                        (p[axis * 2 + 1] as usize).checked_sub(1),
                        p[axis * 2] as usize + 1,
                    )
                }
                None => {
                    let at = self.lower_bound(axis, o[axis]);
                    (at.checked_sub(1), at)
                }
            };
            start[axis] = [back, Some(fwd).filter(|&i| i < self.axes[axis].len())];
        }

        let mut events = [Event::default(); MAX_EVENTS];
        let mut n = 0;
        for c in candidates {
            if !self.contains(c) || origin.unit == Some(c) || !predicate(c) {
                continue;
            }
            let (x, y) = position_of(c);
            let pos = [i32::from(x), i32::from(y)];
            let distance = approximate_distance(pos[0] - o[0], pos[1] - o[1]);
            for slot in 0..4 {
                let axis = slot / 2;
                let j = self.pos[c.index()][slot] as usize;
                let [back, fwd] = start[axis];
                let reach = [
                    back.filter(|&b| j <= b).map(|b| (b - j, axis * 2)),
                    fwd.filter(|&f| j >= f).map(|f| (j - f, axis * 2 + 1)),
                ];
                for (round, k) in reach.into_iter().flatten() {
                    if n == MAX_EVENTS {
                        return self.nearest(origin, area, position_of, predicate);
                    }
                    events[n] = Event {
                        key: (round as u32, k as u8),
                        coord: self.axes[axis][j].coord,
                        unit: c,
                        pos,
                        distance,
                    };
                    n += 1;
                }
            }
        }
        let events = &mut events[..n];
        events.sort_unstable_by_key(|e| e.key);

        let mut best = approximate_distance(
            (hi[0] - o[0]).max(o[0] - lo[0]),
            (hi[1] - o[1]).max(o[1] - lo[1]),
        );
        let mut best_unit = None;
        let mut round = 0;
        let mut improved = false;
        let mut dead = [false; 4];
        for e in events.iter() {
            if e.key.0 != round {
                // The area shrinks after a round in which the best improved.
                if improved {
                    for axis in [X, Y] {
                        lo[axis] = lo[axis].max(o[axis] - best);
                        hi[axis] = hi[axis].min(o[axis] + best);
                    }
                    improved = false;
                }
                round = e.key.0;
            }
            let k = usize::from(e.key.1);
            if dead[k] || e.distance >= best {
                continue;
            }
            let (axis, forward) = (k / 2, k % 2 == 1);
            let (reached, killed) = if forward {
                (e.coord + extent[axis] < hi[axis], e.pos[axis] >= hi[axis])
            } else {
                (
                    e.coord - extent[axis + 2] >= lo[axis],
                    e.pos[axis] < lo[axis],
                )
            };
            if !reached {
                return self.nearest(origin, area, position_of, predicate);
            }
            if killed {
                dead[k] = true;
                continue;
            }
            let across = e.pos[1 - axis];
            if across >= lo[1 - axis] && across < hi[1 - axis] {
                best = e.distance;
                best_unit = Some(e.unit);
                improved = true;
            }
        }
        best_unit
    }
}
