use super::*;
use crate::path::testmap::{self, TestUnits};

const SCV: Extents = Extents::new(11, 11, 11, 11);

fn mover(p: (i16, i16)) -> LegalUnit {
    LegalUnit {
        position: Point::new(p.0, p.1),
        extents: SCV,
        ground: true,
        uninterruptible: false,
        flingy_flag_8: false,
        movement_direction: 0x40,
        move_target: Point::new(p.0, p.1),
    }
}

/// How many draws took `rng` from `start`.
fn draws(start: Rng, rng: Rng) -> usize {
    let mut r = start;
    (0..20)
        .find(|_| {
            let same = r == rng;
            r.draw();
            same
        })
        .expect("within 20 draws")
}

/// A seed whose first draw on `0..=31` satisfies `want`.
fn seed_where(want: impl Fn(i32) -> bool) -> Rng {
    (1..u32::MAX)
        .map(Rng::new)
        .find(|r| {
            let mut c = *r;
            want(c.draw_range(0, 31))
        })
        .unwrap()
}

#[test]
fn clip_keeps_the_inside_part() {
    let r = Rect::new(10, 10, 20, 20);
    assert_eq!(clip([0, 15, 30, 15], r), Some([10, 15, 20, 15]));
    assert_eq!(clip([12, 0, 12, 12], r), Some([12, 10, 12, 12]));
    assert_eq!(clip([0, 0, 5, 0], r), None);
    assert_eq!(clip([0, 25, 30, 25], r), None);
}

#[test]
fn clear_and_uninterruptible_cases_make_no_draws() {
    let t = testmap::open(16, 12);
    let mut u = TestUnits::at(&[(Point::new(100, 100), Extents::new(16, 16, 16, 16))]);
    let start = Rng::new(5);
    let mut rng = start;
    let mut c = Rect::new(0, 0, 0, 0);
    let mut m = mover((40, 40));
    assert_eq!(
        find_legal_position(&t, &mut u, &mut rng, &m, &mut c),
        Legal::Clear
    );
    m.ground = false;
    m.position = Point::new(100, 100);
    assert_eq!(
        find_legal_position(&t, &mut u, &mut rng, &m, &mut c),
        Legal::Clear
    );
    m.ground = true;
    m.uninterruptible = true;
    assert_eq!(
        find_legal_position(&t, &mut u, &mut rng, &m, &mut c),
        Legal::Collision
    );
    assert_eq!(rng, start);
}

#[test]
fn a_moving_blocker_holds_with_one_draw_three_quarters_of_the_time() {
    let t = testmap::open(16, 12);
    let mut u = TestUnits::at(&[(Point::new(100, 100), Extents::new(16, 16, 16, 16))]);
    u.states[0].at_move_target = false;
    let start = seed_where(|a| a < 24);
    let mut rng = start;
    let mut c = Rect::new(0, 0, 0, 0);
    let m = mover((105, 100));
    assert_eq!(
        find_legal_position(&t, &mut u, &mut rng, &m, &mut c),
        Legal::Collision
    );
    assert_eq!(draws(start, rng), 1);
    // The clearance rect was refreshed for the position.
    assert_eq!(c, clearance_rect(t.contours(), SCV, m.position));
}

#[test]
fn a_moving_blocker_otherwise_takes_a_random_step() {
    let t = testmap::open(16, 12);
    let mut u = TestUnits::at(&[(Point::new(100, 100), Extents::new(4, 4, 4, 4))]);
    u.states[0].at_move_target = false;
    let start = seed_where(|a| a >= 24);
    let mut rng = start;
    let mut c = Rect::new(0, 0, 0, 0);
    let m = mover((105, 100));
    let r = find_legal_position(&t, &mut u, &mut rng, &m, &mut c);
    let n = draws(start, rng);
    // A, then B and C, and when that step is blocked E and F (the target is near).
    assert!(n == 3 || n == 5, "{n} draws, {r:?}");
}

#[test]
fn a_still_blocker_moves_the_mover_to_its_border_without_drawing() {
    let t = testmap::open(16, 12);
    let mut u = TestUnits::at(&[(Point::new(100, 100), Extents::new(16, 16, 16, 16))]);
    let start = Rng::new(7);
    let mut rng = start;
    let mut c = Rect::new(0, 0, 0, 0);
    let m = mover((110, 100));
    // Grown box: right edge 116 + 11 + 1 = 128.
    assert_eq!(
        find_legal_position(&t, &mut u, &mut rng, &m, &mut c),
        Legal::MoveTo(Point::new(128, 100))
    );
    assert_eq!(rng, start);
}

#[test]
fn a_misfit_in_a_walkable_region_draws_twice() {
    let t = testmap::map(&["........", "...h....", "........", "........", "########"]);
    // The unwalkable right half of the half-walkable tile (3, 1).
    let mut u = TestUnits::default();
    let start = Rng::new(11);
    let mut rng = start;
    let mut c = Rect::new(0, 0, 0, 0);
    let m = mover((124, 48));
    assert!(!type_fits(&t, SCV, m.position));
    let r = find_legal_position(&t, &mut u, &mut rng, &m, &mut c);
    let region = t.regions().region_at(124, 48);
    let walkable = t.regions().regions()[usize::from(region)].is_walkable();
    let n = draws(start, rng);
    if walkable {
        assert_eq!(n, 2, "{r:?}");
    } else {
        assert!(n <= 1, "{r:?}");
    }
    assert_ne!(r, Legal::Clear);
}
