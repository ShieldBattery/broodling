//! The border query, the area query and the movement sweep (spec 4.1 to 4.3).

use super::entry::{Edge, Idx, NarrowEdge, fold_key_mask};
use super::{Core, Finder, LATE, Mark, Rect, Storage, X, Y};
use crate::list::Slot;

impl<E: Edge, I: Idx> Core<E, I> {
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

    fn border_early(&self, marks: &[Mark], g: u8, rect: Rect, out: &mut Vec<Slot>) {
        let Some((x_begin, x_end, y_begin, y_end)) = self.border_ranges(rect) else {
            return;
        };
        for e in &self.axes[X][x_begin..x_end] {
            let unit = e.unit();
            let u = unit.index();
            if marks[u].get() == g {
                continue;
            }
            marks[u].set(g);
            let p = self.pos[u];
            if p[3].as_usize() >= y_begin && p[2].as_usize() < y_end {
                out.push(unit);
            }
        }
    }

    fn border_each_early(&self, marks: &[Mark], g: u8, rect: Rect, mut f: impl FnMut(Slot)) {
        let Some((x_begin, x_end, y_begin, y_end)) = self.border_ranges(rect) else {
            return;
        };
        for (i, e) in self.axes[X].iter().enumerate().take(x_end).skip(x_begin) {
            let unit = e.unit();
            let u = unit.index();
            let p = self.pos[u];
            let left = p[0].as_usize();
            if (i == left || left < x_begin)
                && marks[u].get() != g
                && p[3].as_usize() >= y_begin
                && p[2].as_usize() < y_end
            {
                f(unit);
            }
        }
        for e in &self.axes[X][x_begin..x_end] {
            marks[e.unit().index()].set(g);
        }
    }

    #[inline]
    fn border_late(&self, rect: Rect, mut f: impl FnMut(Slot)) {
        let [xs, ys] = &self.axes;
        let (top, bottom) = (i32::from(rect.top), i32::from(rect.bottom));
        // Empty unless some y entry lies in `top..bottom` (spec 4.1).
        if !self.bands[Y].has_entry_in(ys, top, bottom) {
            return;
        }
        let x_begin = self.lower_bound(X, rect.left.into());
        let x_end = self.lower_bound(X, rect.right.into()).max(x_begin);
        let in_y = |e: &E| e.in_y_range(rect.top, rect.bottom);
        for_each_passing(&xs[x_begin..x_end], in_y, |e| {
            let unit = e.unit();
            if !e.high() || self.pos[unit.index()][0].as_usize() < x_begin {
                f(unit);
            }
        });
    }

    #[inline]
    pub(super) fn border_late_keyed(
        &self,
        rect: Rect,
        keys: u16,
        key_of: impl Fn(Slot) -> u8,
        mut f: impl FnMut(Slot) -> bool,
    ) {
        let [xs, ys] = &self.axes;
        let (top, bottom) = (i32::from(rect.top), i32::from(rect.bottom));
        if !self.bands[Y].has_entry_in(ys, top, bottom) {
            return;
        }
        let x_begin = self.lower_bound(X, rect.left.into());
        let x_end = self.lower_bound(X, rect.right.into()).max(x_begin);
        let keys8 = fold_key_mask(keys);
        let need_exact = keys & 0xf7c0 != 0;
        let matches = |e: &E| {
            debug_assert_eq!(
                e.key_bucket(),
                super::entry::key_bucket(key_of(e.unit())),
                "inlined finder edge key bucket out of sync"
            );
            e.in_y_range(rect.top, rect.bottom) & (((keys8 >> e.key_bucket()) & 1) != 0)
        };
        for_each_passing_while(&xs[x_begin..x_end], matches, |e| {
            let unit = e.unit();
            // Buckets 0..=6 are exact (players 0..5 and neutral 11); only bucket 7 needs the
            // full 16-bit key check, and only when `keys` holds a bucket-7 key.
            let key_ok = !need_exact || e.key_bucket() < 7 || ((keys >> key_of(unit)) & 1 != 0);
            if key_ok && (!e.high() || self.pos[unit.index()][0].as_usize() < x_begin) {
                return f(unit);
            }
            true
        });
    }

    fn area_early(
        &self,
        marks: &[Mark],
        rect: Rect,
        (x_end, x_limit): (i32, Option<i32>),
        (y_end, y_limit): (i32, Option<i32>),
        out: &mut Vec<Slot>,
    ) {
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
            let u = e.unit().index();
            let low = xs[self.pos[u][0].as_usize()].coord();
            marks[u].set(u8::from(x_limit.is_none_or(|lim| low <= lim)));
        }
        // Pass 2: y range, mark 3 where the widened y test passes and the mark is 1.
        for e in &ys[y_begin..y_stop] {
            let u = e.unit().index();
            let low = ys[self.pos[u][2].as_usize()].coord();
            if marks[u].get() == 1 && y_limit.is_none_or(|lim| low <= lim) {
                marks[u].set(3);
            }
        }
        // Pass 3: x range again, output marks of 3 and reset every visited mark.
        for e in &xs[x_begin..x_stop] {
            let unit = e.unit();
            let u = unit.index();
            if marks[u].get() == 3 {
                out.push(unit);
            }
            marks[u].set(0);
        }
    }

    fn area_late(
        &self,
        rect: Rect,
        (x_end, x_limit): (i32, Option<i32>),
        (y_end, y_limit): (i32, Option<i32>),
        max_counted_width: i32,
        counted_heights: (i32, i32),
        out: &mut Vec<Slot>,
    ) {
        let xs = &self.axes[X];
        let top = i32::from(rect.top);
        let x_begin = self.lower_bound(X, rect.left.into());
        // A unit kept has its `L` at most `right`; when that lies before the range, its `R`, at
        // most the widest box counted past `L`, is its first edge in it. No later entry is one.
        let x_stop_coord = x_limit.map_or(x_end, |right| {
            let widest = i32::from(rect.left) + max_counted_width;
            x_end.min((right + 1).max(widest))
        });
        let x_stop = self.lower_bound(X, x_stop_coord).max(x_begin);
        let y_lim = y_limit.unwrap_or(i32::MAX);
        let in_y = |c: i32| (top <= c) & (c < y_end);
        let passes_y = |e: &E| {
            let [t, b] = e.across();
            (in_y(t) | in_y(b)) & (t <= y_lim)
        };
        // Every index before `x_begin` has coordinate `< rect.left`, so when `rect.left <= lim`
        // any unit whose `L` lies before `x_begin` automatically satisfies `L <= lim` without
        // reloading `xs[l]`.
        let left_le_lim = x_limit.is_none_or(|lim| i32::from(rect.left) <= lim);
        let kept = |e: &E| {
            if !e.high() {
                x_limit.is_none_or(|lim| e.coord() <= lim)
            } else {
                let l = self.pos[e.unit().index()][0].as_usize();
                l < x_begin && (left_le_lim || x_limit.is_none_or(|lim| xs[l].coord() <= lim))
            }
        };
        #[cfg(debug_assertions)]
        {
            let full_end = self.lower_bound(X, x_end).max(x_begin);
            debug_assert!(
                xs[x_stop..full_end]
                    .iter()
                    .all(|e| !(passes_y(e) && kept(e)))
            );
        }
        if x_begin >= x_stop {
            return;
        }
        // When no box is inverted (`min_h >= 0`) and none is tall enough to span `[top, y_end)`
        // without an edge inside it (`B - T >= y_end - top + 1`, so `max_h <= y_end - top`), the
        // 5-compare `passes_y` reduces to a 2-compare 16-bit interval test. Debug builds compare
        // the two on every entry the walk tests.
        let same = |fast: bool, e: &E| {
            debug_assert_eq!(fast, passes_y(e), "area y fast test differs");
            fast
        };
        let (min_h, max_h) = counted_heights;
        if min_h >= 0 && top <= y_end && max_h <= y_end - top {
            if let Some(lim) = y_limit {
                if lim < y_end && NarrowEdge::fits(lim) {
                    let lim16 = lim as i16;
                    for_each_passing(
                        &xs[x_begin..x_stop],
                        |e| same(e.in_y_le(rect.top, lim16), e),
                        |e| {
                            if kept(e) {
                                out.push(e.unit());
                            }
                        },
                    );
                    return;
                }
            } else if NarrowEdge::fits(y_end) {
                let end16 = y_end as i16;
                for_each_passing(
                    &xs[x_begin..x_stop],
                    |e| same(e.in_y_range(rect.top, end16), e),
                    |e| {
                        if kept(e) {
                            out.push(e.unit());
                        }
                    },
                );
                return;
            }
        }
        for_each_passing(&xs[x_begin..x_stop], passes_y, |e| {
            if kept(e) {
                out.push(e.unit());
            }
        });
    }

    #[inline]
    fn sweep_find(
        &self,
        mover: Slot,
        dx: i32,
        dy: i32,
        mut accept: impl FnMut(Slot) -> bool,
    ) -> Option<Slot> {
        let p = self.pos[mover.index()];
        if p[0] == I::NOT_IN {
            return None;
        }
        for (axis, d, d_across) in [(X, dx, dy), (Y, dy, dx)] {
            if d == 0 {
                continue;
            }
            let a = &self.axes[axis];
            if d > 0 {
                let hi_idx = p[axis * 2 + 1].as_usize();
                let high = a[hi_idx];
                let hc = high.coord();
                let limit = h(hc.wrapping_add(d));
                let has_prev_eq = hi_idx > 0 && a[hi_idx - 1].coord() == hc;
                let has_next_in = hi_idx + 1 < a.len() && h(a[hi_idx + 1].coord()) <= limit;
                // Common case: no equal neighbor before `hi_idx` and no entry after it within
                // `limit`, so only `mover`'s own edge lies in range.
                if !has_prev_eq && !has_next_in {
                    continue;
                }
                let [a0, a1] = high.across();
                // The other-axis range of the mover's box, swept along that axis by its delta.
                let (o_lo, o_hi) = (h(a0.wrapping_add(d_across)), h(a1.wrapping_add(d_across)));
                // `lower_bound(R)`: back from the mover's `R` entry over the equal ones.
                let start = if has_prev_eq {
                    let mut s = hi_idx - 1;
                    while s > 0 && a[s - 1].coord() == hc {
                        s -= 1;
                    }
                    s
                } else if h(hc) <= limit {
                    hi_idx + 1
                } else {
                    continue;
                };
                for e in &a[start..] {
                    if h(e.coord()) > limit {
                        break;
                    }
                    if e.overlaps_across_16(o_lo, o_hi) {
                        let unit = e.unit();
                        if unit != mover && accept(unit) {
                            return Some(unit);
                        }
                    }
                }
            } else {
                let lo_idx = p[axis * 2].as_usize();
                let low = a[lo_idx];
                let lc = low.coord();
                let limit = h(lc.wrapping_add(d));
                let has_next_eq = lo_idx + 1 < a.len() && a[lo_idx + 1].coord() == lc;
                let has_prev_in = lo_idx > 0 && h(a[lo_idx - 1].coord()) >= limit;
                if !has_next_eq && !has_prev_in {
                    continue;
                }
                let [a0, a1] = low.across();
                let (o_lo, o_hi) = (h(a0.wrapping_add(d_across)), h(a1.wrapping_add(d_across)));
                // `upper_bound(L)`: on from the mover's `L` entry over the equal ones.
                let end = if has_next_eq {
                    let mut e = lo_idx + 2;
                    while e < a.len() && a[e].coord() == lc {
                        e += 1;
                    }
                    e
                } else if h(lc) >= limit {
                    lo_idx
                } else {
                    continue;
                };
                for e in a[..end].iter().rev() {
                    if h(e.coord()) < limit {
                        break;
                    }
                    if e.overlaps_across_16(o_lo, o_hi) {
                        let unit = e.unit();
                        if unit != mover && accept(unit) {
                            return Some(unit);
                        }
                    }
                }
            }
        }
        None
    }
}

impl Core<NarrowEdge, u16> {
    #[inline]
    fn sweep_find_narrow(
        &self,
        mover: Slot,
        dx: i32,
        dy: i32,
        mut accept: impl FnMut(Slot) -> bool,
    ) -> Option<Slot> {
        let p = self.pos[mover.index()];
        if p[0] == u16::NOT_IN {
            return None;
        }
        let mover_raw = mover.index() as u16;
        if dx != 0
            && let Some(hit) = Self::sweep_axis_narrow(
                &self.axes[X],
                p[0].as_usize(),
                p[1].as_usize(),
                dx,
                dy,
                mover_raw,
                &mut accept,
            )
        {
            return Some(hit);
        }
        if dy != 0 {
            return Self::sweep_axis_narrow(
                &self.axes[Y],
                p[2].as_usize(),
                p[3].as_usize(),
                dy,
                dx,
                mover_raw,
                &mut accept,
            );
        }
        None
    }

    #[inline]
    fn sweep_axis_narrow(
        a: &[NarrowEdge],
        lo_idx: usize,
        hi_idx: usize,
        d: i32,
        d_across: i32,
        mover_raw: u16,
        accept: &mut impl FnMut(Slot) -> bool,
    ) -> Option<Slot> {
        if d > 0 {
            let high = a[hi_idx];
            let hc = high.coord_i16();
            let limit = hc.wrapping_add(d as i16);
            if hc > limit {
                return None;
            }
            let has_prev_eq = hi_idx > 0 && a[hi_idx - 1].coord_i16() == hc;
            let has_next_in = hi_idx + 1 < a.len() && a[hi_idx + 1].coord_i16() <= limit;
            if !has_prev_eq && !has_next_in {
                return None;
            }
            let [a0, a1] = high.across();
            let (o_lo, o_hi) = (h(a0.wrapping_add(d_across)), h(a1.wrapping_add(d_across)));
            let start = if has_prev_eq {
                let mut s = hi_idx - 1;
                while s > 0 && a[s - 1].coord_i16() == hc {
                    s -= 1;
                }
                s
            } else {
                hi_idx + 1
            };
            let (chunks, rem) = a[start..].as_chunks::<8>();
            for chunk in chunks {
                let test = |e: &NarrowEdge| {
                    (e.coord_i16() <= limit)
                        & e.overlaps_across_16(o_lo, o_hi)
                        & (e.unit_raw() != mover_raw)
                };
                let lo = (u32::from(test(&chunk[0])) | (u32::from(test(&chunk[1])) << 1))
                    | ((u32::from(test(&chunk[2])) << 2) | (u32::from(test(&chunk[3])) << 3));
                let hi = ((u32::from(test(&chunk[4])) << 4) | (u32::from(test(&chunk[5])) << 5))
                    | ((u32::from(test(&chunk[6])) << 6) | (u32::from(test(&chunk[7])) << 7));
                let mut hits = lo | hi;
                #[cfg(debug_assertions)]
                for (k, e) in chunk.iter().enumerate() {
                    let want = (e.coord_i16() <= limit)
                        && e.overlaps_across_16(o_lo, o_hi)
                        && e.unit_raw() != mover_raw;
                    debug_assert_eq!((hits >> k) & 1 != 0, want);
                }
                while hits != 0 {
                    let unit = chunk[hits.trailing_zeros() as usize].unit();
                    if accept(unit) {
                        return Some(unit);
                    }
                    hits &= hits - 1;
                }
                if chunk[7].coord_i16() > limit {
                    return None;
                }
            }
            for e in rem {
                if e.coord_i16() > limit {
                    return None;
                }
                if e.overlaps_across_16(o_lo, o_hi) && e.unit_raw() != mover_raw {
                    let unit = e.unit();
                    if accept(unit) {
                        return Some(unit);
                    }
                }
            }
            None
        } else {
            let low = a[lo_idx];
            let lc = low.coord_i16();
            let limit = lc.wrapping_add(d as i16);
            if lc < limit {
                return None;
            }
            let has_next_eq = lo_idx + 1 < a.len() && a[lo_idx + 1].coord_i16() == lc;
            let has_prev_in = lo_idx > 0 && a[lo_idx - 1].coord_i16() >= limit;
            if !has_next_eq && !has_prev_in {
                return None;
            }
            let [a0, a1] = low.across();
            let (o_lo, o_hi) = (h(a0.wrapping_add(d_across)), h(a1.wrapping_add(d_across)));
            let end = if has_next_eq {
                let mut e = lo_idx + 2;
                while e < a.len() && a[e].coord_i16() == lc {
                    e += 1;
                }
                e
            } else {
                lo_idx
            };
            let (rem, chunks) = a[..end].as_rchunks::<8>();
            for chunk in chunks.iter().rev() {
                let test = |e: &NarrowEdge| {
                    (e.coord_i16() >= limit)
                        & e.overlaps_across_16(o_lo, o_hi)
                        & (e.unit_raw() != mover_raw)
                };
                let lo = (u32::from(test(&chunk[0])) | (u32::from(test(&chunk[1])) << 1))
                    | ((u32::from(test(&chunk[2])) << 2) | (u32::from(test(&chunk[3])) << 3));
                let hi = ((u32::from(test(&chunk[4])) << 4) | (u32::from(test(&chunk[5])) << 5))
                    | ((u32::from(test(&chunk[6])) << 6) | (u32::from(test(&chunk[7])) << 7));
                let mut hits = lo | hi;
                #[cfg(debug_assertions)]
                for (k, e) in chunk.iter().enumerate() {
                    let want = (e.coord_i16() >= limit)
                        && e.overlaps_across_16(o_lo, o_hi)
                        && e.unit_raw() != mover_raw;
                    debug_assert_eq!((hits >> k) & 1 != 0, want);
                }
                while hits != 0 {
                    let k = 31 - hits.leading_zeros() as usize;
                    let unit = chunk[k].unit();
                    if accept(unit) {
                        return Some(unit);
                    }
                    hits ^= 1u32 << k;
                }
                if chunk[0].coord_i16() < limit {
                    return None;
                }
            }
            for e in rem.iter().rev() {
                if e.coord_i16() < limit {
                    return None;
                }
                if e.overlaps_across_16(o_lo, o_hi) && e.unit_raw() != mover_raw {
                    let unit = e.unit();
                    if accept(unit) {
                        return Some(unit);
                    }
                }
            }
            None
        }
    }
}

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
        match &self.storage {
            Storage::Narrow(c) => c.border_early(&self.marks, g, rect, out),
            Storage::Wide(c) => c.border_early(&self.marks, g, rect, out),
        }
    }

    /// [`Self::border_query`] without a buffer: the same units in the same order, each handed to
    /// `f`. A unit's first x edge in the range is its left one unless that lies before the range,
    /// so no mark is needed to skip its second, and the marks are written only once `f` has seen
    /// every unit; this lets a search run inside another search's predicate (the AI's spell
    /// scoring inside its nearest-target search).
    pub fn border_each(&self, rect: Rect, f: impl FnMut(Slot)) {
        let g = self.next_generation();
        if g == LATE {
            return self.border_late(rect, f);
        }
        match &self.storage {
            Storage::Narrow(c) => c.border_each_early(&self.marks, g, rect, f),
            Storage::Wide(c) => c.border_each_early(&self.marks, g, rect, f),
        }
    }

    /// A border query once the generation window is closed (spec 4.6): no mark can equal the
    /// generation, so none is read or written. The x walk tests the y range on each entry's own
    /// copy of `T` and `B`, which is the same test as on indices: an index at or past
    /// `lower_bound_y(top)` holds a coordinate at or past `top`, and one before the first index
    /// at or past `bottom` a coordinate below `bottom`. A unit's second x edge in the range is
    /// skipped by index: its first is its left one unless that lies before the range.
    #[inline]
    pub(super) fn border_late(&self, rect: Rect, mut f: impl FnMut(Slot)) {
        if !self.may_hold(rect, u16::MAX) {
            #[cfg(debug_assertions)]
            match &self.storage {
                Storage::Narrow(c) => {
                    c.border_late(rect, |u| panic!("may_hold missed {u:?} in {rect:?}"))
                }
                Storage::Wide(c) => {
                    c.border_late(rect, |u| panic!("may_hold missed {u:?} in {rect:?}"))
                }
            }
            return;
        }
        match &self.storage {
            Storage::Narrow(c) => c.border_late(rect, f),
            Storage::Wide(c) => Self::border_late_wide(c, rect, &mut f),
        }
    }

    #[cold]
    #[inline(never)]
    fn border_late_wide(
        c: &Core<super::entry::WideEdge, u32>,
        rect: Rect,
        f: &mut dyn FnMut(Slot),
    ) {
        c.border_late(rect, f);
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
        let x = scan_end(rect.left, rect.right, self.max_width);
        let y = scan_end(rect.top, rect.bottom, self.max_height);
        if !self.generation_window_open() {
            let w = self.occupancy.widths.1;
            let h = self.occupancy.heights;
            match &self.storage {
                Storage::Narrow(c) => c.area_late(rect, x, y, w, h, out),
                Storage::Wide(c) => Self::area_late_wide(c, rect, x, y, w, h, out),
            }
            return;
        }
        match &self.storage {
            Storage::Narrow(c) => c.area_early(&self.marks, rect, x, y, out),
            Storage::Wide(c) => c.area_early(&self.marks, rect, x, y, out),
        }
    }

    #[cold]
    #[inline(never)]
    fn area_late_wide(
        c: &Core<super::entry::WideEdge, u32>,
        rect: Rect,
        x: (i32, Option<i32>),
        y: (i32, Option<i32>),
        w: i32,
        h: (i32, i32),
        out: &mut Vec<Slot>,
    ) {
        c.area_late(rect, x, y, w, h, out);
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
    #[inline]
    pub fn sweep_find(
        &self,
        mover: Slot,
        dx: i32,
        dy: i32,
        mut accept: impl FnMut(Slot) -> bool,
    ) -> Option<Slot> {
        match &self.storage {
            Storage::Narrow(c) => c.sweep_find_narrow(mover, dx, dy, accept),
            Storage::Wide(c) => Self::sweep_find_wide(c, mover, dx, dy, &mut accept),
        }
    }

    #[cold]
    #[inline(never)]
    fn sweep_find_wide(
        c: &Core<super::entry::WideEdge, u32>,
        mover: Slot,
        dx: i32,
        dy: i32,
        accept: &mut dyn FnMut(Slot) -> bool,
    ) -> Option<Slot> {
        c.sweep_find(mover, dx, dy, accept)
    }
}

/// Hand `f` each entry that `test` passes, in order. `test` is evaluated on 8-entry (one cache
/// line of [`NarrowEdge`]) chunks with constant shifts and balanced bitwise ORs, avoiding
/// variable-shift dependencies and stack buffers while keeping `tzcnt` extraction.
#[inline]
fn for_each_passing<E>(entries: &[E], test: impl Fn(&E) -> bool, mut f: impl FnMut(&E)) {
    for_each_passing_while(entries, test, |e| {
        f(e);
        true
    });
}

/// Like [`for_each_passing`], stopping immediately when `f` returns `false`.
#[inline]
fn for_each_passing_while<E>(
    entries: &[E],
    test: impl Fn(&E) -> bool,
    mut f: impl FnMut(&E) -> bool,
) {
    let (chunks, rem) = entries.as_chunks::<8>();
    for chunk in chunks {
        let lo = (u32::from(test(&chunk[0])) | (u32::from(test(&chunk[1])) << 1))
            | ((u32::from(test(&chunk[2])) << 2) | (u32::from(test(&chunk[3])) << 3));
        let hi = ((u32::from(test(&chunk[4])) << 4) | (u32::from(test(&chunk[5])) << 5))
            | ((u32::from(test(&chunk[6])) << 6) | (u32::from(test(&chunk[7])) << 7));
        let mut hits = lo | hi;
        while hits != 0 {
            if !f(&chunk[hits.trailing_zeros() as usize]) {
                return;
            }
            hits &= hits - 1;
        }
    }
    for e in rem {
        if test(e) && !f(e) {
            return;
        }
    }
}

/// The sweep compares 16-bit values (spec 4.3).
#[inline(always)]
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
