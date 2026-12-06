//! Terrain tests at run time (spec 1.8): is a point blocked, the clearance rect cache, the
//! segment test and the step test movement runs every frame.

use super::{Extents, MapSize, Units};
use crate::finder::Rect;
use crate::geom::Point;
use crate::list::Slot;
use crate::terrain::{ChunkEntry, Contour, Contours, Terrain};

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

/// An expanded edge's `pos`, `from` and `to`.
type Expanded = (i32, i32, i32);

/// An edge with the mover's inner offsets: `pos + o[side]`, `from + o[flags & 3]`,
/// `to + o[(flags >> 2) & 3]`.
fn expanded(o: &[i32; 4], side: usize, c: &Contour) -> Expanded {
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
///
/// The scan ahead visits only edges that can meet the starting box ([`SideWalk`]); any other
/// edge it would pass is either one that never meets or one beyond the box, after which every
/// later edge is beyond it too.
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
    // The first `pos` each side walks from: sides 0 and 3 walk down from the last edge at or
    // below it, 1 and 2 up from the first at or above it.
    let keys = [y - o[0], x - o[1], y - o[2], x - o[3]];
    let start: [Option<usize>; 4] = [
        sides[0]
            .partition_point(|c| i32::from(c.pos) <= keys[0])
            .checked_sub(1),
        Some(sides[1].partition_point(|c| i32::from(c.pos) < keys[1])),
        Some(sides[2].partition_point(|c| i32::from(c.pos) < keys[2])),
        sides[3]
            .partition_point(|c| i32::from(c.pos) <= keys[3])
            .checked_sub(1),
    ];
    let mut walks: [SideWalk; 4] =
        std::array::from_fn(|s| SideWalk::new(contours, s, &o, b, keys[s], start[s]));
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
    // A side's next edge that meets the box: its round (offset from the side's first edge) and
    // its expanded `pos`, `from`, `to`; `None` once the side is past the box.
    let mut next = |s: usize, b: &[i32; 4]| -> Option<(usize, Expanded)> {
        let first = start[s]?;
        loop {
            let i = walks[s].next()?;
            let e = expanded(&o, s, &sides[s][i]);
            if past(s, e.0, b) {
                return None;
            }
            if meets(s, e.1, e.2, b) {
                return Some((first.abs_diff(i), e));
            }
        }
    };
    let mut due: [Option<(usize, Expanded)>; 4] = [None; 4];
    for (s, d) in due.iter_mut().enumerate() {
        *d = next(s, &b);
    }
    loop {
        // The earliest due edge, round first, then side.
        let mut pick: Option<(usize, usize)> = None;
        for (s, d) in due.iter().enumerate() {
            if let Some((r, _)) = *d
                && pick.is_none_or(|(pr, _)| r < pr)
            {
                pick = Some((r, s));
            }
        }
        let Some((_, s)) = pick else { break };
        let Some((_, (pos, from, to))) = due[s] else {
            break;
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
        due[s] = next(s, &b);
    }
    Rect::new(b[0] as i16, b[1] as i16, b[2] as i16, b[3] as i16)
}

/// One side's edges for the clearance rect's walk, as array indices in walk order from its first
/// edge: every edge, or only those that can meet the starting box on the other axis. Those are
/// the union of the contour chunk lists (pathfinding.md 7) of the two 128-wide windows that make
/// up the box's 257-pixel span, each list in array order.
enum SideWalk<'a> {
    /// The next index, and the walk's direction.
    All {
        next: Option<usize>,
        len: usize,
        up: bool,
    },
    /// Two lists cut to the walk's part, with how many of each are taken; a down walk takes
    /// from the lists' ends.
    Lists {
        lists: [&'a [ChunkEntry]; 2],
        taken: [usize; 2],
        up: bool,
    },
}

impl<'a> SideWalk<'a> {
    fn new(
        contours: &'a Contours,
        s: usize,
        o: &[i32; 4],
        b: [i32; 4],
        key: i32,
        start: Option<usize>,
    ) -> Self {
        let up = s == 1 || s == 2;
        let len = contours.side(s).len();
        let all = Self::All {
            next: start,
            len,
            up,
        };
        let lo = if s.is_multiple_of(2) { b[0] } else { b[1] };
        let chunks = contours.chunks();
        let mut lists = [&[][..]; 2];
        for (k, list) in lists.iter_mut().enumerate() {
            let w = lo + 128 * k as i32;
            // Up walks take the entries at or above `key`, down walks those at or below.
            let Some((whole, at)) = chunks.near_split(s, w, w + 128, o, key + i32::from(!up))
            else {
                return all;
            };
            *list = if up { &whole[at..] } else { &whole[..at] };
        }
        Self::Lists {
            lists,
            taken: [0; 2],
            up,
        }
    }

    fn next(&mut self) -> Option<usize> {
        match self {
            Self::All { next, len, up } => {
                let i = (*next).filter(|&i| i < *len)?;
                *next = if *up { Some(i + 1) } else { i.checked_sub(1) };
                Some(i)
            }
            Self::Lists { lists, taken, up } => {
                let up = *up;
                let peek = |l: &[ChunkEntry], t: usize| {
                    (t < l.len()).then(|| l[if up { t } else { l.len() - 1 - t }].index)
                };
                let heads = [peek(lists[0], taken[0]), peek(lists[1], taken[1])];
                let i = match (heads[0], heads[1]) {
                    (None, None) => return None,
                    (Some(a), None) => a,
                    (None, Some(c)) => c,
                    (Some(a), Some(c)) => {
                        if up {
                            a.min(c)
                        } else {
                            a.max(c)
                        }
                    }
                };
                for (t, h) in taken.iter_mut().zip(heads) {
                    if h == Some(i) {
                        *t += 1;
                    }
                }
                Some(usize::from(i))
            }
        }
    }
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
