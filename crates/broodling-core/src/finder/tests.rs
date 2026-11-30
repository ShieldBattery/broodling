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
    f.axes[0]
        .iter()
        .map(|e| (e.coord, e.unit.index()))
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
    assert!(f.axes[0][0].high);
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
