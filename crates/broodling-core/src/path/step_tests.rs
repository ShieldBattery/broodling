use super::*;
use crate::path::testmap::{self, TestUnits};
use proptest::prelude::*;

const SCV: Extents = Extents::new(11, 11, 11, 11);

fn walled() -> Terrain {
    testmap::map(&[
        "................",
        "................",
        "....#######.....",
        "....#######.....",
        "................",
        ".........#......",
        "................",
        "......^^^.......",
        "................",
        "################",
    ])
}

/// Spec 1.8.2 written out literally, against which `Contours::box_is_clear` is checked.
fn box_clear_literal(c: &Contours, x: i32, y: i32, e: Extents) -> bool {
    let (l, t, r, b) = (
        x - i32::from(e.left),
        y - i32::from(e.top),
        x + i32::from(e.right),
        y + i32::from(e.bottom),
    );
    let hit = |s: usize, lo: i32, hi: i32, a: i32, z: i32| {
        c.side(s).iter().any(|k| {
            let p = i32::from(k.pos);
            lo <= p && p <= hi && i32::from(k.from) <= z && i32::from(k.to) >= a
        })
    };
    !(hit(0, t, y - 1, l, r)
        || hit(1, x + 1, r, t, b)
        || hit(2, y + 1, b, l, r)
        || hit(3, l, x - 1, t, b))
}

/// The game's walk for the clearance rect written out edge by edge, every edge of each side in
/// turn, against which [`clearance_rect`] is checked.
fn clearance_rect_walk(contours: &Contours, extents: Extents, p: Point) -> Rect {
    let o = extents.inner();
    let (x, y) = (i32::from(p.x), i32::from(p.y));
    let (mut left, mut top, mut right, mut bottom) = (x - 128, y - 128, x + 128, y + 128);
    let sides = [
        contours.side(0),
        contours.side(1),
        contours.side(2),
        contours.side(3),
    ];
    // Cursors: sides 0 and 3 walk down (next index is cursor - 1), 1 and 2 walk up.
    let mut cur: [Option<usize>; 4] = [
        sides[0]
            .partition_point(|c| i32::from(c.pos) <= y - o[0])
            .checked_sub(1),
        Some(sides[1].partition_point(|c| i32::from(c.pos) < x - o[1])),
        Some(sides[2].partition_point(|c| i32::from(c.pos) < y - o[2])),
        sides[3]
            .partition_point(|c| i32::from(c.pos) <= x - o[3])
            .checked_sub(1),
    ];
    loop {
        let mut live = false;
        for s in 0..4 {
            let Some(i) = cur[s] else { continue };
            let Some(c) = sides[s].get(i) else {
                cur[s] = None;
                continue;
            };
            let (pos, from, to) = expanded(&o, s, c);
            let past = match s {
                0 => pos < top,
                1 => pos > right,
                2 => pos > bottom,
                _ => pos < left,
            };
            if past {
                cur[s] = None;
                continue;
            }
            live = true;
            cur[s] = if s == 0 || s == 3 {
                i.checked_sub(1)
            } else {
                Some(i + 1)
            };
            let meets = if s % 2 == 0 {
                from <= right && to >= left
            } else {
                from <= bottom && to >= top
            };
            if !meets {
                continue;
            }
            match s {
                0 => {
                    if x < from && y - pos < from - x {
                        right = from - 1;
                    } else if x > to && y - pos < x - to {
                        left = to + 1;
                    } else {
                        top = pos + 1;
                    }
                }
                1 => {
                    if y < from && pos - x < from - y {
                        bottom = from - 1;
                    } else if y > to && pos - x < y - to {
                        top = to + 1;
                    } else {
                        right = pos - 1;
                    }
                }
                2 => {
                    if x < from && pos - y < from - x {
                        right = from - 1;
                    } else if x > to && pos - y < x - to {
                        left = to + 1;
                    } else {
                        bottom = pos - 1;
                    }
                }
                _ => {
                    if y < from && x - pos < from - y {
                        bottom = from - 1;
                    } else if y > to && x - pos < y - to {
                        top = to + 1;
                    } else {
                        left = pos + 1;
                    }
                }
            }
        }
        if !live {
            break;
        }
    }
    Rect::new(left as i16, top as i16, right as i16, bottom as i16)
}

/// A random map of `w` x `h` tiles, each low, high, unwalkable or half walkable.
fn random_map(w: usize, cells: &[u8]) -> Terrain {
    let rows: Vec<String> = cells
        .chunks(w)
        .map(|r| {
            r.iter()
                .map(|&c| ['.', '.', '^', '#', 'h'][usize::from(c % 5)])
                .collect()
        })
        .collect();
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    testmap::map(&rows)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn clearance_rect_matches_the_walk(
        cells in proptest::collection::vec(0u8..5, 24 * 16),
        l in 0i16..48, t in 0i16..48, r in 0i16..48, b in 0i16..48,
    ) {
        let tm = random_map(24, &cells);
        let c = tm.contours();
        let e = Extents::new(l, t, r, b);
        for y in (-40i16..16 * 32 + 40).step_by(7) {
            for x in (-40i16..24 * 32 + 40).step_by(5) {
                let p = Point::new(x, y);
                prop_assert_eq!(clearance_rect(c, e, p), clearance_rect_walk(c, e, p), "{:?}", p);
            }
        }
    }

    /// With unit types' own extents, which the contour chunk lists cover, on a wider map so the
    /// box's span lies inside it.
    #[test]
    fn clearance_rect_matches_the_walk_for_unit_types(
        cells in proptest::collection::vec(0u8..5, 40 * 24),
        unit in 0usize..broodling_rules::generated::units::BOUNDS.len(),
    ) {
        let tm = random_map(40, &cells);
        let c = tm.contours();
        let [l, t, r, b] = broodling_rules::generated::units::BOUNDS[unit];
        let e = Extents::new(l, t, r, b);
        for y in (-40i16..24 * 32 + 40).step_by(9) {
            for x in (-40i16..40 * 32 + 40).step_by(7) {
                let p = Point::new(x, y);
                prop_assert_eq!(clearance_rect(c, e, p), clearance_rect_walk(c, e, p), "{:?}", p);
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]
    #[test]
    fn box_is_clear_matches_spec_1_8_2(x in 0i16..512, y in 0i16..300, l in 0i16..20, r in 0i16..20, t in 0i16..20, b in 0i16..20) {
        let tm = walled();
        let e = Extents::new(l, t, r, b);
        prop_assert_eq!(
            tm.contours().box_is_clear(x, y, e.as_array()),
            box_clear_literal(tm.contours(), i32::from(x), i32::from(y), e)
        );
    }

    #[test]
    fn every_point_in_the_clearance_rect_is_clear(x in 20i16..490, y in 20i16..260, dx in -128i16..=128, dy in -128i16..=128) {
        let tm = walled();
        let p = Point::new(x, y);
        prop_assume!(type_fits(&tm, SCV, p));
        let r = clearance_rect(tm.contours(), SCV, p);
        prop_assert!(rect_contains(r, p), "{:?} not in {:?}", p, r);
        let q = Point::new(x + dx, y + dy);
        if rect_contains(r, q) {
            prop_assert!(tm.contours().box_is_clear(q.x, q.y, SCV.as_array()), "{:?} in {:?} from {:?}", q, r, p);
        }
    }
}

#[test]
fn segment_test_blocks_across_a_wall_only() {
    let t = walled();
    let c = t.contours();
    // Straight down through the wall at rows 2 and 3.
    assert!(!segment_is_clear(
        c,
        SCV,
        Point::new(200, 40),
        Point::new(200, 140)
    ));
    // Alongside it, in the open.
    assert!(segment_is_clear(
        c,
        SCV,
        Point::new(40, 40),
        Point::new(40, 140)
    ));
    assert!(segment_is_clear(
        c,
        SCV,
        Point::new(40, 40),
        Point::new(100, 40)
    ));
    // Sideways into it.
    assert!(!segment_is_clear(
        c,
        SCV,
        Point::new(100, 80),
        Point::new(200, 80)
    ));
}

#[test]
fn step_test_answers_from_a_stale_rect() {
    let t = walled();
    let c = t.contours();
    let p = Point::new(200, 40);
    let mut rect = Rect::new(0, 0, 0, 0);
    // Outside the cache: recomputed, then the segment test blocks the step into the wall.
    assert!(step_blocked(c, SCV, &mut rect, p, (0, 60)));
    assert_eq!(rect, clearance_rect(c, SCV, p));
    // A cache that (wrongly) spans the wall says free and is not refreshed.
    let mut stale = Rect::new(0, 0, 500, 300);
    assert!(!step_blocked(c, SCV, &mut stale, p, (0, 60)));
    assert_eq!(stale, Rect::new(0, 0, 500, 300));
}

#[test]
fn blocked_reports_bounds_units_by_size_and_terrain() {
    let t = walled();
    let mut u = TestUnits::at(&[
        (Point::new(300, 200), Extents::new(5, 5, 5, 5)),
        (Point::new(310, 200), Extents::new(16, 16, 16, 16)),
        (Point::new(320, 200), Extents::new(16, 16, 16, 16)),
    ]);
    assert_eq!(
        blocked_at(&t, &mut u, SCV, Point::new(5, 100)),
        Blocked::Terrain
    );
    // The larger box wins; of two equal, the earlier in query order.
    assert_eq!(
        blocked_at(&t, &mut u, SCV, Point::new(300, 200)),
        Blocked::Unit(Slot::new(1))
    );
    assert_eq!(
        blocked_at(&t, &mut u, SCV, Point::new(200, 80)),
        Blocked::Terrain
    );
    assert_eq!(
        blocked_at(&t, &mut u, SCV, Point::new(40, 40)),
        Blocked::Free
    );
}

#[test]
fn air_step_only_checks_the_map() {
    let map = MapSize {
        width: 512,
        height: 320,
    };
    assert!(!step_blocked_air(map, SCV, Point::new(200, 80), (0, 10)));
    assert!(step_blocked_air(map, SCV, Point::new(12, 80), (-2, 0)));
}
