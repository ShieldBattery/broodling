//! Countdowns, tiles, the per-player tables, selections, triggers and the held game state.

use super::{ConvertError, slot};
use crate::snapshot::{Globals, Snapshot};
use broodling_core::cadence::{VisionCountdown, WalkCountdown};
use broodling_core::game::Countdowns;
use broodling_core::held::{Held, Trigger};
use broodling_core::import::TilesImage;
use broodling_core::list::Slot;
use broodling_core::players::Players;
use broodling_core::select::Selections;
use broodling_core::triggers::Triggers;

/// Score rows that hold the men, building and factory counters (`unit-timers.md` 3.10):
/// all units, then completed units.
pub const MEN: (usize, usize) = (0, 1);
pub const BUILDINGS: (usize, usize) = (7, 8);
pub const FACTORIES: (usize, usize) = (14, 15);

pub(super) fn countdowns(s: &Snapshot) -> Countdowns {
    Countdowns {
        vision: VisionCountdown::from_raw(s.vision_update_counter),
        main_order: WalkCountdown::main_order().with_raw(s.order_timer_reset),
        secondary_order: WalkCountdown::secondary_order().with_raw(s.secondary_order_timer_reset),
    }
}

pub(super) fn tiles(s: &Snapshot) -> TilesImage {
    TilesImage {
        flags: s.tiles.flags.clone(),
        tile_ids: s.tiles.tile_ids.clone(),
        creep_originals: s.tiles.creep_originals.clone(),
    }
}

fn globals(s: &Snapshot) -> Result<&Globals, ConvertError> {
    s.globals
        .as_ref()
        .ok_or_else(|| ConvertError("the dump lacks the global ranges".into()))
}

fn signed(row: &[u32; 12]) -> [i32; 12] {
    row.map(|v| v as i32)
}

pub(super) fn players(s: &Snapshot) -> Result<Players, ConvertError> {
    let g = globals(s)?;
    let t = &s.game;
    let mut p = Players::new();
    for (i, rec) in t.players.iter().enumerate().take(12) {
        p.kinds[i] = rec.player_type;
        p.races[i] = rec.race;
    }
    p.minerals = t.minerals;
    p.gas = t.gas;
    p.cumulative_minerals = t.cumulative_minerals;
    p.cumulative_gas = t.cumulative_gas;
    p.alliances = t.alliances;
    p.shared_vision = t.visions;
    for (row, src) in p.unit_available.iter_mut().zip(&t.unit_availability) {
        *row = *src;
    }
    p.tech_available = t.tech_availability;
    p.tech_researched = t.tech_level;
    p.upgrade_max = t.upgrade_limit;
    p.upgrade_level = t.upgrade_level;
    p.researching = t.tech_in_progress;
    p.upgrading = t.upgrade_in_progress;
    for (ty, (all, done)) in g.all_by_type.iter().zip(&g.completed_by_type).enumerate() {
        p.all.by_type[ty] = signed(all);
        p.completed.by_type[ty] = signed(done);
    }
    for race in 0..3 {
        p.completed.supply[race] = signed(&g.supply[race][0]);
        p.all.supply[race] = signed(&g.supply[race][1]);
    }
    let sc = &t.scores;
    for (all, done, set) in [
        (MEN.0, MEN.1, 0),
        (BUILDINGS.0, BUILDINGS.1, 1),
        (FACTORIES.0, FACTORIES.1, 2),
    ] {
        let (a, d) = (signed(&sc[all]), signed(&sc[done]));
        match set {
            0 => (p.all.men, p.completed.men) = (a, d),
            1 => (p.all.buildings, p.completed.buildings) = (a, d),
            _ => (p.all.factories, p.completed.factories) = (a, d),
        }
    }
    let score = &mut p.scores;
    for (r, row) in score.rows.iter_mut().enumerate() {
        if ![MEN, BUILDINGS, FACTORIES]
            .iter()
            .any(|&(a, d)| r == a || r == d)
        {
            *row = sc[r];
        }
    }
    score.kills = t.unit_kills.clone().into_boxed_slice();
    score.deaths = t.deaths.clone().into_boxed_slice();
    Ok(p)
}

pub(super) fn selections(s: &Snapshot) -> Result<Selections, ConvertError> {
    let g = globals(s)?;
    let mut sel = Selections::default();
    for (p, units) in g.selections.iter().enumerate().take(8) {
        for (i, &u) in units.iter().enumerate().take(12) {
            sel.units[p][i] = Slot::new(u);
        }
    }
    for (dst, src) in sel.groups.iter_mut().zip(&g.hotkeys) {
        *dst = *src;
    }
    for (dst, src) in sel.stamps.iter_mut().zip(&g.stamps) {
        *dst = *src;
    }
    Ok(sel)
}

pub(super) fn triggers(s: &Snapshot) -> Triggers {
    let t = &s.triggers;
    Triggers {
        execution_timer: t.execution_timer,
        tick_timer: t.elapsed_time_tick_timer,
        leaderboard_timer: t.leaderboard_refresh_timer,
        elapsed_seconds: s.game.elapsed_seconds,
        results: s.game.victory_state,
        has_triggers: core::array::from_fn(|p| t.lists.get(p).is_some_and(|l| !l.is_empty())),
        started_active: t.active.map(|a| a != 0),
        all_units_cache: t.all_units_cache.clone().into_boxed_slice(),
        completed_units_cache: t.completed_units_cache.clone().into_boxed_slice(),
    }
}

/// The receding-creep lists, each from the head, and the recede and retry timers.
pub(super) fn receding(s: &Snapshot) -> ([Vec<(u8, u8)>; 9], i32, i32) {
    let d = &s.tiles.dcreep;
    (
        core::array::from_fn(|n| d.lists[n].iter().map(|e| (e.x, e.y)).collect()),
        d.next_update,
        d.unit_next_update,
    )
}

/// The lurker hit ring as rows of (lurker, unit) slots, the row and the fill.
pub(super) fn lurker_ring(s: &Snapshot) -> ([[(Slot, Slot); 16]; 32], u8, u8) {
    let m = &s.misc;
    let rows = core::array::from_fn(|r| {
        core::array::from_fn(|i| {
            m.lurker_hits
                .get(r)
                .and_then(|row| row.get(i))
                .map_or((Slot::NONE, Slot::NONE), |h| {
                    (slot(h.lurker), slot(h.target))
                })
        })
    });
    (rows, m.lurker_row as u8, m.lurker_fill as u8)
}

pub(super) fn held(s: &Snapshot) -> Held {
    let g = &s.game;
    let m = &s.misc;
    let t = &s.triggers;
    Held {
        custom_score: g.custom_score,
        player_forces: g.player_forces,
        force_flags: g.force_flags,
        countdown_timer: g.countdown_timer,
        leaderboard: g.leaderboard,
        pauses_remaining: g.pauses_remaining,
        team_game_main_player: g.team_game_main_player,
        active_net_players: g.active_net_players,
        player_randomization: g.player_randomization,
        player_records: g
            .players
            .iter()
            .map(|p| (p.id, p.storm_id, p.team))
            .collect(),
        is_paused: m.is_paused,
        draw_cursor_marker: m.draw_cursor_marker,
        trigger_current_player: t.current_player,
        trigger_result_check_timer: t.result_check_timer,
        trigger_victory_states: t.victory_states,
        trigger_wait_active: t.wait_active,
        trigger_wait_timers: t.wait_timers,
        trigger_lists: t
            .lists
            .iter()
            .map(|list| {
                list.iter()
                    .map(|n| Trigger {
                        conditions: n
                            .conditions
                            .iter()
                            .map(|c| {
                                [
                                    c.location,
                                    c.player,
                                    c.amount,
                                    u32::from(c.unit_id),
                                    u32::from(c.comparison),
                                    u32::from(c.condition),
                                    u32::from(c.kind),
                                    u32::from(c.flags),
                                    u32::from(c.mask),
                                ]
                            })
                            .collect(),
                        actions: n
                            .actions
                            .iter()
                            .map(|a| {
                                [
                                    a.location,
                                    a.string,
                                    a.sound,
                                    a.time,
                                    a.player,
                                    a.param,
                                    u32::from(a.unit_id),
                                    u32::from(a.action),
                                    u32::from(a.modifier),
                                    u32::from(a.flags),
                                    u32::from(a.mask),
                                ]
                            })
                            .collect(),
                        flags: n.flags,
                        players: n.players,
                        current_action: n.current_action,
                    })
                    .collect()
            })
            .collect(),
    }
}
