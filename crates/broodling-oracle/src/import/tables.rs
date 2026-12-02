//! Countdowns, tiles, the per-player tables, selections, triggers and the held game state.

use super::{ConvertError, slot};
use crate::snapshot::{Globals, Snapshot, TriggerNode};
use broodling_core::cadence::{VisionCountdown, WalkCountdown};
use broodling_core::game::Countdowns;
use broodling_core::held::Held;
use broodling_core::import::TilesImage;
use broodling_core::list::Slot;
use broodling_core::players::Players;
use broodling_core::select::Selections;
use broodling_core::setup::ums::Location;
use broodling_core::triggers::program::{ACTIONS, TriggerBody, TriggerCopy};
use broodling_core::triggers::{CountCache, Leaderboard, Triggers};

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

/// A dumped trigger as the engine's record and the copy's run state: the action flag 1 of the
/// current action is the copy's "wait started", the rest is the record.
pub(crate) fn trigger_record(n: &TriggerNode) -> (TriggerBody, TriggerCopy) {
    use broodling_core::triggers::program::{Action, Condition};
    let mut actions = [Action::default(); ACTIONS];
    for (dst, a) in actions.iter_mut().zip(&n.actions) {
        *dst = Action {
            location: a.location,
            string: a.string,
            sound: a.sound,
            time: a.time,
            player: a.player,
            param: a.param,
            unit_id: a.unit_id,
            action: a.action,
            modifier: a.modifier,
            flags: a.flags,
            padding: a.padding,
            mask: a.mask,
        };
    }
    let started = actions
        .iter()
        .enumerate()
        .fold(0u64, |m, (i, a)| m | (u64::from(a.flags & 1) << i));
    let body = TriggerBody {
        conditions: n.conditions.map(|c| Condition {
            location: c.location,
            player: c.player,
            amount: c.amount,
            unit_id: c.unit_id,
            comparison: c.comparison,
            condition: c.condition,
            kind: c.kind,
            flags: c.flags,
            mask: c.mask,
        }),
        actions,
        flags: n.flags,
        players: n.players,
        current_action: n.current_action,
    }
    .record_key();
    let copy = TriggerCopy {
        body: 0,
        flags: n.flags,
        current_action: n.current_action,
        started,
    };
    (body, copy)
}

pub(super) fn triggers(s: &Snapshot) -> Result<Triggers, ConvertError> {
    let t = &s.triggers;
    let g = &s.game;
    // The image's own program: each distinct record once, in order of first appearance; the
    // import maps it onto the game's. A list is dumped from its head, so it runs reversed.
    let mut program: Vec<TriggerBody> = Vec::new();
    let mut index = std::collections::BTreeMap::new();
    let mut lists: [Vec<TriggerCopy>; 8] = Default::default();
    for (dst, nodes) in lists.iter_mut().zip(&t.lists) {
        for n in nodes.iter().rev() {
            let (body, mut copy) = trigger_record(n);
            let i = *index.entry(body.clone()).or_insert_with(|| {
                program.push(body);
                program.len() - 1
            });
            copy.body = u16::try_from(i)
                .map_err(|_| ConvertError("more than 65535 distinct triggers".into()))?;
            dst.push(copy);
        }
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
        program: program.into(),
        lists,
        started_active: t.active.map(|a| a != 0),
        all_units_cache: t.all_units_cache.clone().into_boxed_slice(),
        completed_units_cache: t.completed_units_cache.clone().into_boxed_slice(),
        // Not dumped: the category copies and which counts the caches hold. A run starts by
        // marking them stale, so only a game imported mid-run would differ.
        category_cache: [[0; 12]; 6],
        cache: CountCache::Stale,
        wait_active: t.wait_active.map(|a| a != 0),
        wait_timers: t.wait_timers,
        // The game speed is the setup's: the import sets it.
        frame_ms: 42,
        switches: g.switches,
        countdown: g.countdown_timer,
        countdown_paused: g.countdown_paused != 0,
        custom_score: g.custom_score,
        leaderboard: Leaderboard::from_bytes(g.leaderboard),
        mission_objectives: g.mission_objectives,
        locations: g
            .locations
            .iter()
            .map(|l| Location {
                left: l.left as u32,
                top: l.top as u32,
                right: l.right as u32,
                bottom: l.bottom as u32,
                string: l.unk,
                flags: l.flags,
            })
            .collect(),
        // Not dumped: the map's, which the import sets from the setup.
        unit_properties: Box::default(),
        // Not dumped: a script lives from its trigger's run to the next object step.
        ai_scripts: Default::default(),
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
        player_forces: g.player_forces,
        force_flags: g.force_flags,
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
