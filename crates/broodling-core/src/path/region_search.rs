//! The region search, the long path (spec 1.4, `calculate_path`): A* over the region
//! graph from the start point's region to the end point's.

use super::distance_fp8;
use super::heap::Heap;
use crate::geom::Point;
use crate::terrain::Regions;
use crate::terrain::regions::Region;

/// The region graph a search walks: the map's, or one with regions taken out of it for the
/// computer AI's choke search (`computer-ai.md` 6.4).
pub trait Graph {
    fn regions(&self) -> &[Region];
    /// A region's neighbors, walkable ones first.
    fn neighbors(&self, region: u16) -> &[u16];
    /// The walkable prefix of [`Graph::neighbors`].
    fn ground_neighbors(&self, region: u16) -> &[u16];
}

impl Graph for Regions {
    fn regions(&self) -> &[Region] {
        Regions::regions(self)
    }

    fn neighbors(&self, region: u16) -> &[u16] {
        Regions::neighbors(self, region)
    }

    fn ground_neighbors(&self, region: u16) -> &[u16] {
        Regions::ground_neighbors(self, region)
    }
}

/// Nodes one pass may create.
const MAX_NODES: usize = 350;
/// Heap entries at which a pass stops.
const MAX_OPEN: usize = 125;
/// Regions a route stores.
pub const MAX_ROUTE: usize = 50;
/// The root's heuristic and total.
const ROOT_TOTAL: i32 = 0x40_0000;
const NO_NODE: u16 = u16::MAX;

/// A region route: the regions in travel order and the counts the path record keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegionRoute {
    pub regions: [u16; MAX_ROUTE],
    /// `min(chain length, 50)`.
    pub count: u16,
    /// The chain length wrapped to a byte (`total_region_count`).
    pub total: u8,
    /// The region cursor, -1 after a search.
    pub cursor: i16,
    /// The search fell back to the node nearest the target ("region path incomplete").
    pub incomplete: bool,
}

impl Default for RegionRoute {
    fn default() -> Self {
        Self {
            regions: [0; MAX_ROUTE],
            count: 0,
            total: 0,
            cursor: -1,
            incomplete: false,
        }
    }
}

impl RegionRoute {
    pub fn as_slice(&self) -> &[u16] {
        &self.regions[..usize::from(self.count)]
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Node {
    region: u16,
    parent: u16,
    h: i32,
    g: i32,
    closed: bool,
}

/// Scratch for the region search, sized once for a map's regions. A copy keeps the reserves.
#[derive(Clone, Debug)]
pub struct RegionSearch {
    nodes: Box<[Node; MAX_NODES]>,
    node_count: usize,
    heap: Heap<{ MAX_OPEN + 2 }>,
    /// Per region, the index of its node in the current pass (the region's `search_scratch`).
    scratch: Vec<u16>,
}

/// One pass's fixed inputs.
struct Pass {
    start: (i32, i32),
    end: (i32, i32),
    start_region: u16,
    /// The region whose node sits at the end point: E, or the substitute G on the retry.
    end_region: u16,
    src_group: u16,
}

impl Pass {
    /// A node's point: the start region gets the start point, the pass's end region the end point,
    /// any other region its center.
    #[inline]
    fn point_of(&self, region: u16, reg: &Region) -> (i32, i32) {
        if region == self.start_region {
            self.start
        } else if region != self.end_region {
            let c = reg.center;
            (c[0] as i32, c[1] as i32)
        } else {
            self.end
        }
    }
}

impl RegionSearch {
    pub fn new(region_count: usize) -> Self {
        Self {
            nodes: Box::new([Node::default(); MAX_NODES]),
            node_count: 0,
            heap: Heap::new(),
            scratch: vec![NO_NODE; region_count],
        }
    }

    /// Search from `start` to `end` (spec 1.4), returning the route; `None` if it is empty.
    pub fn search(&mut self, regions: &Regions, start: Point, end: Point) -> Option<RegionRoute> {
        let s = regions.region_at(start.x as u16, start.y as u16);
        let e = regions.region_at(end.x as u16, end.y as u16);
        self.search_between(regions, s, e, start, end)
    }

    /// [`Self::search`] between given regions `s` and `e`, with `start` and `end` the points
    /// their nodes sit at, as a caller that fills the search context itself does.
    pub fn search_between<G: Graph>(
        &mut self,
        regions: &G,
        s: u16,
        e: u16,
        start: Point,
        end: Point,
    ) -> Option<RegionRoute> {
        let mut route = RegionRoute::default();
        if s == e {
            route.regions[0] = s;
            route.count = 1;
            route.total = 1;
            return Some(route);
        }
        let group = |r: u16| regions.regions()[usize::from(r)].group;
        let src_group = group(s);
        let mut pass = Pass {
            start: super::fp8(start),
            end: super::fp8(end),
            start_region: s,
            end_region: e,
            src_group,
        };
        if src_group == group(e) {
            let result = self.pass(regions, &pass, s, e, pass.end, &mut route.incomplete);
            self.write_forward(result, &mut route);
        } else {
            let result = self.pass(regions, &pass, e, s, pass.start, &mut route.incomplete);
            let found = self.nodes[usize::from(result)].region;
            if found == s {
                self.write_reversed(regions, result, src_group, &mut route);
            } else {
                // SC:R always retries forward toward the substitute, whose node sits at the
                // original end point (spec 6; OpenBW differs).
                self.clear_scratch();
                pass.end_region = found;
                let result = self.pass(regions, &pass, s, found, pass.end, &mut route.incomplete);
                self.write_forward(result, &mut route);
            }
        }
        self.clear_scratch();
        (route.count > 0).then_some(route)
    }

    fn clear_scratch(&mut self) {
        let nlen = self.node_count.min(MAX_NODES);
        for n in &self.nodes[..nlen] {
            self.scratch[usize::from(n.region)] = NO_NODE;
        }
    }

    /// One A* pass from `root` toward `goal` with heuristic target `target`; returns the result
    /// node's index.
    fn pass<G: Graph>(
        &mut self,
        regions: &G,
        p: &Pass,
        root: u16,
        goal: u16,
        target: (i32, i32),
        incomplete: &mut bool,
    ) -> u16 {
        self.heap.clear();
        self.nodes[0] = Node {
            region: root,
            parent: NO_NODE,
            h: ROOT_TOTAL,
            g: 0,
            closed: false,
        };
        self.node_count = 1;
        self.scratch[usize::from(root)] = 0;
        self.heap.push(0, ROOT_TOTAL);
        let all = regions.regions();
        loop {
            let Some(cur) = self.heap.pop() else {
                return self.fallback(regions, target, incomplete);
            };
            #[cfg(debug_assertions)]
            debug_assert!(self.heap.debug_keys_match(|id| {
                let n = &self.nodes[usize::from(id)];
                n.g + n.h
            }));
            let ci = usize::from(cur);
            let cur_region = self.nodes[ci].region;
            if cur_region == goal {
                return cur;
            }
            self.nodes[ci].closed = true;
            let cur_g = self.nodes[ci].g;
            let cur_parent = self.nodes[ci].parent;
            let cur_reg = &all[usize::from(cur_region)];
            let cur_point = p.point_of(cur_region, cur_reg);
            let list = if cur_reg.group == p.src_group {
                regions.ground_neighbors(cur_region)
            } else {
                regions.neighbors(cur_region)
            };
            for &r in list {
                let existing = self.scratch[usize::from(r)];
                if existing == NO_NODE {
                    let reg = &all[usize::from(r)];
                    let pt = p.point_of(r, reg);
                    let h = distance_fp8(pt, target);
                    let mut c = distance_fp8(cur_point, pt);
                    if reg.group != p.src_group {
                        c *= 2;
                    }
                    let g = cur_g + c;
                    let idx = self.node_count;
                    debug_assert!(idx < MAX_NODES);
                    self.nodes[idx] = Node {
                        region: r,
                        parent: cur,
                        h,
                        g,
                        closed: false,
                    };
                    self.node_count = idx + 1;
                    let n = idx as u16;
                    self.scratch[usize::from(r)] = n;
                    self.heap.push(n, h + g);
                    if self.heap.len() == MAX_OPEN || self.node_count == MAX_NODES {
                        break;
                    }
                    continue;
                }
                if cur_parent == existing {
                    continue;
                }
                let n = &mut self.nodes[usize::from(existing)];
                if cur_g >= n.g {
                    continue;
                }
                let reg = &all[usize::from(r)];
                let mut c = distance_fp8(cur_point, p.point_of(r, reg));
                if reg.group != p.src_group {
                    c *= 2;
                }
                let g = cur_g + c;
                if g >= n.g {
                    continue;
                }
                n.parent = cur;
                n.g = g;
                let total = n.h + g;
                if n.closed {
                    n.closed = false;
                    self.heap.push(existing, total);
                } else {
                    self.heap.update(existing, total);
                }
                if self.heap.len() == MAX_OPEN {
                    break;
                }
            }
            if self.heap.len() == MAX_OPEN || self.node_count == MAX_NODES {
                return self.heap.pop().unwrap_or(0);
            }
        }
    }

    /// The unreachable fallback: the node with the smallest `h`, the root's recomputed from its
    /// region's center, ties to the earliest.
    fn fallback<G: Graph>(
        &mut self,
        regions: &G,
        target: (i32, i32),
        incomplete: &mut bool,
    ) -> u16 {
        *incomplete = true;
        let c = regions.regions()[usize::from(self.nodes[0].region)].center;
        self.nodes[0].h = distance_fp8((c[0] as i32, c[1] as i32), target);
        let mut best = 0;
        let nlen = self.node_count.min(MAX_NODES);
        for (i, n) in self.nodes[..nlen].iter().enumerate().skip(1) {
            if n.h < self.nodes[best].h {
                best = i;
            }
        }
        best as u16
    }

    /// The chain from `result` to the root, at most the 50 nearest the root, root first.
    fn write_forward(&self, result: u16, route: &mut RegionRoute) {
        let mut len = 0u16;
        let mut at = result;
        while at != NO_NODE {
            len += 1;
            at = self.nodes[usize::from(at)].parent;
        }
        let count = len.min(MAX_ROUTE as u16);
        let mut at = result;
        for _ in count..len {
            at = self.nodes[usize::from(at)].parent;
        }
        for i in (0..usize::from(count)).rev() {
            route.regions[i] = self.nodes[usize::from(at)].region;
            at = self.nodes[usize::from(at)].parent;
        }
        route.count = count;
        route.total = len as u8;
        route.cursor = -1;
    }

    /// From the start-region node toward the root while in the start group, at most 50 written.
    fn write_reversed<G: Graph>(
        &self,
        regions: &G,
        result: u16,
        group: u16,
        route: &mut RegionRoute,
    ) {
        let mut len = 0u16;
        let mut at = result;
        while at != NO_NODE {
            let region = self.nodes[usize::from(at)].region;
            if regions.regions()[usize::from(region)].group != group {
                break;
            }
            if usize::from(len) < MAX_ROUTE {
                route.regions[usize::from(len)] = region;
            }
            len += 1;
            at = self.nodes[usize::from(at)].parent;
        }
        route.count = len.min(MAX_ROUTE as u16);
        route.total = len as u8;
        route.cursor = -1;
    }
}

#[cfg(test)]
#[path = "region_search_tests.rs"]
mod tests;
