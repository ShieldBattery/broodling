//! Border, area and sweep queries: hand-built inclusion edges, then properties against the model.

use super::model::{Model, assert_same};
use super::tests::{apply, op_strategy};
use super::{Finder, FinderBox, Rect};
use crate::list::Slot;
use proptest::prelude::*;

fn s(i: usize) -> Slot {
    Slot::new(i)
}

fn bx(l: i32, r: i32, t: i32, b: i32) -> FinderBox {
    FinderBox {
        left: l,
        top: t,
        right: r,
        bottom: b,
    }
}

/// A finder with `maxW = maxH = 16`, units inserted in the order given.
fn build(units: &[(usize, FinderBox)]) -> Finder {
    let mut f = Finder::new(16, 16, 16);
    for &(u, b) in units {
        f.insert(s(u), b);
    }
    f
}

fn ids(v: &[Slot]) -> Vec<usize> {
    v.iter().map(|u| u.index()).collect()
}

fn border(f: &mut Finder, r: Rect) -> Vec<usize> {
    let mut out = Vec::with_capacity(17);
    f.border_query(r, &mut out);
    ids(&out)
}

fn area(f: &mut Finder, r: Rect) -> Vec<usize> {
    let mut out = Vec::with_capacity(17);
    f.area_query(r, &mut out);
    ids(&out)
}

fn sweep(f: &Finder, m: usize, dx: i32, dy: i32) -> Vec<usize> {
    let mut out = Vec::with_capacity(64);
    f.movement_sweep(s(m), dx, dy, &mut out);
    ids(&out)
}

#[test]
fn border_includes_an_edge_at_left_and_excludes_one_at_right() {
    // Unit 0 covers x 10..=20, y 0..=10.
    let mut f = build(&[(0, bx(10, 20, 0, 10))]);
    assert_eq!(
        border(&mut f, Rect::new(20, 0, 30, 5)),
        [0],
        "R == rect.left is in"
    );
    assert_eq!(
        border(&mut f, Rect::new(0, 0, 10, 5)),
        Vec::<usize>::new(),
        "L == rect.right is out"
    );
    assert_eq!(border(&mut f, Rect::new(0, 0, 11, 5)), [0]);
}

#[test]
fn border_includes_b_at_top_and_excludes_t_at_bottom() {
    let mut f = build(&[(0, bx(10, 20, 0, 10)), (1, bx(10, 20, 20, 30))]);
    // y range 10..20: unit 0's B == top is in; unit 1's T == bottom is out.
    assert_eq!(border(&mut f, Rect::new(0, 10, 15, 20)), [0]);
}

#[test]
fn border_misses_a_unit_spanning_the_range() {
    let mut f = build(&[(0, bx(0, 100, 0, 10))]);
    assert_eq!(
        border(&mut f, Rect::new(40, 0, 60, 10)),
        Vec::<usize>::new()
    );
}

#[test]
fn border_is_empty_when_the_y_range_holds_no_entry() {
    // SPEC? The empty-y-range early exit (spec 4.1) also hides a unit spanning the whole y range.
    let mut f = build(&[(0, bx(10, 20, 0, 100))]);
    assert_eq!(
        border(&mut f, Rect::new(5, 40, 30, 60)),
        Vec::<usize>::new()
    );
    // With an entry in the y range (unit 1's T) the spanning unit is found through its x edge.
    f.insert(s(1), bx(50, 60, 50, 52));
    assert_eq!(border(&mut f, Rect::new(5, 40, 30, 60)), [0]);
}

#[test]
fn border_lists_a_unit_once_in_x_array_order() {
    let mut f = build(&[
        (0, bx(10, 12, 0, 5)),
        (1, bx(8, 30, 0, 5)),
        (2, bx(11, 11, 0, 5)),
    ]);
    // x: 8(1) 10(0) 11(2) 11(2) 12(0) 30(1); the unit order is by first edge in range.
    assert_eq!(border(&mut f, Rect::new(0, 0, 40, 5)), [1, 0, 2]);
}

#[test]
fn area_is_inclusive_when_narrower_than_max() {
    let mut f = build(&[
        (0, bx(14, 20, 0, 5)),
        (1, bx(15, 20, 0, 5)),
        (2, bx(2, 10, 0, 5)),
    ]);
    // width 3 < 16: L == rect.right (14) is in, L == 15 is out; R == rect.left (10) is in.
    assert_eq!(area(&mut f, Rect::new(10, 0, 14, 5)), [2, 0]);
}

#[test]
fn area_finds_a_unit_spanning_a_narrow_rect() {
    let mut f = build(&[(0, bx(10, 20, 0, 5))]);
    assert_eq!(area(&mut f, Rect::new(12, 0, 14, 5)), [0]);
}

#[test]
fn area_excludes_l_at_right_when_at_least_max_wide() {
    let mut f = build(&[(0, bx(16, 20, 0, 5)), (1, bx(15, 20, 0, 5))]);
    // Width 17 >= 16: x test is an edge in [0, 16).
    assert_eq!(area(&mut f, Rect::new(0, 0, 16, 5)), [1]);
    // Width 16 is also "at least max".
    assert_eq!(area(&mut f, Rect::new(0, 0, 15, 5)), Vec::<usize>::new());
}

#[test]
fn area_applies_the_same_rules_in_y() {
    let mut f = build(&[(0, bx(0, 4, 14, 20)), (1, bx(0, 4, 15, 20))]);
    assert_eq!(
        area(&mut f, Rect::new(0, 10, 4, 14)),
        [0],
        "narrow: T == bottom is in"
    );
    assert_eq!(
        area(&mut f, Rect::new(0, -1, 4, 14)),
        Vec::<usize>::new(),
        "wide: T == bottom is out"
    );
}

#[test]
fn area_scan_end_is_zero_extended_from_16_bits() {
    let mut f = build(&[(0, bx(592, 608, 0, 5)), (1, bx(-50, -40, 0, 5))]);
    // Width >= 16, so the x scan end is rect.right. At -1 (0xffff) it is passed as 65535 and
    // the scan reaches unit 0 far beyond the rectangle; sign-extended it would stop at -1.
    assert_eq!(area(&mut f, Rect::new(-100, 0, -1, 5)), [1, 0]);
    // At 0 the scan stops before x 0.
    assert_eq!(area(&mut f, Rect::new(-100, 0, 0, 5)), [1]);
    // The same in y (unit 1's equal x edges sit before unit 0's).
    let mut g = build(&[(0, bx(0, 5, 592, 608)), (1, bx(0, 5, -50, -40))]);
    assert_eq!(area(&mut g, Rect::new(0, -100, 5, -1)), [1, 0]);
    assert_eq!(area(&mut g, Rect::new(0, -100, 5, 0)), [1]);
}

#[test]
fn late_queries_leave_the_marks_clean() {
    let mut f = build(&[(0, bx(10, 20, 0, 5)), (1, bx(30, 40, 0, 5))]);
    for _ in 0..3 {
        border(&mut f, Rect::new(100, 0, 150, 5));
    }
    area(&mut f, Rect::new(0, 0, 50, 5));
    border(&mut f, Rect::new(0, 0, 50, 5));
    assert!(f.marks.iter().all(|m| m.get() == 0));
}

/// The first border query leaves mark 1, an area query whose y range but not x range holds the
/// unit turns it into 3, and the third border query, whose generation is 3, passes over the unit.
#[test]
fn the_third_border_query_misses_a_unit_an_area_query_marked() {
    let mut f = build(&[(0, bx(10, 20, 0, 5)), (1, bx(30, 40, 0, 5))]);
    let all = Rect::new(0, -1, 50, 6);
    assert_eq!(border(&mut f, all), [0, 1], "generation 1");
    assert_eq!(area(&mut f, Rect::new(28, 0, 42, 5)), [1]);
    assert_eq!(
        border(&mut f, Rect::new(100, 0, 150, 5)),
        Vec::<usize>::new()
    );
    assert_eq!(border(&mut f, all), [1], "generation 3 skips unit 0");
    assert_eq!(border(&mut f, all), [0, 1], "generation 4 finds both");
    // The same through `border_each`, with its marks written after the walk.
    let mut g = build(&[(0, bx(10, 20, 0, 5)), (1, bx(30, 40, 0, 5))]);
    g.border_each(all, |_| {});
    area(&mut g, Rect::new(28, 0, 42, 5));
    g.border_each(Rect::new(100, 0, 150, 5), |_| {});
    let mut each = Vec::new();
    g.border_each(all, |u| each.push(u.index()));
    assert_eq!(each, [1]);
    // Once the frame loop runs, the window is closed and the stale 3 is never matched.
    let mut h = build(&[(0, bx(10, 20, 0, 5)), (1, bx(30, 40, 0, 5))]);
    border(&mut h, all);
    area(&mut h, Rect::new(28, 0, 42, 5));
    h.close_generation_window();
    assert_eq!(border(&mut h, all), [0, 1]);
}

#[test]
fn sweep_includes_the_leading_edge_touch() {
    // Mover 0: x 10..=20. Unit 1 starts at 21, one pixel beyond R; a step of 1 reaches it.
    let f = build(&[
        (0, bx(10, 20, 0, 10)),
        (1, bx(21, 30, 0, 10)),
        (2, bx(22, 30, 0, 10)),
    ]);
    assert_eq!(sweep(&f, 0, 1, 0), [1]);
    assert_eq!(sweep(&f, 0, 0, 0), Vec::<usize>::new());
}

#[test]
fn sweep_keeps_duplicates_and_both_sweeps() {
    // Unit 1 has L = 22 and R = 24 inside R + 5 = 25: twice in the x sweep, and its y edges
    // (0 and 10 against the mover's y sweep 10..=15) bring it again in the y sweep.
    let f = build(&[(0, bx(10, 20, 0, 10)), (1, bx(22, 24, 0, 10))]);
    assert_eq!(sweep(&f, 0, 5, 5), [1, 1, 1]);
}

#[test]
fn sweep_starts_at_the_run_start_going_up_and_the_run_end_going_down() {
    // Three units whose R is 20, 0 inserted in the middle: the run is 2, 0, 1 in x order.
    let f = build(&[
        (1, bx(0, 20, 0, 10)),
        (0, bx(10, 20, 0, 10)),
        (2, bx(5, 20, 0, 10)),
    ]);
    assert_eq!(
        sweep(&f, 0, 1, 0),
        [2, 1],
        "units before the mover's own R are included"
    );
    // Three units whose L is 10: x order 3, 0, 4 for the L entries.
    let g = build(&[
        (4, bx(10, 15, 0, 10)),
        (0, bx(10, 20, 0, 10)),
        (3, bx(10, 12, 0, 10)),
    ]);
    assert_eq!(sweep(&g, 0, -1, 0), [4, 3]);
}

#[test]
fn sweep_of_a_hidden_mover_is_empty() {
    let f = build(&[(1, bx(0, 5, 0, 5))]);
    assert_eq!(sweep(&f, 0, 5, 5), Vec::<usize>::new());
}

#[test]
fn sweep_tests_the_other_axis_overlap() {
    // Unit 1 is level with the mover, unit 2 is far below it: only unit 1 is in a dx sweep.
    let f = build(&[
        (0, bx(10, 20, 0, 10)),
        (1, bx(21, 25, 5, 8)),
        (2, bx(21, 25, 40, 50)),
    ]);
    assert_eq!(sweep(&f, 0, 2, 0), [1]);
}

fn queries_agree(f: &mut Finder, m: &Model, r: Rect, mover: usize, dx: i32, dy: i32) {
    let max = (f.max_width, f.max_height);
    assert_eq!(border(f, r), ids(&m.border(r)), "border {r:?}");
    let mut each = Vec::new();
    f.border_each(r, |u| each.push(u.index()));
    assert_eq!(each, ids(&m.border(r)), "border_each {r:?}");
    assert_eq!(area(f, r), ids(&m.area(r, max)), "area {r:?}");
    // The same queries past the generation window, which take the markless paths.
    let mut late = f.clone();
    late.close_generation_window();
    assert_eq!(border(&mut late, r), ids(&m.border(r)), "late border {r:?}");
    assert_eq!(area(&mut late, r), ids(&m.area(r, max)), "late area {r:?}");
    assert_eq!(
        sweep(f, mover, dx, dy),
        ids(&m.sweep(s(mover), dx, dy)),
        "sweep"
    );
    // The first accepted entry, for an acceptance that skips some units.
    let picky = |u: Slot| !u.index().is_multiple_of(3);
    assert_eq!(
        f.sweep_find(s(mover), dx, dy, picky),
        m.sweep(s(mover), dx, dy).into_iter().find(|&u| picky(u)),
        "sweep_find"
    );
    may_hold_is_sound(f, r);
}

/// `may_hold` is false for no key of a unit the border query returns.
fn may_hold_is_sound(f: &Finder, r: Rect) {
    f.assert_occupancy();
    let mut late = f.clone();
    late.close_generation_window();
    for u in border(&mut late, r) {
        let k = late.occupancy.key(s(u));
        assert!(f.may_hold(r, 1 << k), "unit {u} key {k} in {r:?}");
    }
}

/// A rectangle's low edge and extent: mostly over the units, sometimes far left of them and wide,
/// so a scan end negative as 16 bits occurs in both branches.
fn edge_and_extent() -> impl Strategy<Value = (i16, i16)> {
    prop_oneof![3 => (-2..14i16, 0..10i16), 1 => (-60..-2i16, 0..60i16)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    /// The finder is built by a random history (so equal-coordinate order varies), then every
    /// query is compared with the model's membership-and-order derivation.
    #[test]
    fn queries_match_the_model(
        ops in prop::collection::vec(op_strategy(), 1..60),
        r in (edge_and_extent(), edge_and_extent()).prop_map(|((l, w), (t, h))| (l, t, w, h)),
        mover in 0..8usize,
        dx in -4..=4i32,
        dy in -4..=4i32,
    ) {
        // Unit extents are at most 3 wide (< 16), so the widening rule reduces to intersection.
        let mut f = Finder::new(8, 16, 16);
        let mut m = Model::default();
        for u in 0..8 {
            f.set_key(s(u), (u % 3) as u8);
        }
        for (i, op) in ops.iter().enumerate() {
            apply(&mut f, &mut m, op);
            f.set_key(s(i % 8), (i % 5) as u8);
        }
        assert_same(&f, &m);
        let rect = Rect::new(r.0, r.1, r.0 + r.2, r.1 + r.3);
        queries_agree(&mut f, &m, rect, mover, dx, dy);
    }

    /// With a small `maxW`/`maxH` just above the unit size, both the narrow and the wide
    /// branches of the area query occur, and agree with plain box intersection.
    #[test]
    fn area_membership_is_box_intersection(
        ops in prop::collection::vec(op_strategy(), 1..60),
        r in (-2..14i16, -2..14i16, 0..10i16, 0..10i16),
    ) {
        let mut f = Finder::new(8, 5, 5);
        let mut m = Model::default();
        for op in &ops {
            apply(&mut f, &mut m, op);
        }
        let rect = Rect::new(r.0, r.1, r.0 + r.2, r.1 + r.3);
        let got = area(&mut f, rect);
        let mut late = f.clone();
        late.close_generation_window();
        prop_assert_eq!(&area(&mut late, rect), &got, "markless area");
        let mut sorted = got.clone();
        sorted.sort_unstable();
        sorted.dedup();
        prop_assert_eq!(sorted.len(), got.len(), "no duplicates");
        let wide_x = i32::from(rect.right) - i32::from(rect.left) + 1 >= 5;
        let wide_y = i32::from(rect.bottom) - i32::from(rect.top) + 1 >= 5;
        let mut expect: Vec<usize> = m.units().into_iter().filter(|&(_, b)| {
            let (l, t, rr, bb) = (rect.left.into(), rect.top.into(), rect.right.into(), rect.bottom.into());
            let x = if wide_x { [b.left, b.right].iter().any(|&c| c >= l && c < rr) } else { b.left <= rr && b.right >= l };
            let y = if wide_y { [b.top, b.bottom].iter().any(|&c| c >= t && c < bb) } else { b.top <= bb && b.bottom >= t };
            x && y
        }).map(|(u, _)| u.index()).collect();
        expect.sort_unstable();
        // The scan-range emptiness exit can only drop units that the rectangle misses anyway.
        prop_assert_eq!(sorted, expect);
    }
}

/// Many units, so that walks span several of the border query's chunks, against the model;
/// then spread over several occupancy cells, with large boxes, moves of many pixels and owner
/// changes.
#[test]
fn crowded_queries_match_the_model() {
    for (spread, size, step) in [(400, 12, 4), (3000, 250, 300)] {
        crowded(spread, size, step);
    }
}

fn crowded(spread: u32, size: u32, step: u32) {
    let mut seed = 0x1234_5678u32;
    let mut next = |n: u32| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        ((seed >> 16) % n) as i32
    };
    let mut f = Finder::new(300, 256, 256);
    let mut m = Model::default();
    for u in 0..300 {
        let (x, y) = (next(spread) - 300, next(spread) - 300);
        let b = bx(x, x + 1 + next(size), y, y + 1 + next(size));
        f.insert(s(u), b);
        m.insert(s(u), b);
    }
    for _ in 0..600 {
        let u = s(next(300) as usize);
        let (dx, dy) = (
            next(2 * step + 1) - step as i32,
            next(2 * step + 1) - step as i32,
        );
        f.shift(u, dx, dy);
        m.shift(u, dx, dy);
        f.set_key(u, next(16) as u8);
    }
    assert_same(&f, &m);
    f.close_generation_window();
    for _ in 0..200 {
        let (l, t) = (next(spread + 40) - 320, next(spread + 40) - 320);
        let r = Rect::new(
            l as i16,
            t as i16,
            (l + next(spread / 2)) as i16,
            (t + next(spread / 2)) as i16,
        );
        let mut out = Vec::with_capacity(301);
        f.border_query(r, &mut out);
        assert_eq!(ids(&out), ids(&m.border(r)), "border {r:?}");
        f.area_query(r, &mut out);
        assert_eq!(ids(&out), ids(&m.area(r, (256, 256))), "area {r:?}");
        may_hold_is_sound(&f, r);
    }
}
