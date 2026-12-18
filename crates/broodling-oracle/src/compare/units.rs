//! Unit lists, unit fields by slot, and the finder arrays.

use super::Comparison;
use crate::snapshot::{self as snap, Snapshot, UnitSnap};
use broodling_core::Game;
use broodling_core::flingy::{Flingy, Target};
use broodling_core::list::{List, Slot};
use broodling_core::unit::Unit;

pub(super) fn slots(it: impl Iterator<Item = Slot>) -> Vec<usize> {
    it.map(Slot::index).collect()
}

pub(super) fn opt(s: Slot) -> Option<usize> {
    s.get().map(Slot::index)
}

pub(super) fn point(p: broodling_core::geom::Point) -> snap::Point {
    snap::Point { x: p.x, y: p.y }
}

pub(super) fn target(t: Target) -> snap::Target {
    snap::Target {
        pos: point(t.pos),
        unit: opt(t.unit),
    }
}

pub(super) fn compare(c: &mut Comparison, g: &Game, s: &Snapshot) {
    let u = &g.units;
    c.check("unit count", "game", s.unit_count, u.pool.count());
    c.check(
        "unit capacity",
        "game",
        s.unit_limit,
        u.pool.capacity() as usize,
    );
    let list = |l: List| slots(u.walk(l));
    let l = &s.unit_lists;
    c.check("list.active", "active", l.active.clone(), list(u.active));
    c.check("list.hidden", "hidden", l.hidden.clone(), list(u.hidden));
    c.check("list.dying", "dying", l.dying.clone(), list(u.dying));
    c.check(
        "list.revealers",
        "revealers",
        l.revealers.clone(),
        list(u.revealers),
    );
    c.check(
        "list.free",
        "free",
        l.free.clone(),
        list(*u.pool.free_list()),
    );
    for (p, real) in l.players.iter().enumerate() {
        c.check(
            "list.player",
            &format!("player {p}"),
            real.clone(),
            slots(u.player_units(p as u8)),
        );
    }
    for real in &s.units {
        let slot = Slot::new(real.slot);
        let ours = &u[slot];
        let at = format!("unit {} (type {:#x})", real.slot, real.unit_id);
        unit(c, g, &at, slot, ours, real, s);
    }
    finder(c, g, s);
}

fn unit(c: &mut Comparison, g: &Game, at: &str, slot: Slot, u: &Unit, r: &UnitSnap, s: &Snapshot) {
    c.check("unit.type", at, r.unit_id, u.unit_id.0);
    c.check("unit.player", at, r.player, u.player);
    c.check("unit.hp", at, r.hp, u.flingy.hp);
    c.check("unit.shields", at, r.shields, u.shields);
    c.check("unit.energy", at, r.energy, u.energy);
    c.check(
        "unit.flags",
        at,
        format!("{:#010x}", r.flags),
        format!("{:#010x}", u.status_flags),
    );
    c.check(
        "unit.has sprite",
        at,
        r.sprite.is_some(),
        u.flingy.sprite.is_some(),
    );
    c.check(
        "unit.use counter",
        at,
        r.use_counter,
        g.units.pool.counter(slot),
    );
    c.check("unit.subunit", at, r.subunit, opt(u.subunit));
    flingy(c, at, &u.flingy, &r.flingy);
    c.check(
        "unit.movement state",
        at,
        r.movement_state,
        u.movement_state,
    );
    c.check("unit.order", at, r.order, u.order.0);
    c.check("unit.order state", at, r.order_state, u.order_state);
    c.check(
        "unit.order signal",
        at,
        r.order_signal,
        u.flingy.order_signal,
    );
    c.check("unit.order fow", at, r.order_fow_unit, u.order_fow_unit);
    c.check(
        "unit.order timer",
        at,
        r.order_timer,
        g.unit_order_timer(slot),
    );
    c.check("unit.order wait", at, r.order_wait, g.unit_order_wait(slot));
    c.check(
        "unit.order target",
        at,
        r.order_target,
        target(u.order_target),
    );
    let real_queue: Vec<(u8, u16, snap::Target)> = r
        .order_queue
        .iter()
        .filter_map(|&o| s.orders.iter().find(|x| x.slot == o))
        .map(|o| (o.order_id, o.fow_unit, o.target))
        .collect();
    let queue: Vec<(u8, u16, snap::Target)> = g
        .order_queue(slot)
        .map(|o| (o.order.0, o.fow, target(o.target)))
        .collect();
    c.check("unit.order queue", at, real_queue, queue);
    c.check(
        "unit.secondary order",
        at,
        r.secondary_order,
        u.secondary_order.0,
    );
    c.check(
        "unit.secondary order state",
        at,
        r.secondary_order_state,
        u.secondary_order_state,
    );
    c.check(
        "unit.secondary order wait",
        at,
        r.secondary_order_wait,
        u.secondary_order_wait,
    );
    c.check(
        "unit.invisibility effects",
        at,
        r.invisibility_effects,
        u.invisibility_effects,
    );
    c.check(
        "unit.detection status",
        at,
        r.detection_status,
        u.detection_status,
    );
    c.check(
        "unit.secondary order target",
        at,
        r.secondary_order_target,
        target(u.secondary_order_target),
    );
    c.check("unit.cooldowns", at, r.cooldowns, u.cooldowns);
    c.check("unit.build queue", at, r.build_queue, u.build_queue);
    c.check(
        "unit.build slot",
        at,
        r.current_build_slot,
        u.current_build_slot,
    );
    c.check(
        "unit.build time",
        at,
        r.remaining_build_time,
        u.remaining_build_time,
    );
    c.check("unit.build gain", at, r.build_gain, u.build_gain);
    c.check(
        "unit.previous type",
        at,
        r.previous_unit_id,
        u.previous_unit_id,
    );
    c.check(
        "unit.wireframe seed",
        at,
        r.wireframe_seed,
        u.wireframe_seed,
    );
    c.check(
        "unit.move target timer",
        at,
        r.move_target_update_timer,
        g.unit_move_target_update_timer(slot),
    );
    c.check("unit.death timer", at, r.death_timer, u.death_timer);
    c.check(
        "unit.finder indices",
        at,
        r.position_search,
        g.finder().edge_indices(slot),
    );
    c.check("unit.repulse", at, r.repulse, u.repulse);
    c.check("unit.repulse chunk", at, r.repulse_chunk, u.repulse_chunk);
    super::state::unit_more(c, at, u, r, g.unit_status_cycle(slot));
    hangar(c, g, at, u, r, s);
    if let Some(p) = &r.powerup {
        c.check(
            "powerup.origin and carrier",
            at,
            (p.origin, p.carrier),
            (point(u.powerup.origin), opt(u.powerup.carrier)),
        );
    }
    if let Some(w) = &r.worker {
        let o = &u.worker;
        c.check("worker.powerup", at, w.powerup, opt(o.powerup));
        c.check(
            "worker.target pos",
            at,
            w.harvest_target_pos,
            point(o.harvest_target_pos),
        );
        c.check(
            "worker.current target",
            at,
            w.current_harvest_target,
            opt(o.current_harvest_target),
        );
        c.check("worker.repair timer", at, w.repair_timer, o.repair_timer);
        c.check("worker.harvesting", at, w.is_harvesting, o.is_harvesting);
        c.check(
            "worker.carried",
            at,
            w.carried_resources,
            o.carried_resources,
        );
        c.check("worker.target", at, w.harvest_target, opt(o.harvest_target));
        c.check(
            "worker.awaiting links",
            at,
            (w.prev_awaiting, w.next_awaiting),
            (opt(o.prev_awaiting), opt(o.next_awaiting)),
        );
    }
    if let Some(res) = &r.resource {
        let o = &u.resource;
        c.check("resource.amount", at, res.amount, o.amount);
        c.check("resource.animation", at, res.iscript_anim, o.iscript_anim);
        c.check(
            "resource.awaiting",
            at,
            res.has_awaiting_workers,
            o.has_awaiting_workers,
        );
        c.check(
            "resource.first awaiting",
            at,
            res.first_awaiting_worker,
            opt(o.first_awaiting_worker),
        );
        c.check("resource.area", at, res.resource_area, o.resource_area);
    }
    if let Some(b) = &r.building {
        let o = &u.building;
        c.check("building.tech", at, b.tech, o.tech);
        c.check("building.upgrade", at, b.upgrade, o.upgrade);
        c.check(
            "building.addon",
            at,
            (b.addon, b.addon_type),
            (opt(o.addon), o.addon_type),
        );
        c.check(
            "building.research time",
            at,
            b.research_time,
            o.research_time,
        );
        c.check("building.larva timer", at, b.larva_timer, o.larva_timer);
        c.check("building.creep timer", at, b.creep_timer, o.creep_timer);
        c.check("building.landing", at, b.is_landing, o.is_landing);
        c.check(
            "building.upgrade level",
            at,
            b.upgrade_level,
            o.upgrade_level,
        );
    }
    if let Some(n) = r.nuke_silo {
        let o = &u.building;
        c.check(
            "building.silo",
            at,
            (n.nuke, n.has_nuke),
            (opt(o.silo_nuke), o.silo_ready),
        );
    }
    if let Some(n) = r.nydus_exit {
        c.check("building.nydus", at, n, opt(u.building.nydus_partner));
    }
    if let Some(rally) = r.rally {
        c.check("building.rally", at, rally, target(u.rally));
    }
}

/// A Carrier's or Reaver's two hangar lists, each as (child, previous) from the head, with the
/// stored counts; an Interceptor's or Scarab's parent and whether it is in flight. A child's own
/// links are compared only through the lists: the game leaves them stale on a dead child.
fn hangar(c: &mut Comparison, g: &Game, at: &str, u: &Unit, r: &UnitSnap, s: &Snapshot) {
    if let Some(h) = &r.hangar {
        let links = &g.units.hangar_links;
        let ours = |l: List| -> Vec<(usize, Option<usize>)> {
            l.iter(links)
                .map(|x| (x.index(), opt(links[x.index()].prev)))
                .collect()
        };
        let inside = ours(u.hangar_inside);
        let outside = ours(u.hangar_outside);
        c.check(
            "hangar.counts",
            at,
            (h.inside_count, h.outside_count),
            (inside.len() as u8, outside.len() as u8),
        );
        c.check("hangar.inside", at, dump_hangar(s, h.first_inside), inside);
        c.check(
            "hangar.outside",
            at,
            dump_hangar(s, h.first_outside),
            outside,
        );
    }
    if let Some(h) = &r.hangar_child {
        c.check(
            "hangar.child",
            at,
            (h.parent, h.is_outside),
            (opt(u.hangar_parent), u8::from(u.hangar_in_flight)),
        );
    }
}

/// A hangar list in a dump as (child, previous) from `head`, cut at a unit that is not a live
/// child or after as many steps as there are units.
fn dump_hangar(s: &Snapshot, head: Option<usize>) -> Vec<(usize, Option<usize>)> {
    let mut out = Vec::new();
    let mut cur = head;
    while let Some(x) = cur {
        let Some(h) = s
            .units
            .iter()
            .find(|u| u.slot == x)
            .and_then(|u| u.hangar_child)
        else {
            out.push((x, None));
            break;
        };
        out.push((x, h.prev));
        if out.len() > s.units.len() {
            break;
        }
        cur = h.next;
    }
    out
}

pub(super) fn flingy(c: &mut Comparison, at: &str, f: &Flingy, r: &snap::Flingy) {
    c.check("flingy.id", at, r.flingy_id, u16::from(f.flingy_id.0));
    c.check("flingy.flags", at, r.flags, f.flags);
    c.check("flingy.facing", at, r.facing, f.facing);
    c.check("flingy.turn rate", at, r.turn_rate, f.turn_rate);
    c.check(
        "flingy.movement direction",
        at,
        r.movement_direction,
        f.movement_direction,
    );
    c.check("flingy.movement type", at, r.movement_type, f.movement_type);
    c.check("flingy.new direction", at, r.new_direction, f.new_direction);
    c.check(
        "flingy.target direction",
        at,
        r.target_direction,
        f.target_direction,
    );
    c.check("flingy.position", at, r.position, point(f.position));
    c.check(
        "flingy.exact position",
        at,
        r.exact_position,
        f.exact_position,
    );
    c.check("flingy.top speed", at, r.top_speed, f.top_speed);
    c.check(
        "flingy.speed",
        at,
        (r.current_speed, r.next_speed),
        (f.current_speed, f.next_speed),
    );
    c.check("flingy.velocity", at, r.velocity, f.velocity);
    c.check("flingy.acceleration", at, r.acceleration, f.acceleration);
    c.check(
        "flingy.move target",
        at,
        r.move_target,
        target(f.move_target),
    );
    c.check(
        "flingy.next waypoint",
        at,
        r.next_waypoint,
        point(f.next_waypoint),
    );
    c.check(
        "flingy.facing target",
        at,
        r.final_waypoint,
        point(f.facing_target),
    );
}

/// The finder's two arrays, entry for entry.
fn finder(c: &mut Comparison, g: &Game, s: &Snapshot) {
    let f = g.finder();
    let ours = |it: &mut dyn Iterator<Item = (Slot, i32)>| -> Vec<(usize, i32)> {
        it.map(|(u, v)| (u.index(), v)).collect()
    };
    let (x, y) = (ours(&mut f.x_entries()), ours(&mut f.y_entries()));
    c.check("finder.length", "x", s.finder.x.len(), x.len());
    c.check("finder.length", "y", s.finder.y.len(), y.len());
    for (axis, real, mine) in [("x", &s.finder.x, &x), ("y", &s.finder.y, &y)] {
        for (i, (r, m)) in real.iter().zip(mine.iter()).enumerate() {
            c.check(&format!("finder.{axis}"), &format!("{axis}[{i}]"), r, m);
        }
    }
}
