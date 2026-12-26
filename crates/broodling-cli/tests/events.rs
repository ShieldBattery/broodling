//! The event log is output only: every game under `testdata/games` is played with a log that
//! records everything, the detail included, drained every frame, and its state digests
//! (`Game::digest`) at sampled frames and at the end must equal a plain play's.
//!
//! The stream must also hold together: frames never go back, every unit an event names was
//! announced first, no unit dies twice, the building events name buildings and the others do
//! not, the only type changes reported are a Siege Tank's and a Templar's into an Archon (the
//! rest are steps of a unit or building being made), the supply the first thing each player
//! begins at is the player's supply at the start (the item's own supply is not in it), and a unit
//! that is refused something as it carries its order out gives the order up: it is refused the
//! same on frame after frame only for as many orders as a queue holds.
//!
//! `BROODLING_REPLAY=<name>` (a file stem) checks one game. A debug build plays the first 2000
//! frames of each (`check_frames`).

use broodling_cli::{ReplayFile, Session, check_frames, games_to_check};
use broodling_core::Game;
use broodling_core::events::{Event, EventOptions, NO_UNIT, Phase, Record, UnitRef, is_building};

/// The most orders a unit has queued, under ShieldBattery's limit, and the one it carries out.
const ORDER_QUEUE: u32 = 13;

/// Frames between sampled digests.
const SAMPLE: u32 = 1500;

/// One play: the digests at each sampled frame, every record its log drained and each
/// player's used supply of their own race, in halves, before the first frame.
struct Play {
    digests: Vec<(u32, u64)>,
    records: Vec<Record>,
    start: [i32; 8],
}

/// Each player's used supply of their own race, in halves.
fn supplies(g: &Game) -> [i32; 8] {
    let pl = &g.players;
    core::array::from_fn(|p| pl.all.supply[usize::from(pl.races[p]).min(2)][p])
}

/// One play, with a log or without.
fn play(r: &ReplayFile, log: bool) -> Result<Play, String> {
    let mut s = Session::load(&r.path)?;
    if log {
        s.game.enable_events(EventOptions { detail: true });
    }
    let start = supplies(&s.game);
    let mut digests = Vec::new();
    let mut records = Vec::new();
    while !s.done() && s.game.frame < check_frames() {
        s.step();
        records.extend(s.game.drain_events());
        if s.game.frame % SAMPLE == 0 || s.done() || s.game.frame >= check_frames() {
            digests.push((s.game.frame, s.game.digest()));
        }
    }
    Ok(Play {
        digests,
        records,
        start,
    })
}

/// The unit an event announces, if any, and whether it must be new: a building or unit started
/// may be one already known (a Drone into its building, a Larva into a Drone).
fn announced(e: &Event) -> Option<(UnitRef, bool)> {
    match *e {
        Event::UnitCreated { unit, .. } => Some((unit, true)),
        Event::UnitStarted { unit, .. } | Event::BuildingStarted { unit, .. } => {
            Some((unit, false))
        }
        _ => None,
    }
}

/// The units an event names besides one it announces.
fn named(e: &Event) -> Vec<UnitRef> {
    match *e {
        Event::UnitCreated { source, .. } => vec![source],
        Event::UnitStarted { producer, .. } => vec![producer],
        Event::BuildingStarted { builder, .. } => vec![builder],
        Event::UnitCompleted { unit }
        | Event::BuildingCompleted { unit }
        | Event::UnitCanceled { unit, .. }
        | Event::BuildingCanceled { unit, .. }
        | Event::UnitMorphed { unit, .. }
        | Event::OwnerChanged { unit, .. }
        | Event::ProductionQueued { unit, .. }
        | Event::ProductionStalled { unit, .. }
        | Event::ProductionCanceled { unit, .. }
        | Event::StatusChanged { unit, .. }
        | Event::Seen { unit, .. }
        | Event::VisionChanged { unit, .. }
        | Event::ResourcesDelivered { unit, .. }
        | Event::Research { unit, .. }
        | Event::Upgrade { unit, .. } => vec![unit],
        Event::UnitDied { unit, killer, .. } | Event::BuildingDestroyed { unit, killer, .. } => {
            vec![unit, killer]
        }
        Event::Command(c) => vec![c.target],
        Event::Attack { unit, target, .. }
        | Event::OrderChanged { unit, target, .. }
        | Event::Refused { unit, target, .. }
        | Event::SpellCast { unit, target, .. } => vec![unit, target],
        Event::Damage { unit, attacker, .. } => vec![unit, attacker],
        Event::SpellHit { unit, caster, .. } => vec![unit, caster],
        Event::CommandUnit { .. }
        | Event::PlayerLeft { .. }
        | Event::PlayerResult { .. }
        | Event::Inexact { .. } => Vec::new(),
    }
}

/// Whether the event is about a building (`Some(true)`), a unit that is not one
/// (`Some(false)`), or either.
fn about_buildings(e: &Event) -> Option<(UnitRef, bool)> {
    match *e {
        Event::BuildingStarted { unit, .. }
        | Event::BuildingCompleted { unit }
        | Event::BuildingCanceled { unit, .. }
        | Event::BuildingDestroyed { unit, .. } => Some((unit, true)),
        Event::UnitStarted { unit, .. }
        | Event::UnitCompleted { unit }
        | Event::UnitCanceled { unit, .. }
        | Event::UnitDied { unit, .. } => Some((unit, false)),
        _ => None,
    }
}

/// The type changes no other event tells: a Siege Tank between its modes, a High or Dark Templar
/// into its Archon.
const MORPHS: [(u16, u16); 4] = [(0x05, 0x1e), (0x1e, 0x05), (0x43, 0x44), (0x3d, 0x3f)];

/// Where the stream does not hold together, if anywhere.
fn coherent(records: &[Record], start: &[i32; 8]) -> Result<(), String> {
    let mut known = std::collections::BTreeSet::new();
    let mut died = std::collections::BTreeSet::new();
    let mut begun = std::collections::BTreeSet::new();
    let mut refused = std::collections::BTreeMap::new();
    let mut frame = 0;
    for r in records {
        if let Event::UnitStarted { unit, supply, .. } | Event::BuildingStarted { unit, supply, .. } =
            r.event
            && begun.insert(unit.player)
            && start.get(usize::from(unit.player)) != Some(&i32::from(supply))
        {
            return Err(format!(
                "player {} began first at {supply} half supply, not the start's",
                unit.player
            ));
        }
        if r.frame < frame {
            return Err(format!("frame {} after {frame}: {:?}", r.frame, r.event));
        }
        frame = r.frame;
        if let Some((unit, new)) = announced(&r.event)
            && !known.insert(unit.id)
            && new
        {
            return Err(format!("unit {} announced twice: {r:?}", unit.id));
        }
        if let Some(u) = named(&r.event)
            .into_iter()
            .find(|u| u.id != NO_UNIT && !known.contains(&u.id))
        {
            return Err(format!(
                "unit {} named before it was announced: {r:?}",
                u.id
            ));
        }
        if let Some((unit, building)) = about_buildings(&r.event)
            && is_building(unit.unit_type) != building
        {
            return Err(format!(
                "a building event about a unit or the reverse: {r:?}"
            ));
        }
        if let Event::Refused {
            unit,
            action,
            phase: Phase::Arrival | Phase::Order,
            reason,
            ..
        } = r.event
        {
            let last = refused
                .entry(unit.id)
                .or_insert((r.frame, action, reason, 0));
            let same = (last.1, last.2) == (action, reason) && r.frame <= last.0 + 1;
            *last = (r.frame, action, reason, if same { last.3 + 1 } else { 1 });
            if last.3 > ORDER_QUEUE {
                return Err(format!("the same refusal over and over: {r:?}"));
            }
        }
        if let Event::UnitMorphed { unit, from } = r.event
            && !MORPHS.contains(&(from, unit.unit_type))
        {
            return Err(format!("a type change other events should tell: {r:?}"));
        }
        if let Event::UnitDied { unit, .. } | Event::BuildingDestroyed { unit, .. } = r.event
            && !died.insert(unit.id)
        {
            return Err(format!("unit {} died twice", unit.id));
        }
    }
    Ok(())
}

fn check(r: &ReplayFile) -> Result<String, String> {
    let plain = play(r, false)?.digests;
    let Play {
        digests: logged,
        records,
        start,
    } = play(r, true)?;
    if let Some((x, y)) = plain.iter().zip(&logged).find(|(x, y)| x != y) {
        return Err(format!(
            "the log changed the game at frame {} ({x:?}, {y:?})",
            x.0
        ));
    }
    coherent(&records, &start)?;
    Ok(format!(
        "{} digests equal, {} events",
        plain.len(),
        records.len()
    ))
}

#[test]
fn the_event_log_leaves_the_game_alone() {
    let replays = games_to_check();
    let results: Vec<_> = std::thread::scope(|s| {
        let handles: Vec<_> = replays.iter().map(|r| s.spawn(|| check(r))).collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|_| Err("panicked".to_string())))
            .collect()
    });
    let mut failed = 0;
    for (r, result) in replays.iter().zip(&results) {
        match result {
            Ok(line) => println!("{}: {line}", r.name),
            Err(e) => {
                failed += 1;
                println!("{}: FAILED: {e}", r.name);
            }
        }
    }
    assert_eq!(failed, 0, "{failed} games failed");
}
