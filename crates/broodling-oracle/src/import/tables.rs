//! Countdowns, tiles, the per-player tables, selections, triggers and the held game state.

use super::{ConvertError, slot};
use crate::snapshot::{Globals, Snapshot, TriggerAction, TriggerNode};
use broodling_core::cadence::{VisionCountdown, WalkCountdown};
use broodling_core::game::Countdowns;
use broodling_core::held::Held;
use broodling_core::import::TilesImage;
use broodling_core::list::Slot;
use broodling_core::players::Players;
use broodling_core::select::Selections;
use broodling_core::triggers::{Melee, MeleeList, TriggerRun, Triggers};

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
        p.forces[i] = rec.team;
        p.storm_ids[i] = u8::try_from(rec.storm_id).unwrap_or(0xff);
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
        p.supply_max[race] = signed(&g.supply[race][2]);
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

/// Which melee trigger a node is: Melee.trg's record exactly, whatever its run state. Each has
/// one condition on the current player (group 13) and one action, and runs for all players
/// (group 17).
pub(crate) fn melee_kind(n: &TriggerNode) -> Option<Melee> {
    let (c, rest) = n.conditions.split_first()?;
    let (a, more) = n.actions.split_first()?;
    let kind = match (c.condition, c.unit_id, a.action) {
        (14, 0, 1) => Melee::Victory,
        (2, 231, 2) => Melee::Defeat,
        _ => return None,
    };
    let only_all_players = n
        .players
        .iter()
        .enumerate()
        .all(|(i, &b)| b == u8::from(i == 17));
    let condition = (
        c.location,
        c.player,
        c.amount,
        c.comparison,
        c.kind,
        c.flags,
        c.mask,
    ) == (0, 13, 0, 1, 0, 0, 0);
    let action = *a
        == TriggerAction {
            action: a.action,
            ..Default::default()
        };
    let empty = rest.iter().all(|c| *c == Default::default())
        && more.iter().all(|a| *a == Default::default());
    (only_all_players && condition && action && empty).then_some(kind)
}

/// A player's list as the engine holds it: empty, or Victory then Defeat.
fn melee_list(p: usize, nodes: &[TriggerNode]) -> Result<Option<MeleeList>, ConvertError> {
    let run = |n: &TriggerNode| TriggerRun {
        flags: n.flags,
        current_action: n.current_action,
    };
    match nodes {
        [] => Ok(None),
        [v, d] if melee_kind(v) == Some(Melee::Victory) && melee_kind(d) == Some(Melee::Defeat) => {
            Ok(Some(MeleeList {
                victory: run(v),
                defeat: run(d),
            }))
        }
        _ => Err(ConvertError(format!(
            "player {p}'s trigger list is not Melee.trg's two triggers"
        ))),
    }
}

pub(super) fn triggers(s: &Snapshot) -> Result<Triggers, ConvertError> {
    let t = &s.triggers;
    if t.wait_active != [0; 8] || t.wait_timers != [0; 8] {
        return Err(ConvertError("a trigger Wait is running".into()));
    }
    let mut lists = [None; 8];
    for (p, (dst, nodes)) in lists.iter_mut().zip(&t.lists).enumerate() {
        *dst = melee_list(p, nodes)?;
    }
    Ok(Triggers {
        execution_timer: t.execution_timer,
        tick_timer: t.elapsed_time_tick_timer,
        leaderboard_timer: t.leaderboard_refresh_timer,
        elapsed_seconds: s.game.elapsed_seconds,
        results: s.game.victory_state,
        current_player: u8::try_from(t.current_player)
            .map_err(|_| ConvertError("the trigger player is out of range".into()))?,
        result_check_timer: t.result_check_timer,
        victory_states: t.victory_states,
        lists,
        started_active: t.active.map(|a| a != 0),
        all_units_cache: t.all_units_cache.clone().into_boxed_slice(),
        completed_units_cache: t.completed_units_cache.clone().into_boxed_slice(),
    })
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
    Held {
        custom_score: g.custom_score,
        player_forces: g.player_forces,
        force_flags: g.force_flags,
        countdown_timer: g.countdown_timer,
        leaderboard: g.leaderboard,
        pauses_remaining: g.pauses_remaining,
        active_net_players: g.active_net_players,
        player_randomization: g.player_randomization,
        player_records: g
            .players
            .iter()
            .map(|p| (p.id, p.storm_id, p.team))
            .collect(),
        is_paused: m.is_paused,
        draw_cursor_marker: m.draw_cursor_marker,
    }
}
