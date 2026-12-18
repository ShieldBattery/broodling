use super::*;
use proptest::prelude::*;

#[test]
fn direction_axis_cases() {
    assert_eq!(xy_direction(0, 0), 0);
    assert_eq!(xy_direction(0, -5), 0);
    assert_eq!(xy_direction(0, 5), 128);
    assert_eq!(xy_direction(10, 0), 64);
    assert_eq!(xy_direction(-10, 0), 192);
}

#[test]
fn direction_quadrants() {
    // t = 1792 / 100 = 17, first entry >= 17 is 19 at index 2.
    assert_eq!(xy_direction(100, 7), 66);
    assert_eq!(xy_direction(100, -7), 62);
    // dx < 0 flips the sign of t: 1792 / -100 = -17, a = -2.
    assert_eq!(xy_direction(-100, 7), 190);
    assert_eq!(xy_direction(-100, -7), 194);
}

#[test]
fn direction_boundaries() {
    assert_eq!(xy_direction(256, 7), 64); // |t| == 7 -> index 0
    assert_eq!(xy_direction(256, 8), 65); // |t| == 8 -> index 1
    assert_eq!(xy_direction(256, 13), 65);
    assert_eq!(xy_direction(256, 14), 66);
    assert_eq!(xy_direction(256, -7), 64); // negated 0 is 0
    assert_eq!(xy_direction(256, -8), 63);
    // Truncation toward zero: 256 / 300 = 0.
    assert_eq!(xy_direction(300, 1), 64);
    // 256 / 3 = 85 is exactly entry 12; 256 / -3 = -85.
    assert_eq!(xy_direction(3, 1), 76);
    assert_eq!(xy_direction(-3, 1), 180);
    // Last real entry, then the catch-all.
    assert_eq!(xy_direction(1, 40), 126); // t = 10240
    assert_eq!(xy_direction(1, 41), 127); // t = 10496
    assert_eq!(xy_direction(1, 1000), 127);
    assert_eq!(xy_direction(-1, 1000), 192 - 63);
}

#[test]
fn direction_extremes_do_not_panic() {
    for dx in [i32::MIN, -1, 1, i32::MAX] {
        for dy in [i32::MIN, -1, 0, 1, i32::MAX] {
            let _ = xy_direction(dx, dy);
        }
    }
}

#[test]
fn distance_cases() {
    assert_eq!(approximate_distance(0, 0), 0);
    assert_eq!(approximate_distance(5, 0), 5);
    assert_eq!(approximate_distance(-5, 0), 5);
    // M >> 2 >= m at the boundary: 25 >= 25 shortcut, 25 < 26 formula.
    assert_eq!(approximate_distance(100, 25), 100);
    // w = 39: 100 + 9 + 0 - 1 - 6.
    assert_eq!(approximate_distance(100, 26), 102);
    assert_eq!(approximate_distance(-26, 100), 102);
    // w = 4: 4 + 1 + 0 - 0 - 0.
    assert_eq!(approximate_distance(3, -4), 5);
    // w = 1500: 1000 + 375 + 11 - 15 - 62.
    assert_eq!(approximate_distance(1000, 1000), 1309);
    // i32::MIN keeps its sign after the wrapping abs and is the smaller operand.
    assert_eq!(approximate_distance(i32::MIN, 7), 7);
}

#[test]
fn table_anchors_and_symmetry() {
    assert_eq!(DIRECTION_VECTORS[0], (0, -256));
    assert_eq!(DIRECTION_VECTORS[64], (256, 0));
    assert_eq!(DIRECTION_VECTORS[128], (0, 256));
    assert_eq!(DIRECTION_VECTORS[192], (-256, 0));
    for d in 0..64 {
        let (x, y) = DIRECTION_VECTORS[d];
        // Rotating by a quarter turn maps (x, y) to (-y, x).
        assert_eq!(DIRECTION_VECTORS[d + 64], (-y, x), "d = {d}");
        assert_eq!(DIRECTION_VECTORS[d + 128], (-x, -y), "d = {d}");
        assert_eq!(DIRECTION_VECTORS[d + 192], (y, -x), "d = {d}");
        // Mirror about the vertical axis.
        assert_eq!(DIRECTION_VECTORS[(256 - d) & 255], (-x, y), "d = {d}");
    }
}

#[test]
fn velocity_cases() {
    assert_eq!(velocity(0, 1024), (0, -1024));
    assert_eq!(velocity(64, 1024), (1024, 0));
    // Direction 32 is (181, -181): 18100 >> 8 = 70; -18100 >> 8 floors to -71.
    assert_eq!(velocity(32, 100), (70, -71));
    assert_eq!(velocity(1, 0), (0, 0));
    // Wrapping multiply, then arithmetic shift.
    assert_eq!(
        velocity(64, i32::MAX),
        (256i32.wrapping_mul(i32::MAX) >> 8, 0)
    );
}

#[test]
fn direction_of_table_vectors() {
    let mut exceptions = Vec::new();
    for d in 0..=255u8 {
        let (x, y) = DIRECTION_VECTORS[usize::from(d)];
        let got = xy_direction(x * 16, y * 16);
        if got != d {
            exceptions.push((d, got));
        }
    }
    eprintln!("round-trip exceptions: {exceptions:?}");
    for &(d, got) in &exceptions {
        let diff = i32::from(d.wrapping_sub(got) as i8).abs();
        assert!(diff <= 1, "d = {d}, got {got}");
    }
}

#[test]
fn direction_matches_atan2() {
    let mut max_err = 0.0f64;
    for dx in -200..=200i32 {
        for dy in -200..=200i32 {
            if dx == 0 && dy == 0 {
                continue;
            }
            let ideal = f64::from(dx).atan2(f64::from(-dy)) * 128.0 / std::f64::consts::PI;
            let ideal = ideal.rem_euclid(256.0);
            let got = f64::from(xy_direction(dx, dy));
            let diff = (ideal - got).abs();
            max_err = max_err.max(diff.min(256.0 - diff));
        }
    }
    eprintln!("max atan2 error: {max_err} direction units");
    assert!(max_err <= 2.0, "{max_err}");
}

proptest! {
    #[test]
    fn distance_symmetries(dx in -1_000_000i32..1_000_000, dy in -1_000_000i32..1_000_000) {
        let d = approximate_distance(dx, dy);
        prop_assert_eq!(d, approximate_distance(dy, dx));
        prop_assert_eq!(d, approximate_distance(-dx, dy));
        prop_assert_eq!(d, approximate_distance(dx, -dy));
    }

    #[test]
    fn direction_of_negation_is_opposite(dx in -5000i32..5000, dy in -5000i32..5000) {
        prop_assume!(dx != 0 && dy != 0);
        let a = i32::from(xy_direction(dx, dy));
        let b = i32::from(xy_direction(-dx, -dy));
        let diff = (a - b).rem_euclid(256);
        prop_assert!((127..=129).contains(&diff), "{a} {b}");
    }
}

#[test]
fn slope_index_is_the_table_search() {
    let search = |mag: u32| SLOPE_TABLE.partition_point(|&e| e < mag).min(63) as i32;
    for mag in 0..=1 << 20 {
        assert_eq!(slope_index(mag), search(mag), "{mag}");
    }
    for mag in [u32::MAX, u32::MAX - 1, 1 << 31, (1 << 31) - 1, 1 << 24] {
        assert_eq!(slope_index(mag), search(mag), "{mag}");
    }
}

#[test]
fn xy_direction_matches_reference_division() {
    let reference = |dx: i32, dy: i32| -> u8 {
        if dx == 0 {
            return if dy <= 0 { 0 } else { 128 };
        }
        let t = dy.wrapping_shl(8).wrapping_div(dx);
        let idx = SLOPE_TABLE
            .partition_point(|&e| e < t.unsigned_abs())
            .min(63) as i32;
        let a = if t < 0 { -idx } else { idx };
        let r = if dx > 0 { a + 64 } else { a + 192 };
        (r & 255) as u8
    };
    for dx in -260..=260 {
        for dy in -260..=260 {
            assert_eq!(xy_direction(dx, dy), reference(dx, dy), "({dx}, {dy})");
        }
    }
    let edges = [
        i32::MIN,
        i32::MIN + 1,
        -(1 << 23),
        -(1 << 23) + 1,
        -65536,
        -65535,
        -4096,
        -257,
        -256,
        -255,
        -2,
        -1,
        0,
        1,
        2,
        255,
        256,
        257,
        4096,
        65535,
        65536,
        (1 << 23) - 1,
        1 << 23,
        i32::MAX - 1,
        i32::MAX,
    ];
    for &dx in &edges {
        for &dy in &edges {
            assert_eq!(xy_direction(dx, dy), reference(dx, dy), "({dx}, {dy})");
        }
    }
}
