//! State the engine holds without modelling (`broodling_core::held`), against the dump.
//!
//! A game started from frame 0 holds none of it, so this is compared only for imported games
//! ([`super::compare_all`]). After a step, a difference here names an unbuilt subsystem that
//! would have written the field.

use super::Comparison;
use super::units::opt;
use crate::snapshot::Snapshot;
use broodling_core::Game;
use broodling_core::list::Slot;

pub(super) fn compare(c: &mut Comparison, g: &Game, s: &Snapshot) {
    for r in &s.units {
        let u = &g.units[Slot::new(r.slot)].held;
        let at = format!("unit {} (type {:#x})", r.slot, r.unit_id);
        let at = at.as_str();
        c.check(
            "held.unit counters",
            at,
            (r.unk86, r.attack_notify_timer, r.ai_spell_flags),
            (u.unk86, u.attack_notify_timer, u.ai_spell_flags),
        );
        c.check(
            "held.unit irradiation",
            at,
            (
                r.status.irradiated_by,
                r.status.irradiate_player,
                r.status.unk125,
                r.unk106,
            ),
            (opt(u.irradiated_by), u.irradiate_player, u.unk125, u.unk106),
        );
        c.check(
            "held.unit seeds",
            at,
            ((r.bullet_spread_seed >> 8) as u8, r.has_ai),
            (u.spread_high, u.has_ai),
        );
        c.check(
            "held.unit hangar",
            at,
            r.hangar.map(|h| {
                (
                    h.first_inside,
                    h.first_outside,
                    h.inside_count,
                    h.outside_count,
                )
            }),
            u.hangar.map(|h| {
                (
                    opt(h.first_inside),
                    opt(h.first_outside),
                    h.inside_count,
                    h.outside_count,
                )
            }),
        );
        c.check(
            "held.unit hangar child",
            at,
            r.hangar_child
                .map(|h| (h.parent, h.next, h.prev, h.is_outside)),
            u.hangar_child
                .map(|h| (opt(h.parent), opt(h.next), opt(h.prev), h.is_outside)),
        );
        c.check(
            "held.unit views",
            at,
            (
                r.nydus_exit,
                r.powerup.map(|p| (p.origin, p.carrier)),
                r.nuke_silo.map(|n| (n.nuke, n.has_nuke)),
                r.resource.map_or(0, |x| x.ai_used_resource),
            ),
            (
                u.nydus_exit.map(opt),
                u.powerup
                    .map(|p| (super::units::point(p.origin), opt(p.carrier))),
                u.nuke_silo.map(|n| (opt(n.nuke), n.has_nuke)),
                u.ai_used_resource,
            ),
        );
    }
    game(c, g, s);
}

fn game(c: &mut Comparison, g: &Game, s: &Snapshot) {
    let h = &g.held;
    let t = &s.game;
    let m = &s.misc;
    c.check("held.custom score", "game", t.custom_score, h.custom_score);
    c.check(
        "held.game setup",
        "game",
        (
            t.player_forces,
            t.force_flags,
            t.team_game_main_player,
            t.active_net_players,
            t.player_randomization,
        ),
        (
            h.player_forces,
            h.force_flags,
            h.team_game_main_player,
            h.active_net_players,
            h.player_randomization,
        ),
    );
    c.check(
        "held.game flow",
        "game",
        (
            t.countdown_timer,
            t.leaderboard,
            t.pauses_remaining,
            m.is_paused,
            m.draw_cursor_marker,
        ),
        (
            h.countdown_timer,
            h.leaderboard,
            h.pauses_remaining,
            h.is_paused,
            h.draw_cursor_marker,
        ),
    );
    let records: Vec<_> = t
        .players
        .iter()
        .map(|p| (p.id, p.storm_id, p.team))
        .collect();
    c.check(
        "held.player records",
        "game",
        records,
        h.player_records.clone(),
    );
    // The resource-area table and its recount are computer-AI data (`gathering.md` 2.5): read
    // only by the AI, EUD and saved games, never by a human-only game's simulation. Not kept.
    triggers(c, g, s);
}

fn triggers(c: &mut Comparison, g: &Game, s: &Snapshot) {
    let h = &g.held;
    let t = &s.triggers;
    c.check(
        "held.trigger state",
        "game",
        (
            t.current_player,
            t.result_check_timer,
            t.victory_states,
            t.wait_active,
            t.wait_timers,
        ),
        (
            h.trigger_current_player,
            h.trigger_result_check_timer,
            h.trigger_victory_states,
            h.trigger_wait_active,
            h.trigger_wait_timers,
        ),
    );
    let counts: Vec<usize> = t.lists.iter().map(Vec::len).collect();
    let ours: Vec<usize> = h.trigger_lists.iter().map(Vec::len).collect();
    c.check("held.trigger lists", "game", counts, ours);
    for (p, (list, mine)) in t.lists.iter().zip(&h.trigger_lists).enumerate() {
        for (i, (n, m)) in list.iter().zip(mine).enumerate() {
            let at = format!("player {p} trigger {i}");
            c.check(
                "held.trigger",
                &at,
                (n.flags, n.players, n.current_action, n.actions.len()),
                (m.flags, m.players, m.current_action, m.actions.len()),
            );
        }
    }
}
