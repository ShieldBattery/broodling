//! The computer AI's state (`computer-ai.md` 2): the script pool always, and in a game with a
//! computer every pool record on a list, each list in its order, the free lists, the player
//! data, the regions, the counters and the resource area table. Records off every list are
//! stale and not compared, except a free script's flag bits 1 and 2.

use super::Comparison;
use crate::snapshot::Snapshot;
use broodling_core::Game;
use broodling_core::ai::{AiState, NONE, PLAYERS, Pool, Scripts};
use broodling_core::list::Slot;

fn list<T: Clone + Default>(p: &Pool<T>, head: u16) -> Vec<u16> {
    p.iter(head).collect()
}

fn scripts(c: &mut Comparison, theirs: &Scripts, ours: &Scripts) {
    let (t, o) = (list(&theirs.pool, theirs.head), list(&ours.pool, ours.head));
    c.check("ai.script list", "active", &t, &o);
    for &i in t.iter().filter(|i| o.contains(i)) {
        c.check(
            "ai.script",
            &format!("script {i}"),
            theirs.pool.rec[usize::from(i)],
            ours.pool.rec[usize::from(i)],
        );
    }
    let (tf, of) = (
        theirs.pool.free_list().collect::<Vec<_>>(),
        ours.pool.free_list().collect::<Vec<_>>(),
    );
    c.check("ai.script list", "free", &tf, &of);
    c.check(
        "ai.script free flags",
        "free",
        tf.iter()
            .map(|&i| theirs.pool.rec[usize::from(i)].flags & 6)
            .collect::<Vec<_>>(),
        tf.iter()
            .map(|&i| ours.pool.rec[usize::from(i)].flags & 6)
            .collect::<Vec<_>>(),
    );
}

/// The records of one list in each, compared where both have the slot.
fn records<T: Clone + Default + PartialEq + std::fmt::Debug>(
    c: &mut Comparison,
    class: &str,
    at: &str,
    (tp, th): (&Pool<T>, u16),
    (op, oh): (&Pool<T>, u16),
) {
    let (t, o) = (list(tp, th), list(op, oh));
    c.check(&format!("{class} list"), at, &t, &o);
    for &i in t.iter().filter(|i| o.contains(i)) {
        c.check(
            class,
            &format!("{at} {class} {i}"),
            &tp.rec[usize::from(i)],
            &op.rec[usize::from(i)],
        );
    }
}

fn state(c: &mut Comparison, t: &AiState, o: &AiState) {
    for p in 0..PLAYERS {
        let at = format!("player {p}");
        let (mut tp, mut op) = (t.players[p], o.players[p]);
        // Only the live part of the heap is state.
        for a in [&mut tp, &mut op] {
            for q in a.requests.iter_mut().skip(usize::from(a.request_count)) {
                *q = Default::default();
            }
        }
        c.check(
            "ai.player budget",
            &at,
            (
                tp.mineral_need,
                tp.gas_need,
                tp.supply_need,
                tp.minerals_available,
                tp.gas_available,
                tp.supply_available,
            ),
            (
                op.mineral_need,
                op.gas_need,
                op.supply_need,
                op.minerals_available,
                op.gas_available,
                op.supply_available,
            ),
        );
        c.check(
            "ai.player heap",
            &at,
            &tp.requests[..usize::from(tp.request_count)],
            &op.requests[..usize::from(op.request_count)],
        );
        c.check(
            "ai.player flags",
            &at,
            (
                tp.flags,
                tp.placement_failed,
                tp.train_unit_id,
                tp.cooldowns,
                tp.defense_priority_base,
            ),
            (
                op.flags,
                op.placement_failed,
                op.train_unit_id,
                op.cooldowns,
                op.defense_priority_base,
            ),
        );
        c.check("ai.player", &at, tp, op);
        records(
            c,
            "ai.town",
            &at,
            (&t.towns, t.town_lists[p]),
            (&o.towns, o.town_lists[p]),
        );
        for town in list(&t.towns, t.town_lists[p]) {
            if o.towns.iter(o.town_lists[p]).all(|x| x != town) {
                continue;
            }
            let (tt, ot) = (
                &t.towns.rec[usize::from(town)],
                &o.towns.rec[usize::from(town)],
            );
            let at = format!("town {town}");
            records(
                c,
                "ai.worker",
                &at,
                (&t.workers, tt.workers),
                (&o.workers, ot.workers),
            );
            records(
                c,
                "ai.building",
                &at,
                (&t.buildings, tt.buildings),
                (&o.buildings, ot.buildings),
            );
        }
        records(
            c,
            "ai.guard",
            &at,
            (&t.guards, t.guard_lists[p]),
            (&o.guards, o.guard_lists[p]),
        );
    }
    c.check("ai.counters", "game", t.counters, o.counters);
    for (name, tf, of) in [
        ("towns", t.towns.free, o.towns.free),
        ("workers", t.workers.free, o.workers.free),
        ("buildings", t.buildings.free, o.buildings.free),
        ("military", t.military.free, o.military.free),
        ("guards", t.guards.free, o.guards.free),
    ] {
        c.check("ai.free head", name, tf, of);
    }
    // The military pool is shared and LIFO: a record's slot depends on the whole free order.
    c.check(
        "ai.free list",
        "military",
        t.military.free_list().collect::<Vec<_>>(),
        o.military.free_list().collect::<Vec<_>>(),
    );
    c.check("ai.region count", "game", t.region_count, o.region_count);
    if t.region_count == o.region_count {
        for (k, (tr, or)) in t.regions.iter().zip(o.regions.iter()).enumerate() {
            let n = usize::from(t.region_count.max(1));
            let at = format!("player {} region {}", k / n, k % n);
            c.check("ai.region", &at, tr, or);
            if tr.military != NONE || or.military != NONE {
                records(
                    c,
                    "ai.military",
                    &at,
                    (&t.military, tr.military),
                    (&o.military, or.military),
                );
            }
        }
    }
    c.check("ai.reachability", "game", &t.reachability, &o.reachability);
    c.check(
        "ai.reachability",
        "ticks and sources",
        (t.reachability_ticks, t.reachability_sources),
        (o.reachability_ticks, o.reachability_sources),
    );
    c.check(
        "ai.resource areas",
        "table",
        &t.resource_areas,
        &o.resource_areas,
    );
}

pub(super) fn compare(c: &mut Comparison, g: &Game, s: &Snapshot) {
    scripts(c, &s.ai.scripts, &g.scripts);
    match (&s.ai.state, g.ai.as_deref()) {
        (Some(t), Some(o)) => state(c, t, o),
        (t, o) => c.check("ai.state", "game", t.is_some(), o.is_some()),
    }
    for r in &s.units {
        let ours = g.units[Slot::new(r.slot)].held.ai;
        c.check(
            "unit.ai",
            &format!("unit {} (type {:#x})", r.slot, r.unit_id),
            r.ai,
            ours,
        );
    }
}
