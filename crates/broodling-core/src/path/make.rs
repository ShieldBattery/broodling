//! `make_path` (spec 1.2) and the waypoint update it runs for ground units (1.3), over the unit
//! state they read and write.

use super::record::{PathId, PathPool, PathRecord};
use super::slide::direction_distance;
use super::waypoints::{Mover, RouteSearch, Searcher};
use super::{Extents, Units, distance};
use crate::flingy::flags as fl;
use crate::geom::{DIRECTION_VECTORS, Point};
use crate::list::Slot;
use crate::terrain::Terrain;

/// **Seam**: the unit fields pathfinding reads and writes. The engine copies them out of its unit
/// and back around a call.
#[derive(Clone, Copy, Debug)]
pub struct PathUnit {
    pub position: Point,
    pub extents: Extents,
    /// Status 0x100000.
    pub ground: bool,
    pub path: Option<PathId>,
    pub move_target: Point,
    pub move_target_unit: Option<Slot>,
    /// `next_move_waypoint`.
    pub next_waypoint: Point,
    pub facing_target: Point,
    pub flingy_flags: u8,
    /// The flingy's movement control (`flingy.dat`).
    pub movement_control: u8,
    pub movement_direction: u8,
    pub target_direction: u8,
    /// Status 0x80000.
    pub immovable: bool,
    /// The mover's halt distance (24.8), for the substitute of 1.7.3.
    pub halt_distance: i32,
}

impl PathUnit {
    /// The fields the keep test reads.
    pub fn keep(&self) -> KeepUnit {
        KeepUnit {
            position: self.position,
            path: self.path,
            move_target: self.move_target,
            movement_control: self.movement_control,
            movement_direction: self.movement_direction,
            target_direction: self.target_direction,
        }
    }
}

/// What the keep test reads of the unit: a subset of [`PathUnit`], which the engine gathers by
/// itself for the test movement asks every frame.
#[derive(Clone, Copy, Debug)]
pub struct KeepUnit {
    pub position: Point,
    pub path: Option<PathId>,
    pub move_target: Point,
    pub movement_control: u8,
    pub movement_direction: u8,
    pub target_direction: u8,
}

/// What 1.7.3 needs of the move-target unit.
#[derive(Clone, Copy, Debug)]
pub struct TargetMotion {
    /// Flingy flag 2.
    pub moving: bool,
    pub position: Point,
    pub movement_direction: u8,
}

/// The keep test (`unit_can_keep_current_path_waypoint`).
pub fn can_keep_waypoint(terrain: &Terrain, pool: &PathPool, u: &PathUnit) -> bool {
    keeps_waypoint(terrain, pool, &u.keep())
}

/// The keep test on the fields it reads.
pub fn keeps_waypoint(terrain: &Terrain, pool: &PathPool, u: &KeepUnit) -> bool {
    let Some(id) = u.path else { return false };
    let r: &PathRecord = pool.get(id);
    let (p, n) = (u.position, r.next);
    if p == n {
        return false;
    }
    if n == u.move_target || u.movement_control != 0 {
        return true;
    }
    let d = distance(p, n);
    if d > 16 {
        return true;
    }
    if 2 * d >= i32::from(direction_distance(u.movement_direction, u.target_direction)) {
        return true;
    }
    if i32::from(r.waypoint_cursor) < i32::from(r.waypoint_count) - 1 {
        return false;
    }
    let region = terrain.regions().region_at(p.x as u16, p.y as u16);
    let word = r.route_word(i32::from(r.waypoint_count) * 2 + i32::from(r.region_cursor));
    region != word
}

/// Trim to the record (`allocate_path_for_route_counts`): `(waypoints, regions)`.
pub fn trim(w: usize, r: usize) -> (usize, usize) {
    if ((r + 2 * w) * 2 + 35) & 0xfffc > 128 {
        if w < 24 { (w, (24 - w) * 2) } else { (23, 1) }
    } else {
        (w, r)
    }
}

/// Spec 1.7.3, `unit_apply_path_waypoint_target`: the move target becomes the substitute, or a
/// point ahead of a moving move-target unit when that is on the map.
fn apply_substitute(
    u: &mut PathUnit,
    map_w: i32,
    map_h: i32,
    sub: Point,
    target: Option<TargetMotion>,
) {
    let mut to = sub;
    if let Some(t) = target.filter(|t| t.moving) {
        let (vx, vy) = DIRECTION_VECTORS[usize::from(t.movement_direction)];
        // The mover's halt distance (`flingy_stopping_distance`, 24.8), read from the binary.
        let len = 3 * u.halt_distance;
        let x = i32::from(t.position.x) + (vx.wrapping_mul(len) >> 8 >> 8);
        let y = i32::from(t.position.y) + (vy.wrapping_mul(len) >> 8 >> 8);
        if ((x as u16) as i32) < map_w && ((y as u16) as i32) < map_h {
            to = Point::new(x as i16, y as i16);
        }
    }
    // `set_flingy_move_target`: nothing if unchanged; else the move target and the
    // next waypoint become the point and flingy flags become `(flags & !4) | 1`. It clears the
    // move-target unit, which the caller puts back.
    if u.move_target != to {
        u.move_target = to;
        u.next_waypoint = to;
        u.flingy_flags = (u.flingy_flags & !fl::COASTING) | fl::TURN_PENDING;
    }
}

/// `update_unit_path_waypoint` (spec 1.3): advance the waypoint, extend the route or
/// search afresh. Returns the next waypoint, or `None` with the unit left without a path.
#[allow(clippy::too_many_arguments)] // Each is a distinct input of the game's function.
pub fn update_waypoint<U: Units>(
    searcher: &mut Searcher,
    terrain: &Terrain,
    units: &mut U,
    pool: &mut PathPool,
    u: &mut PathUnit,
    target: Point,
    target_motion: Option<TargetMotion>,
    frame: u32,
) -> Option<Point> {
    u.flingy_flags &= !fl::PATH_END_B;
    u.flingy_flags |= fl::PATH_END_A;
    let mover = Mover {
        extents: u.extents,
        move_target_unit: u.move_target_unit,
    };
    if let Some(id) = u.path {
        let r = pool.get_mut(id);
        r.waypoint_cursor = r.waypoint_cursor.wrapping_add(1);
        if r.waypoint_cursor < r.waypoint_count {
            return Some(next_from_record(pool, u, id));
        }
    }
    let mut s = RouteSearch::new(u.position, target);
    let mut built = false;
    if let Some(id) = u.path {
        // Extend: copy the old route only when the extension criteria pass, then free the path.
        let r = pool.get(id);
        let (cur, count, total) = (
            i32::from(r.region_cursor),
            i32::from(r.region_count),
            i32::from(r.total_regions),
        );
        let can_extend = cur + 1 < count && (total == count || cur + 4 < count);
        if can_extend {
            s.endpoint = r.destination;
            let rc = usize::from(r.region_count).min(super::region_search::MAX_ROUTE);
            for (i, slot) in s.route.regions[..rc].iter_mut().enumerate() {
                *slot = r.region(i);
            }
            s.route.count = rc as u16;
            s.route.total = r.total_regions;
            s.route.cursor = i16::from(r.region_cursor);
        }
        pool.free(id);
        u.path = None;
        if can_extend
            && searcher.recalculate(terrain, units, &mover, &mut s)
            && s.route.count != 0
            && s.waypoint_count != 0
        {
            built = true;
        }
    }
    if !built
        && (!searcher.calculate_into(terrain, units, &mover, u.position, target, &mut s)
            || s.route.count == 0
            || s.waypoint_count == 0)
    {
        return None;
    }
    if s.reached && s.endpoint != target {
        let (w, h) = (
            i32::from(terrain.width()) * 32,
            i32::from(terrain.height()) * 32,
        );
        apply_substitute(u, w, h, s.endpoint, target_motion);
        u.immovable = s.stuck;
    }
    let (w, r) = trim(s.waypoint_count, usize::from(s.route.count));
    u.path = pool.alloc();
    let id = u.path?;
    let rec = pool.get_mut(id);
    rec.delay = 0;
    rec.start_frame = frame;
    rec.flags = 0;
    rec.waypoint_count = w as u8;
    rec.waypoint_cursor = 0;
    rec.region_count = r as u8;
    rec.total_regions = s.route.total;
    let cursor = s.route.cursor as u8 as i8;
    rec.region_cursor = cursor.min(r as u8 as i8);
    for (i, &p) in s.waypoints[..w].iter().enumerate() {
        rec.set_waypoint(i, p);
    }
    for i in 0..r {
        rec.route[2 * w + i] = s.route.regions[i];
    }
    rec.source = u.position;
    // The destination is the target unless the search reached its final endpoint: a nudged endpoint
    // (1.7.2) the search did not reach is not stored.
    rec.destination = if s.reached { s.endpoint } else { target };
    Some(next_from_record(pool, u, id))
}

/// Step 6: read the waypoint at the cursor into the next waypoint and set the hints.
fn next_from_record(pool: &mut PathPool, u: &mut PathUnit, id: PathId) -> Point {
    let r = pool.get_mut(id);
    let next = r.waypoint(usize::from(r.waypoint_cursor));
    r.next = next;
    if next == u.move_target {
        u.flingy_flags &= !fl::PATH_END_A;
    } else if distance(next, r.destination) < 16 {
        u.flingy_flags |= fl::PATH_END_B;
    }
    next
}

/// `make_path` for a ground unit; `Game::make_path` takes the non-ground branch
/// itself. Returns the game's result: false when the unit failed to path.
#[allow(clippy::too_many_arguments)] // Each is a distinct input of the game's function.
pub fn make_path<U: Units>(
    searcher: &mut Searcher,
    terrain: &Terrain,
    units: &mut U,
    pool: &mut PathPool,
    u: &mut PathUnit,
    target: Point,
    target_motion: Option<TargetMotion>,
    frame: u32,
) -> bool {
    if can_keep_waypoint(terrain, pool, u) {
        return true;
    }
    make_path_after_keep(
        searcher,
        terrain,
        units,
        pool,
        u,
        target,
        target_motion,
        frame,
    )
}

/// [`make_path`] when the caller has already established that [`can_keep_waypoint`] is false.
#[allow(clippy::too_many_arguments)] // Each is a distinct input of the game's function.
pub(crate) fn make_path_after_keep<U: Units>(
    searcher: &mut Searcher,
    terrain: &Terrain,
    units: &mut U,
    pool: &mut PathPool,
    u: &mut PathUnit,
    target: Point,
    target_motion: Option<TargetMotion>,
    frame: u32,
) -> bool {
    debug_assert!(!can_keep_waypoint(terrain, pool, u));
    let Some(next) = update_waypoint(
        searcher,
        terrain,
        units,
        pool,
        u,
        target,
        target_motion,
        frame,
    ) else {
        return false;
    };
    // `set_flingy_next_move_waypoint`.
    u.facing_target = next;
    if u.next_waypoint != next {
        u.next_waypoint = next;
        u.flingy_flags |= fl::TURN_PENDING;
    }
    true
}

#[cfg(test)]
#[path = "make_tests.rs"]
mod tests;
