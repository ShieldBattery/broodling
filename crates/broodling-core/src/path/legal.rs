//! The legal-position search, movement's CheckIllegal (spec 1.10,
//! `unit_move_to_legal_position_if_needed`): where a ground unit standing somewhere
//! blocked moves to, with every RNG draw (source 50) in the game's order.

use super::step::{Blocked, blocked_at, clearance_rect, rect_contains, type_fits};
use super::waypoints::into_region;
use super::{Extents, MapSize, Units, distance};
use crate::finder::{FinderBox, Rect};
use crate::geom::{DIRECTION_VECTORS, Point, xy_direction};
use crate::list::Slot;
use crate::rng::Rng;
use crate::terrain::Terrain;

/// Movement states 0x0C and 0x0D (CheckIllegal, MoveToLegal).
const STATE_CHECK_ILLEGAL: u8 = 0x0c;
const STATE_MOVE_TO_LEGAL: u8 = 0x0d;

/// What the search reads of another unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockerState {
    /// Status "can move".
    pub can_move: bool,
    pub at_move_target: bool,
    pub movement_state: u8,
    /// A building that is not lifted.
    pub landed_building: bool,
}

impl BlockerState {
    pub const IDLE: Self = Self {
        can_move: true,
        at_move_target: true,
        movement_state: 0,
        landed_building: false,
    };
}

/// The mover's state.
#[derive(Clone, Copy, Debug)]
pub struct LegalUnit {
    pub position: Point,
    pub extents: Extents,
    /// Status 0x100000.
    pub ground: bool,
    /// Status 0x1000 or 0x2000 (`unit_order_is_uninterruptible`).
    pub uninterruptible: bool,
    /// Flingy flag 8.
    pub flingy_flag_8: bool,
    pub movement_direction: u8,
    pub move_target: Point,
}

/// The search's outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Legal {
    /// Not a ground unit, or not blocked: nothing happens (returns 0).
    Clear,
    /// Set the collision flag (0x40000) and return 0.
    Collision,
    /// Move to the point (step 5): free the path, set the move target or the next waypoint, a
    /// single-step path, zero the clearance rect, return 1.
    MoveTo(Point),
    /// A walled-in unwalkable region with no neighbours at all, which has no defined result and is
    /// not reproduced.
    Undefined,
}

/// Run the search. `clearance` is the mover's cached clearance rect, which the blocker branch
/// refreshes as the step test would.
pub fn find_legal_position<U: Units + ?Sized>(
    terrain: &Terrain,
    units: &mut U,
    rng: &mut Rng,
    m: &LegalUnit,
    clearance: &mut Rect,
) -> Legal {
    if !m.ground {
        return Legal::Clear;
    }
    let blocked = blocked_at(terrain, units, m.extents, m.position);
    if blocked == Blocked::Free {
        return Legal::Clear;
    }
    if m.uninterruptible || m.flingy_flag_8 {
        return Legal::Collision;
    }
    let candidate = if type_fits(terrain, m.extents, m.position) {
        match blocked {
            Blocked::Unit(b) => {
                if !rect_contains(*clearance, m.position) {
                    *clearance = clearance_rect(terrain.contours(), m.extents, m.position);
                }
                around_blocker(terrain, units, rng, m, *clearance, b)
            }
            _ => m.position,
        }
    } else {
        match in_regions(terrain, rng, m.position) {
            Some(p) => p,
            None => return Legal::Undefined,
        }
    };
    let map = MapSize::of(terrain);
    let e = m.extents;
    let x = i32::from(candidate.x).clamp(i32::from(e.left), map.width - i32::from(e.right) - 1);
    let y = i32::from(candidate.y).clamp(i32::from(e.top), map.height - i32::from(e.bottom) - 33);
    let p = Point::new(x as i16, y as i16);
    if p == m.position {
        Legal::Collision
    } else {
        Legal::MoveTo(p)
    }
}

fn same_group(terrain: &Terrain, a: Point, b: Point) -> bool {
    let r = terrain.regions();
    r.group_at(a.x as u16, a.y as u16) == r.group_at(b.x as u16, b.y as u16)
}

/// `position + (vector[dir] * length * 256) >> 16` per axis, length in pixels.
fn step(p: Point, dir: u8, length: i32) -> Point {
    step_fp8(p, dir, length << 8)
}

/// `position + (vector[dir] * length) >> 16` per axis, length in 24.8.
fn step_fp8(p: Point, dir: u8, length: i32) -> Point {
    let (vx, vy) = DIRECTION_VECTORS[usize::from(dir)];
    Point::new(
        (i32::from(p.x) + (vx.wrapping_mul(length) >> 16)) as i16,
        (i32::from(p.y) + (vy.wrapping_mul(length) >> 8 >> 8)) as i16,
    )
}

/// One draw of source 50 (`rand_between_synced`).
fn draw(rng: &mut Rng, min: i32, max: i32) -> i32 {
    rng.draw_range(min, max)
}

/// An axis-aligned segment, `(x0, y0, x1, y1)`.
type Segment = [i16; 4];

/// `clip_line_to_rect`: Cohen–Sutherland on an inclusive rect; `None` on a miss.
pub fn clip(seg: Segment, r: Rect) -> Option<Segment> {
    let code = |x: i16, y: i16| {
        let mut c = 0;
        if x < r.left {
            c |= 1;
        }
        if x > r.right {
            c |= 2;
        }
        if y > r.bottom {
            c |= 4;
        }
        if y < r.top {
            c |= 8;
        }
        c
    };
    let [mut x0, mut y0, mut x1, mut y1] = seg;
    let (mut c0, mut c1) = (code(x0, y0), code(x1, y1));
    while c0 | c1 != 0 {
        if c0 & c1 != 0 {
            return None;
        }
        let first = c0 != 0;
        let c = if first { c0 } else { c1 };
        let (ax, ay, bx, by) = (i32::from(x0), i32::from(y0), i32::from(x1), i32::from(y1));
        let (nx, ny) = if c & 8 != 0 || c & 4 != 0 {
            let edge = i32::from(if c & 8 != 0 { r.top } else { r.bottom });
            (ax + (edge - ay) * (bx - ax) / (by - ay), edge)
        } else {
            let edge = i32::from(if c & 2 != 0 { r.right } else { r.left });
            (edge, ay + (by - ay) * (edge - ax) / (bx - ax))
        };
        if first {
            (x0, y0) = (nx as i16, ny as i16);
            c0 = code(x0, y0);
        } else {
            (x1, y1) = (nx as i16, ny as i16);
            c1 = code(x1, y1);
        }
    }
    Some([x0, y0, x1, y1])
}

fn grown(b: FinderBox, e: Extents) -> Rect {
    Rect::new(
        (b.left - i32::from(e.right) - 1) as i16,
        (b.top - i32::from(e.bottom) - 1) as i16,
        (b.right + i32::from(e.left) + 1) as i16,
        (b.bottom + i32::from(e.top) + 1) as i16,
    )
}

/// `find_legal_position_around_blocking_unit`.
fn around_blocker<U: Units + ?Sized>(
    terrain: &Terrain,
    units: &mut U,
    rng: &mut Rng,
    m: &LegalUnit,
    clearance: Rect,
    blocker: Slot,
) -> Point {
    let p = m.position;
    let bs = units.blocker_state(blocker);
    let moving = bs.can_move
        && (!bs.at_move_target
            || bs.movement_state == STATE_CHECK_ILLEGAL
            || bs.movement_state == STATE_MOVE_TO_LEGAL);
    if moving {
        if draw(rng, 0, 31) < 24 {
            return p;
        }
    } else {
        let g = grown(units.finder_box(blocker), m.extents);
        let mut segs: [Option<Segment>; 4] = [
            Some([g.left, g.top, g.right, g.top]),
            Some([g.right, g.top, g.right, g.bottom]),
            Some([g.left, g.bottom, g.right, g.bottom]),
            Some([g.left, g.top, g.left, g.bottom]),
        ];
        for s in &mut segs {
            *s = s.and_then(|v| clip(v, clearance));
        }
        let e = m.extents;
        let query = Rect::new(
            g.left - e.left,
            g.top - e.top,
            g.right + e.right,
            g.bottom + e.bottom,
        );
        units.pathing_overlaps(query, &mut |_, b| {
            let r = grown(b, e);
            for s in &mut segs {
                *s = s.and_then(|v| clip(v, r));
            }
        });
        let mut best: Option<Point> = None;
        let mut best_d = 9999;
        for s in segs.iter().flatten() {
            let q = Point::new(
                p.x.clamp(s[0].min(s[2]), s[0].max(s[2])),
                p.y.clamp(s[1].min(s[3]), s[1].max(s[3])),
            );
            let d = distance(p, q);
            if d < best_d {
                best_d = d;
                best = Some(q);
            }
        }
        if let Some(q) = best
            && type_fits(terrain, m.extents, q)
            && blocked_at(terrain, units, m.extents, q) == Blocked::Free
            && same_group(terrain, p, q)
        {
            return q;
        }
    }
    let triple = !moving && bs.landed_building;
    let b = draw(rng, -3, 3);
    let c = draw(rng, 2, 4);
    let mut len = 4 * c;
    if triple {
        len *= 3;
    }
    let q = step(p, m.movement_direction.wrapping_add((16 * b) as u8), len);
    if blocked_at(terrain, units, m.extents, q) == Blocked::Free && same_group(terrain, p, q) {
        return q;
    }
    let d = distance(p, m.move_target);
    let wander = d <= 32 || draw(rng, 0, 31) >= 24;
    let q = if wander {
        let e = draw(rng, -2, 2);
        let f = draw(rng, -2, 2);
        Point::new(
            (i32::from(p.x) + 16 * e) as i16,
            (i32::from(p.y) + 16 * f) as i16,
        )
    } else {
        let g = draw(rng, -1, 1);
        let h = draw(rng, 2, 4);
        let to = xy_direction(
            i32::from(m.move_target.x) - i32::from(p.x),
            i32::from(m.move_target.y) - i32::from(p.y),
        );
        let mut len = 4 * h;
        if triple {
            len *= 3;
        }
        step(p, to.wrapping_add((16 * g) as u8), len)
    };
    match blocked_at(terrain, units, m.extents, q) {
        Blocked::Terrain => p,
        Blocked::Unit(u) if moving && !units.blocker_state(u).can_move => p,
        _ if !same_group(terrain, p, q) => p,
        _ => q,
    }
}

/// `find_nearby_legal_position_in_pathing_regions`, for a position the type does not
/// fit. `None` for the walled-in region with no neighbours (see [`Legal::Undefined`]).
fn in_regions(terrain: &Terrain, rng: &mut Rng, p: Point) -> Option<Point> {
    let regions = terrain.regions();
    let id = regions.region_at(p.x as u16, p.y as u16);
    let r = &regions.regions()[usize::from(id)];
    let centre = |n: u16| {
        let c = regions.regions()[usize::from(n)].center;
        Point::new((c[0] >> 8) as i16, (c[1] >> 8) as i16)
    };
    let dir_to = |q: Point| {
        xy_direction(
            i32::from(q.x) - i32::from(p.x),
            i32::from(q.y) - i32::from(p.y),
        )
    };
    if r.is_walkable() {
        let c = centre(id);
        let i = draw(rng, -2, 2);
        let j = draw(rng, 2, 4);
        let dir = dir_to(c).wrapping_add((16 * i) as u8);
        let len = (j << 11).min((distance(p, c) << 8) - 1);
        let q = step_fp8(p, dir, len);
        let on_map = MapSize::of(terrain).contains(q);
        return Some(if on_map && same_group(terrain, p, q) {
            q
        } else {
            p
        });
    }
    let ground = regions.ground_neighbours(id);
    if ground.is_empty() {
        // Binary reading: the range is the neighbour count minus the ignored count (region 0,
        // listed last), so region 0 is never chosen.
        let all = regions.neighbours(id);
        let n = all.len() - usize::from(regions.ignored_neighbours(id));
        let k = draw(rng, 0, n as i32 - 1);
        let &target = all[..n].get(k as usize)?;
        let c = centre(target);
        let len = distance(p, c).min(64);
        return Some(step(p, dir_to(c), len));
    }
    let mut best = None;
    let mut best_d = 0x8000;
    for &n in ground {
        let d = distance(p, centre(n));
        if d < best_d {
            best_d = d;
            best = Some(n);
        }
    }
    let best = best?;
    let a = regions.regions()[usize::from(best)].area;
    let (x, y) = (i32::from(p.x), i32::from(p.y));
    let outside = x + 32 < i32::from(a.left)
        || x - 32 >= i32::from(a.right)
        || y + 32 < i32::from(a.top)
        || y - 32 >= i32::from(a.bottom);
    if outside {
        let last = *ground.last()?;
        return Some(step(p, dir_to(centre(last)), 64));
    }
    let q = into_region(terrain, best, p);
    Some(if q == p { step(p, 0, 64) } else { q })
}

#[cfg(test)]
#[path = "legal_tests.rs"]
mod tests;
