//! The event log is output only: every game under `testdata/games` is played with a log that
//! records everything, the detail included, drained every frame, and its state digests
//! (`Game::digest`) at sampled frames and at the end must equal a plain play's. The stream must
//! also hold together: frames never go back, every unit an event names was announced first, no
//! unit dies twice, and the supply the first thing each player begins at is the player's supply
//! at the start: the item's own supply is not in it. `BROODLING_REPLAY=<name>` (a file stem) checks one game. A debug build
//! plays the first 2000 frames of each (`check_frames`).

use broodling_cli::{ReplayFile, Session, check_frames, games_to_check};
use broodling_core::Game;
use broodling_core::events::{Event, EventOptions, NO_UNIT, Record};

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

/// The units an event names, as a unit or as its other party.
fn named(e: &Event) -> Vec<u32> {
    match *e {
        Event::UnitCreated { .. } => Vec::new(),
        Event::UnitCompleted { unit, .. }
        | Event::UnitMorphed { unit, .. }
        | Event::OwnerChanged { unit, .. }
        | Event::CommandUnit { unit }
        | Event::Refused { unit, .. }
        | Event::StatusChanged { unit, .. }
        | Event::Seen { unit, .. }
        | Event::VisionChanged { unit, .. }
        | Event::ResourcesDelivered { unit, .. }
        | Event::Research { unit, .. }
        | Event::Upgrade { unit, .. } => vec![unit],
        Event::UnitDied { unit, killer, .. } => vec![unit, killer],
        Event::Command(c) => vec![c.target],
        Event::ConstructionStarted {
            builder, building, ..
        } => vec![builder, building],
        Event::ProductionQueued { producer, .. }
        | Event::ProductionStalled { producer, .. }
        | Event::ProductionCanceled { producer, .. } => vec![producer],
        Event::ProductionStarted { producer, unit, .. } => vec![producer, unit],
        Event::Attack { unit, target, .. }
        | Event::OrderChanged { unit, target, .. }
        | Event::SpellCast { unit, target, .. } => vec![unit, target],
        Event::Damage { unit, attacker, .. } => vec![unit, attacker],
        Event::SpellHit { unit, caster, .. } => vec![unit, caster],
        Event::PlayerLeft { .. } | Event::PlayerResult { .. } | Event::Inexact { .. } => Vec::new(),
    }
}

/// Where the stream does not hold together, if anywhere.
fn coherent(records: &[Record], start: &[i32; 8]) -> Result<(), String> {
    let mut created = std::collections::BTreeSet::new();
    let mut died = std::collections::BTreeSet::new();
    let mut begun = std::collections::BTreeSet::new();
    let mut frame = 0;
    for r in records {
        if let Event::ProductionStarted { player, supply, .. }
        | Event::ConstructionStarted { player, supply, .. } = r.event
            && begun.insert(player)
            && start.get(usize::from(player)) != Some(&i32::from(supply))
        {
            return Err(format!(
                "player {player} began first at {supply} half supply, not the start's"
            ));
        }
        if r.frame < frame {
            return Err(format!("frame {} after {frame}: {:?}", r.frame, r.event));
        }
        frame = r.frame;
        if let Event::UnitCreated { unit, .. } = r.event
            && !created.insert(unit)
        {
            return Err(format!("unit {unit} created twice"));
        }
        if let Some(u) = named(&r.event)
            .into_iter()
            .find(|&u| u != NO_UNIT && !created.contains(&u))
        {
            return Err(format!("unit {u} named before it was created: {r:?}"));
        }
        if let Event::UnitDied { unit, .. } = r.event
            && !died.insert(unit)
        {
            return Err(format!("unit {unit} died twice"));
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
