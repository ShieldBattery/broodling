//! The border query, the area query and the movement sweep (spec 4.1 to 4.3).

use super::{Entry, Finder, LATE, NOT_IN, Rect, X, Y};
use crate::list::Slot;

impl Finder {
    /// Spec 4.1, `find_unit_borders_rect`: units with an x edge in `left..right` whose y range
    /// reaches `top..bottom`, each at the first of its x edges in the range, in x-array order.
    ///
    /// Clears `out` first. Does not find a unit that spans the x range without an edge in it,
    /// nor, in a game's third border query, one an area query left a stale mark 3 on (spec 4.6).
    pub fn border_query(&mut self, rect: Rect, out: &mut Vec<Slot>) {
        out.clear();
        let g = self.next_generation();
        if g == LATE {
            return self.border_late(rect, |u| out.push(u));
        }
        let Some((x_begin, x_end, y_begin, y_end)) = self.border_ranges(rect) else {
            return;
        };
        for e in &self.axes[X][x_begin..x_end] {
            let u = e.unit.index();
            if self.marks[u].get() == g {
                continue;
            }
            self.marks[u].set(g);
            let p = self.pos[u];
            if p[3] as usize >= y_begin && (p[2] as usize) < y_end {
                out.push(e.unit);
            }
        }
    }

    /// [`Self::border_query`] without a buffer: the same units in the same order, each handed to
    /// `f`. A unit's first x edge in the range is its left one unless that lies before the range,
    /// so no mark is needed to skip its second, and the marks are written only once `f` has seen
    /// every unit; this lets a search run inside another search's predicate (the AI's spell
    /// scoring inside its nearest-target search).
    pub fn border_each(&self, rect: Rect, mut f: impl FnMut(Slot)) {
        let g = self.next_generation();
        if g == LATE {
            return self.border_late(rect, f);
        }
        let Some((x_begin, x_end, y_begin, y_end)) = self.border_ranges(rect) else {
            return;
        };
        for (i, e) in self.axes[X].iter().enumerate().take(x_end).skip(x_begin) {
            let u = e.unit.index();
            let p = self.pos[u];
            let left = p[0] as usize;
            if (i == left || left < x_begin)
                && self.marks[u].get() != g
                && p[3] as usize >= y_begin
                && (p[2] as usize) < y_end
            {
                f(e.unit);
            }
        }
        for e in &self.axes[X][x_begin..x_end] {
            self.marks[e.unit.index()].set(g);
        }
    }

    /// A border query once the generation window is closed (spec 4.6): no mark can equal the
    /// generation, so none is read or written. The x walk tests the y range on each entry's own
    /// copy of `T` and `B`, which is the same test as on indices: an index at or past
    /// `lower_bound_y(top)` holds a coordinate at or past `top`, and one before the first index
    /// at or past `bottom` a coordinate below `bottom`. A unit's second x edge in the range is
    /// skipped by index: its first is its left one unless that lies before the range.
    pub(super) fn border_late(&self, rect: Rect, mut f: impl FnMut(Slot)) {
        let [xs, ys] = &self.axes;
        let (top, bottom) = (i32::from(rect.top), i32::from(rect.bottom));
        // Empty unless some y entry lies in `top..bottom` (spec 4.1).
        let y_begin = self.lower_bound(Y, top);
        if ys.get(y_begin).is_none_or(|e| e.coord >= bottom) {
            return;
        }
        let x_begin = self.lower_bound(X, rect.left.into());
        let x_end = self.lower_bound(X, rect.right.into()).max(x_begin);
        let in_y = |e: &Entry| (e.across[1] >= top) & (e.across[0] < bottom);
        for_each_passing(&xs[x_begin..x_end], in_y, |e| {
            if !e.high || (self.pos[e.unit.index()][0] as usize) < x_begin {
                f(e.unit);
            }
        });
    }

    /// The x range `x_begin..x_end` a border query walks and the y range `y_begin..y_end` a
    /// unit's entries must reach, or `None` when it walks nothing.
    fn border_ranges(&self, rect: Rect) -> Option<(usize, usize, usize, usize)> {
        let y_begin = self.lower_bound(Y, rect.top.into());
        let y_end = self.lower_bound(Y, rect.bottom.into()).max(y_begin);
        let x_begin = self.lower_bound(X, rect.left.into());
        if y_end == y_begin || x_begin >= self.axes[X].len() {
            return None;
        }
        let x_end = self.lower_bound(X, rect.right.into()).max(x_begin);
        Some((x_begin, x_end, y_begin, y_end))
    }

    /// The generation of the next border query (`find_unit_borders_rect`), counted
    /// on before it looks at the arrays. The game's counter starts at 0 with the process and
    /// is never reset; a game is taken to be the process's first (spec 4.6).
    fn next_generation(&self) -> u8 {
        let g = self.generation.get().saturating_add(1).min(LATE);
        self.generation.set(g);
        g
    }

    /// Take the generation past 3, so that no stale mark is ever matched again (spec 4.6): once
    /// the frame loop runs, the cursor's hit test (`decide_cursor_type`) counts the
    /// game's generation on as well, which the simulation cannot follow.
    pub fn close_generation_window(&mut self) {
        self.generation.set(LATE);
    }

    /// Whether a border query can still match a stale mark (spec 4.6). Once the window is
    /// closed, a border query's result depends only on the arrays and the rectangle.
    pub fn generation_window_open(&self) -> bool {
        self.generation.get() < LATE
    }

    /// Spec 4.2, `find_units_intersecting_rect`: units whose box intersects `rect`, both rectangle
    /// edges inclusive when the rectangle is narrower than the largest unit (see the spec for the
    /// wider case), in x-array order of each unit's first x edge in the scan range.
    ///
    /// Clears `out` first. The three passes use the per-unit marks and leave those of the x
    /// range zero; pass 2 also turns a stale 1 outside it into 3 (spec 4.6).
    pub fn area_query(&mut self, rect: Rect, out: &mut Vec<Slot>) {
        out.clear();
        let (x_end, x_limit) = scan_end(rect.left, rect.right, self.max_width);
        let (y_end, y_limit) = scan_end(rect.top, rect.bottom, self.max_height);
        if !self.generation_window_open() {
            return self.area_late(rect, (x_end, x_limit), (y_end, y_limit), out);
        }
        let x_begin = self.lower_bound(X, rect.left.into());
        let x_stop = self.lower_bound(X, x_end);
        let y_begin = self.lower_bound(Y, rect.top.into());
        let y_stop = self.lower_bound(Y, y_end);
        let [xs, ys] = &self.axes;
        if x_begin >= x_stop || y_begin >= y_stop {
            return;
        }
        // Pass 1: x range, mark 1 where the widened x test passes.
        for e in &xs[x_begin..x_stop] {
            let u = e.unit.index();
            let low = xs[self.pos[u][0] as usize].coord;
            self.marks[u].set(u8::from(x_limit.is_none_or(|lim| low <= lim)));
        }
        // Pass 2: y range, mark 3 where the widened y test passes and the mark is 1.
        for e in &ys[y_begin..y_stop] {
            let u = e.unit.index();
            let low = ys[self.pos[u][2] as usize].coord;
            if self.marks[u].get() == 1 && y_limit.is_none_or(|lim| low <= lim) {
                self.marks[u].set(3);
            }
        }
        // Pass 3: x range again, output marks of 3 and reset every visited mark.
        for e in &xs[x_begin..x_stop] {
            let u = e.unit.index();
            if self.marks[u].get() == 3 {
                out.push(e.unit);
            }
            self.marks[u].set(0);
        }
    }

    /// [`Self::area_query`] once the generation window is closed (spec 4.6), in one pass over the
    /// x range without marks: a stale mark can then change no query, and what the three passes
    /// decide is a test on each unit's coordinates. A unit is kept at its first x edge in the
    /// range if the widened x test passes on its `L`, one of its `T` and `B` (the entry's copies)
    /// lies in the y scan range, and the widened y test passes on its `T`.
    fn area_late(
        &self,
        rect: Rect,
        (x_end, x_limit): (i32, Option<i32>),
        (y_end, y_limit): (i32, Option<i32>),
        out: &mut Vec<Slot>,
    ) {
        let xs = &self.axes[X];
        let top = i32::from(rect.top);
        let y_limit = y_limit.unwrap_or(i32::MAX);
        let x_begin = self.lower_bound(X, rect.left.into());
        let full_end = self.lower_bound(X, x_end).max(x_begin);
        // A unit kept has its `L` at most `right`; when that lies before the range, its `R`, at
        // most the widest box counted past `L`, is its first edge in it. No later entry is one.
        let x_end = x_limit.map_or(full_end, |right| {
            let widest = i32::from(rect.left) + self.occupancy.widths.1;
            self.lower_bound(X, x_end.min((right + 1).max(widest)))
                .max(x_begin)
        });
        let in_y = |c: i32| (top <= c) & (c < y_end);
        let passes_y =
            |e: &Entry| (in_y(e.across[0]) | in_y(e.across[1])) & (e.across[0] <= y_limit);
        // Whether a unit is kept at entry `e`, given that it passes the y tests.
        let kept = |e: &Entry| {
            let low = if !e.high {
                e.coord
            } else {
                let l = self.pos[e.unit.index()][0] as usize;
                if l >= x_begin {
                    // Its `L` entry came first.
                    return false;
                }
                xs[l].coord
            };
            x_limit.is_none_or(|lim| low <= lim)
        };
        debug_assert!(
            xs[x_end..full_end]
                .iter()
                .all(|e| !(passes_y(e) && kept(e)))
        );
        for_each_passing(&xs[x_begin..x_end], passes_y, |e| {
            if kept(e) {
                out.push(e.unit);
            }
        });
    }

    /// Spec 4.3, `query_units_for_movement_delta`: every edge of another unit inside the range
    /// `mover`'s box sweeps when moved by `(dx, dy)`, x sweep first, then y, into `out`.
    ///
    /// Clears `out` first. **A unit appears once per edge in range**, in both sweeps if need be.
    /// A mover not in the finder (hidden) gets an empty result.
    pub fn movement_sweep(&self, mover: Slot, dx: i32, dy: i32, out: &mut Vec<Slot>) {
        out.clear();
        self.sweep_find(mover, dx, dy, |u| {
            out.push(u);
            false
        });
    }

    /// The first entry of [`Self::movement_sweep`]'s list that `accept` takes, without building
    /// the list: `accept` sees the same entries in the same order, up to the one it takes.
    pub fn sweep_find(
        &self,
        mover: Slot,
        dx: i32,
        dy: i32,
        mut accept: impl FnMut(Slot) -> bool,
    ) -> Option<Slot> {
        let p = self.pos[mover.index()];
        if p[0] == NOT_IN {
            return None;
        }
        let delta = [dx, dy];
        for axis in [X, Y] {
            let a = &self.axes[axis];
            let (low, high) = (a[p[axis * 2] as usize], a[p[axis * 2 + 1] as usize]);
            // The other-axis range of the mover's box, swept along that axis by its delta.
            let d_across = delta[1 - axis];
            let (o_lo, o_hi) = (h(low.across[0] + d_across), h(low.across[1] + d_across));
            let mut take = |e: &Entry| {
                e.unit != mover
                    && h(e.across[1]) >= o_lo
                    && h(e.across[0]) <= o_hi
                    && accept(e.unit)
            };
            let d = delta[axis];
            if d > 0 {
                // `lower_bound(R)`: back from the mover's `R` entry over the equal ones.
                let mut start = p[axis * 2 + 1] as usize;
                while start > 0 && a[start - 1].coord == high.coord {
                    start -= 1;
                }
                let limit = h(high.coord + d);
                let mut walk = a[start..].iter().take_while(|e| h(e.coord) <= limit);
                if let Some(e) = walk.find(|e| take(e)) {
                    return Some(e.unit);
                }
            } else if d < 0 {
                // `upper_bound(L)`: on from the mover's `L` entry over the equal ones.
                let mut end = p[axis * 2] as usize + 1;
                while end < a.len() && a[end].coord == low.coord {
                    end += 1;
                }
                let limit = h(low.coord + d);
                let mut walk = a[..end].iter().rev().take_while(|e| h(e.coord) >= limit);
                if let Some(e) = walk.find(|e| take(e)) {
                    return Some(e.unit);
                }
            }
        }
        None
    }
}

/// Hand `f` each entry that `test` passes, in order. `test` is evaluated on a chunk of entries
/// at a time without branching, since the walks it serves keep few of the entries they cross.
fn for_each_passing(entries: &[Entry], test: impl Fn(&Entry) -> bool, mut f: impl FnMut(&Entry)) {
    for chunk in entries.chunks(32) {
        let mut hits = chunk
            .iter()
            .enumerate()
            .fold(0u32, |m, (k, e)| m | u32::from(test(e)) << k);
        while hits != 0 {
            f(&chunk[hits.trailing_zeros() as usize]);
            hits &= hits - 1;
        }
    }
}

/// The sweep compares 16-bit values (spec 4.3).
fn h(v: i32) -> i16 {
    v as i16
}

/// The scan end and the widened test limit for one axis of the area query (spec 4.2).
///
/// A rectangle narrower than `max` scans to `lo - 1 + max` (16-bit) and also requires the unit's
/// low edge to be `<= hi`; otherwise it scans to `hi` with no extra test. The width is compared
/// in 32 bits; the scan end is zero-extended from its 16 bits, as the game passes it, so one
/// negative in 16 bits (a trigger location's cut edge) scans to the array's end.
fn scan_end(lo: i16, hi: i16, max: i16) -> (i32, Option<i32>) {
    if i32::from(hi) - i32::from(lo) + 1 < i32::from(max) {
        let end = lo.wrapping_sub(1).wrapping_add(max);
        (i32::from(end as u16), Some(hi.into()))
    } else {
        (i32::from(hi as u16), None)
    }
}
