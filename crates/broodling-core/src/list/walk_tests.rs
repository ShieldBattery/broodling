//! The consequences listed in kernel spec 3.3, each as a named test, plus a randomized check of
//! both walk disciplines against a model of the semantics.

use super::model::World;
use super::*;
use proptest::prelude::*;

const A: usize = 0;
const B: usize = 1;

/// Visit list `A` with a choose-before walk, calling `body(world, visit_index, slot)`.
fn walk_before(w: &mut World, mut body: impl FnMut(&mut World, usize, usize)) -> Vec<usize> {
    let mut walk = ChooseBefore::new(&w.lists[A]);
    let mut seen = vec![];
    while let Some(s) = walk.advance(&w.links) {
        body(w, seen.len(), s.index());
        seen.push(s.index());
        w.check();
    }
    seen
}

/// Visit list `A` with a choose-after walk, calling `body(world, visit_index, slot)`.
fn walk_after(w: &mut World, mut body: impl FnMut(&mut World, usize, usize)) -> Vec<usize> {
    let mut walk = ChooseAfter::new(&w.lists[A]);
    let mut seen = vec![];
    while let Some(s) = walk.advance(&w.links) {
        body(w, seen.len(), s.index());
        seen.push(s.index());
        w.check();
    }
    seen
}

#[test]
fn unmutated_walks_visit_every_element_in_order() {
    let mut w = World::with_lists(5, &[&[3, 1, 4, 0]]);
    assert_eq!(walk_before(&mut w, |_, _, _| {}), [3, 1, 4, 0]);
    assert_eq!(walk_after(&mut w, |_, _, _| {}), [3, 1, 4, 0]);
    let mut empty = World::new(2, 1);
    assert!(walk_before(&mut empty, |_, _, _| {}).is_empty());
    assert!(walk_after(&mut empty, |_, _, _| {}).is_empty());
}

#[test]
fn choose_before_is_unaffected_by_the_current_element_being_removed() {
    let mut w = World::with_lists(6, &[&[0, 1, 2, 3]]);
    let seen = walk_before(&mut w, |w, _, s| w.detach(s));
    assert_eq!(seen, [0, 1, 2, 3]);
    assert!(w.lists[A].is_empty());
}

#[test]
fn choose_before_follows_the_chosen_next_element_to_another_list_at_head() {
    let mut w = World::with_lists(8, &[&[0, 1, 2], &[5, 6]]);
    let seen = walk_before(&mut w, |w, n, _| {
        if n == 0 {
            w.push_head(B, 1);
        }
    });
    // Element 1 was chosen before 0's body moved it to B's head: the walk continues along B.
    assert_eq!(seen, [0, 1, 5, 6]);
    assert_eq!(w.real(A), [0, 2]);
}

#[test]
fn choose_before_follows_the_chosen_next_element_to_another_list_at_second() {
    let mut w = World::with_lists(8, &[&[0, 1, 2], &[5, 6]]);
    let seen = walk_before(&mut w, |w, n, _| {
        if n == 0 {
            w.insert_second(B, 1);
        }
    });
    assert_eq!(seen, [0, 1, 6]);
}

#[test]
fn choose_before_does_not_visit_an_element_inserted_at_second_even_at_the_head() {
    let mut w = World::with_lists(8, &[&[0, 1, 2]]);
    let seen = walk_before(&mut w, |w, n, _| {
        if n == 0 {
            w.insert_second(A, 7);
        }
    });
    // The next element (1) was chosen before the body inserted 7 behind the head.
    assert_eq!(seen, [0, 1, 2]);
    assert_eq!(w.real(A), [0, 7, 1, 2]);
}

#[test]
fn choose_before_keeps_going_when_the_current_element_moves_itself() {
    let mut w = World::with_lists(8, &[&[0, 1, 2], &[5]]);
    let seen = walk_before(&mut w, |w, n, s| {
        if n == 1 {
            w.push_head(B, s);
        }
    });
    assert_eq!(seen, [0, 1, 2]);
    assert_eq!(w.real(B), [1, 5]);
}

#[test]
fn choose_after_visits_an_element_inserted_at_second_when_the_walk_is_at_the_head() {
    let mut w = World::with_lists(8, &[&[0, 1, 2]]);
    let seen = walk_after(&mut w, |w, n, _| {
        if n == 0 {
            w.insert_second(A, 7);
        }
    });
    assert_eq!(seen, [0, 7, 1, 2]);
}

#[test]
fn choose_after_skips_an_element_inserted_at_second_once_the_walk_has_left_the_head() {
    let mut w = World::with_lists(8, &[&[0, 1, 2, 3]]);
    let seen = walk_after(&mut w, |w, n, _| {
        if n == 1 {
            // The walk is at element 1, so the new element lands after 0 and before 1:
            // insertion at the second position is behind the walk.
            w.insert_second(A, 7);
        }
    });
    assert_eq!(seen, [0, 1, 2, 3]);
    assert_eq!(w.real(A), [0, 7, 1, 2, 3]);
}

#[test]
fn choose_after_follows_an_element_that_moved_itself_to_another_list() {
    let mut w = World::with_lists(8, &[&[0, 1, 2], &[5, 6]]);
    let seen = walk_after(&mut w, |w, n, s| {
        if n == 1 {
            w.push_head(B, s);
        }
    });
    // Element 1 moved to B's head, so the walk goes on to 5 and 6 and never sees 2.
    assert_eq!(seen, [0, 1, 5, 6]);
    assert_eq!(w.real(A), [0, 2]);
}

#[test]
fn choose_after_ends_when_the_current_element_is_removed() {
    // The removed element's links are reset, so there is nothing to follow. The spec does not
    // say whether the game leaves stale links; see the module report.
    let mut w = World::with_lists(8, &[&[0, 1, 2]]);
    let seen = walk_after(&mut w, |w, n, s| {
        if n == 1 {
            w.detach(s);
        }
    });
    assert_eq!(seen, [0, 1]);
}

#[test]
fn choose_after_skips_a_next_element_moved_away_by_the_current_body() {
    let mut w = World::with_lists(8, &[&[0, 1, 2], &[5]]);
    let seen = walk_after(&mut w, |w, n, _| {
        if n == 0 {
            w.push_head(B, 1);
        }
    });
    assert_eq!(seen, [0, 2]);
}

#[test]
fn both_walks_can_start_from_a_slot() {
    let w = World::with_lists(4, &[&[0, 1, 2]]);
    let mut b = ChooseBefore::starting_at(Slot::new(1));
    assert_eq!(b.advance(&w.links), Some(Slot::new(1)));
    assert_eq!(b.advance(&w.links), Some(Slot::new(2)));
    assert_eq!(b.advance(&w.links), None);
    let mut a = ChooseAfter::starting_at(Slot::NONE);
    assert_eq!(a.advance(&w.links), None);
}

// ---- Randomized: both disciplines against a model of the semantics. ----

#[derive(Clone, Copy, Debug)]
enum Who {
    Current,
    Next,
    Fresh,
}

#[derive(Clone, Copy, Debug)]
enum Action {
    Nothing,
    Detach(Who),
    Move {
        who: Who,
        list: usize,
        at_head: bool,
    },
}

fn who() -> impl Strategy<Value = Who> {
    prop_oneof![Just(Who::Current), Just(Who::Next), Just(Who::Fresh)]
}

fn action() -> impl Strategy<Value = Action> {
    prop_oneof![
        Just(Action::Nothing),
        who().prop_map(Action::Detach),
        (who(), 0..2usize, any::<bool>()).prop_map(|(who, list, at_head)| Action::Move {
            who,
            list,
            at_head
        }),
    ]
}

/// Apply one body action to world (real and model together).
fn apply(w: &mut World, cur: usize, action: Action) {
    let target = |who: Who, w: &World| match who {
        Who::Current => Some(cur),
        Who::Next => w.model.next_of(cur),
        Who::Fresh => w.model.first_detached(w.slots()),
    };
    match action {
        Action::Nothing => {}
        Action::Detach(who) => {
            if let Some(t) = target(who, w) {
                w.detach(t);
            }
        }
        Action::Move { who, list, at_head } => {
            if let Some(t) = target(who, w) {
                w.insert(list, t, at_head);
            }
        }
    }
}

const MAX_VISITS: usize = 60;

proptest! {
    #[test]
    fn choose_before_matches_the_model(
        initial in prop::sample::subsequence((0..10usize).collect::<Vec<_>>(), 0..10),
        other in prop::sample::subsequence((0..10usize).collect::<Vec<_>>(), 0..10),
        actions in prop::collection::vec(action(), MAX_VISITS),
    ) {
        let (mut w, other) = setup(&initial, &other);
        let mut walk = ChooseBefore::new(&w.lists[A]);
        let mut expected = w.model.lists[A].first().copied();
        for action in actions {
            let got = walk.advance(&w.links).map(Slot::index);
            prop_assert_eq!(got, expected);
            let Some(cur) = got else { break };
            // The model's discipline: the successor is read before the body runs.
            expected = w.model.next_of(cur);
            apply(&mut w, cur, action);
            w.check();
        }
        let _ = other;
    }

    #[test]
    fn choose_after_matches_the_model(
        initial in prop::sample::subsequence((0..10usize).collect::<Vec<_>>(), 0..10),
        other in prop::sample::subsequence((0..10usize).collect::<Vec<_>>(), 0..10),
        actions in prop::collection::vec(action(), MAX_VISITS),
    ) {
        let (mut w, _) = setup(&initial, &other);
        let mut walk = ChooseAfter::new(&w.lists[A]);
        let mut expected = w.model.lists[A].first().copied();
        for action in actions {
            let got = walk.advance(&w.links).map(Slot::index);
            prop_assert_eq!(got, expected);
            let Some(cur) = got else { break };
            apply(&mut w, cur, action);
            // The model's discipline: the successor is read after the body has run.
            expected = w.model.next_of(cur);
            w.check();
        }
    }
}

/// Two lists over 10 slots: `initial` on A, and those of `other` not already placed on B.
fn setup(initial: &[usize], other: &[usize]) -> (World, Vec<usize>) {
    let b: Vec<usize> = other
        .iter()
        .copied()
        .filter(|s| !initial.contains(s))
        .collect();
    let w = World::with_lists(10, &[initial, &b]);
    (w, b)
}
