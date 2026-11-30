use super::*;
use crate::path::testmap::{self, TestUnits};

const SCV: Extents = Extents::new(11, 11, 11, 11);

fn mover() -> Mover {
    Mover {
        extents: SCV,
        move_target_unit: None,
    }
}

#[test]
fn spiral_visits_rings_side_by_side() {
    let mut seen = Vec::new();
    spiral((0, 0), 1, 4, |x, y| {
        seen.push((x, y));
        false
    });
    assert_eq!(
        seen,
        [
            (0, 0),
            (0, 0),
            (0, 0),
            (0, 0),
            (-1, -1),
            (0, -1),
            (1, -1),
            (1, -1),
            (1, 0),
            (1, 1),
            (1, 1),
            (0, 1),
            (-1, 1),
            (-1, 1),
            (-1, 0),
            (-1, -1),
        ]
    );
}

#[test]
fn nudge_leaves_an_unwalkable_tile() {
    let t = testmap::map(&[
        "........", "........", "...#....", "........", "........", "########",
    ]);
    // Centre of the blocked tile (3, 2).
    let p = nudge(&t, SCV, Point::new(112, 80)).unwrap();
    assert_ne!(p, Point::new(112, 80));
    let b = SCV.box_at(p);
    for ty in b.top / 32..=b.bottom / 32 {
        for tx in b.left / 32..=b.right / 32 {
            assert!(!(tx == 3 && ty == 2), "{p:?} still over the wall");
        }
    }
    // Already fine: the first test passes at the point itself.
    assert_eq!(nudge(&t, SCV, Point::new(40, 40)), Some(Point::new(40, 40)));
}

#[test]
fn into_region_finds_the_nearest_tile_of_the_region() {
    let t = testmap::open(16, 12);
    let r = t.regions();
    let region = r.region_at(40, 40);
    let p = into_region(&t, region, Point::new(500, 340));
    assert_eq!(r.region_at(p.x as u16, p.y as u16), region);
    assert_eq!((p.x % 32, p.y % 32), (16, 16));
}

#[test]
fn far_target_builds_toward_the_region_after_next() {
    let t = testmap::open(64, 40);
    let mut u = TestUnits::default();
    let mut s = Searcher::new(&t);
    let rs = s
        .calculate(
            &t,
            &mut u,
            &mover(),
            Point::new(40, 40),
            Point::new(1900, 1100),
        )
        .unwrap();
    assert!(rs.route.count > 3, "{:?}", rs.route.as_slice());
    assert!(rs.waypoint_count > 0);
    assert_eq!(rs.route.cursor, 0);
    assert!(!rs.reached && !rs.stuck);
    assert_eq!(rs.endpoint, Point::new(1900, 1100));
}

#[test]
fn near_target_is_reached() {
    let t = testmap::open(16, 12);
    let mut u = TestUnits::default();
    let mut s = Searcher::new(&t);
    let rs = s
        .calculate(
            &t,
            &mut u,
            &mover(),
            Point::new(40, 40),
            Point::new(300, 200),
        )
        .unwrap();
    assert!(rs.reached);
    assert_eq!(*rs.waypoints().last().unwrap(), Point::new(300, 200));
    assert_eq!(rs.endpoint, Point::new(300, 200));
}

#[test]
fn start_on_the_target_unit_border_is_one_waypoint() {
    let t = testmap::open(16, 12);
    let mut u = TestUnits::at(&[(Point::new(100, 100), Extents::new(10, 10, 10, 10))]);
    let mut s = Searcher::new(&t);
    let m = Mover {
        extents: SCV,
        move_target_unit: Some(Slot::new(0)),
    };
    // Grown box left edge: 90 - 11 - 1 = 78.
    let rs = s
        .calculate(&t, &mut u, &m, Point::new(78, 100), Point::new(100, 100))
        .unwrap();
    assert_eq!(rs.waypoints(), &[Point::new(78, 100)]);
    assert!(rs.reached && !rs.stuck);
}

#[test]
fn recalculate_refuses_when_already_at_the_endpoint() {
    let t = testmap::open(16, 12);
    let mut u = TestUnits::default();
    let mut s = Searcher::new(&t);
    let mut rs = RouteSearch::new(Point::new(40, 40), Point::new(40, 40));
    assert!(!s.recalculate(&t, &mut u, &mover(), &mut rs));
}
