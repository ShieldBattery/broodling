//! The fields of `broodling_core::held` against the dump.
//!
//! Most of them are only carried through import, so a game started from frame 0 does not hold
//! them, and this is compared only for imported games ([`super::compare_all`]). The computer AI
//! writes the unit fields `ai`, `ai_spell_flags` and `ai_used_resource`, and live play the pause
//! state and `active_net_players`; the rest are at most zeroed at unit creation, so after a step
//! a difference there means the game wrote a field the engine only carries.

use super::Comparison;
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
            (r.status.unk125, r.unk106),
            (u.unk125, u.unk106),
        );
        c.check(
            "held.unit seeds",
            at,
            ((r.bullet_spread_seed >> 8) as u8, r.ai),
            (u.spread_high, u.ai),
        );
        c.check(
            "held.unit views",
            at,
            r.resource.map_or(0, |x| x.ai_used_resource),
            u.ai_used_resource,
        );
    }
    game(c, g, s);
}

fn game(c: &mut Comparison, g: &Game, s: &Snapshot) {
    let h = &g.held;
    let t = &s.game;
    let m = &s.misc;
    c.check(
        "held.game setup",
        "game",
        (
            t.player_forces,
            t.force_flags,
            t.active_net_players,
            t.player_randomization,
        ),
        (
            h.player_forces,
            h.force_flags,
            h.active_net_players,
            h.player_randomization,
        ),
    );
    c.check(
        "held.game flow",
        "game",
        (t.pauses_remaining, m.is_paused, m.draw_cursor_marker),
        (h.pauses_remaining, h.is_paused, h.draw_cursor_marker),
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
    // The resource-area table and its recount are computer-AI data (`gathering.md` 2.5), kept
    // and compared with the rest of the AI's state.
}
