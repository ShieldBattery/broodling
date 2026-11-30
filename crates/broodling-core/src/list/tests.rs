use super::model::World;
use super::*;
use proptest::prelude::*;

#[test]
fn slot_none_is_distinct_and_default() {
    assert!(Slot::NONE.is_none());
    assert_eq!(Slot::default(), Slot::NONE);
    assert_eq!(Slot::new(3399).index(), 3399);
    assert_eq!(Slot::new(3).get(), Some(Slot::new(3)));
    assert_eq!(Slot::NONE.get(), None);
}

#[test]
fn insert_second_into_empty_list_makes_head_and_tail() {
    let mut w = World::new(4, 1);
    w.insert_second(0, 2);
    w.check();
    assert_eq!(w.real(0), [2]);
    assert_eq!(w.lists[0].head(), Slot::new(2));
    assert_eq!(w.lists[0].tail(), Slot::new(2));
}

#[test]
fn insert_second_into_one_element_list_changes_the_tail() {
    let mut w = World::with_lists(4, &[&[0]]);
    w.insert_second(0, 1);
    w.check();
    assert_eq!(w.real(0), [0, 1]);
    assert_eq!(w.lists[0].tail(), Slot::new(1));
}

#[test]
fn insert_second_into_longer_list_keeps_the_tail() {
    let mut w = World::with_lists(6, &[&[0, 1, 2]]);
    w.insert_second(0, 5);
    w.check();
    assert_eq!(w.real(0), [0, 5, 1, 2]);
    assert_eq!(w.lists[0].tail(), Slot::new(2));
    assert_eq!(w.lists[0].head(), Slot::new(0));
}

#[test]
fn push_head_into_empty_and_nonempty_lists() {
    let mut w = World::new(4, 1);
    w.push_head(0, 1);
    assert_eq!(w.lists[0].tail(), Slot::new(1));
    w.push_head(0, 3);
    w.check();
    assert_eq!(w.real(0), [3, 1]);
    assert_eq!(w.lists[0].tail(), Slot::new(1));
}

#[test]
fn unlink_head_middle_tail_and_only_element() {
    let mut w = World::with_lists(6, &[&[0, 1, 2, 3]]);
    w.detach(1);
    w.check();
    assert_eq!(w.real(0), [0, 2, 3]);
    w.detach(3);
    w.check();
    assert_eq!(w.lists[0].tail(), Slot::new(2));
    w.detach(0);
    w.check();
    assert_eq!(w.lists[0].head(), Slot::new(2));
    w.detach(2);
    w.check();
    assert!(w.lists[0].is_empty());
}

#[test]
fn unlink_resets_the_removed_slots_links() {
    let mut w = World::with_lists(3, &[&[0, 1, 2]]);
    w.detach(1);
    assert_eq!(w.links[1], Link::UNLINKED);
}

#[test]
fn pop_head_removes_in_order() {
    let mut w = World::with_lists(3, &[&[2, 0, 1]]);
    let mut got = vec![];
    while let Some(s) = w.lists[0].pop_head(&mut w.links) {
        got.push(s.index());
    }
    assert_eq!(got, [2, 0, 1]);
    assert!(w.lists[0].is_empty());
}

#[test]
fn next_of_reads_the_link() {
    let w = World::with_lists(3, &[&[2, 0, 1]]);
    assert_eq!(next_of(&w.links, Slot::new(2)), Slot::new(0));
    assert_eq!(next_of(&w.links, Slot::new(1)), Slot::NONE);
}

#[test]
fn validate_rejects_a_broken_back_link_and_a_cycle() {
    let mut w = World::with_lists(3, &[&[0, 1, 2]]);
    w.links[1].prev = Slot::new(2);
    assert!(!w.lists[0].validate(&w.links));
    let mut w = World::with_lists(3, &[&[0, 1, 2]]);
    w.links[2].next = Slot::new(1);
    w.links[1].prev = Slot::new(0);
    assert!(!w.lists[0].validate(&w.links));
}

#[test]
fn three_lists_share_one_link_set_without_interference() {
    let mut w = World::with_lists(9, &[&[0, 1], &[2, 3, 4], &[5]]);
    w.insert_second(2, 8);
    w.insert_second(0, 7);
    w.detach(3);
    w.check();
    assert_eq!(w.real(0), [0, 7, 1]);
    assert_eq!(w.real(1), [2, 4]);
    assert_eq!(w.real(2), [5, 8]);
}

#[derive(Clone, Debug)]
enum Op {
    Second {
        set: usize,
        slot: usize,
        list: usize,
    },
    Head {
        set: usize,
        slot: usize,
        list: usize,
    },
    Unlink {
        set: usize,
        slot: usize,
    },
}

fn op_strategy(slots: usize) -> impl Strategy<Value = Op> {
    let set = 0..2usize;
    let slot = 0..slots;
    let list = 0..3usize;
    prop_oneof![
        (set.clone(), slot.clone(), list.clone()).prop_map(|(set, slot, list)| Op::Second {
            set,
            slot,
            list
        }),
        (set.clone(), slot.clone(), list).prop_map(|(set, slot, list)| Op::Head {
            set,
            slot,
            list
        }),
        (set, slot).prop_map(|(set, slot)| Op::Unlink { set, slot }),
    ]
}

proptest! {
    /// Two independent link sets over the same slot indices, each with three lists, driven by
    /// random operations and compared with the model after every one. The untouched set's raw
    /// links must not change at all.
    #[test]
    fn lists_match_the_model_and_link_sets_are_independent(
        ops in prop::collection::vec(op_strategy(10), 0..120)
    ) {
        let mut sets = [World::new(10, 3), World::new(10, 3)];
        for op in ops {
            let (set, other) = match op {
                Op::Second { set, .. } | Op::Head { set, .. } | Op::Unlink { set, .. } => {
                    (set, 1 - set)
                }
            };
            let untouched = sets[other].links.clone();
            match op {
                Op::Second { slot, list, .. } => sets[set].insert_second(list, slot),
                Op::Head { slot, list, .. } => sets[set].push_head(list, slot),
                Op::Unlink { slot, .. } => sets[set].detach(slot),
            }
            sets[set].check();
            prop_assert_eq!(&sets[other].links, &untouched);
            sets[other].check();
        }
    }
}

/// Build a list of `order` over `n` fresh links.
fn plain(n: usize, order: &[usize]) -> (Vec<Link>, List) {
    let mut links = vec![Link::UNLINKED; n];
    let mut list = List::EMPTY;
    for &i in order.iter().rev() {
        list.push_head(&mut links, Slot::new(i));
    }
    (links, list)
}

fn order(links: &[Link], list: &List) -> Vec<usize> {
    list.iter(links).map(Slot::index).collect()
}

#[test]
fn insert_before_and_after_place_next_to_the_anchor() {
    let (mut links, mut list) = plain(6, &[0, 1, 2]);
    list.insert_before(&mut links, Slot::new(1), Slot::new(3));
    list.insert_after(&mut links, Slot::new(1), Slot::new(4));
    assert_eq!(order(&links, &list), [0, 3, 1, 4, 2]);
    assert!(list.validate(&links));
}

#[test]
fn insert_before_head_and_after_tail_move_the_ends() {
    let (mut links, mut list) = plain(4, &[0]);
    list.insert_before(&mut links, Slot::new(0), Slot::new(1));
    list.insert_after(&mut links, Slot::new(0), Slot::new(2));
    assert_eq!(order(&links, &list), [1, 0, 2]);
    assert_eq!((list.head(), list.tail()), (Slot::new(1), Slot::new(2)));
    assert!(list.validate(&links));
}
