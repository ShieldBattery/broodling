use super::*;
use crate::path::testmap::{self, TestUnits};

fn unit(pos: (i16, i16)) -> PathUnit {
    PathUnit {
        position: Point::new(pos.0, pos.1),
        extents: Extents::new(11, 11, 11, 11),
        ground: true,
        path: None,
        move_target: Point::new(pos.0, pos.1),
        move_target_unit: None,
        next_waypoint: Point::new(pos.0, pos.1),
        facing_target: Point::new(pos.0, pos.1),
        flingy_flags: 0,
        movement_control: 0,
        movement_direction: 0,
        target_direction: 0,
        immovable: false,
        halt_distance: 0,
    }
}

#[test]
fn trim_matches_the_record_arithmetic() {
    assert_eq!(trim(10, 26), (10, 26));
    // (29 + 20) * 2 + 35 = 133 -> 132 > 128.
    assert_eq!(trim(10, 29), (10, 28));
    assert_eq!(trim(30, 5), (23, 1));
    assert_eq!(trim(24, 1), (23, 1));
    assert_eq!(trim(1, 50), (1, 46));
}

#[test]
fn keep_test_rules_in_order() {
    let t = testmap::open(16, 12);
    let mut pool = PathPool::new();
    let mut u = unit((100, 100));
    assert!(!can_keep_waypoint(&t, &pool, &u), "no path");
    let id = pool
        .single_step(None, u.position, Point::new(110, 100))
        .unwrap();
    u.path = Some(id);
    u.move_target = Point::new(300, 300);
    // d = 10, direction distance 0: 20 >= 0 keeps.
    assert!(can_keep_waypoint(&t, &pool, &u));
    u.movement_direction = 0;
    u.target_direction = 0x80;
    // 20 < 128; the one waypoint is the last; the stale region word decides.
    let here = t.regions().region_at(100, 100);
    pool.get_mut(id).route[2] = here;
    assert!(!can_keep_waypoint(&t, &pool, &u));
    pool.get_mut(id).route[2] = here + 1;
    assert!(can_keep_waypoint(&t, &pool, &u));
    // The next waypoint being the move target keeps, being the position does not.
    u.move_target = Point::new(110, 100);
    pool.get_mut(id).route[2] = here;
    assert!(can_keep_waypoint(&t, &pool, &u));
    u.position = Point::new(110, 100);
    assert!(!can_keep_waypoint(&t, &pool, &u));
}

#[test]
fn non_ground_units_take_a_single_step_path() {
    let t = testmap::open(16, 12);
    let mut pool = PathPool::new();
    let mut s = Searcher::new(&t);
    let mut units = TestUnits::default();
    let mut u = unit((100, 100));
    u.ground = false;
    let mut set = None;
    assert!(make_path(
        &mut s,
        &t,
        &mut units,
        &mut pool,
        &mut u,
        Point::new(300, 200),
        None,
        5,
        |_, _, p| set = Some(p)
    ));
    assert_eq!(set, Some(Point::new(300, 200)));
    let r = pool.get(u.path.unwrap());
    assert_eq!(
        (r.waypoint_count, r.region_count, r.total_regions),
        (1, 1, 1)
    );
    assert_eq!(r.start_frame, 0, "the start frame is not written");
    assert_eq!(r.next, Point::new(300, 200));
}

#[test]
fn ground_paths_are_stored_and_advanced() {
    let t = testmap::open(48, 32);
    let mut pool = PathPool::new();
    let mut s = Searcher::new(&t);
    let mut units = TestUnits::default();
    let mut u = unit((40, 40));
    u.move_target = Point::new(1400, 900);
    let target = u.move_target;
    assert!(make_path(
        &mut s,
        &t,
        &mut units,
        &mut pool,
        &mut u,
        target,
        None,
        77,
        |_, _, _| unreachable!()
    ));
    let id = u.path.unwrap();
    let r = *pool.get(id);
    assert_eq!(
        (r.start_frame, r.flags, r.delay, r.waypoint_cursor),
        (77, 0, 0, 0)
    );
    assert_eq!((r.source, r.destination), (Point::new(40, 40), target));
    assert_eq!(r.region_cursor, 0);
    assert!(r.waypoint_count >= 1 && r.region_count > 1);
    assert_eq!(u.next_waypoint, r.waypoint(0));
    assert_eq!(r.next, r.waypoint(0));
    assert_ne!(u.flingy_flags & FLINGY_TURN_PENDING, 0);
    assert_ne!(u.flingy_flags & FLINGY_HINT_NOT_TARGET, 0);
    if r.waypoint_count > 1 {
        let next = update_waypoint(&mut s, &t, &mut units, &mut pool, &mut u, target, None, 78);
        assert_eq!(next, Some(r.waypoint(1)));
        assert_eq!(pool.get(id).waypoint_cursor, 1);
    }
}

#[test]
fn an_empty_pool_fails_a_ground_path() {
    let t = testmap::open(16, 12);
    let mut pool = PathPool::new();
    while pool.alloc().is_some() {}
    let mut s = Searcher::new(&t);
    let mut units = TestUnits::default();
    let mut u = unit((40, 40));
    assert!(!make_path(
        &mut s,
        &t,
        &mut units,
        &mut pool,
        &mut u,
        Point::new(300, 200),
        None,
        0,
        |_, _, _| ()
    ));
    assert_eq!(u.path, None);
    u.ground = false;
    assert!(make_path(
        &mut s,
        &t,
        &mut units,
        &mut pool,
        &mut u,
        Point::new(300, 200),
        None,
        0,
        |_, _, _| ()
    ));
    assert_eq!(u.path, None);
}
