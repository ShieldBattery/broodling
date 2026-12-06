//! The short search (spec 1.6, `search_unit_path_waypoints`): A* over points inside
//! the local area, toward a target point, with terrain edges and nearby units as obstacles.

mod expand;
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
    total: i32,
    dirs: u8,
    goal: bool,
    closed: bool,
    in_target: bool,
    in_marked: bool,
}

/// A point as one word, for comparing node points.
fn pack(p: Point) -> u32 {
    u32::from(p.x as u16) | u32::from(p.y as u16) << 16
}

/// Short search scratch, sized once for a map. A copy keeps the reserves.
#[derive(Debug)]
pub struct ShortSearch {
    nodes: Vec<Node>,
    /// Each node's point packed by [`pack`], beside `nodes`, for the lookup by point.
    keys: [u32; MAX_NODES],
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

impl Clone for ShortSearch {
    fn clone(&self) -> Self {
        Self {
            nodes: crate::recopy::clone_keeping_capacity(&self.nodes),
            keys: self.keys,
            heap: self.heap.clone(),
            coverage: self.coverage.clone(),
            marks: self.marks.clone(),
            ws: self.ws.clone(),
        }
    }
}

impl ShortSearch {
    pub fn new(region_count: usize) -> Self {
        Self {
            nodes: Vec::with_capacity(MAX_NODES),
            keys: [0; MAX_NODES],
            heap: Heap::new(),
            coverage: Coverage::new(),
            marks: vec![0; region_count],
            ws: Box::new(Workspace::new(Extents::default())),
        }
    }

    /// Run one search.
    pub fn search<U: Units + ?Sized>(
        &mut self,
        terrain: &Terrain,
        units: &U,
        q: &ShortQuery,
    ) -> Result<ShortPath, ShortError> {
        let regions = terrain.regions();
        let map = MapSize::of(terrain);
        let region_at = |p: Point| regions.region_at(p.x as u16, p.y as u16);
        let start_region = region_at(q.start);
        let endpoint_region = region_at(q.endpoint);
        let tr = q.target_region;
        let penalize = tr < 2500 && regions.regions()[usize::from(tr)].class != class::UNWALKABLE;
        let goal_neighbor = if tr == NO_REGION { endpoint_region } else { tr };
        let ctx = Ctx {
            target: fp8(q.target),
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
        self.ws.set_extents(q.extents);
        self.ws.target = (i32::from(q.target.x), i32::from(q.target.y));
        self.ws.target_box = q.target_unit.map(|(_, b)| b);
        self.ws.target_unit = q.target_unit.map(|(u, _)| u);
        self.coverage.reset(map.width);
        self.nodes.clear();
        self.heap.clear();
        self.keys[0] = pack(q.start);
        self.nodes.push(Node {
            pos: q.start,
            parent: NO_NODE,
            region: start_region,
            h: ROOT_TOTAL,
            total: ROOT_TOTAL,
            dirs: 0xff,
            ..Node::default()
        });
        self.push(0);

        let mut out = ShortPath {
            waypoints: [Point::default(); MAX_WAYPOINTS],
            count: 0,
            reached: false,
            stuck: false,
        };
        let result = match self.main_loop(terrain, map, units, &ctx, &mut out) {
            Ok(Some(r)) => r,
            Ok(None) => self.fallback(regions, &ctx, goal_neighbor, &mut out),
            Err(e) => {
                self.clear_marks(regions, goal_neighbor, start_region);
                return Err(e);
            }
        };
        self.write(result, &mut out);
        self.clear_marks(regions, goal_neighbor, start_region);
        if out.count == 0 {
            return Err(ShortError::NoWaypoint);
        }
        Ok(out)
    }

    fn clear_marks(&mut self, regions: &crate::terrain::Regions, goal_neighbor: u16, start: u16) {
        for &n in regions.ground_neighbors(goal_neighbor) {
            if n != start {
                self.marks[usize::from(n)] = 0;
            }
        }
    }

    /// The first node after the root at `pos`, in creation order (binary: the scan begins at
    /// node 1, so the root is never matched).
    fn find_node(&self, pos: Point) -> Option<u16> {
        const LANES: usize = 16;
        let key = pack(pos);
        let mut base = 1;
        for chunk in self.keys[1..self.nodes.len()].chunks(LANES) {
            let hits = chunk
                .iter()
                .enumerate()
                .fold(0u32, |m, (k, &p)| m | u32::from(p == key) << k);
            if hits != 0 {
                return Some((base + hits.trailing_zeros() as usize) as u16);
            }
            base += LANES;
        }
        None
    }

    fn push(&mut self, n: u16) {
        let nodes = &self.nodes;
        self.heap.push(n, &|i| nodes[usize::from(i)].total);
    }

    /// Spec 1.6.1: `Some(result)` when a node is chosen, `None` for the fallback.
    fn main_loop<U: Units + ?Sized>(
        &mut self,
        terrain: &Terrain,
        map: MapSize,
        units: &U,
        ctx: &Ctx,
        out: &mut ShortPath,
    ) -> Result<Option<u16>, ShortError> {
        let regions = terrain.regions();
        let mut goal_seen = false;
        let mut tired = false;
        let mut pending_target = 0i32;
        let mut pending_marked = 0i32;
        loop {
            let cur = {
                let nodes = &self.nodes;
                self.heap.pop(&|i| nodes[usize::from(i)].total)
            };
            let Some(cur) = cur else {
                return Ok(None);
            };
            let ci = usize::from(cur);
            if self.nodes[ci].goal {
                out.reached = true;
                return Ok(Some(cur));
            }
            let c = self.nodes[ci];
            if c.dirs != 0 {
                self.nodes[ci].dirs =
                    self.coverage
                        .mask(i32::from(c.pos.x), i32::from(c.pos.y), c.dirs);
            }
            if pending_target > 0
                && !goal_seen
                && !(ctx.target_is_endpoint && self.nodes.len() < 150)
            {
                tired = true;
            }
            if pending_marked > 0 && !goal_seen && self.nodes.len() >= 200 {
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
            if goal_seen || tired || self.nodes[ci].dirs == 0 {
                continue;
            }
            let (x, y) = (i32::from(c.pos.x), i32::from(c.pos.y));
            if self
                .ws
                .expand(terrain.contours(), map, units, x, y, self.nodes[ci].dirs)
                .is_err()
            {
                return Err(ShortError::WouldOverflow);
            }
            for a in &self.ws.areas[..self.ws.nareas] {
                self.coverage.add(a[0], a[1], a[2], a[3]);
            }
            let mut found_goal = false;
            for k in 0..self.ws.ncand {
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
                let region = regions.region_at(pos.x as u16, pos.y as u16);
                let mut cost = distance_fp8(fp8(pos), fp8(c.pos));
                if ctx.penalize && region != ctx.target_region && region != ctx.start_region {
                    cost *= 2;
                }
                let g = self.nodes[ci].g + cost;
                match self.find_node(pos) {
                    None => {
                        let h = distance_fp8(fp8(pos), ctx.target);
                        let n = Node {
                            pos,
                            parent: cur,
                            region,
                            g,
                            h,
                            total: g + h,
                            dirs: cand.dirs,
                            goal: cand.goal,
                            closed: cand.dirs == 0 && !cand.goal,
                            in_target: region == ctx.target_region,
                            in_marked: self.marks[usize::from(region)] != 0,
                        };
                        let id = self.nodes.len() as u16;
                        self.keys[usize::from(id)] = pack(pos);
                        self.nodes.push(n);
                        if !n.closed {
                            self.push(id);
                            pending_target += i32::from(n.in_target);
                            pending_marked += i32::from(n.in_marked);
                        }
                        if self.heap.len() == MAX_OPEN || self.nodes.len() == MAX_NODES {
                            break;
                        }
                    }
                    Some(id) => {
                        if self.nodes[ci].parent == id {
                            continue;
                        }
                        let n = &mut self.nodes[usize::from(id)];
                        if g < n.g {
                            n.parent = cur;
                            n.g = g;
                            n.total = g + n.h;
                            if n.closed {
                                n.dirs = cand.dirs;
                                n.closed = false;
                                n.goal = cand.goal;
                                let (t, m) = (n.in_target, n.in_marked);
                                self.push(id);
                                pending_target += i32::from(t);
                                pending_marked += i32::from(m);
                            } else {
                                let nodes = &self.nodes;
                                self.heap.update(id, &|i| nodes[usize::from(i)].total);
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
            if (self.heap.len() == MAX_OPEN || self.nodes.len() == MAX_NODES)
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
        out: &mut ShortPath,
    ) -> u16 {
        let mut count = 0i32;
        let mut count_end = 0i32;
        let mut pending_target = self
            .nodes
            .iter()
            .filter(|n| !n.closed && n.in_target)
            .count() as i32;
        for i in 1..self.nodes.len() {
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
            for (i, n) in self.nodes.iter().enumerate().skip(1) {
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
            for (i, n) in self.nodes.iter().enumerate().skip(1) {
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
    fn write(&self, result: u16, out: &mut ShortPath) {
        let mut cap = [0u16; MAX_CAPTURE];
        let mut k = 0;
        let mut at = result;
        while at != NO_NODE && k < MAX_CAPTURE {
            cap[k] = at;
            k += 1;
            at = self.nodes[usize::from(at)].parent;
        }
        out.count = 0;
        if k >= 3 {
            let m = (k - 2).min(MAX_WAYPOINTS - 1);
            for j in 0..m {
                out.waypoints[j] = self.nodes[usize::from(cap[k - 2 - j])].pos;
            }
            out.count = m;
        }
        if k >= 2 {
            out.waypoints[out.count] = self.nodes[usize::from(result)].pos;
            out.count += 1;
        }
    }
}
