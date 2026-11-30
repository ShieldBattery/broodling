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
