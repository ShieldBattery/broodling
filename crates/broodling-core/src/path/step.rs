//! Terrain tests at run time (spec 1.8): is a point blocked, the clearance rect cache, the
//! segment test and the step test movement runs every frame.

use super::{Extents, MapSize, Units};
use crate::finder::Rect;
use crate::geom::Point;
use crate::list::Slot;
use crate::terrain::{Contour, Contours, Terrain};

/// What blocks a point (spec 1.8.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked {
    Free,
    /// Off the map or the terrain does not fit (-1 in the game).
    Terrain,
    Unit(Slot),
}

/// `unit_type_can_fit_at_position` (placement.md 1.1): bounds, point walkability, contour
/// clearance.
pub fn type_fits(terrain: &Terrain, extents: Extents, p: Point) -> bool {
    let map = MapSize::of(terrain);
    let (x, y) = (i32::from(p.x), i32::from(p.y));
    let e = extents;
    if x < i32::from(e.left)
        || x + i32::from(e.right) >= map.width
        || y < i32::from(e.top)
        || y + i32::from(e.bottom) >= map.height
    {
        return false;
    }
    terrain.is_walkable(p.x as u16, p.y as u16)
        && terrain.contours().box_is_clear(p.x, p.y, e.as_array())
}

/// `find_blocking_unit_or_terrain_at_position`: the mover's box at `p` must be on
/// the map; then the largest unit blocking movement whose stored box overlaps it; then the
/// terrain fit.
pub fn blocked_at<U: Units + ?Sized>(
    terrain: &Terrain,
    units: &mut U,
    extents: Extents,
    p: Point,
) -> Blocked {
    let map = MapSize::of(terrain);
    let b = extents.box_at(p);
    if b.left < 0 || b.right >= map.width || b.top < 0 || b.bottom >= map.height {
        return Blocked::Terrain;
    }
    let rect = Rect::new(b.left as i16, b.top as i16, b.right as i16, b.bottom as i16);
    let mut best: Option<(Slot, i32)> = None;
    units.area_blockers(rect, &mut |u, ub, e| {
        if ub.left > b.right || ub.right < b.left || ub.top > b.bottom || ub.bottom < b.top {
            return;
        }
        // `unit_collision_width * unit_collision_height` of the unit's type, strict `>` from 0.
        //
        let area = (i32::from(e.left) + i32::from(e.right) + 1)
            * (i32::from(e.top) + i32::from(e.bottom) + 1);
        if best.is_none_or(|(_, a)| area > a) {
            best = Some((u, area));
        }
    });
    match best {
        Some((u, _)) => Blocked::Unit(u),
        None if type_fits(terrain, extents, p) => Blocked::Free,
        None => Blocked::Terrain,
    }
}

/// An edge with the mover's inner offsets: `pos + o[side]`, `from + o[flags & 3]`,
/// `to + o[(flags >> 2) & 3]`.
fn expanded(o: &[i32; 4], side: usize, c: &Contour) -> (i32, i32, i32) {
    (
        i32::from(c.pos) + o[side],
        i32::from(c.from) + o[usize::from(c.flags & 3)],
        i32::from(c.to) + o[usize::from((c.flags >> 2) & 3)],
    )
}

/// Whether `p` lies inside a rect, all edges inclusive.
pub fn rect_contains(r: Rect, p: Point) -> bool {
    r.left <= p.x && p.x <= r.right && r.top <= p.y && p.y <= r.bottom
}

/// `calculate_dynamic_pathing_clearance_rect` (spec 1.8.3): the box around `p` the
/// mover can step anywhere in without crossing a contour.
///
/// The game walks the four sides in rounds, one edge of each side per round in side order, from
/// the edges nearest `p` outward. An edge that overlaps the box (`meets`) shrinks it; a side ends
/// at its first edge beyond the box (`past`). Only edges that meet change anything, and since the
/// box only ever shrinks, an edge that does not meet the box when it is reached never will, and
/// one beyond it stays beyond (edges further along a side lie further out). So each side is
/// scanned ahead to its next edge that meets the box as it stands, and those edges are handled in
/// the game's order, round then side, each tested again against the box at its turn: the same
/// box as walking every edge.
pub fn clearance_rect(contours: &Contours, extents: Extents, p: Point) -> Rect {
    let o = extents.inner();
    let (x, y) = (i32::from(p.x), i32::from(p.y));
    // left, top, right, bottom.
    let mut b = [x - 128, y - 128, x + 128, y + 128];
    let sides = [
        contours.side(0),
        contours.side(1),
        contours.side(2),
        contours.side(3),
    ];
    // Where each side's walk starts: sides 0 and 3 walk down (index start - round), 1 and 2 up.
    let start: [Option<usize>; 4] = [
        sides[0]
            .partition_point(|c| i32::from(c.pos) <= y - o[0])
            .checked_sub(1),
        Some(sides[1].partition_point(|c| i32::from(c.pos) < x - o[1])),
        Some(sides[2].partition_point(|c| i32::from(c.pos) < y - o[2])),
        sides[3]
            .partition_point(|c| i32::from(c.pos) <= x - o[3])
            .checked_sub(1),
    ];
    let edge = |s: usize, round: usize| -> Option<(i32, i32, i32)> {
        let i = start[s]?;
        let i = if s == 0 || s == 3 {
            i.checked_sub(round)?
        } else {
            i + round
        };
        sides[s].get(i).map(|c| expanded(&o, s, c))
    };
    let past = |s: usize, pos: i32, b: &[i32; 4]| match s {
        0 => pos < b[1],
        1 => pos > b[2],
        2 => pos > b[3],
        _ => pos < b[0],
    };
    let meets = |s: usize, from: i32, to: i32, b: &[i32; 4]| {
        if s == 0 || s == 2 {
            from <= b[2] && to >= b[0]
        } else {
            from <= b[3] && to >= b[1]
        }
    };
    // The round of a side's next edge that meets the box, from `round` on.
    let next = |s: usize, mut round: usize, b: &[i32; 4]| -> Option<usize> {
        loop {
            let (pos, from, to) = edge(s, round)?;
            if past(s, pos, b) {
                return None;
            }
            if meets(s, from, to, b) {
                return Some(round);
            }
            round += 1;
        }
    };
    let mut due: [Option<usize>; 4] = [0, 1, 2, 3].map(|s| next(s, 0, &b));
    loop {
        // The earliest due edge, round first, then side.
        let mut pick: Option<(usize, usize)> = None;
        for (s, d) in due.iter().enumerate() {
            if let Some(r) = *d
                && pick.is_none_or(|(pr, _)| r < pr)
            {
                pick = Some((r, s));
            }
        }
        let Some((round, s)) = pick else { break };
        let Some((pos, from, to)) = edge(s, round) else {
            due[s] = None;
            continue;
        };
        if past(s, pos, &b) {
            due[s] = None;
            continue;
        }
        if meets(s, from, to, &b) {
            let [left, top, right, bottom] = &mut b;
            match s {
                0 => {
                    if x < from && y - pos < from - x {
                        *right = from - 1;
                    } else if x > to && y - pos < x - to {
                        *left = to + 1;
                    } else {
                        *top = pos + 1;
                    }
                }
                1 => {
                    if y < from && pos - x < from - y {
                        *bottom = from - 1;
                    } else if y > to && pos - x < y - to {
                        *top = to + 1;
                    } else {
                        *right = pos - 1;
                    }
                }
                2 => {
                    if x < from && pos - y < from - x {
                        *right = from - 1;
                    } else if x > to && pos - y < x - to {
                        *left = to + 1;
                    } else {
                        *bottom = pos - 1;
                    }
                }
                _ => {
                    if y < from && x - pos < from - y {
                        *bottom = from - 1;
                    } else if y > to && x - pos < y - to {
                        *top = to + 1;
                    } else {
                        *left = pos + 1;
                    }
                }
            }
        }
        due[s] = next(s, round + 1, &b);
    }
    Rect::new(b[0] as i16, b[1] as i16, b[2] as i16, b[3] as i16)
}

/// `dynamic_pathing_segment_is_clear`: whether the mover can go from `p` to `e`
/// without an expanded contour edge in the way.
pub fn segment_is_clear(contours: &Contours, extents: Extents, p: Point, e: Point) -> bool {
    let o = extents.inner();
    let (px, py, ex, ey) = (
        i32::from(p.x),
        i32::from(p.y),
        i32::from(e.x),
        i32::from(e.y),
    );
    let (xmin, xmax, ymin, ymax) = (px.min(ex), px.max(ex), py.min(ey), py.max(ey));
    // An edge meeting the span blocks unless it is convex at both ends and strictly inside it.
    // On the x sides (1 and 3) the game's first test is `from < hi && to > lo`,
    // where the y sides have `from < lo && to > hi`: any strict overlap blocks there, so the
    // exemption is reachable only for an edge that just touches the span.
    let blocks = |(_, from, to): (i32, i32, i32), flags: u8, lo: i32, hi: i32, x_side: bool| {
        if from > hi || to < lo {
            return false;
        }
        if x_side && from < hi && to > lo {
            return true;
        }
        !(flags & 0x30 == 0x30 && from > lo && to < hi)
    };
    let down = |s: usize, key: i32, stop: i32, lo: i32, hi: i32| {
        let a = contours.side(s);
        let end = a.partition_point(|c| i32::from(c.pos) <= key);
        a[..end]
            .iter()
            .rev()
            .map(|c| (expanded(&o, s, c), c.flags))
            .take_while(|&((pos, _, _), _)| pos >= stop)
            .any(|(v, f)| blocks(v, f, lo, hi, s % 2 == 1))
    };
    let up = |s: usize, key: i32, stop: i32, lo: i32, hi: i32| {
        let a = contours.side(s);
        let start = a.partition_point(|c| i32::from(c.pos) < key);
        a[start..]
            .iter()
            .map(|c| (expanded(&o, s, c), c.flags))
            .take_while(|&((pos, _, _), _)| pos <= stop)
            .any(|(v, f)| blocks(v, f, lo, hi, s % 2 == 1))
    };
    if ey < py && down(0, py - o[0], ey, xmin, xmax) {
        return false;
    }
    if ey > py && up(2, py - o[2], ey, xmin, xmax) {
        return false;
    }
    if ex < px && down(3, px - o[3], ex, ymin, ymax) {
        return false;
    }
    if ex > px && up(1, px - o[1], ex, ymin, ymax) {
        return false;
    }
    true
}

/// `unit_pathing_blocks_movement_delta` for a ground mover (spec 1.8.3): whether the
/// step `d` from `p` is blocked by terrain, refreshing the cached clearance rect when the end
/// point leaves it.
pub fn step_blocked(
    contours: &Contours,
    extents: Extents,
    clearance: &mut Rect,
    p: Point,
    d: (i16, i16),
) -> bool {
    let e = Point::new(p.x.wrapping_add(d.0), p.y.wrapping_add(d.1));
    if rect_contains(*clearance, e) {
        return false;
    }
    *clearance = clearance_rect(contours, extents, p);
    if rect_contains(*clearance, e) {
        return false;
    }
    !segment_is_clear(contours, extents, p, e)
}

/// The step test for a non-ground mover: only its box must stay on the map.
pub fn step_blocked_air(map: MapSize, extents: Extents, p: Point, d: (i16, i16)) -> bool {
    let b = extents.box_at(Point::new(p.x.wrapping_add(d.0), p.y.wrapping_add(d.1)));
    !(b.left >= 0 && b.right < map.width && b.top >= 0 && b.bottom < map.height)
}

#[cfg(test)]
#[path = "step_tests.rs"]
mod tests;
