//! The fields compared only for imported games ([`super::compare_all`]): those of
//! `broodling_core::held`, the computer AI's unit fields and the live game's pause and net state.
//!
//! A game started from frame 0 does not hold most of them. The held fields are only carried
//! through import and at most zeroed at unit creation, so after a step a difference there means
//! the game wrote a field the engine only carries. The computer AI writes its unit fields, and
//! live play the pause state and `active_net_players`.

use super::Comparison;
use crate::snapshot::Snapshot;
use broodling_core::Game;
use broodling_core::list::Slot;

pub(super) fn compare(c: &mut Comparison, g: &Game, s: &Snapshot) {
    for r in &s.units {
        let unit = &g.units[Slot::new(r.slot)];
        let u = &unit.held;
        let at = format!("unit {} (type {:#x})", r.slot, r.unit_id);
        let at = at.as_str();
        c.check(
            "held.unit counters",
            at,
            (r.unk86, r.attack_notify_timer),
            (u.unk86, u.attack_notify_timer),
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
            (r.bullet_spread_seed >> 8) as u8,
            u.spread_high,
        );
        c.check(
            "unit.ai marks",
            at,
            (
                r.ai,
                r.ai_spell_flags,
                r.resource.map_or(0, |x| x.ai_used_resource),
            ),
            (unit.ai, unit.ai_spell_flags, unit.ai_used_resource),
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
        (t.player_forces, t.force_flags, t.player_randomization),
        (h.player_forces, h.force_flags, h.player_randomization),
    );
    c.check(
        "held.game flow",
        "game",
        m.draw_cursor_marker,
        h.draw_cursor_marker,
    );
    let l = &g.live;
    c.check(
        "live.pause and net",
        "game",
        (t.pauses_remaining, m.is_paused, t.active_net_players),
        (l.pauses_remaining, l.is_paused, l.active_net_players),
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
