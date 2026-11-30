//! The slide directions (spec 1.9): which way FixTerrain and FixCollision slide.

use super::Extents;
use crate::finder::FinderBox;
use crate::geom::{Point, xy_direction};

/// `circular_direction_distance`: the shorter way round between two directions.
pub fn direction_distance(a: u8, b: u8) -> u8 {
    let d = a.wrapping_sub(b);
    d.min(d.wrapping_neg())
}

/// `terrain_slide_free_direction`, for FixTerrain: `dir` is the movement direction,
/// `d` the proposed step, `x_blocked` the step test (1.8.3) on the x-only step `(d.0, 0)`. That
/// probe can refresh the clearance rect, so it is called only when the spec's rule needs it.
pub fn terrain_slide(dir: u8, d: (i16, i16), x_blocked: impl FnOnce() -> bool) -> Option<u8> {
    let q = dir >> 6;
    let x_axis = d.0 != 0 && (d.1 == 0 || x_blocked());
    let r: i16 = if x_axis {
        if d.0 >= 0 {
            [0, 0x80, -1, -1][usize::from(q)]
        } else {
            [-1, -1, 0x80, 0][usize::from(q)]
        }
    } else if d.1 < 0 {
        [0x40, -1, -1, 0xc0][usize::from(q)]
    } else {
        [-1, 0x40, 0xc0, -1][usize::from(q)]
    };
    u8::try_from(r).ok()
}

/// `slide_free_direction_for_blocking_unit` inputs.
#[derive(Clone, Copy, Debug)]
pub struct BlockerSlide {
    pub blocker_hidden: bool,
    pub movement_direction: u8,
    pub position: Point,
    pub next_waypoint: Point,
    /// The blocker's stored finder box.
    pub blocker: FinderBox,
    /// The mover's collision box.
    pub mover: FinderBox,
    pub extents: Extents,
}

/// Which side of the mover the blocker is on (spec 1.9 step 3): 0 up, 1 right, 2 down, 3 left.
pub fn blocker_side(blocker: FinderBox, mover: FinderBox) -> u8 {
    if blocker.right < mover.left {
        return 3;
    }
    if blocker.left > mover.right {
        return 1;
    }
    if blocker.bottom < mover.top {
        return 0;
    }
    if blocker.top > mover.bottom {
        return 2;
    }
    let d = [
        ((blocker.left - mover.right).abs(), 1),
        ((blocker.right - mover.left).abs(), 3),
        ((blocker.top - mover.bottom).abs(), 2),
        ((blocker.bottom - mover.top).abs(), 0),
    ];
    let mut best = d[0];
    for v in &d[1..] {
        if v.0 < best.0 {
            best = *v;
        }
    }
    best.1
}

/// The slide direction around a blocking unit, `None` for -1. `free` is the blocked test (1.8.1)
/// on a probe point, true when free.
pub fn blocker_slide(s: &BlockerSlide, mut free: impl FnMut(Point) -> bool) -> Option<u8> {
    if s.blocker_hidden {
        return None;
    }
    let to_next = xy_direction(
        i32::from(s.next_waypoint.x) - i32::from(s.position.x),
        i32::from(s.next_waypoint.y) - i32::from(s.position.y),
    );
    if direction_distance(s.movement_direction, to_next) >= 0x50 {
        return None;
    }
    let q = to_next >> 6;
    let e = s.extents;
    let b = s.blocker;
    let xl = b.left - i32::from(e.right) - 1;
    let xh = b.right + i32::from(e.left) + 1;
    let yl = b.top - i32::from(e.bottom) - 1;
    let yh = b.bottom + i32::from(e.top) + 1;
    let (mut px, mut py) = (s.mover.left, s.mover.top);
    let slide = match blocker_side(b, s.mover) {
        0 => {
            py = yh;
            match q {
                0 => Some(0x40),
                3 => Some(0xc0),
                _ => None,
            }
        }
        1 => {
            px = xl;
            match q {
                0 => Some(0),
                1 => Some(0x80),
                _ => None,
            }
        }
        2 => {
            py = yl;
            match q {
                1 => Some(0x40),
                2 => Some(0xc0),
                _ => None,
            }
        }
        _ => {
            px = xh;
            match q {
                3 => Some(0),
                2 => Some(0x80),
                _ => None,
            }
        }
    }?;
    let point = |x: i32, y: i32| Point::new(x as i16, y as i16);
    let tries: [(Point, u8); 2] = match slide {
        0 => [(point(px, yl), 0), (point(px, yh), 0x80)],
        0x80 => [(point(px, yh), 0x80), (point(px, yl), 0)],
        0x40 => [(point(xh, py), 0x40), (point(xl, py), 0xc0)],
        _ => [(point(xl, py), 0xc0), (point(xh, py), 0x40)],
    };
    tries.into_iter().find(|&(p, _)| free(p)).map(|(_, d)| d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terrain_slide_table() {
        // Blocked x, moving right, quadrant 0: 0; quadrant 2: none.
        assert_eq!(terrain_slide(0x10, (2, 0), || unreachable!()), Some(0));
        assert_eq!(terrain_slide(0x90, (2, 0), || unreachable!()), None);
        // Both axes moving: the x probe decides.
        assert_eq!(terrain_slide(0x50, (2, 2), || true), Some(0x80));
        assert_eq!(terrain_slide(0x50, (2, 2), || false), Some(0x40));
        assert_eq!(terrain_slide(0xd0, (0, -2), || unreachable!()), Some(0xc0));
        assert_eq!(terrain_slide(0xd0, (-2, 0), || unreachable!()), Some(0));
    }

    #[test]
    fn side_prefers_separation_then_the_smallest_gap() {
        let m = FinderBox {
            left: 100,
            top: 100,
            right: 120,
            bottom: 120,
        };
        let b = |l, t, r, bo| FinderBox {
            left: l,
            top: t,
            right: r,
            bottom: bo,
        };
        assert_eq!(blocker_side(b(80, 100, 99, 120), m), 3);
        assert_eq!(blocker_side(b(121, 100, 140, 120), m), 1);
        assert_eq!(blocker_side(b(100, 80, 120, 99), m), 0);
        // Overlapping: right gap |110 - 120| = 10 beats down |118 - 120| = 2? No: down wins.
        assert_eq!(blocker_side(b(110, 118, 130, 140), m), 2);
        // Ties keep the earlier (right before left).
        assert_eq!(blocker_side(b(100, 50, 120, 200), m), 1);
    }

    #[test]
    fn blocker_slide_probes_in_order() {
        let e = Extents::new(10, 10, 10, 10);
        let s = BlockerSlide {
            blocker_hidden: false,
            movement_direction: 0x40,
            position: Point::new(100, 100),
            next_waypoint: Point::new(150, 101),
            blocker: FinderBox {
                left: 111,
                top: 80,
                right: 130,
                bottom: 120,
            },
            mover: e.box_at(Point::new(100, 100)),
            extents: e,
        };
        // Blocker to the right, heading in quadrant 1: slide 0x80 tries y = yh first.
        let mut seen = Vec::new();
        assert_eq!(
            blocker_slide(&s, |p| {
                seen.push(p);
                false
            }),
            None
        );
        assert_eq!(seen, [Point::new(100, 131), Point::new(100, 69)]);
        assert_eq!(blocker_slide(&s, |p| p.y == 69), Some(0));
        let mut away = s;
        away.movement_direction = 0xc0;
        assert_eq!(blocker_slide(&away, |_| true), None);
    }
}
