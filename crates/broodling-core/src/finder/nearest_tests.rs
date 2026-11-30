//! Nearest-unit search tests (spec 4.4).

use super::{Finder, FinderBox, Origin, Rect};
use crate::geom::approximate_distance;
use crate::list::Slot;
use proptest::prelude::*;
use std::cell::RefCell;

fn s(i: usize) -> Slot {
    Slot::new(i)
}

/// Units at the given positions, each with the box `position +- 1`, inserted in order.
fn world(positions: &[(i16, i16)]) -> Finder {
    let mut f = Finder::new(positions.len().max(1), 16, 16);
    for (i, &(x, y)) in positions.iter().enumerate() {
        f.insert(
            s(i),
            FinderBox {
                left: i32::from(x) - 1,
                top: i32::from(y) - 1,
                right: i32::from(x) + 1,
                bottom: i32::from(y) + 1,
            },
        );
    }
    f
}

fn point(x: i16, y: i16) -> Origin {
    Origin { x, y, unit: None }
}

const ALL: Rect = Rect::new(0, 0, 100, 100);

#[test]
fn ties_go_to_the_first_found_in_cursor_order() {
    // Equidistant units at x = 40 and x = 60 on the same row: x backward runs first.
    let pos = [(60, 50), (40, 50)];
    let f = world(&pos);
    let got = f.nearest(point(50, 50), ALL, |u| pos[u.index()], |_| true);
    assert_eq!(got, Some(s(1)));
    // The same units with the roles swapped in the array still give the backward unit.
    let pos = [(40, 50), (60, 50)];
    let f = world(&pos);
    let got = f.nearest(point(50, 50), ALL, |u| pos[u.index()], |_| true);
    assert_eq!(got, Some(s(0)));
}

#[test]
fn a_tie_depends_on_the_equal_coordinate_order() {
    // Units 0 (below) and 1 (above) share x edges 49 and 51; unit 1 was inserted last so its
    // edges sit first: x array [49(1) 49(0) 51(1) 51(0)]. The backward cursor starts at 49(0).
    let pos = [(50, 60), (50, 40)];
    let f = world(&pos);
    let got = f.nearest(point(50, 50), ALL, |u| pos[u.index()], |_| true);
    assert_eq!(got, Some(s(0)));
}

#[test]
fn predicate_runs_once_per_in_area_edge_before_the_distance_test() {
    // One unit at (60, 50): x edge 59 (forward), y edges 49 (backward) and 51 (forward) are
    // reached in the first round; its x edge 61 is outside the shrunken area afterwards.
    let pos = [(60, 50)];
    let f = world(&pos);
    let calls = RefCell::new(0);
    let got = f.nearest(
        point(50, 50),
        ALL,
        |u| pos[u.index()],
        |_| {
            *calls.borrow_mut() += 1;
            true
        },
    );
    assert_eq!(got, Some(s(0)));
    assert_eq!(*calls.borrow(), 3);
}

#[test]
fn a_rejected_unit_still_costs_its_predicate_calls_and_never_wins() {
    let pos = [(55, 50), (80, 50)];
    let f = world(&pos);
    let calls = RefCell::new(Vec::new());
    let got = f.nearest(
        point(50, 50),
        ALL,
        |u| pos[u.index()],
        |u| {
            calls.borrow_mut().push(u.index());
            u.index() != 0
        },
    );
    assert_eq!(got, Some(s(1)));
    // Unit 0 is asked about on every in-area edge the cursors reach: more than once.
    assert!(calls.borrow().iter().filter(|&&u| u == 0).count() >= 2);
}

#[test]
fn the_area_shrinks_after_an_improving_round() {
    // A at (55, 50) is found in round 1 (distance 5); B at (80, 60) is then outside the shrunk
    // area [45, 55) x [45, 55) and the predicate is never asked about it.
    let pos = [(55, 50), (80, 60)];
    let f = world(&pos);
    let seen = RefCell::new(Vec::new());
    let got = f.nearest(
        point(50, 50),
        ALL,
        |u| pos[u.index()],
        |u| {
            seen.borrow_mut().push(u.index());
            true
        },
    );
    assert_eq!(got, Some(s(0)));
    assert!(!seen.borrow().contains(&1));
    assert_eq!(*seen.borrow(), [0, 0, 0]);
}

#[test]
fn a_unit_origin_excludes_itself_and_starts_at_its_own_entries() {
    let pos = [(50, 50), (53, 50), (46, 50)];
    let f = world(&pos);
    let from = Origin {
        x: 50,
        y: 50,
        unit: Some(s(0)),
    };
    let got = f.nearest(from, ALL, |u| pos[u.index()], |_| true);
    assert_eq!(got, Some(s(1)));
    // A hidden unit (not in the finder) searches from its position and is still excluded.
    let mut g = Finder::new(3, 16, 16);
    g.insert(
        s(1),
        FinderBox {
            left: 52,
            top: 49,
            right: 54,
            bottom: 51,
        },
    );
    g.insert(
        s(2),
        FinderBox {
            left: 45,
            top: 49,
            right: 47,
            bottom: 51,
        },
    );
    let got = g.nearest(from, ALL, |u| pos[u.index()], |_| true);
    assert_eq!(got, Some(s(1)));
}

#[test]
fn nothing_closer_than_the_initial_bound_gives_none() {
    let pos = [(0, 0)];
    let f = world(&pos);
    // Unit 0 is at the area's top-left corner, but the area excludes everything else.
    let got = f.nearest(
        point(50, 50),
        Rect::new(10, 10, 20, 20),
        |u| pos[u.index()],
        |_| true,
    );
    assert_eq!(got, None);
    let empty = Finder::new(1, 16, 16);
    assert_eq!(empty.nearest(point(1, 1), ALL, |_| (0, 0), |_| true), None);
}

fn brute(
    pos: &[(i16, i16)],
    present: &[bool],
    origin: Origin,
    area: Rect,
    pred: impl Fn(usize) -> bool,
) -> Option<i32> {
    let (ox, oy) = (i32::from(origin.x), i32::from(origin.y));
    let mut best = approximate_distance(
        (i32::from(area.right) - ox).max(ox - i32::from(area.left)),
        (i32::from(area.bottom) - oy).max(oy - i32::from(area.top)),
    );
    let mut found = None;
    for (i, &(x, y)) in pos.iter().enumerate() {
        let inside = x >= area.left && x < area.right && y >= area.top && y < area.bottom;
        if !present[i] || !inside || origin.unit == Some(s(i)) || !pred(i) {
            continue;
        }
        let d = approximate_distance(i32::from(x) - ox, i32::from(y) - oy);
        if d < best {
            best = d;
            found = Some(d);
        }
    }
    found
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(600))]

    /// The distance found equals the brute-force minimum over every candidate, whatever the
    /// insertion order, and the winner is a candidate at that distance.
    #[test]
    fn nearest_distance_is_the_brute_force_minimum(
        pos in prop::collection::vec((0..40i16, 0..40i16), 1..9),
        present in prop::collection::vec(any::<bool>(), 9),
        margins in (2..30i16, 2..30i16, 3..30i16, 3..30i16),
        origin in (0..40i16, 0..40i16),
        from_unit in prop::option::of(0..9usize),
        modulus in 1..4usize,
    ) {
        let n = pos.len();
        let mut f = Finder::new(n, 16, 16);
        for (i, &(x, y)) in pos.iter().enumerate().filter(|(i, _)| present[*i]) {
            f.insert(s(i), FinderBox {
                left: i32::from(x) - 1, top: i32::from(y) - 1,
                right: i32::from(x) + 1, bottom: i32::from(y) + 1,
            });
        }
        let unit = from_unit.filter(|&u| u < n).map(s);
        let (ox, oy) = unit.map_or(origin, |u| pos[u.index()]);
        // A backward cursor only stops at the area's low side and a forward one at its high
        // side (spec 4.4), so units whose position lies just beyond the other side can be tested
        // when the box edges straddle it. Keeping the origin two pixels inside rules that out.
        let area = Rect::new(ox - margins.0, oy - margins.1, ox + margins.2, oy + margins.3);
        let origin = Origin { x: ox, y: oy, unit };
        let pred = |i: usize| !i.is_multiple_of(modulus);
        let got = f.nearest(origin, area, |u| pos[u.index()], |u| pred(u.index()));
        let want = brute(&pos, &present[..n], origin, area, pred);
        match (got, want) {
            (None, None) => {}
            (Some(u), Some(d)) => {
                let (x, y) = pos[u.index()];
                prop_assert_eq!(approximate_distance(i32::from(x) - i32::from(ox), i32::from(y) - i32::from(oy)), d);
                prop_assert!(pred(u.index()) && present[u.index()] && origin.unit != Some(u));
            }
            other => prop_assert!(false, "mismatch {:?}", other),
        }
    }
}
