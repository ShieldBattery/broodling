//! Obstacle edge collection for a short-search node expansion (spec 1.6.2–1.6.3): copying local
//! terrain contours and blocking unit edges into the four sorted side buffers of [`Workspace`].

use super::super::{Axis, Units};
use super::expand::{EDGE_CAP, Edge, Workspace};
use super::node_index::BlockCache;
use crate::list::Slot;
use crate::terrain::Contours;

/// Finder entries the unit pass tests together (at most 64, the mask's width).
const STRETCH: usize = 64;

impl Workspace {
    /// Insert or merge (`insert_or_merge_pathfinder_obstacle_edge`), from the side's
    /// cursor, which then points at the inserted or merged edge. The terrain copy sets the cursor
    /// to the buffer start once per side; the unit pass sets it there before every edge.
    ///
    /// `e` already carries inner-shifted `(pos', from', to')`; `(raw_from, raw_to)` are the
    /// unshifted endpoints, used only when merging with an existing edge that may have different
    /// corner flags.
    #[inline]
    pub(super) fn insert_shifted(&mut self, s: usize, e: Edge, raw_from: i16, raw_to: i16) {
        let n = self.counts[s].min(EDGE_CAP);
        let mut i = self.cursor[s];
        if i == 0 && n > 8 {
            debug_assert!(self.edges[s][..n].windows(2).all(|w| w[0].pos <= w[1].pos));
            i = self.edges[s][..n].partition_point(|b| b.pos < e.pos);
        }
        while i < n {
            let b = self.edges[s][i];
            if b.pos < e.pos {
                i += 1;
                continue;
            }
            if b.pos > e.pos {
                break;
            }
            if b.to < e.from {
                i += 1;
                continue;
            }
            if i32::from(b.from) - 1 > i32::from(e.to) {
                break;
            }
            let m = &mut self.edges[s][i];
            let from_off = self.o[usize::from(m.flags & 3)];
            let to_off = self.o[usize::from((m.flags >> 2) & 3)];
            m.from = m.from.min((i32::from(raw_from) + from_off) as i16);
            m.to = m.to.max((i32::from(raw_to) + to_off) as i16);
            self.cursor[s] = i;
            return;
        }
        if n == EDGE_CAP {
            self.overflow = true;
            return;
        }
        if i < n {
            self.edges[s].copy_within(i..n, i + 1);
        }
        self.edges[s][i] = e;
        self.counts[s] = n + 1;
        self.cursor[s] = i;
    }

    /// Verify in debug builds that a fast edge append produced the exact same side buffer, cursor,
    /// and overflow flag as [`Self::insert_shifted`].
    #[cfg(debug_assertions)]
    #[allow(clippy::too_many_arguments)] // Debug snapshot of the pre-append buffer state.
    fn assert_append_matches_insert(
        &self,
        s: usize,
        e: Edge,
        raw_from: i16,
        raw_to: i16,
        before_edges: &[Edge; EDGE_CAP],
        before_n: usize,
        before_cursor: usize,
        before_overflow: bool,
        after_n: usize,
        after_cursor: usize,
    ) {
        let mut check = self.clone();
        check.edges[s] = *before_edges;
        check.counts[s] = before_n;
        check.cursor[s] = before_cursor;
        check.overflow = before_overflow;
        check.insert_shifted(s, e, raw_from, raw_to);
        debug_assert_eq!(after_n, check.counts[s], "fast append count differs");
        debug_assert_eq!(after_cursor, check.cursor[s], "fast append cursor differs");
        debug_assert_eq!(
            self.overflow, check.overflow,
            "fast append overflow differs"
        );
        debug_assert_eq!(
            &self.edges[s][..after_n],
            &check.edges[s][..check.counts[s]],
            "fast append edges differ from insert_shifted"
        );
    }

    /// Step 2, `copy_dynamic_pathing_edges_for_expansion`.
    pub(super) fn copy_terrain(&mut self, contours: &Contours) {
        if contours.is_clear_beyond(self.x, self.y, 64 + self.max_ext + 1) {
            #[cfg(debug_assertions)]
            {
                self.copy_terrain_scan(contours);
                debug_assert_eq!(self.counts, [0; 4]);
            }
            return;
        }
        self.copy_terrain_scan(contours);
    }

    fn copy_terrain_scan(&mut self, contours: &Contours) {
        let [minx, miny, maxx, maxy] = self.area;
        let (x, y, o) = (self.x, self.y, self.o);
        self.cursor = [0; 4];
        // Per side: the first `pos` walked (inclusive when the flag is set) and the last.
        let spans = [
            (miny - o[0] - 1, true, y - o[0] - 1),
            (x - o[1], false, maxx - o[1] + 1),
            (y - o[2], false, maxy - o[2] + 1),
            (minx - o[3] - 1, true, x - o[3] - 1),
        ];
        for (s, (key, inclusive, last)) in spans.into_iter().enumerate() {
            // The first `pos` walked. Contours live on the 8-pixel minitile lattice (`8*m - 1`
            // for sides 0/3, `8*q` for sides 1/2), so narrow spans between lattice lines hold no
            // contours and skip chunk/band lookups altogether.
            let first = if inclusive { key } else { key + 1 };
            let next_lattice = if s == 0 || s == 3 {
                ((first + 8) & !7) - 1
            } else {
                ((first + 7) & !7).max(8)
            };
            if next_lattice > last {
                #[cfg(debug_assertions)]
                {
                    let side = contours.side(s);
                    let start = side.partition_point(|c| i32::from(c.pos) < first);
                    debug_assert!(start >= side.len() || i32::from(side[start].pos) > last);
                }
                continue;
            }
            let (lo, hi) = if s % 2 == 0 {
                (minx, maxx)
            } else {
                (miny, maxy)
            };
            // The contours that can meet the window, in array order; the rest are never kept.
            match contours.chunks().near_from(s, lo, hi, &o, first) {
                Some(list) => {
                    let side = contours.side(s);
                    self.copy_sorted(
                        s,
                        (lo, hi),
                        last,
                        list.iter().map(|e| {
                            let c = side[usize::from(e.index)];
                            (c.pos, c.from, c.to, c.flags)
                        }),
                    );
                }
                None => {
                    let side = contours.side(s);
                    let start = side.partition_point(|c| i32::from(c.pos) < first);
                    self.copy_sorted(
                        s,
                        (lo, hi),
                        last,
                        side[start..].iter().map(|c| (c.pos, c.from, c.to, c.flags)),
                    );
                }
            }
        }
    }

    /// Insert sorted terrain edges `(pos, from, to, flags)` of side `s` up to `pos` `last` whose
    /// inner-offset range meets `lo..=hi`. Appends directly when the edge strictly follows the
    /// tail, falling back to `insert_shifted` only on equal-`pos` overlap or out-of-order shifted
    /// endpoints.
    #[inline]
    fn copy_sorted(
        &mut self,
        s: usize,
        (lo, hi): (i32, i32),
        last: i32,
        entries: impl Iterator<Item = (i16, i16, i16, u8)>,
    ) {
        let o = self.o;
        let pos_off = o[s];
        let mut n = self.counts[s];
        let mut cursor = self.cursor[s];
        for (cpos, cfrom, cto, flags) in entries {
            if i32::from(cpos) > last {
                break;
            }
            let from_in = i32::from(cfrom) + o[usize::from(flags & 3)];
            let to_in = i32::from(cto) + o[usize::from((flags >> 2) & 3)];
            if from_in <= hi && to_in >= lo {
                let e = Edge {
                    pos: (i32::from(cpos) + pos_off) as i16,
                    from: from_in as i16,
                    to: to_in as i16,
                    flags,
                };
                let can_append = n == 0 || {
                    let prev = self.edges[s][n - 1];
                    e.pos > prev.pos || (cursor == n - 1 && e.pos == prev.pos && prev.to < e.from)
                };
                if can_append {
                    #[cfg(debug_assertions)]
                    let (before_edges, before_n, before_cursor, before_overflow) =
                        (self.edges[s], n, cursor, self.overflow);
                    if n == EDGE_CAP {
                        self.overflow = true;
                    } else {
                        self.edges[s][n] = e;
                        cursor = n;
                        n += 1;
                    }
                    #[cfg(debug_assertions)]
                    self.assert_append_matches_insert(
                        s,
                        e,
                        cfrom,
                        cto,
                        &before_edges,
                        before_n,
                        before_cursor,
                        before_overflow,
                        n,
                        cursor,
                    );
                } else {
                    self.counts[s] = n;
                    self.cursor[s] = cursor;
                    self.insert_shifted(s, e, cfrom, cto);
                    n = self.counts[s];
                    cursor = self.cursor[s];
                }
            }
        }
        self.counts[s] = n;
        self.cursor[s] = cursor;
        debug_assert!(self.edges[s][..n].windows(2).all(|w| w[0].pos <= w[1].pos));
    }

    /// Step 3, `add_blocking_unit_edges_for_expansion` (spec 1.6.3).
    pub(super) fn copy_units<U: Units>(&mut self, units: &U, block_cache: &mut BlockCache) {
        let area = self.area;
        let pos = (self.x, self.y);
        let o = self.o;
        let target = self.target_unit;
        let accept =
            |u: Slot| Some(u) == target || block_cache.get_or_eval(u, || units.blocks_pathing(u));
        let emit = |s: usize, ep: i16, from: i16, to: i16| {
            let flags = if s.is_multiple_of(2) { 0x3d } else { 0x32 };
            let from_off = o[usize::from(flags & 3)];
            let to_off = o[usize::from((flags >> 2) & 3)];
            let e = Edge {
                pos: (i32::from(ep) + o[s]) as i16,
                from: (i32::from(from) + from_off) as i16,
                to: (i32::from(to) + to_off) as i16,
                flags,
            };
            let n = self.counts[s].min(EDGE_CAP);
            if n < EDGE_CAP && (n == 0 || e.pos > self.edges[s][n - 1].pos) {
                #[cfg(debug_assertions)]
                let (before_edges, before_overflow) = (self.edges[s], self.overflow);
                self.edges[s][n] = e;
                self.counts[s] = n + 1;
                self.cursor[s] = n;
                #[cfg(debug_assertions)]
                self.assert_append_matches_insert(
                    s,
                    e,
                    from,
                    to,
                    &before_edges,
                    n,
                    0,
                    before_overflow,
                    n + 1,
                    n,
                );
            } else if n == EDGE_CAP && e.pos > self.edges[s][EDGE_CAP - 1].pos {
                // `insert_shifted` from the buffer start refuses it there, leaving the cursor at
                // the start.
                #[cfg(debug_assertions)]
                let (before_edges, before_overflow) = (self.edges[s], self.overflow);
                self.cursor[s] = 0;
                self.overflow = true;
                #[cfg(debug_assertions)]
                self.assert_append_matches_insert(
                    s,
                    e,
                    from,
                    to,
                    &before_edges,
                    n,
                    0,
                    before_overflow,
                    n,
                    0,
                );
            } else {
                self.cursor[s] = 0;
                self.insert_shifted(s, e, from, to);
            }
        };
        if units.copy_unit_edges(area, pos, o, accept, emit) {
            return;
        }
        let [minx, miny, maxx, maxy] = area;
        let (x, y, o) = (self.x, self.y, self.o);
        // Side, array, start key, inclusive end, whether the unit's high edge (`B` or `R`) is
        // the one kept, and the flags.
        let sides = [
            (0, Axis::Y, miny - o[0] - 1, y - o[0] - 1, true, 0x3d),
            (1, Axis::X, x - o[1], maxx - o[1] + 1, false, 0x32),
            (2, Axis::Y, y - o[2], maxy - o[2] + 1, false, 0x3d),
            (3, Axis::X, minx - o[3] - 1, x - o[3] - 1, true, 0x32),
        ];
        for (s, axis, key, last, want_high, flags) in sides {
            // The game keeps an entry when the unit's stored index for the side's edge names it,
            // which is when the entry's high flag is the edge's. The range is the unit's two
            // stored coordinates on the other axis, which the entry carries.
            let (lo, hi) = if s % 2 == 0 {
                (minx, maxx)
            } else {
                (miny, maxy)
            };
            let (from_off, to_off) = (o[usize::from(flags & 3)], o[usize::from((flags >> 2) & 3)]);
            let meets = |across: [i32; 2]| {
                (i32::from(across[0] as i16) + from_off <= hi)
                    & (i32::from(across[1] as i16) + to_off >= lo)
            };
            // The band's entries a stretch at a time: the tests make a mask without a branch per
            // entry (few entries pass), then the passing ones are taken in array order.
            let mut i = units.finder_lower_bound(axis, key);
            let band_end = units
                .finder_lower_bound(axis, last.saturating_add(1))
                .max(i);
            while i < band_end {
                let end = band_end.min(i + STRETCH);
                let mut hits = 0u64;
                for k in i..end {
                    let (_, _, high) = units.finder_entry(axis, k);
                    let m = (high == want_high) & meets(units.finder_across(axis, k));
                    hits |= u64::from(m) << (k - i);
                }
                while hits != 0 {
                    let k = i + hits.trailing_zeros() as usize;
                    hits &= hits - 1;
                    let (unit, coord, _) = units.finder_entry(axis, k);
                    if Some(unit) == self.target_unit || units.blocks_pathing(unit) {
                        let across = units.finder_across(axis, k);
                        let raw_from = across[0] as i16;
                        let raw_to = across[1] as i16;
                        let e = Edge {
                            pos: (i32::from(coord as i16) + o[s]) as i16,
                            from: (i32::from(raw_from) + from_off) as i16,
                            to: (i32::from(raw_to) + to_off) as i16,
                            flags,
                        };
                        // Each unit edge scans from the buffer's start (binary: the caller
                        // resets the cursor before every call), so it merges with any equal-pos
                        // edge.
                        self.cursor[s] = 0;
                        self.insert_shifted(s, e, raw_from, raw_to);
                    }
                }
                i = end;
            }
        }
    }
}
