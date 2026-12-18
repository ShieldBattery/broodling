//! The short search (spec 1.6, `search_unit_path_waypoints`): A* over points inside
//! the local area, toward a target point, with terrain edges and nearby units as obstacles.

mod edges;
mod expand;
mod node_index;
mod quadrants;

#[cfg(test)]
#[path = "short_tests.rs"]
mod tests;

pub use expand::Overflow;

use super::coverage::Coverage;
use super::heap::Heap;
use super::{Extents, MapSize, Units, distance_fp8, fp8};
use crate::geom::Point;
use crate::list::Slot;
use crate::terrain::Terrain;
use crate::terrain::regions::class;
use expand::Workspace;
use node_index::{BlockCache, NodeIndex};

const MAX_NODES: usize = 250;
const MAX_OPEN: usize = 150;
/// Most waypoints a search writes.
pub const MAX_WAYPOINTS: usize = 50;
/// Points captured from the result toward the root.
const MAX_CAPTURE: usize = 128;
const ROOT_TOTAL: i32 = 0x40_0000;
const NO_NODE: u16 = u16::MAX;
/// "No target region" (spec 1.5 step 3).
pub const NO_REGION: u16 = 0x1ffe;

/// What one short search is asked.
#[derive(Clone, Copy, Debug)]
pub struct ShortQuery {
    /// The search's start point (the mover's position).
    pub start: Point,
    /// The point searched toward.
    pub target: Point,
    /// The next region of the route, or [`NO_REGION`].
    pub target_region: u16,
    /// The route's endpoint (the search record's destination).
    pub endpoint: Point,
    /// The mover's type extents.
    pub extents: Extents,
    /// The target unit and its box grown by the mover (spec 1.5 step 5), if any.
    pub target_unit: Option<(Slot, [i32; 4])>,
}

/// A short search's result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShortPath {
    pub waypoints: [Point; MAX_WAYPOINTS],
    pub count: usize,
    /// "Reached final endpoint".
    pub reached: bool,
    pub stuck: bool,
}

impl ShortPath {
    pub fn as_slice(&self) -> &[Point] {
        &self.waypoints[..self.count]
    }
}

/// Result metadata of [`ShortSearch::search_into`]; waypoints are written into the caller's slice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct ShortMeta {
    pub count: usize,
    pub reached: bool,
    pub stuck: bool,
}

/// Why a short search produced no path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortError {
    /// The result is the root: no waypoint (spec 1.6.4, `k == 1`).
    NoWaypoint,
    /// An insert past the room of an edge buffer or the candidate array, which has no defined
    /// result (spec 5). Not expected in practice.
    WouldOverflow,
}

#[derive(Clone, Copy, Debug, Default)]
struct Node {
    pos: Point,
    parent: u16,
    region: u16,
    g: i32,
    h: i32,
    dirs: u8,
    goal: bool,
    closed: bool,
    in_target: bool,
    in_marked: bool,
}

/// Short search scratch, sized once for a map. A copy keeps the reserves.
#[derive(Clone, Debug)]
pub struct ShortSearch {
    nodes: Box<[Node; MAX_NODES]>,
    node_count: usize,
    /// The nodes after the root, by point.
    index: NodeIndex,
    /// Per-search cache of `units.blocks_pathing(slot)`.
    block_cache: BlockCache,
    heap: Heap<{ MAX_OPEN + 2 }>,
    coverage: Coverage,
    /// Per region, the mark of the goal-neighbor regions (the region `search_scratch`).
    marks: Vec<u16>,
    ws: Box<Workspace>,
}

/// The per-search fixed values the main loop needs.
struct Ctx {
    target: (i32, i32),
    target_region: u16,
    start_region: u16,
    endpoint_region: u16,
    penalize: bool,
    target_is_endpoint: bool,
}

impl ShortSearch {
    pub fn new(region_count: usize) -> Self {
        Self {
            nodes: Box::new([Node::default(); MAX_NODES]),
            node_count: 0,
            index: NodeIndex::new(),
            block_cache: BlockCache::new(),
            heap: Heap::new(),
            coverage: Coverage::new(),
            marks: vec![0; region_count],
            ws: Box::new(Workspace::new(Extents::default())),
        }
    }

    /// Run one search.
    pub fn search<U: Units>(
        &mut self,
        terrain: &Terrain,
        units: &U,
        q: &ShortQuery,
    ) -> Result<ShortPath, ShortError> {
        let start_region = terrain
            .regions()
            .region_at(q.start.x as u16, q.start.y as u16);
        self.search_with_start_region(terrain, units, q, start_region)
    }

    /// Run one search when the caller has already looked up `start_region = region_at(q.start)`.
    pub fn search_with_start_region<U: Units>(
        &mut self,
        terrain: &Terrain,
        units: &U,
        q: &ShortQuery,
        start_region: u16,
    ) -> Result<ShortPath, ShortError> {
        let mut out = ShortPath {
            waypoints: [Point::default(); MAX_WAYPOINTS],
            count: 0,
            reached: false,
            stuck: false,
        };
        let meta = self.search_into(terrain, units, q, start_region, &mut out.waypoints)?;
        out.count = meta.count;
        out.reached = meta.reached;
        out.stuck = meta.stuck;
        Ok(out)
    }

    /// Run one search, writing waypoints directly into `waypoints[..meta.count]`.
    pub(super) fn search_into<U: Units>(
        &mut self,
        terrain: &Terrain,
        units: &U,
        q: &ShortQuery,
        start_region: u16,
        waypoints: &mut [Point; MAX_WAYPOINTS],
    ) -> Result<ShortMeta, ShortError> {
        let regions = terrain.regions();
        let map = MapSize::of(terrain);
        debug_assert_eq!(
            start_region,
            regions.region_at(q.start.x as u16, q.start.y as u16)
        );
        let tr = q.target_region;
        let penalize = tr < 2500 && regions.regions()[usize::from(tr)].class != class::UNWALKABLE;
        self.ws.set_extents(q.extents);
        self.ws.target = (i32::from(q.target.x), i32::from(q.target.y));
        self.ws.target_box = q.target_unit.map(|(_, b)| b);
        self.ws.target_unit = q.target_unit.map(|(u, _)| u);

        self.block_cache.clear();
        // Run the root expansion before touching marks, coverage, heap, or node index: when the
        // first expansion already reaches a unique goal point (1-expansion search), we return
        // directly without initializing or clearing any A* scratch.
        if self
            .ws
            .expand(
                terrain.contours(),
                map,
                units,
                &mut self.block_cache,
                i32::from(q.start.x),
                i32::from(q.start.y),
                0xff,
            )
            .is_err()
        {
            return Err(ShortError::WouldOverflow);
        }
        let target_fp8 = fp8(q.target);
        if self.ws.goal_mask != 0
            && let Some(goal_pos) = self.unique_goal_winner(
                regions,
                map,
                target_fp8,
                tr,
                start_region,
                penalize,
                q.start,
                0,
            )
        {
            waypoints[0] = goal_pos;
            return Ok(ShortMeta {
                count: 1,
                reached: true,
                stuck: false,
            });
        }

        let endpoint_region = regions.region_at(q.endpoint.x as u16, q.endpoint.y as u16);
        let goal_neighbor = if tr == NO_REGION { endpoint_region } else { tr };
        let ctx = Ctx {
            target: target_fp8,
            target_region: tr,
            start_region,
            endpoint_region,
            penalize,
            target_is_endpoint: q.target == q.endpoint,
        };
        for &n in regions.ground_neighbors(goal_neighbor) {
            if n != start_region {
                self.marks[usize::from(n)] = 1;
            }
        }
        self.coverage.reset(map.width);
        self.heap.clear();
        self.index.clear();
        self.nodes[0] = Node {
            pos: q.start,
            parent: NO_NODE,
            region: start_region,
            h: ROOT_TOTAL,
            dirs: 0xff,
            closed: true,
            ..Node::default()
        };
        self.node_count = 1;

        let mut meta = ShortMeta::default();
        let result = match self.main_loop(terrain, map, units, &ctx, &mut meta) {
            Ok(Some(r)) => r,
            Ok(None) => self.fallback(regions, &ctx, goal_neighbor, &mut meta),
            Err(e) => {
                self.clear_marks(regions, goal_neighbor, start_region);
                return Err(e);
            }
        };
        meta.count = self.write(result, waypoints);
        self.clear_marks(regions, goal_neighbor, start_region);
        if meta.count == 0 {
            return Err(ShortError::NoWaypoint);
        }
        Ok(meta)
    }

    fn clear_marks(&mut self, regions: &crate::terrain::Regions, goal_neighbor: u16, start: u16) {
        for &n in regions.ground_neighbors(goal_neighbor) {
            if n != start {
                self.marks[usize::from(n)] = 0;
            }
        }
    }

    /// The first node after the root at `pos` (packed as `key`), in creation order (binary: the
    /// scan begins at node 1, so the root is never matched), or `Err(slot)` for direct insertion.
    #[inline]
    fn probe_node(&self, key: u32, pos: Point) -> Result<u16, usize> {
        let found = self.index.probe_key(key);
        debug_assert_eq!(
            found.ok(),
            (1..self.node_count)
                .find(|&i| self.nodes[i].pos == pos)
                .map(|i| i as u16)
        );
        found
    }

    /// If an expansion added a goal candidate and neither capacity limit can be hit, return the
    /// winning goal point whenever every candidate is on the map and either all goal candidates
    /// share one point or one distinct goal point has a strictly smallest `g + h` (so heap
    /// tie-breaking and coverage updates cannot change the outcome).
    #[allow(clippy::too_many_arguments)] // Distinct search inputs before `Ctx` is built.
    fn unique_goal_winner(
        &self,
        regions: &crate::terrain::Regions,
        map: MapSize,
        target_fp8: (i32, i32),
        target_region: u16,
        start_region: u16,
        penalize: bool,
        cur_pos: Point,
        cur_g: i32,
    ) -> Option<Point> {
        let cands = &self.ws.cands[..self.ws.ncand.min(expand::CAND_CAP)];
        // The full pass reports an overflow for a candidate off the map. A quadrant's edge
        // endpoints can lie far outside `area`, so an interior `area` proves nothing: every
        // candidate is checked.
        for cand in cands {
            if !map.contains(Point::new(cand.x as i16, cand.y as i16)) {
                return None;
            }
        }
        let mut gm = self.ws.goal_mask;
        debug_assert_eq!(
            gm,
            cands
                .iter()
                .enumerate()
                .fold(0u32, |m, (k, c)| m | (u32::from(c.goal) << k))
        );
        let res = if gm == 0 {
            None
        } else if gm & (gm - 1) == 0 {
            // Single goal candidate: no tie is possible.
            let c = self.ws.cands[gm.trailing_zeros() as usize];
            Some(Point::new(c.x as i16, c.y as i16))
        } else if self.ws.target_box.is_none() {
            // Without a target box, every goal candidate lies on `self.ws.target`.
            let fp = Point::new(self.ws.target.0 as i16, self.ws.target.1 as i16);
            debug_assert!(
                cands
                    .iter()
                    .filter(|c| c.goal)
                    .all(|c| Point::new(c.x as i16, c.y as i16) == fp)
            );
            Some(fp)
        } else {
            let cur_fp8 = fp8(cur_pos);
            let mut best_pos = Point::default();
            let mut best_total = i32::MAX;
            let mut tied = false;
            while gm != 0 {
                let k = gm.trailing_zeros() as usize;
                gm &= gm - 1;
                let cand = self.ws.cands[k];
                let pos = Point::new(cand.x as i16, cand.y as i16);
                if best_total != i32::MAX && pos == best_pos {
                    continue;
                }
                let mut cost = distance_fp8(fp8(pos), cur_fp8);
                if penalize {
                    let region = regions.region_at(pos.x as u16, pos.y as u16);
                    if region != target_region && region != start_region {
                        cost *= 2;
                    }
                }
                let total = cur_g + cost + distance_fp8(fp8(pos), target_fp8);
                if total < best_total {
                    best_total = total;
                    best_pos = pos;
                    tied = false;
                } else if total == best_total {
                    tied = true;
                }
            }
            (!tied).then_some(best_pos)
        };
        #[cfg(debug_assertions)]
        {
            let cur_fp8 = fp8(cur_pos);
            let mut ref_pos = Point::default();
            let mut ref_total = i32::MAX;
            let mut ref_tied = false;
            let mut ref_any = false;
            for cand in cands {
                if !cand.goal {
                    continue;
                }
                let pos = Point::new(cand.x as i16, cand.y as i16);
                if ref_any && pos == ref_pos {
                    continue;
                }
                let mut cost = distance_fp8(fp8(pos), cur_fp8);
                if penalize {
                    let region = regions.region_at(pos.x as u16, pos.y as u16);
                    if region != target_region && region != start_region {
                        cost *= 2;
                    }
                }
                let total = cur_g + cost + distance_fp8(fp8(pos), target_fp8);
                if !ref_any || total < ref_total {
                    ref_any = true;
                    ref_total = total;
                    ref_pos = pos;
                    ref_tied = false;
                } else if total == ref_total {
                    ref_tied = true;
                }
            }
            let expected = (ref_any && !ref_tied).then_some(ref_pos);
            debug_assert_eq!(
                res, expected,
                "unique_goal_winner differs from full candidate loop"
            );
        }
        res
    }

    /// Spec 1.6.1: `Some(result)` when a node is chosen, `None` for the fallback.
    /// Entered with the root node (`0`) already closed and expanded into `self.ws`.
    fn main_loop<U: Units>(
        &mut self,
        terrain: &Terrain,
        map: MapSize,
        units: &U,
        ctx: &Ctx,
        out: &mut ShortMeta,
    ) -> Result<Option<u16>, ShortError> {
        let regions = terrain.regions();
        let mut goal_seen = false;
        let mut tired = false;
        let mut pending_target = 0i32;
        let mut pending_marked = 0i32;
        let mut cur = 0u16;
        let mut ci = 0usize;
        let mut c = self.nodes[0];
        let mut first_iter = true;
        loop {
            if first_iter {
                first_iter = false;
            } else {
                let Some(next) = self.heap.pop() else {
                    return Ok(None);
                };
                #[cfg(debug_assertions)]
                debug_assert!(self.heap.debug_keys_match(|id| {
                    let n = &self.nodes[usize::from(id)];
                    n.g + n.h
                }));
                cur = next;
                ci = usize::from(cur);
                if self.nodes[ci].goal {
                    out.reached = true;
                    return Ok(Some(cur));
                }
                c = self.nodes[ci];
                if pending_target > 0
                    && !goal_seen
                    && !(ctx.target_is_endpoint && self.node_count < 150)
                {
                    tired = true;
                }
                if pending_marked > 0 && !goal_seen && self.node_count >= 200 {
                    tired = true;
                }
                if c.in_target && tired {
                    return Ok(Some(cur));
                }
                self.nodes[ci].closed = true;
                if c.in_target {
                    pending_target -= 1;
                }
                if c.in_marked {
                    pending_marked -= 1;
                    if tired {
                        return Ok(None);
                    }
                }
                if goal_seen || tired || c.dirs == 0 {
                    continue;
                }
                let dirs = self
                    .coverage
                    .mask(i32::from(c.pos.x), i32::from(c.pos.y), c.dirs);
                self.nodes[ci].dirs = dirs;
                if dirs == 0 {
                    continue;
                }
                let (x, y) = (i32::from(c.pos.x), i32::from(c.pos.y));
                if self
                    .ws
                    .expand(
                        terrain.contours(),
                        map,
                        units,
                        &mut self.block_cache,
                        x,
                        y,
                        dirs,
                    )
                    .is_err()
                {
                    return Err(ShortError::WouldOverflow);
                }
                if self.ws.goal_mask != 0
                    && self.heap.len() + self.ws.ncand < MAX_OPEN
                    && self.node_count + self.ws.ncand < MAX_NODES
                    && let Some(goal_pos) = self.unique_goal_winner(
                        regions,
                        map,
                        ctx.target,
                        ctx.target_region,
                        ctx.start_region,
                        ctx.penalize,
                        c.pos,
                        c.g,
                    )
                {
                    let id = self.node_count;
                    self.nodes[id] = Node {
                        pos: goal_pos,
                        parent: cur,
                        goal: true,
                        ..Node::default()
                    };
                    self.node_count = id + 1;
                    out.reached = true;
                    return Ok(Some(id as u16));
                }
            }
            self.coverage.add_areas(&self.ws.areas[..self.ws.nareas]);
            let cur_fp8 = fp8(c.pos);
            let cur_g = self.nodes[ci].g;
            let cur_parent = self.nodes[ci].parent;
            let mut found_goal = false;
            let ncand = self.ws.ncand.min(expand::CAND_CAP);
            for k in 0..ncand {
                let mut cand = self.ws.cands[k];
                if cand.goal {
                    found_goal = true;
                } else if cand.dirs != 0 {
                    cand.dirs = self.coverage.mask(cand.x, cand.y, cand.dirs);
                    if cand.dirs == 0 {
                        continue;
                    }
                }
                let pos = Point::new(cand.x as i16, cand.y as i16);
                if !map.contains(pos) {
                    return Err(ShortError::WouldOverflow);
                }
                let key = self.ws.cand_xy[k];
                match self.probe_node(key, pos) {
                    Err(slot) => {
                        let region = regions.region_at(pos.x as u16, pos.y as u16);
                        let pos_fp8 = fp8(pos);
                        let mut cost = distance_fp8(pos_fp8, cur_fp8);
                        if ctx.penalize && region != ctx.target_region && region != ctx.start_region
                        {
                            cost *= 2;
                        }
                        let g = cur_g + cost;
                        let h = distance_fp8(pos_fp8, ctx.target);
                        let n = Node {
                            pos,
                            parent: cur,
                            region,
                            g,
                            h,
                            dirs: cand.dirs,
                            goal: cand.goal,
                            closed: cand.dirs == 0 && !cand.goal,
                            in_target: region == ctx.target_region,
                            in_marked: self.marks[usize::from(region)] != 0,
                        };
                        let id = self.node_count;
                        debug_assert!(id < MAX_NODES);
                        self.index.put_key(slot, key, id as u16);
                        self.nodes[id] = n;
                        self.node_count = id + 1;
                        if !n.closed {
                            self.heap.push(id as u16, g + h);
                            pending_target += i32::from(n.in_target);
                            pending_marked += i32::from(n.in_marked);
                        }
                        if self.heap.len() == MAX_OPEN || self.node_count == MAX_NODES {
                            break;
                        }
                    }
                    Ok(id) => {
                        if cur_parent == id {
                            continue;
                        }
                        let n = &mut self.nodes[usize::from(id)];
                        if cur_g >= n.g {
                            if !n.closed {
                                n.dirs &= cand.dirs;
                            }
                            continue;
                        }
                        let mut cost = distance_fp8(fp8(pos), cur_fp8);
                        if ctx.penalize
                            && n.region != ctx.target_region
                            && n.region != ctx.start_region
                        {
                            cost *= 2;
                        }
                        let g = cur_g + cost;
                        if g < n.g {
                            n.parent = cur;
                            n.g = g;
                            let total = g + n.h;
                            if n.closed {
                                n.dirs = cand.dirs;
                                n.closed = false;
                                n.goal = cand.goal;
                                let (t, m) = (n.in_target, n.in_marked);
                                self.heap.push(id, total);
                                pending_target += i32::from(t);
                                pending_marked += i32::from(m);
                            } else {
                                self.heap.update(id, total);
                            }
                            if self.heap.len() == MAX_OPEN {
                                break;
                            }
                        } else if !n.closed {
                            n.dirs &= cand.dirs;
                        }
                    }
                }
            }
            goal_seen = found_goal;
            if (self.heap.len() == MAX_OPEN || self.node_count == MAX_NODES)
                && !found_goal
                && pending_target == 0
            {
                return Ok(None);
            }
        }
    }

    /// Spec 1.6.4 steps 1 to 5.
    fn fallback(
        &mut self,
        regions: &crate::terrain::Regions,
        ctx: &Ctx,
        goal_neighbor: u16,
        out: &mut ShortMeta,
    ) -> u16 {
        let mut count = 0i32;
        let mut count_end = 0i32;
        let nlen = self.node_count.min(MAX_NODES);
        let mut pending_target = self.nodes[..nlen]
            .iter()
            .filter(|n| !n.closed && n.in_target)
            .count() as i32;
        for i in 1..nlen {
            let n = self.nodes[i];
            let r = usize::from(n.region);
            if self.marks[r] != 0 {
                self.marks[r] += 1;
            }
            if n.closed {
                continue;
            }
            let dirs = if n.dirs != 0 {
                self.coverage
                    .mask(i32::from(n.pos.x), i32::from(n.pos.y), n.dirs)
            } else {
                0
            };
            self.nodes[i].dirs = dirs;
            if dirs != 0 {
                count += 1;
                if n.region == ctx.endpoint_region {
                    count_end += 1;
                }
            } else {
                self.nodes[i].closed = true;
                if n.in_target {
                    pending_target -= 1;
                }
            }
        }
        if ctx.target_is_endpoint {
            count = count_end;
            for &nr in regions.ground_neighbors(goal_neighbor) {
                if nr == ctx.start_region {
                    continue;
                }
                let mark = i32::from(self.marks[usize::from(nr)]);
                if mark < 2 {
                    count += 1;
                    break;
                }
                count = (count - mark / 2).max(0);
            }
        }
        let root_pos = fp8(self.nodes[0].pos);
        self.nodes[0].h = distance_fp8(root_pos, ctx.target);
        let mut best = 0usize;
        if count == 0 && pending_target == 0 {
            let mut best_h = self.nodes[0].h;
            for (i, n) in self.nodes[..nlen].iter().enumerate().skip(1) {
                let ok = ctx.target_is_endpoint || n.region == ctx.start_region;
                if ok && n.h < best_h {
                    best_h = n.h;
                    best = i;
                }
            }
            out.reached = true;
            out.stuck = true;
        } else {
            let mut best_score = ROOT_TOTAL;
            for (i, n) in self.nodes[..nlen].iter().enumerate().skip(1) {
                let mut s = if n.region == ctx.endpoint_region || n.region == ctx.target_region {
                    n.h + n.g / 2
                } else if self.marks[usize::from(n.region)] != 0 {
                    n.h * 3 / 2
                } else if n.region == ctx.start_region {
                    n.h * 2
                } else {
                    n.h * 4
                };
                if n.closed {
                    s *= 32;
                }
                if s < best_score {
                    best_score = s;
                    best = i;
                }
            }
        }
        best as u16
    }

    /// Spec 1.6.4 output: capture up to 128 points from the result toward the root; write the
    /// 49 nearest the root end (dropping the last captured, taken as the root) and the result.
    fn write(&self, result: u16, waypoints: &mut [Point; MAX_WAYPOINTS]) -> usize {
        let mut cap = [0u16; MAX_CAPTURE];
        let mut k = 0;
        let mut at = result;
        while at != NO_NODE && k < MAX_CAPTURE {
            cap[k] = at;
            k += 1;
            at = self.nodes[usize::from(at)].parent;
        }
        let mut count = 0;
        if k >= 3 {
            let m = (k - 2).min(MAX_WAYPOINTS - 1);
            for j in 0..m {
                waypoints[j] = self.nodes[usize::from(cap[k - 2 - j])].pos;
            }
            count = m;
        }
        if k >= 2 {
            waypoints[count] = self.nodes[usize::from(result)].pos;
            count += 1;
        }
        count
    }
}
