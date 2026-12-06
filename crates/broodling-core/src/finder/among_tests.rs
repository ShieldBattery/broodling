//! The candidate-list replay of the nearest-unit search against the walk itself.

use super::among::MAX_EXTENT;
use super::{Finder, FinderBox, Origin, Rect};
use crate::list::Slot;
use proptest::prelude::*;

fn s(i: usize) -> Slot {
    Slot::new(i)
}

/// A unit: position and `[left, top, right, bottom]` extents.
type Unit = ((i16, i16), [i32; 4]);

/// Extents from 1 to the largest of each side, small ones as likely as large ones.
fn extents() -> impl Strategy<Value = [i32; 4]> {
    let side = |m: i32| prop_oneof![1..=8i32, 1..=m];
    (
        side(MAX_EXTENT[0]),
        side(MAX_EXTENT[1]),
        side(MAX_EXTENT[2]),
        side(MAX_EXTENT[3]),
    )
        .prop_map(|(l, t, r, b)| [l, t, r, b])
}

/// Units inserted in order, each then moved by its shift (box and position together), so that
/// equal coordinates take the orders moves give them.
fn world(units: &[Unit], present: &[bool], shifts: &[(i16, i16)]) -> (Finder, Vec<(i16, i16)>) {
    let mut f = Finder::new(units.len().max(1), 256, 160);
    let mut pos: Vec<(i16, i16)> = units.iter().map(|u| u.0).collect();
    for (i, &((x, y), [l, t, r, b])) in units.iter().enumerate() {
        if !present[i] {
            continue;
        }
        let (x, y) = (i32::from(x), i32::from(y));
        f.insert(
            s(i),
            FinderBox {
                left: x - l,
                top: y - t,
                right: x + r,
                bottom: y + b,
            },
        );
    }
    for (i, &(dx, dy)) in shifts.iter().enumerate().take(units.len()) {
        if present[i] {
            f.shift(s(i), dx.into(), dy.into());
            pos[i] = (pos[i].0 + dx, pos[i].1 + dy);
        }
    }
    (f, pos)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]

    /// The replay gives the walk's unit, ties included, for any area and origin. A small span
    /// crowds the units, so that ties, equal edges and wide units straddling the area's sides
    /// are common.
    #[test]
    fn the_replay_gives_the_walks_answer(
        span in prop_oneof![Just(16i16), Just(64), Just(256), Just(800)],
        raw in prop::collection::vec(((any::<u16>(), any::<u16>()), extents()), 1..24),
        present in prop::collection::vec(prop::bool::weighted(0.9), 24),
        shifts in prop::collection::vec((-6..=6i16, -6..=6i16), 24),
        accept in prop::collection::vec(prop::bool::weighted(0.3), 24),
        listed_extra in prop::collection::vec(any::<bool>(), 24),
        area in (any::<u16>(), any::<u16>(), any::<u16>(), any::<u16>()),
        point in (any::<u16>(), any::<u16>()),
        from_unit in prop::option::of(0..24usize),
        bound in extents(),
    ) {
        let n = raw.len();
        // Units crowd around (500, 500); the area's sides are up to 400 away from it on each
        // side, so most areas leave room for the widest units and the replay decides.
        let m = |v: u16| 500 - span / 2 + (v % (span as u16)) as i16;
        // Every extent within the bound the replay is given.
        let units: Vec<Unit> = raw
            .iter()
            .map(|&((x, y), e)| ((m(x), m(y)), [0, 1, 2, 3].map(|s| e[s].min(bound[s]))))
            .collect();
        let (f, pos) = world(&units, &present, &shifts);
        let unit = from_unit.filter(|&u| u < n);
        let (ox, oy) = unit.map_or((m(point.0), m(point.1)), |u| pos[u]);
        let origin = Origin { x: ox, y: oy, unit: unit.map(s) };
        let side = |v: u16| (v % 400) as i16;
        let area = Rect::new(500 - side(area.0), 500 - side(area.1), 500 + side(area.2), 500 + side(area.3));
        let pred = |u: Slot| accept[u.index()];
        // Every accepted unit is listed, some others too, and one twice.
        let listed: Vec<Slot> = (0..n)
            .filter(|&i| accept[i] || listed_extra[i])
            .chain((0..n).filter(|&i| accept[i]).take(1))
            .map(s)
            .collect();
        let at = |u: Slot| pos[u.index()];
        let walked = f.nearest(origin, area, at, pred);
        let replayed = f.nearest_among(origin, area, at, listed, bound, pred);
        prop_assert_eq!(replayed, walked);
    }

    /// Replayed over the units `nearest_candidates` lists, the search gives the walk's unit.
    #[test]
    fn the_listed_candidates_give_the_walks_answer(
        span in prop_oneof![Just(16i16), Just(64), Just(256), Just(800)],
        raw in prop::collection::vec(((any::<u16>(), any::<u16>()), extents()), 1..24),
        present in prop::collection::vec(prop::bool::weighted(0.9), 24),
        shifts in prop::collection::vec((-6..=6i16, -6..=6i16), 24),
        accept in prop::collection::vec(prop::bool::weighted(0.5), 24),
        area in (any::<u16>(), any::<u16>(), any::<u16>(), any::<u16>()),
        point in (any::<u16>(), any::<u16>()),
        from_unit in prop::option::of(0..24usize),
        bound in extents(),
    ) {
        let n = raw.len();
        let m = |v: u16| 500 - span / 2 + (v % (span as u16)) as i16;
        let units: Vec<Unit> = raw
            .iter()
            .map(|&((x, y), e)| ((m(x), m(y)), [0, 1, 2, 3].map(|s| e[s].min(bound[s]))))
            .collect();
        let (mut f, pos) = world(&units, &present, &shifts);
        f.close_generation_window();
        let unit = from_unit.filter(|&u| u < n);
        let (ox, oy) = unit.map_or((m(point.0), m(point.1)), |u| pos[u]);
        let origin = Origin { x: ox, y: oy, unit: unit.map(s) };
        let side = |v: u16| (v % 400) as i16;
        let area = Rect::new(500 - side(area.0), 500 - side(area.1), 500 + side(area.2), 500 + side(area.3));
        let pred = |u: Slot| accept[u.index()];
        let mut listed = Vec::new();
        let at = |u: Slot| pos[u.index()];
        let walked = f.nearest(origin, area, at, pred);
        if f.nearest_candidates(origin, area, |u| listed.push(u)) {
            let replayed = f.nearest_among(origin, area, at, listed, bound, pred);
            prop_assert_eq!(replayed, walked);
        } else {
            prop_assert!(listed.is_empty());
        }
    }
}

#[test]
fn a_nearer_candidate_reached_later_wins() {
    // From (100, 100): unit 0 at (300, 100) is the first x-forward entry, unit 1 at (100, 160)
    // is reached by the y-forward cursor later but nearer.
    let units: [Unit; 2] = [((300, 100), [8, 8, 8, 8]), ((100, 160), [8, 8, 8, 8])];
    let (f, pos) = world(&units, &[true, true], &[]);
    let origin = Origin {
        x: 100,
        y: 100,
        unit: None,
    };
    let area = Rect::new(0, 0, 600, 600);
    let at = |u: Slot| pos[u.index()];
    let walked = f.nearest(origin, area, at, |_| true);
    assert_eq!(walked, Some(s(1)));
    assert_eq!(
        f.nearest_among(origin, area, at, [s(0), s(1)], MAX_EXTENT, |_| true),
        walked
    );
}

#[test]
fn a_tie_goes_to_the_candidate_reached_first() {
    // From (500, 500) both are 10 away: unit 0 at (510, 500), unit 1 at (509, 504). Unit 1's
    // left edge (501) is the x-forward cursor's first entry, before unit 0's bottom edge on the
    // y-forward cursor in the same round.
    let units: [Unit; 2] = [((510, 500), [8, 8, 8, 8]), ((509, 504), [8, 8, 8, 8])];
    let (f, pos) = world(&units, &[true, true], &[]);
    let origin = Origin {
        x: 500,
        y: 500,
        unit: None,
    };
    let area = Rect::new(0, 0, 1000, 1000);
    let at = |u: Slot| pos[u.index()];
    let walked = f.nearest(origin, area, at, |_| true);
    assert_eq!(walked, Some(s(1)));
    assert_eq!(
        f.nearest_among(origin, area, at, [s(0), s(1)], MAX_EXTENT, |_| true),
        walked
    );
}

#[test]
fn a_cursor_killed_exactly_at_the_bound_is_not_taken_as_arriving() {
    // The search from (500, 500) over [400, 600) can reach unit 0 only along x forward, and unit
    // 1, whose left edge 582 sits before unit 0's equal one and whose position is the area's
    // right side, kills that cursor first. With a left bound of 18, unit 0's edge plus the bound
    // is exactly 600: arrival is not proven, and the walk finds nothing. Units 2 and 3 kill the
    // two y cursors before they reach unit 0.
    let units: [Unit; 4] = [
        ((590, 500), [8, 8, 8, 8]),
        ((600, 300), [18, 8, 8, 8]),
        ((100, 399), [8, 8, 8, 95]),
        ((100, 600), [8, 95, 8, 8]),
    ];
    let (f, pos) = world(&units, &[true; 4], &[]);
    let origin = Origin {
        x: 500,
        y: 500,
        unit: None,
    };
    let area = Rect::new(400, 400, 600, 600);
    let at = |u: Slot| pos[u.index()];
    let only = |u: Slot| u == s(0);
    assert_eq!(f.nearest(origin, area, at, only), None);
    assert_eq!(
        f.nearest_among(origin, area, at, [s(0)], [18, 95, 8, 95], only),
        None
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4000))]

    /// With the generation window closed, a unit is in a border query's result exactly when
    /// the single-unit test says so.
    #[test]
    fn border_membership_matches_the_query(
        raw in prop::collection::vec(((0..300i16, 0..300i16), extents()), 1..24),
        present in prop::collection::vec(prop::bool::weighted(0.9), 24),
        shifts in prop::collection::vec((-6..=6i16, -6..=6i16), 24),
        rect in (-50..350i16, -50..350i16, -50..350i16, -50..350i16),
    ) {
        let (mut f, _) = world(&raw, &present, &shifts);
        f.close_generation_window();
        let rect = Rect::new(rect.0, rect.1, rect.2, rect.3);
        let mut found = Vec::with_capacity(raw.len() + 1);
        f.border_query(rect, &mut found);
        for i in 0..raw.len() {
            prop_assert_eq!(f.border_query_holds(rect, s(i)), found.contains(&s(i)), "unit {}", i);
        }
    }
}
