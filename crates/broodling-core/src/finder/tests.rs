//! State-machine tests: random insert, remove and shift sequences against the reference model.

use super::model::{Model, assert_same};
use super::{Finder, FinderBox};
use crate::list::Slot;
use proptest::prelude::*;

const UNITS: usize = 8;

fn slot(i: usize) -> Slot {
    Slot::new(i)
}

#[derive(Clone, Debug)]
pub(super) enum Op {
    Insert {
        unit: usize,
        l: i32,
        w: i32,
        t: i32,
        h: i32,
    },
    Remove(usize),
    Shift {
        unit: usize,
        dx: i32,
        dy: i32,
    },
}

pub(super) fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        (0..UNITS, 0..10i32, 1..4i32, 0..10i32, 1..4i32)
            .prop_map(|(unit, l, w, t, h)| Op::Insert { unit, l, w, t, h }),
        (0..UNITS).prop_map(Op::Remove),
        (0..UNITS, -3..=3i32, -3..=3i32).prop_map(|(unit, dx, dy)| Op::Shift { unit, dx, dy }),
    ]
}

/// Apply `op` to both; a double insert is skipped.
pub(super) fn apply(f: &mut Finder, m: &mut Model, op: &Op) {
    match *op {
        Op::Insert { unit, l, w, t, h } => {
            if m.contains(slot(unit)) {
                return;
            }
            let b = FinderBox {
                left: l,
                top: t,
                right: l + w,
                bottom: t + h,
            };
            f.insert(slot(unit), b);
            m.insert(slot(unit), b);
        }
        Op::Remove(unit) => {
            f.remove(slot(unit));
            m.remove(slot(unit));
        }
        Op::Shift { unit, dx, dy } => {
            f.shift(slot(unit), dx, dy);
            m.shift(slot(unit), dx, dy);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn matches_the_model(ops in prop::collection::vec(op_strategy(), 1..80)) {
        let mut f = Finder::new(UNITS, 16, 16);
        let mut m = Model::default();
        for op in &ops {
            apply(&mut f, &mut m, op);
            assert_same(&f, &m);
        }
    }
}

fn b(l: i32, r: i32, t: i32, bt: i32) -> FinderBox {
    FinderBox {
        left: l,
        top: t,
        right: r,
        bottom: bt,
    }
}

fn x_order(f: &Finder) -> Vec<(i32, usize)> {
    (0..f.axis_len(0))
        .map(|i| {
            let (u, c, _) = f.axis_entry(0, i);
            (c, u.index())
        })
        .collect()
}

#[test]
fn new_edge_lands_before_equal_ones() {
    let mut f = Finder::new(4, 16, 16);
    f.insert(slot(0), b(5, 9, 0, 1));
    f.insert(slot(1), b(5, 9, 0, 1));
    // Unit 1 went first at 5 and at 9.
    assert_eq!(x_order(&f), [(5, 1), (5, 0), (9, 1), (9, 0)]);
    assert_eq!(f.stored_box(slot(1)), Some(b(5, 9, 0, 1)));
    assert_eq!(f.stored_box(slot(2)), None);
    assert_eq!(f.unit_count(), 2);
}

#[test]
fn zero_width_unit_puts_r_before_its_own_l() {
    let mut f = Finder::new(2, 16, 16);
    f.insert(slot(0), b(5, 5, 0, 0));
    // R is inserted second at lower_bound(5), which is before L.
    assert!(f.axis_entry(0, 0).2);
}

#[test]
fn moving_up_lands_before_equals_and_down_after() {
    let mut f = Finder::new(4, 16, 16);
    f.insert(slot(0), b(0, 2, 0, 2));
    f.insert(slot(1), b(10, 12, 0, 2));
    f.insert(slot(2), b(10, 14, 0, 2));
    // x: 0(0) 2(0) 10(2) 10(1) 12(1) 14(2). Move unit 0 right by 8: R 2 -> 10, L 0 -> 8.
    f.shift(slot(0), 8, 0);
    assert_eq!(
        x_order(&f),
        [(8, 0), (10, 0), (10, 2), (10, 1), (12, 1), (14, 2)]
    );
    // Move it back left by 2: L 8 -> 6, R 10 -> 8; the edges move down past nothing equal.
    f.shift(slot(0), -2, 0);
    assert_eq!(
        x_order(&f),
        [(6, 0), (8, 0), (10, 2), (10, 1), (12, 1), (14, 2)]
    );
    // Unit 1 moves left by 2 onto 8..10: L lands after the equal edge, R after unit 2's L.
    f.shift(slot(1), -2, 0);
    assert_eq!(
        x_order(&f),
        [(6, 0), (8, 0), (8, 1), (10, 2), (10, 1), (14, 2)]
    );
}

#[test]
fn an_unmoved_edge_stays_put_among_equals() {
    let mut f = Finder::new(4, 16, 16);
    f.insert(slot(0), b(0, 5, 0, 5));
    f.insert(slot(1), b(5, 9, 0, 5));
    // x: 0(0) 5(1) 5(0) 9(1). Unit 1 moves up by 0 in x but 2 in y: x entries untouched.
    let before = x_order(&f);
    f.shift(slot(1), 0, 2);
    assert_eq!(x_order(&f), before);
}

#[test]
fn shift_and_remove_of_an_absent_unit_do_nothing() {
    let mut f = Finder::new(2, 16, 16);
    f.shift(slot(0), 3, 3);
    f.remove(slot(0));
    assert_eq!(f.unit_count(), 0);
}

#[test]
fn remove_keeps_the_order_of_the_rest() {
    let mut f = Finder::new(4, 16, 16);
    for u in 0..3 {
        f.insert(slot(u), b(4, 8, 4, 8));
    }
    f.remove(slot(1));
    assert_eq!(x_order(&f), [(4, 2), (4, 0), (8, 2), (8, 0)]);
    assert!(!f.contains(slot(1)));
}

#[test]
fn an_edge_arriving_from_below_lands_before_equals() {
    let mut f = Finder::new(2, 16, 16);
    f.insert(slot(0), b(0, 1, 0, 1));
    f.insert(slot(1), b(5, 6, 0, 1));
    // x: 0(0) 1(0) 5(1) 6(1). Moving unit 0 right by 5 puts its R on 6 after passing 5(1).
    f.shift(slot(0), 5, 0);
    assert_eq!(x_order(&f), [(5, 0), (5, 1), (6, 0), (6, 1)]);
}

#[test]
fn widens_transparently_when_coordinates_exceed_i16() {
    let mut f = Finder::new(4, 16, 16);
    let mut m = Model::default();
    let boxes = [
        (0, b(32760, 32765, -10, 10)),
        (1, b(32770, 32790, -10, 10)),
        (2, b(-32770, -32760, 0, 5)),
    ];
    for &(u, bx) in &boxes {
        f.insert(slot(u), bx);
        m.insert(slot(u), bx);
        assert_same(&f, &m);
    }
    f.shift(slot(0), 10, -32770);
    m.shift(slot(0), 10, -32770);
    assert_same(&f, &m);
    f.remove(slot(1));
    m.remove(slot(1));
    assert_same(&f, &m);
}

#[test]
fn widens_on_shift_and_runs_wide_queries() {
    use super::{Origin, Rect};
    let mut f = Finder::new(8, 256, 160);
    let mut m = Model::default();
    f.close_generation_window();
    // Insert within i16 so storage begins narrow.
    for (u, bx, key) in [
        (0, b(32750, 32760, 10, 20), 1u8),
        (1, b(100, 120, 10, 25), 2u8),
        (2, b(115, 130, 15, 30), 3u8),
    ] {
        f.set_key(slot(u), key);
        f.insert(slot(u), bx);
        m.insert(slot(u), bx);
    }
    // Shift unit 0 past i16::MAX, triggering widening on shift.
    f.shift(slot(0), 20, 0);
    m.shift(slot(0), 20, 0);
    assert_same(&f, &m);
    assert_eq!(f.stored_box(slot(0)), Some(b(32770, 32780, 10, 20)));

    // Exercise border, border_each, border_query_keyed, area, sweep, and nearest on wide storage.
    let rect = Rect::new(95, 5, 135, 35);
    let mut out = Vec::new();
    f.border_query(rect, &mut out);
    assert_eq!(out, m.border(rect));
    let mut each = Vec::new();
    f.border_each(rect, |u| each.push(u));
    assert_eq!(each, out);
    let mut keyed = Vec::new();
    f.border_query_keyed(rect, 1 << 3, &mut keyed);
    assert_eq!(keyed, vec![slot(2)]);
    f.area_query(rect, &mut out);
    assert_eq!(out, m.area(rect, (256, 160)));
    f.movement_sweep(slot(1), 5, 5, &mut out);
    assert_eq!(out, m.sweep(slot(1), 5, 5));
    let pos_of = |u: Slot| {
        let bx = m.boxed(u).unwrap();
        (
            ((bx.left + bx.right) / 2) as i16,
            ((bx.top + bx.bottom) / 2) as i16,
        )
    };
    let nearest = f.nearest(
        Origin {
            x: 110,
            y: 17,
            unit: Some(slot(1)),
        },
        Rect::new(0, 0, 200, 200),
        pos_of,
        |_| true,
    );
    assert_eq!(nearest, Some(slot(2)));
    // copy_unit_edges returns false cleanly on wide storage.
    assert!(!f.copy_unit_edges(
        [0, 0, 200, 200],
        (100, 100),
        [0; 4],
        |_| true,
        |_, _, _, _| {
            panic!("wide storage should fall back");
        }
    ));
}

#[test]
fn widens_on_import_and_large_capacity() {
    // Import with coordinates outside i16 widens transparently.
    let x = vec![
        (slot(0), -40_000),
        (slot(0), -39_990),
        (slot(1), 40_000),
        (slot(1), 40_010),
    ];
    let y = vec![(slot(0), 0), (slot(1), 5), (slot(0), 10), (slot(1), 15)];
    let idx = vec![(slot(0), [0, 1, 0, 2]), (slot(1), [2, 3, 1, 3])];
    let f = Finder::from_arrays(4, 256, 160, &x, &y, &idx).unwrap();
    assert_eq!(f.stored_box(slot(0)), Some(b(-40_000, -39_990, 0, 10)));
    assert_eq!(f.stored_box(slot(1)), Some(b(40_000, 40_010, 5, 15)));

    // Capacity above 32,767 starts in wide storage and handles high slot indices.
    let cap = 33_000;
    let hi = slot(32_900);
    let mut big = Finder::new(cap, 256, 160);
    big.close_generation_window();
    big.insert(hi, b(10, 20, 10, 20));
    big.shift(hi, 5, -5);
    assert_eq!(big.stored_box(hi), Some(b(15, 25, 5, 15)));
    let mut out = Vec::new();
    big.border_query(super::Rect::new(0, 0, 30, 30), &mut out);
    assert_eq!(out, vec![hi]);
    big.remove(hi);
    assert!(!big.contains(hi));
}
