//! The ring search's visiting and jumping order, and the footprint arithmetic, on synthetic
//! inputs.

use super::*;

/// A probe that refuses everything and records the order it was asked in.
fn record(visited: &mut Vec<(i16, i16)>) -> impl FnMut(i16, i16) -> Probe + '_ {
    |x, y| {
        visited.push((x, y));
        Probe::Next
    }
}

const SCV: [i16; 4] = [11, 11, 11, 11];

#[test]
fn one_ring_walks_bottom_right_top_left() {
    let mut v = Vec::new();
    let bounds = Rect::new(0, 0, 1000, 1000);
    let found = perimeter_search((96, 96), (16, 16), SCV, bounds, &mut record(&mut v));
    assert_eq!(found, None);
    // cw = 23, w = 16 is not above 2 * cw: the bottom starts at Lx.
    let want = [
        (96, 112),
        (104, 112),
        (112, 112),
        (112, 112),
        (112, 104),
        (112, 96),
        (112, 96),
        (104, 96),
        (96, 96),
        (96, 96),
        (96, 104),
        (96, 112),
    ];
    assert_eq!(v, want);
}

#[test]
fn a_wide_ring_starts_its_bottom_side_past_one_unit() {
    let mut v = Vec::new();
    let bounds = Rect::new(0, 0, 1000, 1000);
    perimeter_search((96, 96), (64, 64), SCV, bounds, &mut record(&mut v));
    // w = 64 > 46: Bx = Lx + ((23 + 7) & !7) = 96 + 24.
    assert_eq!(v[0], (120, 160));
}

#[test]
fn sides_are_clamped_to_the_bounds() {
    let mut v = Vec::new();
    let bounds = Rect::new(100, 100, 108, 1000);
    perimeter_search((96, 96), (16, 16), SCV, bounds, &mut record(&mut v));
    assert!(v.iter().all(|&(x, y)| (100..=108).contains(&x) && y >= 100));
    assert_eq!(v[0], (100, 112));
}

#[test]
fn rings_grow_by_16_until_outside_every_bound() {
    let mut corners = Vec::new();
    let bounds = Rect::new(0, 0, 255, 255);
    let mut probe = |x: i16, y: i16| {
        corners.push((x, y));
        Probe::Next
    };
    assert_eq!(
        ring_search((128, 128), (8, 8), SCV, bounds, &mut probe),
        None
    );
    // Half-sizes 8, 24, ..., 136: the ring at 136 is outside on all four sides.
    let first = corners[0];
    assert_eq!(first, (120, 136));
    assert!(corners.contains(&(8, 248)) || corners.iter().any(|&(_, y)| y == 248));
}

#[test]
fn jumps_clear_the_blocker_and_correct_by_8_minus_the_remainder() {
    let mut v = Vec::new();
    let mut probe = |x: i16, y: i16| {
        v.push((x, y));
        if (x, y) == (96, 112) {
            // Seen from x = 96 (box left 85): s = 130 - 85 + 1 = 46, landing on 142, which is
            // corrected by 2 to 144, past the side's end.
            Probe::Blocked(FinderBox {
                left: 90,
                top: 90,
                right: 130,
                bottom: 130,
            })
        } else {
            Probe::Take
        }
    };
    let bounds = Rect::new(0, 0, 1000, 1000);
    let p = perimeter_search((96, 96), (16, 16), SCV, bounds, &mut probe);
    assert_eq!(v, vec![(96, 112), (112, 112)]);
    assert_eq!(p, Some(Point::new(112, 112)));
    // Moving up from y = 3872, the step 23 lands on 3849 (& 7 = 1): the game adds 7, so the
    // unit lands on 3842, as an Anthem drone does.
    assert_eq!(3872 - jump(23, 3872 - 23), 3842);
    assert_eq!(jump(16, 32), 16, "an aligned landing is not corrected");
}

#[test]
fn start_footprints_snap_to_the_tile_grid() {
    // Command Center at Pole Star's (3808, 272); Hatchery at Anthem's (3808, 3824).
    let (rect, pos) = start_footprint(128, 96, 3808, 272);
    assert_eq!(pos, Point::new(3808, 272));
    assert_eq!(rect, Rect::new(3744, 224, 3871, 319));
    let (_, pos) = start_footprint(128, 96, 3810, 3830);
    assert_eq!(pos, Point::new(3808, 3824));
    let (rect, pos) = start_footprint(128, 96, 100, 100);
    assert_eq!((rect.left, rect.top), (32, 32));
    assert_eq!(pos, Point::new(96, 80));
}

#[test]
fn the_overlord_moves_toward_the_map_center() {
    // Hatchery extents 49 + 49 + 1 by 32 + 32 + 1.
    let p = overlord_position(Point::new(3808, 3824), 4096, 4096);
    assert_eq!(p, Point::new(3709, 3759));
    let p = overlord_position(Point::new(288, 240), 4096, 4096);
    assert_eq!(p, Point::new(387, 305));
}

#[test]
fn bounds_clamp_and_playable_box() {
    let r = clamp_bounds(Rect::new(-5, -5, 5000, 5000), 4096, 4096);
    assert_eq!(r, Rect::new(0, 0, 4095, 4063));
    let b = |l, t, r, bt| FinderBox {
        left: l,
        top: t,
        right: r,
        bottom: bt,
    };
    assert!(box_playable(b(0, 0, 4095, 4063), 4096, 4096));
    assert!(!box_playable(b(0, 0, 4096, 10), 4096, 4096));
    assert!(!box_playable(b(0, 0, 10, 4064), 4096, 4096));
    assert!(!box_playable(b(-1, 0, 10, 10), 4096, 4096));
}
