//! The live driver's standing rules, over every ShieldBattery game under `testdata/games` fed
//! as its turn stream (`broodling_load::turns`): stepping a turn, taking a snapshot and restoring
//! one allocate nothing once the game and its snapshot buffer exist, and a restored game steps
//! exactly as it did the first time.
//!
//! Each replay is stepped to `N` (half its length, within `check_frames`), snapshotted, stepped
//! `M` more turns recording the state digest (`Game::digest`) and ShieldBattery's state hash
//! after each, restored, and stepped the same `M` turns again: every digest and hash must repeat.
//! `BROODLING_REPLAY=<name>` (a file stem) checks one game. A game that is not a ShieldBattery
//! replay, or that has a computer player (which a live game refuses), is skipped, and the test
//! fails if it checks none.

use broodling_cli::count_alloc::{self, Counting};
use broodling_cli::{ReplayFile, check_frames, games_to_check};
use broodling_core::live::{LiveGame, Netcode, Turn, TurnTiming};
use broodling_core::ruleset::GameSource;
use broodling_load::turns::{ReplayStep, replay_turns};

#[global_allocator]
static ALLOC: Counting = Counting;

/// Turns stepped again after the restore.
const M: u32 = 120;

/// One replay's stream, ready to feed.
struct Stream {
    live: LiveGame,
    steps: Vec<ReplayStep>,
    end: u32,
}

fn load(r: &ReplayFile) -> Result<Option<Stream>, String> {
    let bytes = std::fs::read(&r.path).map_err(|e| e.to_string())?;
    let mut loaded = broodling_load::game_setup_from_replay(&bytes).map_err(|e| e.to_string())?;
    let computer = loaded
        .setup
        .players
        .iter()
        .any(|p| p.kind == broodling_core::setup::player_kind::COMPUTER);
    // A live game has no computer players, and only ShieldBattery plays live.
    if !loaded.setup.multiplayer || computer {
        return Ok(None);
    }
    let raw = loaded.raw_commands().map_err(|e| e.to_string())?;
    let (steps, _) = replay_turns(&raw)?;
    let mut setup = loaded.setup;
    setup.source = GameSource::Live;
    let live = LiveGame::start(&setup, TurnTiming::SHIELDBATTERY, Netcode::Rollback)
        .map_err(|e| e.to_string())?;
    Ok(Some(Stream {
        live,
        steps,
        end: loaded.frames,
    }))
}

/// Step one turn of the stream (the frame the game is at), armed: returns the allocator calls.
fn step(s: &mut Stream) -> u64 {
    let empty = ReplayStep::default();
    let frame = s.live.game().frame;
    let step = s.steps.get(frame as usize).unwrap_or(&empty);
    let mut turns = [Turn {
        slot: 0,
        commands: &[],
    }; 8];
    let mut n = 0;
    for (slot, commands) in &step.turns {
        if n < turns.len() {
            turns[n] = Turn {
                slot: *slot,
                commands,
            };
            n += 1;
        }
    }
    for (slot, cmd) in &step.injected {
        s.live.inject(*slot, cmd);
    }
    count_alloc::arm();
    s.live.step_turn(&step.leaves, &turns[..n]);
    count_alloc::disarm()
}

/// What checking one replay found, or `None` where it is not a ShieldBattery replay.
fn check(r: &ReplayFile) -> Result<Option<String>, String> {
    let mut s = match load(r) {
        Ok(Some(s)) => s,
        Ok(None) => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", r.name)),
    };
    let last = s.end.min(check_frames());
    let n = (last / 2).min(last.saturating_sub(M));
    let mut snap = s.live.snapshot_buffer();
    let mut allocating = Vec::new();
    while s.live.game().frame < n {
        let f = s.live.game().frame;
        if step(&mut s) > 0 && s.live.game().inexact().is_none() {
            allocating.push(f);
        }
    }
    count_alloc::arm();
    s.live.snapshot(&mut snap);
    let snapshot_calls = count_alloc::disarm();
    let mut first = Vec::new();
    for _ in 0..M {
        if step(&mut s) > 0 && s.live.game().inexact().is_none() {
            allocating.push(s.live.game().frame);
        }
        first.push((s.live.game().digest(), s.live.state_hash().combined()));
    }
    count_alloc::arm();
    s.live.restore(&snap);
    let restore_calls = count_alloc::disarm();
    let mut again = Vec::new();
    for _ in 0..M {
        step(&mut s);
        again.push((s.live.game().digest(), s.live.state_hash().combined()));
    }
    let mut errors = Vec::new();
    if let Some(i) = first.iter().zip(&again).position(|(a, b)| a != b) {
        errors.push(format!("turn {} after the restore differs", i + 1));
    }
    if !allocating.is_empty() {
        errors.push(format!(
            "{} steps allocated, first at frame {}",
            allocating.len(),
            allocating[0]
        ));
    }
    if snapshot_calls + restore_calls > 0 {
        errors.push(format!(
            "the snapshot made {snapshot_calls} allocator calls and the restore {restore_calls}"
        ));
    }
    let line = format!(
        "{}: snapshot at frame {n}, {M} turns repeated after the restore; inexact {:?}",
        r.name,
        s.live.game().inexact()
    );
    if errors.is_empty() {
        Ok(Some(line))
    } else {
        Err(format!("{line}: {}", errors.join("; ")))
    }
}

#[test]
fn live_stepping_snapshots_and_restores_are_exact_and_allocate_nothing() {
    let replays = games_to_check();
    // One thread per replay: the allocator counts per thread.
    let results: Vec<Result<Option<String>, String>> = std::thread::scope(|sc| {
        let handles: Vec<_> = replays.iter().map(|r| sc.spawn(|| check(r))).collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("a replay's thread panicked"))
            .collect()
    });
    let mut failing = Vec::new();
    let mut checked = 0;
    for r in &results {
        match r {
            Ok(Some(line)) => {
                checked += 1;
                println!("{line}");
            }
            Ok(None) => {}
            Err(line) => {
                println!("{line}");
                failing.push(line.clone());
            }
        }
    }
    assert!(
        checked > 0 || !failing.is_empty(),
        "no ShieldBattery game was checked"
    );
    assert!(failing.is_empty(), "{}", failing.join("\n"));
}
