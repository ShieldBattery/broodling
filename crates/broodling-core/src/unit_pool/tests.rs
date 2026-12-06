use super::*;
use crate::limits::PoolLimits;
use proptest::prelude::*;

fn pool(capacity: u32) -> (UnitPool, Vec<Link>) {
    let mut links = vec![Link::UNLINKED; capacity as usize];
    let pool = UnitPool::new(capacity, &mut links);
    (pool, links)
}

fn free_order(pool: &UnitPool, links: &[Link]) -> Vec<usize> {
    pool.free_list().iter(links).map(Slot::index).collect()
}

#[test]
fn initial_free_list_is_zero_then_descending() {
    let (p, links) = pool(6);
    assert_eq!(free_order(&p, &links), [0, 5, 4, 3, 2, 1]);
    assert!(p.free_list().validate(&links));
    assert_eq!(p.count(), 0);
}

#[test]
fn initial_order_holds_at_both_real_capacities() {
    for limits in [PoolLimits::LEGACY, PoolLimits::EXTENDED] {
        let n = limits.units as usize;
        let mut links = vec![Link::UNLINKED; n];
        let p = UnitPool::new(limits.units, &mut links);
        let order = free_order(&p, &links);
        assert_eq!(order.len(), n);
        assert_eq!(order[..3], [0, n - 1, n - 2]);
        assert_eq!(order[n - 1], 1);
        assert!(order[1..].windows(2).all(|w| w[0] == w[1] + 1));
        assert_eq!(p.capacity(), limits.units);
    }
}

#[test]
fn first_allocations_are_zero_then_n_minus_one_then_n_minus_two() {
    let (mut p, mut links) = pool(10);
    let slots: Vec<usize> = (0..3)
        .map(|_| p.allocate(&mut links).unwrap().0.index())
        .collect();
    assert_eq!(slots, [0, 9, 8]);
    assert_eq!(p.count(), 3);
}

#[test]
fn a_freed_slot_is_reused_after_exactly_one_other_allocation() {
    let (mut p, mut links) = pool(10);
    let (a, _) = p.allocate(&mut links).unwrap();
    let (b, _) = p.allocate(&mut links).unwrap();
    assert_eq!((a.index(), b.index()), (0, 9));
    p.release(&mut links, a);
    assert_eq!(free_order(&p, &links)[..3], [8, 0, 7]);
    assert_eq!(p.allocate(&mut links).unwrap().0.index(), 8);
    assert_eq!(p.allocate(&mut links).unwrap().0.index(), 0);
    assert_eq!(p.allocate(&mut links).unwrap().0.index(), 7);
}

#[test]
fn freeing_into_a_fully_allocated_pool_makes_it_the_only_free_slot() {
    let (mut p, mut links) = pool(3);
    let all: Vec<Slot> = (0..3).map(|_| p.allocate(&mut links).unwrap().0).collect();
    assert!(p.free_list().is_empty());
    p.release(&mut links, all[1]);
    assert_eq!(free_order(&p, &links), [all[1].index()]);
    p.release(&mut links, all[0]);
    // Second position: behind the existing head.
    assert_eq!(free_order(&p, &links), [all[1].index(), all[0].index()]);
}

#[test]
fn allocation_fails_when_count_reaches_capacity_and_changes_nothing() {
    let (mut p, mut links) = pool(3);
    for _ in 0..3 {
        assert!(p.allocate(&mut links).is_some());
    }
    let before = (links.clone(), p.count(), p.counters.clone());
    assert!(p.peek_free().is_none());
    assert!(p.allocate(&mut links).is_none());
    assert_eq!((links, p.count(), p.counters.clone()), before);
}

#[test]
fn peek_without_commit_leaves_the_slot_at_the_head() {
    let (mut p, mut links) = pool(4);
    let first = p.peek_free().unwrap();
    assert_eq!(p.peek_free(), Some(first));
    assert_eq!(p.counter(first), 0);
    assert_eq!(p.count(), 0);
    assert_eq!(p.allocate(&mut links).unwrap().0, first);
}

#[test]
fn first_unit_in_a_slot_has_counter_one_and_tag_slot_plus_one_with_counter() {
    let (mut p, mut links) = pool(10);
    let (slot, tag) = p.allocate(&mut links).unwrap();
    assert_eq!(slot.index(), 0);
    assert_eq!(p.counter(slot), 1);
    assert_eq!(tag.raw(), (1 << 11) | 1);
    let (slot, tag) = p.allocate(&mut links).unwrap();
    assert_eq!(slot.index(), 9);
    assert_eq!(tag.raw(), (1 << 11) | 10);
}

#[test]
fn counter_survives_free_and_wraps_at_32() {
    let (mut p, mut links) = pool(1);
    let mut seen = vec![];
    for _ in 0..34 {
        let (slot, _) = p.allocate(&mut links).unwrap();
        seen.push(p.counter(slot));
        p.release(&mut links, slot);
    }
    let expected: Vec<u8> = (1..=34u32).map(|n| (n % 32) as u8).collect();
    assert_eq!(seen, expected);
    assert_eq!(seen[30..], [31, 0, 1, 2]);
}

#[test]
fn tag_shift_is_11_up_to_1700_and_13_above() {
    for (capacity, shift) in [(1u32, 11u32), (1700, 11), (1701, 13), (3400, 13)] {
        let (mut p, mut links) = pool(capacity);
        let (_, tag) = p.allocate(&mut links).unwrap();
        assert_eq!(tag.raw(), (1 << shift) | 1, "capacity {capacity}");
    }
}

#[test]
fn tags_round_trip_at_both_capacities_for_every_slot_and_counter() {
    for capacity in [1700u32, 3400] {
        let (mut p, mut links) = pool(capacity);
        // Drive every slot through 32+ uses, checking each tag as it is issued.
        let mut live: Vec<Slot> = Vec::new();
        for round in 1..=33u32 {
            while let Some((slot, tag)) = p.allocate(&mut links) {
                assert_eq!(p.lookup(tag), Some(slot));
                assert_eq!(p.tag_of(slot), tag);
                assert_eq!(u32::from(p.counter(slot)), round % 32);
                live.push(slot);
            }
            assert_eq!(live.len(), capacity as usize);
            for slot in live.drain(..) {
                p.release(&mut links, slot);
            }
        }
    }
}

#[test]
fn highest_slot_and_counter_survive_the_encoding() {
    let (mut p, mut links) = pool(3400);
    p.counters[3399] = 30;
    assert_eq!(p.allocate(&mut links).unwrap().0.index(), 0);
    let (slot, tag) = p.allocate(&mut links).unwrap();
    assert_eq!(slot.index(), 3399);
    assert_eq!(p.counter(slot), 31);
    assert_eq!(tag.raw(), (31 << 13) | 3400);
    assert_eq!(p.lookup(tag), Some(slot));
}

#[test]
fn tag_fits_16_bits_at_legacy_capacity_but_not_at_extended() {
    let (mut p, mut links) = pool(1700);
    p.counters.fill(31);
    p.counters[0] = 30;
    let (_, tag) = p.allocate(&mut links).unwrap();
    assert!(tag.raw() <= 0xFFFF);
    let (mut p, mut links) = pool(3400);
    p.counters[0] = 30;
    let (_, tag) = p.allocate(&mut links).unwrap();
    assert_eq!(tag.raw(), (31 << 13) | 1);
    assert!(tag.raw() > 0xFFFF);
}

#[test]
fn a_stale_tag_is_rejected_after_the_slot_is_reused() {
    let (mut p, mut links) = pool(4);
    let (slot, old) = p.allocate(&mut links).unwrap();
    p.release(&mut links, slot);
    // The slot is second in line: take the head, then the slot again.
    p.allocate(&mut links).unwrap();
    let (again, new) = p.allocate(&mut links).unwrap();
    assert_eq!(again, slot);
    assert_ne!(old, new);
    assert_eq!(p.lookup(old), None);
    assert_eq!(p.lookup(new), Some(slot));
}

#[test]
fn a_freed_but_not_reused_slots_old_tag_still_matches_its_counter() {
    // Rejecting removed or dying units is the caller's job; the pool only checks shape and
    // counter, so a freed slot's tag still resolves until the slot is reinitialized.
    let (mut p, mut links) = pool(4);
    let (slot, tag) = p.allocate(&mut links).unwrap();
    p.release(&mut links, slot);
    assert_eq!(p.lookup(tag), Some(slot));
}

#[test]
fn malformed_tags_are_rejected() {
    let (mut p, mut links) = pool(5);
    let (_, tag) = p.allocate(&mut links).unwrap();
    assert_eq!(p.lookup(UnitTag::from_raw(0)), None);
    // Slot field 0 with a counter.
    assert_eq!(p.lookup(UnitTag::from_raw(1 << 11)), None);
    // Slot field beyond the capacity.
    assert_eq!(p.lookup(UnitTag::from_raw((1 << 11) | 6)), None);
    // Counter bits above 5 bits cannot equal any real counter.
    assert_eq!(p.lookup(UnitTag::from_raw(tag.raw() | (32 << 11))), None);
    assert_eq!(p.lookup(UnitTag::from_raw(tag.raw() | 0x8000_0000)), None);
    // A slot never initialized has counter 0, which only a counter-0 tag matches.
    assert_eq!(p.lookup(UnitTag::from_raw(2)), Some(Slot::new(1)));
    assert_eq!(p.lookup(UnitTag::from_raw((1 << 11) | 2)), None);
}

#[test]
fn free_list_shares_the_link_set_with_a_main_list() {
    let (mut p, mut links) = pool(6);
    let mut active = List::EMPTY;
    let (a, _) = p.allocate(&mut links).unwrap();
    active.insert_second(&mut links, a);
    let (b, _) = p.allocate(&mut links).unwrap();
    active.insert_second(&mut links, b);
    assert_eq!(active.iter(&links).collect::<Vec<_>>(), [a, b]);
    assert_eq!(free_order(&p, &links), [4, 3, 2, 1]);
    active.unlink(&mut links, a);
    p.release(&mut links, a);
    assert!(active.validate(&links) && p.free_list().validate(&links));
    assert_eq!(free_order(&p, &links), [4, 0, 3, 2, 1]);
    assert_eq!(active.iter(&links).collect::<Vec<_>>(), [b]);
}

// ---- Model-based ----

#[derive(Clone, Debug)]
enum Op {
    Alloc,
    /// Free the allocated unit at this position (taken modulo the number allocated).
    Free(usize),
    /// A creation that fails after peeking: nothing may change.
    PeekOnly,
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        3 => Just(Op::Alloc),
        2 => any::<usize>().prop_map(Op::Free),
        1 => Just(Op::PeekOnly),
    ]
}

proptest! {
    /// The pool and an `active` list share one link set. A `Vec`-based model tracks the free
    /// order, the active order, the counters and the count; everything is compared after every
    /// operation, including that every live unit's tag resolves to its slot.
    #[test]
    fn pool_matches_the_model(
        capacity in 1u32..9,
        ops in prop::collection::vec(op(), 0..200),
    ) {
        let n = capacity as usize;
        let mut links = vec![Link::UNLINKED; n];
        let mut p = UnitPool::new(capacity, &mut links);
        let mut active = List::EMPTY;

        let mut free_m: Vec<usize> = std::iter::once(0).chain((1..n).rev()).collect();
        let mut active_m: Vec<usize> = Vec::new();
        let mut counters_m = vec![0u8; n];

        for op in ops {
            match op {
                Op::Alloc => {
                    let got = p.allocate(&mut links);
                    if active_m.len() == n {
                        prop_assert!(got.is_none());
                    } else {
                        let want = free_m.remove(0);
                        counters_m[want] = (counters_m[want] + 1) % 32;
                        let (slot, tag) = got.unwrap();
                        prop_assert_eq!(slot.index(), want);
                        prop_assert_eq!(tag.raw(), (u32::from(counters_m[want]) << 11) | (want as u32 + 1));
                        active.insert_second(&mut links, slot);
                        let at = usize::from(!active_m.is_empty());
                        active_m.insert(at, want);
                    }
                }
                Op::Free(k) => {
                    if !active_m.is_empty() {
                        let victim = active_m.remove(k % active_m.len());
                        active.unlink(&mut links, Slot::new(victim));
                        p.release(&mut links, Slot::new(victim));
                        let at = usize::from(!free_m.is_empty());
                        free_m.insert(at, victim);
                    }
                }
                Op::PeekOnly => {
                    prop_assert_eq!(p.peek_free().map(Slot::index), free_m.first().copied().filter(|_| active_m.len() < n));
                }
            }
            prop_assert!(p.free_list().validate(&links));
            prop_assert!(active.validate(&links));
            prop_assert_eq!(free_order(&p, &links), free_m.clone());
            let active_real: Vec<usize> = active.iter(&links).map(Slot::index).collect();
            prop_assert_eq!(&active_real, &active_m);
            prop_assert_eq!(p.count() as usize, active_m.len());
            for (s, &want) in counters_m.iter().enumerate() {
                prop_assert_eq!(p.counter(Slot::new(s)), want);
            }
            for &s in &active_m {
                let tag = p.tag_of(Slot::new(s));
                prop_assert_eq!(p.lookup(tag), Some(Slot::new(s)));
            }
        }
    }
}

#[test]
fn written_from_follows_the_slots_handed_out_and_the_head() {
    let (mut p, mut links) = pool(6);
    assert_eq!(p.written_from(), 6);
    p.allocate(&mut links);
    // Slot 0 handed out; the head is now slot 5, which a creation may write before it commits.
    assert_eq!(p.written_from(), 5);
    p.allocate(&mut links);
    p.allocate(&mut links);
    assert_eq!(p.written_from(), 3);
}

#[test]
fn a_unit_copy_over_a_further_used_game_restores_every_record() {
    use crate::recopy::Recopy;
    use crate::unit::{Unit, Units};
    let mut a = Units::new(6);
    for player in 1..=2 {
        let (slot, _) = a.pool.allocate(&mut a.links).unwrap();
        a[slot].player = player;
    }
    let mut b = a.clone();
    for _ in 0..3 {
        let (slot, _) = b.pool.allocate(&mut b.links).unwrap();
        b[slot].player = 9;
    }
    b.recopy(&a);
    for i in 0..6 {
        assert_eq!(b[Slot::new(i)], a[Slot::new(i)], "slot {i}");
    }
    assert_eq!(b[Slot::new(2)], Unit::default());
}
