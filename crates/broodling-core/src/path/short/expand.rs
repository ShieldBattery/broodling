//! One node's expansion (spec 1.6.2): the swept area, the local obstacle edges (terrain copied
//! from the contours, units from the finder arrays), the nearest edge on each side, pruning, the
//! cardinal candidates, then the four quadrants (`quadrants.rs`).

use super::super::{Axis, Extents, MapSize, Units};
use crate::list::Slot;
use crate::terrain::{Contour, Contours};

/// Edges per side buffer. An insert past it has no defined result and is reported.
pub(super) const EDGE_CAP: usize = 128;
/// Candidates `add` accepts.
pub(super) const CAND_CAP: usize = 32;
/// Areas one expansion records.
const AREA_CAP: usize = 8;
/// Finder entries the unit pass scans before testing the ones it picked.
const PICK_CHUNK: usize = 64;

/// A local edge: raw `pos`, `from`, `to` and the corner flags; the side is the buffer's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Edge {
    pub pos: i16,
    pub from: i16,
    pub to: i16,
    pub flags: u8,
}

/// An edge with an offset set applied: `pos + o[side]`, `from + o[flags & 3]`,
/// `to + o[(flags >> 2) & 3]`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Shifted {
    pub pos: i32,
    pub from: i32,
    pub to: i32,
    pub flags: u8,
}

/// An expansion candidate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Cand {
    pub x: i32,
    pub y: i32,
    pub dirs: u8,
    pub goal: bool,
}

/// A buffer insert or candidate append past its array's room, which has no defined result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Overflow;

/// The expansion workspace.
#[derive(Clone, Debug)]
pub(super) struct Workspace {
    pub o: [i32; 4],
    pub big: [i32; 4],
    edges: [[Edge; EDGE_CAP]; 4],
    counts: [usize; 4],
    cursor: [usize; 4],
    pub ne: [Option<usize>; 4],
    /// The node's point.
    pub x: i32,
    pub y: i32,
    /// The area after the nearest-edge shrink: min x, min y, max x, max y.
    pub area: [i32; 4],
    pub target: (i32, i32),
    /// The target unit's box grown by the mover, `[left, top, right, bottom]`.
    pub target_box: Option<[i32; 4]>,
    pub target_unit: Option<Slot>,
    pub cands: [Cand; CAND_CAP],
    pub ncand: usize,
    pub goal_added: bool,
    pub areas: [[i32; 4]; AREA_CAP],
    pub nareas: usize,
    pub overflow: bool,
}

impl Workspace {
    pub fn new(extents: Extents) -> Self {
        Self {
            o: extents.inner(),
            big: extents.outer(),
            edges: [[Edge::default(); EDGE_CAP]; 4],
            counts: [0; 4],
            cursor: [0; 4],
            ne: [None; 4],
            x: 0,
            y: 0,
            area: [0; 4],
            target: (0, 0),
            target_box: None,
            target_unit: None,
            cands: [Cand::default(); CAND_CAP],
            ncand: 0,
            goal_added: false,
            areas: [[0; 4]; AREA_CAP],
            nareas: 0,
            overflow: false,
        }
    }

    pub fn set_extents(&mut self, extents: Extents) {
        self.o = extents.inner();
        self.big = extents.outer();
    }

    pub fn side(&self, s: usize) -> &[Edge] {
        &self.edges[s][..self.counts[s]]
    }

    fn shift(&self, s: usize, e: Edge, o: &[i32; 4]) -> Shifted {
        Shifted {
            pos: i32::from(e.pos) + o[s],
            from: i32::from(e.from) + o[usize::from(e.flags & 3)],
            to: i32::from(e.to) + o[usize::from((e.flags >> 2) & 3)],
            flags: e.flags,
        }
    }

    /// Edge `i` of side `s` with the inner offsets (`'` in the spec).
    pub fn inner(&self, s: usize, i: usize) -> Shifted {
        self.shift(s, self.edges[s][i], &self.o)
    }

    /// Edge `i` of side `s` with the outer offsets (`"` in the spec).
    pub fn outer(&self, s: usize, i: usize) -> Shifted {
        self.shift(s, self.edges[s][i], &self.big)
    }

    /// Insert or merge (`insert_or_merge_pathfinder_obstacle_edge`), from the side's
    /// cursor, which then points at the inserted or merged edge. The terrain copy sets the cursor
    /// to the buffer start once per side; the unit pass sets it there before every edge.
    fn insert(&mut self, s: usize, e: Edge) {
        let new = self.shift(s, e, &self.o);
        let mut i = self.cursor[s];
        while i < self.counts[s] {
            let b = self.edges[s][i];
            if b.pos < e.pos {
                i += 1;
                continue;
            }
            if b.pos > e.pos {
                break;
            }
            let bs = self.shift(s, b, &self.o);
            if bs.to < new.from {
                i += 1;
                continue;
            }
            if bs.from - 1 > new.to {
                break;
            }
            let m = &mut self.edges[s][i];
            m.from = m.from.min(e.from);
            m.to = m.to.max(e.to);
            self.cursor[s] = i;
            return;
        }
        if self.counts[s] == EDGE_CAP {
            self.overflow = true;
            return;
        }
        let n = self.counts[s];
        self.edges[s].copy_within(i..n, i + 1);
        self.edges[s][i] = e;
        self.counts[s] += 1;
        self.cursor[s] = i;
    }

    /// `find_{south,west,east,north}_pathfinder_obstacle_edge`: the nearest edge on side `s`
    /// from `v` toward `limit` whose inner range meets `a..=b`.
    pub fn find(&self, s: usize, v: i32, a: i32, b: i32, limit: i32) -> Option<usize> {
        let edges = self.side(s);
        let meets = |i: usize| {
            let e = self.inner(s, i);
            e.from.max(a) <= e.to.min(b)
        };
        let key = v - self.o[s];
        let stop = limit - self.o[s];
        if s == 0 || s == 3 {
            let start = edges.partition_point(|e| i32::from(e.pos) <= key);
            (0..start)
                .rev()
                .take_while(|&i| i32::from(edges[i].pos) >= stop)
                .find(|&i| meets(i))
        } else {
            let start = edges.partition_point(|e| i32::from(e.pos) < key);
            (start..edges.len())
                .take_while(|&i| i32::from(edges[i].pos) <= stop)
                .find(|&i| meets(i))
        }
    }

    /// `add_pathfinder_expansion_candidate`.
    pub fn add(&mut self, x: i32, y: i32, dirs: i32) {
        if (x, y) == (self.x, self.y) {
            return;
        }
        let on_box = self.target_box.is_some_and(|[l, t, r, b]| {
            ((x == l || x == r) && (t..=b).contains(&y))
                || ((y == t || y == b) && (l..=r).contains(&x))
        });
        let goal = on_box || (x, y) == self.target;
        let mut dirs = dirs as u8;
        if goal {
            dirs = 0xff;
            self.goal_added = true;
        }
        if self.ncand == CAND_CAP {
            return;
        }
        if !goal
            && let Some(c) = self.cands[..self.ncand]
                .iter_mut()
                .find(|c| (c.x, c.y) == (x, y))
        {
            c.dirs &= dirs;
            return;
        }
        self.cands[self.ncand] = Cand { x, y, dirs, goal };
        self.ncand += 1;
    }

    /// `add_pathfinder_destination_candidate_if_in_area` and `record_pathfinder_expanded_area`.
    pub fn record_area(&mut self, x1: i32, y1: i32, x2: i32, y2: i32) {
        let (l, r) = (x1.min(x2), x1.max(x2));
        let (t, b) = (y1.min(y2), y1.max(y2));
        let (tx, ty) = self.target;
        if (l..=r).contains(&tx) && (t..=b).contains(&ty) {
            // Appended with no count check and no de-duplication.
            if self.ncand == CAND_CAP {
                self.overflow = true;
            } else {
                self.cands[self.ncand] = Cand {
                    x: tx,
                    y: ty,
                    dirs: 0xff,
                    goal: true,
                };
                self.ncand += 1;
            }
            self.goal_added = true;
        }
        if self.nareas < AREA_CAP {
            self.areas[self.nareas] = [l, t, r, b];
            self.nareas += 1;
        }
    }

    /// Expand the node at `(x, y)` with directions `d` (already masked by coverage): fills the
    /// candidates and areas.
    pub fn expand<U: Units + ?Sized>(
        &mut self,
        contours: &Contours,
        map: MapSize,
        units: &U,
        x: i32,
        y: i32,
        d: u8,
    ) -> Result<(), Overflow> {
        self.counts = [0; 4];
        self.ncand = 0;
        self.nareas = 0;
        self.goal_added = false;
        self.overflow = false;
        self.x = x;
        self.y = y;
        let (mut minx, mut miny, mut maxx, mut maxy) = (x - 64, y - 64, x + 64, y + 64);
        if y - 64 < 0 {
            miny = 0;
        }
        if x - 64 < 0 {
            minx = 0;
        }
        if y + 64 >= map.height {
            maxy = map.height - 1;
        }
        if x + 64 >= map.width {
            maxx = map.width - 1;
        }
        if d & 0x19 == 0 {
            miny = y;
        }
        if d & 0x23 == 0 {
            maxx = x;
        }
        if d & 0x46 == 0 {
            maxy = y;
        }
        if d & 0x8c == 0 {
            minx = x;
        }
        self.area = [minx, miny, maxx, maxy];
        self.copy_terrain(contours);
        self.copy_units(units);
        if self.overflow {
            return Err(Overflow);
        }

        self.ne[0] = self.find(0, y, x, x, miny - 1);
        if let Some(i) = self.ne[0] {
            miny = self.inner(0, i).pos + 1;
        }
        self.ne[1] = self.find(1, x, y, y, maxx + 1);
        if let Some(i) = self.ne[1] {
            maxx = self.inner(1, i).pos - 1;
        }
        self.ne[2] = self.find(2, y, x, x, maxy + 1);
        if let Some(i) = self.ne[2] {
            maxy = self.inner(2, i).pos - 1;
        }
        self.ne[3] = self.find(3, x, y, y, minx - 1);
        if let Some(i) = self.ne[3] {
            minx = self.inner(3, i).pos + 1;
        }
        self.area = [minx, miny, maxx, maxy];

        let mut d = d;
        if miny == y && maxx == x {
            d &= !0x01;
        }
        if maxy == y {
            if maxx == x {
                d &= !0x02;
            }
            if minx == x {
                d &= !0x04;
            }
        }
        if miny == y && minx == x {
            d &= !0x08;
        }
        if miny == y {
            d &= !0x10;
        }
        if maxx == x {
            d &= !0x20;
        }
        if maxy == y {
            d &= !0x40;
        }
        if minx == x {
            d &= !0x80;
        }

        if d & 0x10 != 0 {
            d |= 0x09;
            self.add(x, miny, if self.ne[0].is_some() { 0xa6 } else { 0xbf });
        }
        if d & 0x20 != 0 {
            d |= 0x03;
            self.add(maxx, y, if self.ne[1].is_some() { 0x5c } else { 0x7f });
        }
        if d & 0x40 != 0 {
            d |= 0x06;
            self.add(x, maxy, if self.ne[2].is_some() { 0xa9 } else { 0xef });
        }
        if d & 0x80 != 0 {
            d |= 0x0c;
            self.add(minx, y, if self.ne[3].is_some() { 0x53 } else { 0xdf });
        }
        if d & 0x01 != 0 {
            self.northeast();
        }
        if d & 0x02 != 0 {
            self.southeast();
        }
        if d & 0x04 != 0 {
            self.southwest();
        }
        if d & 0x08 != 0 {
            self.northwest();
        }
        if self.overflow {
            return Err(Overflow);
        }
        Ok(())
    }

    /// Step 2, `copy_dynamic_pathing_edges_for_expansion`.
    fn copy_terrain(&mut self, contours: &Contours) {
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
            let (lo, hi) = if s % 2 == 0 {
                (minx, maxx)
            } else {
                (miny, maxy)
            };
            let side = contours.side(s);
            let before = |c: &Contour| {
                let p = i32::from(c.pos);
                if inclusive { p < key } else { p <= key }
            };
            // The contours that can meet the window, in array order; the rest are never kept.
            match contours.chunks().near(s, lo, hi, &o) {
                Some(list) => {
                    let start = list.partition_point(|&i| before(&side[usize::from(i)]));
                    let walk = list[start..].iter().map(|&i| &side[usize::from(i)]);
                    self.copy_contours(s, (lo, hi), last, walk);
                }
                None => {
                    let walk = side[side.partition_point(before)..].iter();
                    self.copy_contours(s, (lo, hi), last, walk);
                }
            }
        }
    }

    /// Insert the contours of side `s` met in `walk` up to `pos` `last` whose range offset by the
    /// inner offsets meets `lo..=hi`.
    fn copy_contours<'a>(
        &mut self,
        s: usize,
        (lo, hi): (i32, i32),
        last: i32,
        walk: impl Iterator<Item = &'a Contour>,
    ) {
        for c in walk {
            if i32::from(c.pos) > last {
                break;
            }
            let e = Edge {
                pos: c.pos,
                from: c.from,
                to: c.to,
                flags: c.flags,
            };
            let sh = self.shift(s, e, &self.o);
            if sh.from <= hi && sh.to >= lo {
                self.insert(s, e);
            }
        }
    }

    /// Step 3, `add_blocking_unit_edges_for_expansion` (spec 1.6.3).
    fn copy_units<U: Units + ?Sized>(&mut self, units: &U) {
        let [minx, miny, maxx, maxy] = self.area;
        let (x, y, o) = (self.x, self.y, self.o);
        let lower = |axis: Axis, k: i32| {
            let (mut lo, mut hi) = (0, units.finder_len(axis));
            while lo < hi {
                let mid = (lo + hi) / 2;
                if units.finder_entry(axis, mid).1 < k {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            lo
        };
        let sides = [
            UnitSide::new(0, Axis::Y, miny - o[0] - 1, y - o[0] - 1, 3, 0x3d),
            UnitSide::new(1, Axis::X, x - o[1], maxx - o[1] + 1, 0, 0x32),
            UnitSide::new(2, Axis::Y, y - o[2], maxy - o[2] + 1, 2, 0x3d),
            UnitSide::new(3, Axis::X, minx - o[3] - 1, x - o[3] - 1, 1, 0x32),
        ];
        for UnitSide {
            side: s,
            axis,
            key,
            last,
            mark,
            other,
            range,
            flags,
        } in sides
        {
            // An entry is the unit's `mark` edge exactly when its high flag matches the mark's
            // (the finder's back-indices name each unit's own entries), so the walk first picks
            // the matching entries of a stretch without a branch per entry, then tests those.
            let want_high = mark % 2 == 1;
            let (len, mut i) = (units.finder_len(axis), lower(axis, key));
            let mut picked = [0u32; PICK_CHUNK];
            let mut more = true;
            while more {
                let end = len.min(i + PICK_CHUNK);
                let mut n = 0;
                more = end < len;
                while i < end {
                    let (_, coord, high) = units.finder_entry(axis, i);
                    if coord > last {
                        more = false;
                        break;
                    }
                    picked[n] = i as u32;
                    n += usize::from(high == want_high);
                    i += 1;
                }
                for &at in &picked[..n] {
                    let (unit, coord, _) = units.finder_entry(axis, at as usize);
                    let idx = units.finder_indices(unit);
                    debug_assert_eq!(idx[mark], at);
                    let lo = units.finder_entry(other, idx[range[0]] as usize).1;
                    let hi = units.finder_entry(other, idx[range[1]] as usize).1;
                    let e = Edge {
                        pos: coord as i16,
                        from: lo as i16,
                        to: hi as i16,
                        flags,
                    };
                    let sh = self.shift(s, e, &self.o);
                    let ok = if s % 2 == 0 {
                        sh.from <= maxx && sh.to >= minx
                    } else {
                        sh.from <= maxy && sh.to >= miny
                    };
                    if ok && (Some(unit) == self.target_unit || units.blocks_pathing(unit)) {
                        // Each unit edge scans from the buffer's start (binary: the caller resets
                        // the cursor before every call), so it merges with any equal-pos edge.
                        self.cursor[s] = 0;
                        self.insert(s, e);
                    }
                }
            }
        }
    }
}

/// One side's walk of the unit pass: the array, its start key and inclusive end, which stored
/// index marks a qualifying entry, the other array's indices giving the range, and the flags.
struct UnitSide {
    side: usize,
    axis: Axis,
    key: i32,
    last: i32,
    mark: usize,
    other: Axis,
    range: [usize; 2],
    flags: u8,
}

impl UnitSide {
    fn new(side: usize, axis: Axis, key: i32, last: i32, mark: usize, flags: u8) -> Self {
        let (other, range) = match axis {
            Axis::Y => (Axis::X, [0, 1]),
            Axis::X => (Axis::Y, [2, 3]),
        };
        Self {
            side,
            axis,
            key,
            last,
            mark,
            other,
            range,
            flags,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ws() -> Workspace {
        Workspace::new(Extents::new(8, 8, 8, 8))
    }

    fn e(pos: i16, from: i16, to: i16) -> Edge {
        Edge {
            pos,
            from,
            to,
            flags: 0x3d,
        }
    }

    #[test]
    fn insert_merges_overlapping_and_touching_ranges() {
        let mut w = ws();
        w.insert(0, e(10, 0, 20));
        w.cursor[0] = 0;
        // Inner offsets: from - 8, to + 8. [30, 40] -> [22, 48] touches [-8, 28]: merged.
        w.insert(0, e(10, 30, 40));
        assert_eq!(w.side(0), &[e(10, 0, 40)]);
        w.insert(0, e(10, 100, 110));
        // The cursor sits at the last insertion, so a smaller pos lands right there, out of
        // order: the game's rule scans only from the cursor.
        w.insert(0, e(5, 0, 1));
        assert_eq!(w.side(0), &[e(10, 0, 40), e(5, 0, 1), e(10, 100, 110)]);
    }

    #[test]
    fn insert_from_the_cursor_can_leave_overlaps_unmerged() {
        let mut w = ws();
        w.insert(0, e(10, 0, 10));
        w.insert(0, e(10, 200, 210));
        // Cursor at the second edge: an overlapping range of the first is inserted, not merged.
        w.insert(0, e(10, 5, 15));
        assert_eq!(w.side(0), &[e(10, 0, 10), e(10, 5, 15), e(10, 200, 210)]);
        let mut w = ws();
        w.insert(0, e(10, 0, 10));
        w.insert(0, e(10, 200, 210));
        w.cursor[0] = 0;
        w.insert(0, e(10, 5, 15));
        assert_eq!(w.side(0), &[e(10, 0, 15), e(10, 200, 210)]);
    }

    #[test]
    fn insert_past_the_buffer_is_reported() {
        let mut w = ws();
        for i in 0..EDGE_CAP as i16 {
            w.insert(1, e(i, 0, 1));
        }
        assert!(!w.overflow);
        w.insert(1, e(500, 0, 1));
        assert!(w.overflow);
    }

    #[test]
    fn candidates_dedupe_and_goals_take_every_direction() {
        let mut w = ws();
        w.target = (50, 50);
        w.add(10, 10, 0x0f);
        w.add(10, 10, 0x3c);
        w.add(0, 0, 0x01); // The node's point.
        w.add(50, 50, 0x01);
        assert_eq!(w.ncand, 2);
        assert_eq!(w.cands[0].dirs, 0x0c);
        assert_eq!((w.cands[1].dirs, w.cands[1].goal), (0xff, true));
        assert!(w.goal_added);
        w.target_box = Some([100, 100, 120, 130]);
        w.add(100, 115, 0x01);
        w.add(110, 115, 0x01);
        assert!(w.cands[2].goal && !w.cands[3].goal);
    }

    #[test]
    fn find_walks_from_the_point_toward_the_limit() {
        let mut w = ws();
        // Side 1 (right): inner pos = pos - 8.
        for p in [40, 60, 80] {
            w.insert(1, e(p, 0, 100));
        }
        assert_eq!(w.find(1, 0, 10, 10, 100), Some(0));
        assert_eq!(w.find(1, 40, 10, 10, 100), Some(1));
        assert_eq!(w.find(1, 40, 10, 10, 51), None);
        // Range miss: inner range of 0x3d edges on side 1 is from - right .. to + left.
        assert_eq!(w.find(1, 0, 200, 300, 100), None);
        // Side 0 (top): inner pos = pos + 8, walks down from v.
        for p in [10, 30] {
            w.insert(0, e(p, 0, 100));
        }
        assert_eq!(w.find(0, 50, 5, 5, 0), Some(1));
        assert_eq!(w.find(0, 30, 5, 5, 0), Some(0));
        assert_eq!(w.find(0, 30, 5, 5, 19), None);
    }
}
