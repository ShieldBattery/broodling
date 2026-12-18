//! One node's expansion (spec 1.6.2): the swept area, the local obstacle edges (terrain copied
//! from the contours, units from the finder arrays), the nearest edge on each side, pruning, the
//! cardinal candidates, then the four quadrants (`quadrants.rs`).

use super::super::{Extents, MapSize, Units};
use super::node_index::BlockCache;
use crate::list::Slot;
use crate::terrain::Contours;

/// Edges per side buffer. An insert past it has no defined result and is reported.
pub(super) const EDGE_CAP: usize = 128;
/// Candidates `add` accepts.
pub(super) const CAND_CAP: usize = 32;
/// Areas one expansion records.
const AREA_CAP: usize = 8;

/// Offset difference from inner (`o`) to outer (`big`) per side/corner slot: `big[k] = o[k] +
/// OUTER_DELTA[k]`.
const OUTER_DELTA: [i32; 4] = [1, -1, -1, 1];

/// A local edge with inner offsets already applied (`pos'`, `from'`, `to'`) and its corner flags;
/// the side is the buffer's.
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

/// Pack `(x, y)` into one `u32` for native SSE2 4-wide candidate deduplication.
#[inline(always)]
const fn pack_xy(x: i32, y: i32) -> u32 {
    (x as u16 as u32) | ((y as u16 as u32) << 16)
}

/// 8-bit mask with bit `k` set iff `slice[k] == xy` (lowers to `pcmpeqd + packssdw + packsswb + pmovmskb`).
#[inline(always)]
fn eq_mask_8(slice: &[u32], xy: u32) -> u32 {
    let s: &[u32; 8] = slice[..8].try_into().unwrap();
    let mut m = 0u32;
    for (k, &cxy) in s.iter().enumerate() {
        m |= u32::from(cxy == xy) << k;
    }
    m
}

/// The expansion workspace.
#[derive(Clone, Debug)]
pub(super) struct Workspace {
    pub o: [i32; 4],
    pub(super) max_ext: i32,
    pub(super) edges: [[Edge; EDGE_CAP]; 4],
    pub(super) counts: [usize; 4],
    pub(super) cursor: [usize; 4],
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
    /// Each candidate's packed `(x, y)` beside `cands`, for branchless 4-wide dedup; entries from
    /// `ncand` on are stale.
    pub cand_xy: [u32; CAND_CAP],
    /// Index in `cands` of each non-goal cardinal `[N, E, S, W]` emitted this expansion, or
    /// `0xff` if not emitted, a goal (which does not dedup) or merged into its opposite.
    card_idx: [u8; 4],
    pub ncand: usize,
    /// Bit `k` is set iff `cands[k].goal` is true (`k < ncand`).
    pub goal_mask: u32,
    /// Whether a candidate can be a goal: always when obstacle edges are present, else whether
    /// `target` or `target_box` meets `area`. False lets [`Self::add`] skip the goal check.
    goal_near: bool,
    pub areas: [[i32; 4]; AREA_CAP],
    pub nareas: usize,
    pub overflow: bool,
}

impl Workspace {
    pub fn new(extents: Extents) -> Self {
        let o = extents.inner();
        Self {
            o,
            max_ext: o[0].abs().max(o[1].abs()).max(o[2].abs()).max(o[3].abs()),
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
            cand_xy: [0; CAND_CAP],
            card_idx: [0xff; 4],
            ncand: 0,
            goal_mask: 0,
            goal_near: true,
            areas: [[0; 4]; AREA_CAP],
            nareas: 0,
            overflow: false,
        }
    }

    pub fn set_extents(&mut self, extents: Extents) {
        let o = extents.inner();
        self.o = o;
        self.max_ext = o[0].abs().max(o[1].abs()).max(o[2].abs()).max(o[3].abs());
    }

    #[inline(always)]
    pub fn side(&self, s: usize) -> &[Edge] {
        &self.edges[s][..self.counts[s].min(EDGE_CAP)]
    }

    /// Edge `i` of side `s` with the inner offsets (`'` in the spec).
    #[inline(always)]
    pub fn inner(&self, s: usize, i: usize) -> Shifted {
        debug_assert!(i < self.counts[s]);
        let e = self.edges[s][i & (EDGE_CAP - 1)];
        Shifted {
            pos: i32::from(e.pos),
            from: i32::from(e.from),
            to: i32::from(e.to),
            flags: e.flags,
        }
    }

    /// Edge `i` of side `s` with the outer offsets (`"` in the spec).
    #[inline(always)]
    pub fn outer(&self, s: usize, i: usize) -> Shifted {
        debug_assert!(i < self.counts[s]);
        let e = self.edges[s][i & (EDGE_CAP - 1)];
        Shifted {
            pos: i32::from(e.pos) + OUTER_DELTA[s],
            from: i32::from(e.from) + OUTER_DELTA[usize::from(e.flags & 3)],
            to: i32::from(e.to) + OUTER_DELTA[usize::from((e.flags >> 2) & 3)],
            flags: e.flags,
        }
    }

    /// Fast path for [`Self::add`] on one of the four cardinal points `[N, E, S, W]`: when that
    /// non-goal cardinal was already added at the start of the expansion and `ncand < CAND_CAP`,
    /// masking its `dirs` in place is exact without scanning `cand_xy` or checking goal state.
    #[inline(always)]
    pub(super) fn add_cardinal(&mut self, side: usize, x: i32, y: i32, dirs: i32) {
        let idx = self.card_idx[side];
        if idx != 0xff && self.ncand < CAND_CAP {
            // `add` masks the first candidate at the point, which must be this one.
            debug_assert_eq!(
                self.cand_xy[..self.ncand]
                    .iter()
                    .position(|&xy| xy == pack_xy(x, y)),
                Some(usize::from(idx))
            );
            let c = &mut self.cands[usize::from(idx)];
            debug_assert_eq!((c.x, c.y, c.goal), (x, y, false));
            c.dirs &= dirs as u8;
        } else {
            self.add(x, y, dirs);
        }
    }

    /// Whether `(x, y)` lies on `target_box`'s border or equals `target`.
    #[inline(always)]
    fn is_goal_exact(&self, x: i32, y: i32) -> bool {
        let on_box = if let Some([l, t, r, b]) = self.target_box {
            debug_assert!(l <= r && t <= b);
            (x.wrapping_sub(l) as u32 <= r.wrapping_sub(l) as u32)
                & (y.wrapping_sub(t) as u32 <= b.wrapping_sub(t) as u32)
                & ((x == l) | (x == r) | (y == t) | (y == b))
        } else {
            false
        };
        on_box | ((x == self.target.0) & (y == self.target.1))
    }

    /// Goal check guarded by `self.goal_near` computed once per expansion.
    #[inline(always)]
    fn is_goal(&self, x: i32, y: i32) -> bool {
        if self.goal_near {
            self.is_goal_exact(x, y)
        } else {
            debug_assert!(!self.is_goal_exact(x, y));
            false
        }
    }

    /// Fast path for [`Self::add`] when `(x, y)` is known distinct from `(self.x, self.y)` and
    /// every candidate already in `cands[..ncand]`, with `ncand < CAND_CAP` (the unpruned
    /// cardinals, except a south or west one on its opposite's point, and the four open-quadrant
    /// corners). Returns whether it was a goal.
    #[inline(always)]
    fn add_distinct(&mut self, x: i32, y: i32, dirs: u8) -> bool {
        let n = self.ncand;
        debug_assert!(n < CAND_CAP);
        debug_assert!(x != self.x || y != self.y);
        debug_assert!(i32::from(x as i16) == x && i32::from(y as i16) == y);
        let xy = pack_xy(x, y);
        debug_assert!(!self.cand_xy[..n].contains(&xy));
        let goal = self.is_goal(x, y);
        let dirs = if goal {
            self.goal_mask |= 1u32 << n;
            0xff
        } else {
            dirs
        };
        self.cands[n] = Cand { x, y, dirs, goal };
        self.cand_xy[n] = xy;
        self.ncand = n + 1;
        goal
    }

    /// `add_pathfinder_expansion_candidate`.
    pub fn add(&mut self, x: i32, y: i32, dirs: i32) {
        if x == self.x && y == self.y {
            return;
        }
        let goal = self.is_goal(x, y);
        let n = self.ncand;
        if n >= CAND_CAP {
            return;
        }
        debug_assert!(i32::from(x as i16) == x && i32::from(y as i16) == y);
        let xy = pack_xy(x, y);
        if !goal {
            let dirs = dirs as u8;
            let mut same = eq_mask_8(&self.cand_xy[0..8], xy);
            if n > 8 {
                same |= eq_mask_8(&self.cand_xy[8..16], xy) << 8;
                if n > 16 {
                    same |= self.eq_mask_hi(xy);
                }
            }
            let bit_n = 1u32 << n;
            same &= bit_n - 1;
            // Branchlessly update the matching candidate in place or append at `n`: writing the
            // new entry at `n` (with `dirs = 0xff`) first is harmless when `same != 0` because
            // `ncand` stays `n`, and `same | bit_n` is always non-zero with its lowest set bit
            // naming either the first match (`< n`) or the newly appended slot (`n`).
            self.cands[n] = Cand {
                x,
                y,
                dirs: 0xff,
                goal: false,
            };
            self.cand_xy[n] = xy;
            let idx = (same | bit_n).trailing_zeros() as usize;
            self.cands[idx].dirs &= dirs;
            self.ncand = n + usize::from(same == 0);
            return;
        }
        self.goal_mask |= 1u32 << n;
        self.cands[n] = Cand {
            x,
            y,
            dirs: 0xff,
            goal: true,
        };
        self.cand_xy[n] = xy;
        self.ncand = n + 1;
    }

    #[cold]
    #[inline(never)]
    fn eq_mask_hi(&self, xy: u32) -> u32 {
        (eq_mask_8(&self.cand_xy[16..24], xy) << 16) | (eq_mask_8(&self.cand_xy[24..32], xy) << 24)
    }

    fn push_cand(&mut self, c: Cand) {
        debug_assert!(i32::from(c.x as i16) == c.x && i32::from(c.y as i16) == c.y);
        self.cands[self.ncand] = c;
        self.cand_xy[self.ncand] = pack_xy(c.x, c.y);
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
                self.goal_mask |= 1u32 << self.ncand;
                self.push_cand(Cand {
                    x: tx,
                    y: ty,
                    dirs: 0xff,
                    goal: true,
                });
            }
        }
        if self.nareas < AREA_CAP {
            self.areas[self.nareas] = [l, t, r, b];
            self.nareas += 1;
        }
    }

    /// Expand the node at `(x, y)` with directions `d` (already masked by coverage): fills the
    /// candidates and areas.
    #[allow(clippy::too_many_arguments)] // Distinct inputs of one node expansion.
    pub fn expand<U: Units>(
        &mut self,
        contours: &Contours,
        map: MapSize,
        units: &U,
        block_cache: &mut BlockCache,
        x: i32,
        y: i32,
        d: u8,
    ) -> Result<(), Overflow> {
        self.counts = [0; 4];
        self.ncand = 0;
        self.nareas = 0;
        self.goal_mask = 0;
        self.overflow = false;
        self.x = x;
        self.y = y;
        let (mut minx, mut miny, mut maxx, mut maxy) = (
            (x - 64).max(0),
            (y - 64).max(0),
            (x + 64).min(map.width - 1),
            (y + 64).min(map.height - 1),
        );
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
        self.copy_units(units, block_cache);
        if self.overflow {
            return Err(Overflow);
        }

        let empty = (self.counts[0] | self.counts[1] | self.counts[2] | self.counts[3]) == 0;
        if empty {
            self.ne = [None; 4];
        } else {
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
        }

        let (n0, e0, s0, w0) = (miny == y, maxx == x, maxy == y, minx == x);
        let prune = (u8::from(n0) * 0x10)
            | (u8::from(e0) * 0x20)
            | (u8::from(s0) * 0x40)
            | (u8::from(w0) * 0x80)
            | u8::from(n0 & e0)
            | (u8::from(s0 & e0) * 0x02)
            | (u8::from(s0 & w0) * 0x04)
            | (u8::from(n0 & w0) * 0x08);
        let mut d = d & !prune;

        // On an empty expansion every candidate is a cardinal or corner of `area`; when obstacle
        // edges are present, quadrant expansions can emit an edge endpoint outside `area`.
        self.goal_near = !empty
            || self
                .target_box
                .is_some_and(|[l, t, r, b]| l <= maxx && r >= minx && t <= maxy && b >= miny)
            || (self.target.0 >= minx
                && self.target.0 <= maxx
                && self.target.1 >= miny
                && self.target.1 <= maxy);

        self.card_idx = [0xff; 4];
        if d & 0x10 != 0 {
            d |= 0x09;
            let idx = self.ncand;
            if !self.add_distinct(x, miny, if self.ne[0].is_some() { 0xa6 } else { 0xbf }) {
                self.card_idx[0] = idx as u8;
            }
        }
        if d & 0x20 != 0 {
            d |= 0x03;
            let idx = self.ncand;
            if !self.add_distinct(maxx, y, if self.ne[1].is_some() { 0x5c } else { 0x7f }) {
                self.card_idx[1] = idx as u8;
            }
        }
        // A unit band starts on the node's own row or column, so `maxy` or `maxx` can be one
        // short of it and equal `miny` or `minx`: the south or west cardinal is then the north or
        // east one, and `add` merges it there. Its `card_idx` stays unset, so later masks of it
        // go through `add` to that first candidate too.
        if d & 0x40 != 0 {
            d |= 0x06;
            let idx = self.ncand;
            let dirs = if self.ne[2].is_some() { 0xa9 } else { 0xef };
            if d & 0x10 != 0 && miny == maxy {
                self.add(x, maxy, dirs.into());
            } else if !self.add_distinct(x, maxy, dirs) {
                self.card_idx[2] = idx as u8;
            }
        }
        if d & 0x80 != 0 {
            d |= 0x0c;
            let idx = self.ncand;
            let dirs = if self.ne[3].is_some() { 0x53 } else { 0xdf };
            if d & 0x20 != 0 && minx == maxx {
                self.add(minx, y, dirs.into());
            } else if !self.add_distinct(minx, y, dirs) {
                self.card_idx[3] = idx as u8;
            }
        }
        if empty {
            if d & 0x01 != 0 {
                if x < maxx && miny < y {
                    self.add_cardinal(1, maxx, y, 0xe7);
                    self.add_distinct(maxx, miny, 0x3b);
                    self.add_cardinal(0, x, miny, 0xdd);
                    self.record_area(x, y, maxx, miny);
                } else {
                    self.northeast();
                }
            }
            if d & 0x02 != 0 {
                if x < maxx && maxy > y {
                    self.add_cardinal(1, maxx, y, 0xbb);
                    self.add_distinct(maxx, maxy, 0x67);
                    self.add_cardinal(2, x, maxy, 0xde);
                    self.record_area(x, y, maxx, maxy);
                } else {
                    self.southeast();
                }
            }
            if d & 0x04 != 0 {
                if x > minx && maxy > y {
                    self.add_cardinal(3, minx, y, 0xbd);
                    self.add_distinct(minx, maxy, 0xce);
                    self.add_cardinal(2, x, maxy, 0x77);
                    self.record_area(x, y, minx, maxy);
                } else {
                    self.southwest();
                }
            }
            if d & 0x08 != 0 {
                if x > minx && miny < y {
                    self.add_cardinal(3, minx, y, 0xee);
                    self.add_distinct(minx, miny, 0x9d);
                    self.add_cardinal(0, x, miny, 0x7b);
                    self.record_area(x, y, minx, miny);
                } else {
                    self.northwest();
                }
            }
        } else {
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
        }
        if self.overflow {
            return Err(Overflow);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "expand_tests.rs"]
mod tests;
