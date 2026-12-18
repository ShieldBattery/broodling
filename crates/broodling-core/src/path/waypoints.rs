//! From regions to waypoints (spec 1.5, `build_unit_path_waypoints`), the endpoint
//! adjustments (1.7.1, 1.7.2) and the two searches the waypoint update runs (1.3):
//! `calculate_unit_path_waypoints` (region search, then the build) and
//! `recalculate_unit_path_waypoints` (the build on an existing route).

use super::region_search::{RegionRoute, RegionSearch};
use super::short::{MAX_WAYPOINTS, NO_REGION, ShortQuery, ShortSearch};
use super::{Extents, MapSize, Units};
use crate::geom::Point;
use crate::list::Slot;
use crate::terrain::regions::{SPLIT_BASE, class};
use crate::terrain::{Regions, Terrain};

/// A search record: the route, the waypoints and the outcome flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RouteSearch {
    pub start: Point,
    /// The route's endpoint (the path's destination), adjusted by the build.
    pub endpoint: Point,
    pub route: RegionRoute,
    pub waypoints: [Point; MAX_WAYPOINTS],
    pub waypoint_count: usize,
    /// "Reached final endpoint".
    pub reached: bool,
    pub stuck: bool,
}

impl RouteSearch {
    pub fn new(start: Point, endpoint: Point) -> Self {
        Self {
            start,
            endpoint,
            route: RegionRoute::default(),
            waypoints: [Point::default(); MAX_WAYPOINTS],
            waypoint_count: 0,
            reached: false,
            stuck: false,
        }
    }

    pub fn waypoints(&self) -> &[Point] {
        &self.waypoints[..self.waypoint_count]
    }
}

/// The mover as the searches see it.
#[derive(Clone, Copy, Debug)]
pub struct Mover {
    pub extents: Extents,
    pub move_target_unit: Option<Slot>,
}

/// All search scratch for one map, allocated once.
#[derive(Clone, Debug)]
pub struct Searcher {
    pub regions: RegionSearch,
    pub short: ShortSearch,
    /// The computer AI's choke queries' edits of the region graph: empty, and with no room,
    /// until a computer's AI starts (`computer-ai.md` 6.4).
    pub chokes: crate::ai::ChokeEdits,
    /// A short search this step had more edges or candidates than its buffers hold; the step
    /// marks the run and clears it.
    pub overflowed: bool,
}

impl Searcher {
    pub fn new(terrain: &Terrain) -> Self {
        let n = terrain.regions().regions().len();
        Self {
            regions: RegionSearch::new(n),
            short: ShortSearch::new(n),
            chokes: crate::ai::ChokeEdits::default(),
            overflowed: false,
        }
    }

    /// `calculate_unit_path_waypoints`: region search, then the build.
    pub fn calculate<U: Units>(
        &mut self,
        terrain: &Terrain,
        units: &mut U,
        mover: &Mover,
        start: Point,
        end: Point,
    ) -> Option<RouteSearch> {
        let mut s = RouteSearch::new(start, end);
        self.calculate_into(terrain, units, mover, start, end, &mut s)
            .then_some(s)
    }

    /// [`Self::calculate`] writing into caller-provided `s` without copying [`RouteSearch`] by
    /// value.
    pub fn calculate_into<U: Units>(
        &mut self,
        terrain: &Terrain,
        units: &mut U,
        mover: &Mover,
        start: Point,
        end: Point,
        s: &mut RouteSearch,
    ) -> bool {
        let Some(route) = self.regions.search(terrain.regions(), start, end) else {
            return false;
        };
        s.start = start;
        s.endpoint = end;
        s.route = route;
        s.waypoint_count = 0;
        s.reached = false;
        s.stuck = false;
        self.build(terrain, units, mover, s)
    }

    /// `recalculate_unit_path_waypoints`: fails at once if the start is the
    /// endpoint; otherwise resets the outputs and builds on the route as it is.
    pub fn recalculate<U: Units>(
        &mut self,
        terrain: &Terrain,
        units: &mut U,
        mover: &Mover,
        s: &mut RouteSearch,
    ) -> bool {
        if s.start == s.endpoint {
            return false;
        }
        s.reached = false;
        s.stuck = false;
        s.waypoint_count = 0;
        self.build(terrain, units, mover, s)
    }

    /// Spec 1.5.
    pub fn build<U: Units>(
        &mut self,
        terrain: &Terrain,
        units: &mut U,
        mover: &Mover,
        s: &mut RouteSearch,
    ) -> bool {
        let regions = terrain.regions();
        let region_at = |p: Point| regions.region_at(p.x as u16, p.y as u16);
        let start_region = region_at(s.start);
        let count = i32::from(s.route.count);
        let from = (i32::from(s.route.cursor) + 1).max(0);
        let Some(i) = (from..count).find(|&i| s.route.regions[i as usize] == start_region) else {
            return false;
        };
        s.route.cursor = i as i16;
        let mut near = count - i <= 3;
        let target = if near {
            s.endpoint
        } else {
            let c = regions.regions()[usize::from(s.route.regions[i as usize + 2])].center;
            Point::new((c[0] as i32 >> 8) as i16, (c[1] as i32 >> 8) as i16)
        };
        let mut target = target;
        let target_region = if i + 1 < count {
            s.route.regions[i as usize + 1]
        } else {
            if start_region != region_at(s.endpoint) {
                s.endpoint = into_region(terrain, start_region, s.endpoint);
                s.stuck = true;
                near = true;
            }
            NO_REGION
        };
        let mut target_unit = None;
        if near {
            let unit = mover
                .move_target_unit
                .or_else(|| units.collision_candidate(s.endpoint))
                .filter(|&u| !units.is_beacon(u));
            if let Some(u) = unit {
                // `unit_collision_rect`, not the finder box: a move-target unit loaded into a
                // transport has none, but keeps its last position.
                let b = units.collision_rect(u);
                let e = mover.extents;
                let grown = [
                    b.left - i32::from(e.right) - 1,
                    b.top - i32::from(e.bottom) - 1,
                    b.right + i32::from(e.left) + 1,
                    b.bottom + i32::from(e.top) + 1,
                ];
                let (x, y) = (i32::from(s.start.x), i32::from(s.start.y));
                let [l, t, r, bo] = grown;
                let on_border = ((x == l || x == r) && (t..=bo).contains(&y))
                    || ((y == t || y == bo) && (l..=r).contains(&x));
                if on_border {
                    s.waypoints[0] = s.start;
                    s.waypoint_count = 1;
                    // The endpoint moves to the start too.
                    s.endpoint = s.start;
                    s.reached = true;
                    s.stuck = false;
                    return true;
                }
                target_unit = Some((u, grown));
            } else if let Some(p) = nudge(terrain, mover.extents, target)
                && p != target
            {
                target = p;
                s.endpoint = p;
            }
        }
        let q = ShortQuery {
            start: s.start,
            target,
            target_region,
            endpoint: s.endpoint,
            extents: mover.extents,
            target_unit,
        };
        let meta = match self
            .short
            .search_into(terrain, units, &q, start_region, &mut s.waypoints)
        {
            Ok(meta) => meta,
            Err(e) => {
                // The engine stops a search its buffers cannot hold; the game's result there is
                // not this "no path" (pathfinding.md 5), so the step marks it.
                self.overflowed |= e == super::short::ShortError::WouldOverflow;
                return false;
            }
        };
        s.waypoint_count = meta.count;
        let last = s.waypoints[meta.count - 1];
        if meta.reached {
            s.reached = true;
            s.stuck |= meta.stuck;
            if !near && last == target {
                s.reached = false;
            } else {
                s.endpoint = last;
            }
        } else if target_region == NO_REGION {
            s.reached = true;
            s.stuck = true;
            s.endpoint = last;
        }
        true
    }
}

/// `get_tile_primary_pathing_region`: a split tile's walkable (mask-clear) region.
pub(crate) fn primary_region(regions: &Regions, tx: usize, ty: usize) -> u16 {
    let e = regions.tile_entry(tx, ty);
    match e.checked_sub(SPLIT_BASE) {
        None => e,
        Some(i) => regions.splits()[usize::from(i)].walkable,
    }
}

/// The square spiral both adjustments walk (`initialize_pathing_position_search`): rings of
/// side `w = 1, 3, ...` below `limit`, each side testing `w` points and stepping after each, then
/// stepping back once; after a ring, one step up-left. `step` is the step length.
fn spiral(
    start: (i32, i32),
    step: i32,
    limit: i32,
    mut test: impl FnMut(i32, i32) -> bool,
) -> Option<(i32, i32)> {
    const DIRS: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
    let (mut x, mut y) = start;
    let mut w = 1;
    while w < limit {
        for (dx, dy) in DIRS {
            for _ in 0..w {
                if test(x, y) {
                    return Some((x, y));
                }
                x += dx * step;
                y += dy * step;
            }
            x -= dx * step;
            y -= dy * step;
        }
        x -= step;
        y -= step;
        w += 2;
    }
    None
}

/// Spec 1.7.1: move a point into `region`, to the center of the nearest tile on the spiral whose
/// primary region it is, or to the region's center.
pub fn into_region(terrain: &Terrain, region: u16, p: Point) -> Point {
    let regions = terrain.regions();
    let r = &regions.regions()[usize::from(region)];
    // The clamp uses the area's stored bounds, right and bottom included.
    let x = i32::from(p.x).clamp(i32::from(r.area.left), i32::from(r.area.right));
    let y = i32::from(p.y).clamp(i32::from(r.area.top), i32::from(r.area.bottom));
    let (w, h) = (i32::from(terrain.width()), i32::from(terrain.height()));
    let found = spiral((x / 32, y / 32), 1, 16, |tx, ty| {
        ((tx as u16 as i32) < w && (ty as u16 as i32) < h)
            && primary_region(regions, tx as usize, ty as usize) == region
    });
    match found {
        Some((tx, ty)) => Point::new((tx * 32 + 16) as i16, (ty * 32 + 16) as i16),
        None => Point::new((r.center[0] >> 8) as i16, (r.center[1] >> 8) as i16),
    }
}

/// Spec 1.7.2, `nudge_position_out_of_unwalkable_regions`: the first point on an
/// 8-pixel spiral (sides 1 to 9) where the mover's box is on the map and over no unwalkable
/// region tile (split tiles pass). `None` leaves the point as it was.
pub fn nudge(terrain: &Terrain, extents: Extents, p: Point) -> Option<Point> {
    let map = MapSize::of(terrain);
    let regions = terrain.regions();
    let e = extents;
    spiral((i32::from(p.x), i32::from(p.y)), 8, 10, |x, y| {
        let (l, t) = (x - i32::from(e.left), y - i32::from(e.top));
        let (r, b) = (x + i32::from(e.right), y + i32::from(e.bottom));
        let on = |v: i32, max: i32| (v as u16 as i32) < max;
        if !(on(l, map.width) && on(t, map.height) && on(r, map.width) && on(b, map.height)) {
            return false;
        }
        for ty in t / 32..=b / 32 {
            for tx in (l / 32..=r / 32).rev() {
                let entry = regions.tile_entry(tx as usize, ty as usize);
                if entry < SPLIT_BASE
                    && regions.regions()[usize::from(entry)].class == class::UNWALKABLE
                {
                    return false;
                }
            }
        }
        true
    })
    .map(|(x, y)| Point::new(x as i16, y as i16))
}

#[cfg(test)]
#[path = "waypoints_tests.rs"]
mod tests;
