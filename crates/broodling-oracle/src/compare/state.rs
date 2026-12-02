//! The rest of the modelled state: the unit fields beyond the frame-0 set, the invisible and
//! pylon lists, freed unit and bullet slots, the path pool, the repulse field, the per-player
//! tables, the trigger step and the small globals.

use super::Comparison;
use super::units::{flingy, opt, point, slots, target};
use crate::import::tables::{BUILDINGS, FACTORIES, MEN, trigger_record};
use crate::snapshot::{BulletSnap, Snapshot, UnitSnap};
use broodling_core::Game;
use broodling_core::bullet::Bullet;
use broodling_core::list::Slot;
use broodling_core::path::PathRecord;
use broodling_core::players::Counters;
use broodling_core::unit::Unit;

/// The status effect bytes in a fixed order, both sides.
fn status_snap(r: &UnitSnap) -> ([u16; 14], [u8; 9]) {
    let s = &r.status;
    (
        [
            s.matrix_hp,
            s.matrix_timer.into(),
            s.stim_timer.into(),
            s.ensnare_timer.into(),
            s.lockdown_timer.into(),
            s.irradiate_timer.into(),
            s.stasis_timer.into(),
            s.plague_timer.into(),
            s.storm_timer.into(),
            s.parasited_by.into(),
            s.is_blind.into(),
            s.maelstrom_timer.into(),
            s.acid_spore_count.into(),
            r.is_being_healed.into(),
        ],
        s.acid_spore_timers,
    )
}

fn status_ours(u: &Unit) -> ([u16; 14], [u8; 9]) {
    let e = &u.effects;
    (
        [
            e.matrix_absorb,
            e.matrix.into(),
            u.stim_timer.into(),
            u.ensnare_timer.into(),
            e.lockdown.into(),
            e.irradiate.into(),
            e.stasis.into(),
            e.plague.into(),
            e.storm.into(),
            u.parasites.into(),
            u.blind.into(),
            e.maelstrom.into(),
            e.acid_spore_count.into(),
            e.being_healed.into(),
        ],
        e.acid_spores,
    )
}

/// The unit fields `units::unit` does not cover.
pub(super) fn unit_more(c: &mut Comparison, at: &str, u: &Unit, r: &UnitSnap) {
    c.check(
        "unit.queue count",
        at,
        r.highlight_order_count,
        u.order_queue_count,
    );
    c.check(
        "unit.previous attacker",
        at,
        r.previous_attacker,
        opt(u.previous_attacker),
    );
    c.check("unit.related", at, r.related, opt(u.connected));
    c.check(
        "unit.irradiate credit",
        at,
        (r.status.irradiated_by, r.status.irradiate_player),
        (opt(u.effects.irradiated_by), u.effects.irradiate_player),
    );
    c.check(
        "unit.last attacking player",
        at,
        r.last_attacking_player,
        u.last_attacking_player,
    );
    c.check("unit.detection", at, r.detection_status, u.detection_status);
    c.check("unit.order flags", at, r.order_flags, u.order_flags);
    c.check(
        "unit.pathing",
        at,
        (r.pathing_flags, r.path_frame),
        (u.pathing_flags, u.pathing_collision_counter),
    );
    c.check(
        "unit.invisibility effects",
        at,
        r.invisibility_effects,
        u.invisibility_effects,
    );
    c.check(
        "unit.cargo flags",
        at,
        r.carried_powerup_flags,
        u.worker.cargo_flags,
    );
    c.check("unit.status", at, status_snap(r), status_ours(u));
    c.check("unit.status cycle", at, r.status.cycle, u.effects.cycle);
    c.check(
        "unit.passengers",
        at,
        crate::import::objects::passengers(r),
        u.passengers,
    );
    c.check(
        "unit.spread index",
        at,
        r.bullet_spread_seed as u8,
        u.spread_index,
    );
    if let Some(m) = r.vulture_mines {
        c.check("unit.mines", at, m, u.mine_count);
    }
    if let Some(w) = r.larva_weights {
        c.check("unit.larva weights", at, w, u.larva_weights);
    }
    c.check("unit.path", at, r.path, u.path.map(|p| p.index()));
    let k = u.clearance;
    c.check(
        "unit.clearance",
        at,
        r.clearance,
        [k.left, k.top, k.right, k.bottom],
    );
    c.check("unit.buttons", at, r.buttons, u.buttons);
    c.check("unit.kills", at, (r.kills, r.rank), (u.kills, u.rank));
    c.check(
        "unit.flame state",
        at,
        r.building_overlay_state,
        u.overlay_state,
    );
    c.check("unit.previous hp", at, r.previous_hp, u.previous_hp);
    c.check(
        "unit.strength",
        at,
        (r.air_strength, r.ground_strength),
        u.strength,
    );
}

fn bullet_fields(c: &mut Comparison, at: &str, r: &BulletSnap, m: &Bullet) {
    c.check("bullet.weapon", at, r.weapon_id, m.weapon.0);
    c.check("bullet.player", at, r.player, m.player);
    c.check("bullet.state", at, r.state, m.state);
    c.check("bullet.target", at, r.target, target(m.target));
    c.check("bullet.parent", at, r.parent, opt(m.parent));
    c.check("bullet.death timer", at, r.death_timer, m.death_timer);
    c.check("bullet.flags", at, r.flags, m.flags);
    c.check(
        "bullet.bounces",
        at,
        (r.bounces_remaining, r.previous_bounce_target),
        (m.bounces_remaining, opt(m.previous_bounce_target)),
    );
    c.check("bullet.spread", at, r.spread_seed, m.spread_seed);
    c.check("bullet.hp", at, r.hp, m.flingy.hp);
    let h = &m.held;
    c.check(
        "bullet.unit fields",
        at,
        (
            r.order_state,
            r.order_signal,
            r.order_fow_unit,
            r.order_timer,
            r.cooldowns,
        ),
        (
            h.order_state,
            m.flingy.order_signal,
            h.order_fow_unit,
            h.order_timer,
            h.cooldowns,
        ),
    );
    flingy(c, &format!("{at} flingy"), &m.flingy, &r.flingy);
}

/// One active bullet's fields (its sprite is compared by the caller).
pub(super) fn bullet(c: &mut Comparison, at: &str, r: &BulletSnap, m: &Bullet) {
    bullet_fields(c, at, r, m);
}

fn counters(c: &mut Comparison, at: &str, s: &Snapshot, ours: &Counters, all: bool) {
    let pick = |row: (usize, usize)| {
        let r = if all { row.0 } else { row.1 };
        s.game.scores[r].map(|v| v as i32)
    };
    let theirs = [pick(MEN), pick(BUILDINGS), pick(FACTORIES)];
    c.check(
        "player.group counters",
        at,
        theirs,
        [ours.men, ours.buildings, ours.factories],
    );
}

pub(super) fn compare(c: &mut Comparison, g: &Game, s: &Snapshot) {
    let u = &g.units;
    c.check(
        "list.invisible",
        "invisible",
        s.misc.invisible.clone(),
        slots(u.invisible.iter(&u.invisible_links)),
    );
    c.check(
        "list.pylons",
        "pylons",
        s.misc.pylons.clone(),
        slots(g.pylon_list()),
    );
    for r in &s.units {
        let Some(p) = &r.pylon else { continue };
        let at = format!("unit {} (type {:#x})", r.slot, r.unit_id);
        let aura = g.pylon_aura(Slot::new(r.slot));
        c.check("unit.pylon aura", &at, p.aura.is_some(), aura.is_some());
        if let (Some(rs), true) = (p.aura.and_then(|a| s.sprite(a)), aura.is_some()) {
            super::sprites::sprite(c, g, s, &format!("{at} aura"), aura, rs);
        }
    }
    for r in &s.free_units {
        let at = format!("free unit {} (type {:#x})", r.slot, r.unit_id);
        let ours = &u[Slot::new(r.slot)];
        c.check("free unit.type", &at, r.unit_id, ours.unit_id.0);
        c.check(
            "free unit.use counter",
            &at,
            r.use_counter,
            u.pool.counter(Slot::new(r.slot)),
        );
        c.check(
            "free unit.move target",
            &at,
            r.flingy.move_target,
            target(ours.flingy.move_target),
        );
        c.check("free unit.repulse", &at, r.repulse, ours.repulse);
    }
    let b = &g.bullets;
    for r in &s.free_bullets {
        let at = format!("free bullet {}", r.slot);
        let m = &b[Slot::new(r.slot)];
        c.check(
            "free bullet.move target",
            &at,
            r.flingy.move_target,
            target(m.flingy.move_target),
        );
        c.check("free bullet.weapon", &at, r.weapon_id, m.weapon.0);
    }
    c.check(
        "bullet.last spawner",
        "bullets",
        (
            s.misc.last_bullet_spawner,
            s.misc.last_bullet_spin_direction,
        ),
        (opt(b.last_spawner), u32::from(b.last_side)),
    );
    if let Some(ctx) = s.misc.iscript_context {
        use crate::snapshot::FlingyContext;
        use broodling_core::game::FlingyRef;
        let ours = match g.context.flingy {
            FlingyRef::None => FlingyContext::None,
            FlingyRef::Unit(u) => FlingyContext::Unit(u.index()),
            FlingyRef::Bullet(b) => FlingyContext::Bullet(b.index()),
        };
        c.check(
            "iscript.context",
            "game",
            (ctx.unit, ctx.flingy, ctx.bullet),
            (opt(g.context.unit), ours, opt(g.context.bullet)),
        );
    }
    let pool = g.path_pool();
    for (i, theirs) in s.paths.records.iter().enumerate() {
        let theirs = PathRecord::from_bytes(theirs).to_bytes();
        c.check(
            "path.record",
            &format!("path {i}"),
            theirs.to_vec(),
            pool.records()[i].to_bytes().to_vec(),
        );
    }
    c.check(
        "path.free head",
        "pool",
        s.paths.first_free,
        pool.first_free().map(|p| p.index()),
    );
    let field = g.repulse_field().cells();
    for (row, (theirs, ours)) in s
        .misc
        .repulse
        .chunks(171)
        .zip(field.chunks(171))
        .enumerate()
    {
        c.check("repulse field", &format!("row {row}"), theirs, ours);
    }
    players(c, g, s);
    let starts: Vec<_> = g.start_locations.iter().map(|&p| point(p)).collect();
    c.check(
        "game.start locations",
        "game",
        s.game.start_positions.to_vec(),
        starts,
    );
    c.check(
        "game.pylon refresh",
        "game",
        s.misc.pylon_refresh != 0,
        g.pylon_refresh(),
    );
    c.check(
        "game.pathing exempt",
        "game",
        s.misc.pathing_ignored_unit,
        opt(g.pathing_exempt()),
    );
    c.check(
        "game.lurker ring cursor",
        "game",
        (s.misc.lurker_row, s.misc.lurker_fill),
        {
            let (_, row, fill) = g.lurker_ring();
            (u32::from(row), u32::from(fill))
        },
    );
    let (rows, _, _) = g.lurker_ring();
    for (r, (theirs, ours)) in s.misc.lurker_hits.iter().zip(rows).enumerate() {
        let ours: Vec<_> = ours.iter().map(|&(a, b)| (opt(a), opt(b))).collect();
        let theirs: Vec<_> = theirs.iter().map(|h| (h.lurker, h.target)).collect();
        c.check("game.lurker ring", &format!("row {r}"), theirs, ours);
    }
    let t = &g.triggers;
    triggers(c, g, s);
    c.check(
        "trigger.unit count caches",
        "game",
        (
            &s.triggers.all_units_cache,
            &s.triggers.completed_units_cache,
        ),
        (
            &t.all_units_cache.to_vec(),
            &t.completed_units_cache.to_vec(),
        ),
    );
}

/// The trigger step's state: the per-run states and timers, and each list's triggers as which
/// melee trigger each is (`None` for any other) with what running it wrote. Waits never run in
/// a melee game, so the engine holds none.
fn triggers(c: &mut Comparison, g: &Game, s: &Snapshot) {
    let (t, d) = (&g.triggers, &s.triggers);
    c.check(
        "trigger.players",
        "game",
        d.active.map(|a| a != 0),
        t.started_active,
    );
    c.check(
        "trigger.state",
        "game",
        (
            d.current_player,
            d.result_check_timer,
            d.victory_states,
            d.wait_active,
            d.wait_timers,
        ),
        (
            u32::from(t.current_player),
            t.result_check_timer,
            t.victory_states,
            t.wait_active.map(u8::from),
            t.wait_timers,
        ),
    );
    let m = &s.game;
    c.check(
        "trigger.map state",
        "game",
        (
            m.switches,
            m.countdown_timer,
            m.countdown_paused != 0,
            m.custom_score,
            m.leaderboard,
            m.mission_objectives,
        ),
        (
            t.switches,
            t.countdown,
            t.countdown_paused,
            t.custom_score,
            t.leaderboard.bytes(),
            t.mission_objectives,
        ),
    );
    // The engine keeps no locations in melee, where the game's are zero.
    let ours = |i: usize| {
        t.locations.get(i).map_or((0, 0, 0, 0, 0, 0), |l| {
            (
                l.left as i32,
                l.top as i32,
                l.right as i32,
                l.bottom as i32,
                l.string,
                l.flags,
            )
        })
    };
    let differ = m
        .locations
        .iter()
        .enumerate()
        .find(|&(i, l)| (l.left, l.top, l.right, l.bottom, l.unk, l.flags) != ours(i));
    c.check(
        "trigger.locations",
        "game",
        differ.map(|(i, l)| (i, (l.left, l.top, l.right, l.bottom, l.unk, l.flags))),
        differ.map(|(i, _)| (i, ours(i))),
    );
    for (p, (theirs, ours)) in d.lists.iter().zip(&t.lists).enumerate() {
        // The dump walks a list from its head; the engine keeps it in run order (from the tail).
        let theirs: Vec<_> = theirs
            .iter()
            .rev()
            .map(|n| {
                let (body, copy) = trigger_record(n);
                (body, copy.flags, copy.current_action, copy.started)
            })
            .collect();
        let ours: Vec<_> = ours
            .iter()
            .map(|copy| {
                let body = t.program[usize::from(copy.body)].record_key();
                (body, copy.flags, copy.current_action, copy.started)
            })
            .collect();
        if theirs.len() != ours.len() || theirs != ours {
            let first = theirs.iter().zip(&ours).position(|(a, b)| a != b);
            c.check(
                "trigger.list",
                &format!("player {p}"),
                // The first copy that differs: its run state, and whether its record matches.
                (
                    theirs.len(),
                    first.map(|i| (theirs[i].1, theirs[i].2, theirs[i].3, true)),
                ),
                (
                    ours.len(),
                    first.map(|i| (ours[i].1, ours[i].2, ours[i].3, theirs[i].0 == ours[i].0)),
                ),
            );
        } else {
            c.check("trigger.list", &format!("player {p}"), true, true);
        }
    }
}

fn players(c: &mut Comparison, g: &Game, s: &Snapshot) {
    let p = &g.players;
    let t = &s.game;
    for (i, rec) in t.players.iter().enumerate().take(12) {
        let at = format!("player {i}");
        c.check(
            "player.slot",
            &at,
            (
                rec.player_type,
                rec.race,
                rec.team,
                u8::try_from(rec.storm_id).unwrap_or(0xff),
            ),
            (p.kinds[i], p.races[i], p.forces[i], p.storm_ids[i]),
        );
        c.check("player.alliances", &at, t.alliances[i], p.alliances[i]);
        c.check("player.vision", &at, t.visions[i], p.shared_vision[i]);
        c.check(
            "player.unit availability",
            &at,
            t.unit_availability[i].to_vec(),
            p.unit_available[i].to_vec(),
        );
        c.check(
            "player.tech",
            &at,
            (t.tech_availability[i], t.tech_level[i]),
            (p.tech_available[i], p.tech_researched[i]),
        );
        c.check(
            "player.upgrades",
            &at,
            (t.upgrade_limit[i].to_vec(), t.upgrade_level[i].to_vec()),
            (p.upgrade_max[i].to_vec(), p.upgrade_level[i].to_vec()),
        );
    }
    c.check(
        "player.in progress",
        "game",
        (t.tech_in_progress, t.upgrade_in_progress),
        (p.researching, p.upgrading),
    );
    counters(c, "all", s, &p.all, true);
    counters(c, "completed", s, &p.completed, false);
    scores(c, g, s);
}

/// The score table, whole: the counter rows from the counters, the rest from the scores.
fn scores(c: &mut Comparison, g: &Game, s: &Snapshot) {
    let p = &g.players;
    let mut ours = p.scores.rows;
    for (rows, set) in [(MEN, 0), (BUILDINGS, 1), (FACTORIES, 2)] {
        let pick = |k: &Counters| [k.men, k.buildings, k.factories][set].map(|v| v as u32);
        ours[rows.0] = pick(&p.all);
        ours[rows.1] = pick(&p.completed);
    }
    let t = &s.game;
    for (r, (theirs, mine)) in t.scores.iter().zip(&ours).enumerate() {
        c.check("player.scores", &format!("row {r}"), theirs, mine);
    }
    c.check(
        "player.kills",
        "game",
        &t.unit_kills,
        &p.scores.kills.to_vec(),
    );
    c.check(
        "player.deaths",
        "game",
        &t.deaths,
        &p.scores.deaths.to_vec(),
    );
}
