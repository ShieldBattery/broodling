//! The live driver against real games, through their replays (`live-play.md` 7, witness 1).
//!
//! A ShieldBattery replay's command section is the commands its recording client ran, each
//! batch tagged with the frame it ran on: first the departures applied at that network step,
//! then each slot's turn, storm ids 7 down to 0. Inverting that rule gives one turn per slot and
//! frame, at ShieldBattery's fixed turn rate one network step per frame. Each replay with a
//! ShieldBattery-mode capture is fed to [`LiveGame`] that way, from the rollback netcode's
//! empty pre-loop step, and must
//!
//! 1. record a replay command section equal to the replay's, byte for byte, and
//! 2. reach the state of every dump of its ShieldBattery-mode captures (at `objects` after the
//!    frame's object step, at `frame_end` after its trigger step), except where a departure is
//!    resolved differently by the live game and by ShieldBattery's playback (`LIVE_DIFFERS`).
//!
//! `BROODLING_CAPTURE=<name>` runs the replay of one capture. Built with the `captures` feature
//! only. The [`ENROLLED`] captures that are not on disk are named in a notice, and the test fails
//! when none is.

#[macro_use]
mod common;

use broodling_core::Game;
use broodling_core::live::{LiveGame, Netcode, Turn, TurnTiming};
use broodling_core::ruleset::GameSource;
use broodling_load::turns::{ReplayStep, replay_turns};
use broodling_oracle::Dump;
use broodling_oracle::captures::{Capture, DumpName, PlaybackMode, oracle_dir};
use broodling_oracle::compare::{DumpTiles, compare};
use broodling_oracle::snapshot::Snapshot;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// `(capture, frame, class, why)`: from dumps after `frame`, `class` (every class for `*`) of a
/// ShieldBattery playback is not what the live game reached. Each is a departure the replay
/// side of `handle_game_player_departure` resolves one way and its live side another
/// (`live-play.md` 4): what the live game does there is read from the binary.
const LIVE_DIFFERS: &[(&str, u32, &str, &str)] = &[
    (
        "ffa7-sb-end",
        0,
        "trigger.results",
        "players dropped (0x57 reason byte 6): the live side writes result 1 for reason \
         0x40000006, the replay side 2 for any recorded byte",
    ),
    ("hash-ffa7", 0, "trigger.results", "as ffa7-sb-end"),
    (
        "sbteam-full",
        1350,
        "*",
        "slot 3 leaves a shared control game: the live side marks its team's main player, the \
         replay side the slot whose number is its force byte",
    ),
    (
        "sbteam2-flags",
        50,
        "*",
        "both teams leave a shared control game: as sbteam-full",
    ),
];

/// The ShieldBattery-mode captures this test holds the driver to: those `replay_run` holds the
/// playback to. Others on disk (taken before brooddump played a replay as ShieldBattery does in
/// full, `live-vs-replay.md` 4) are left out.
const ENROLLED: &[&str] = &[
    "polestar-sb-opening",
    "polestar-sb-f4395",
    "polestar-sb-f14495",
    "anthem-sb-f14195",
    "sbteam-full",
    "sbteam2-flags",
    "dlair-sb-end",
    "fs2v2-sb-end",
    "ffa7-sb-end",
    "tvz-sb-end",
    "pvt-sb-end",
    "pvz-sb-end",
    "ptz-sb-end",
    "pvp-sb-end",
    "hash-pvz",
    "hash-ffa7",
    "hash-sbteam",
];

/// One replay, fed through the live driver, against the dumps of its captures.
fn run(replay: &PathBuf, caps: &[&Capture], log: &mut String) -> Vec<String> {
    let mut failures = Vec::new();
    let names: Vec<&str> = caps.iter().map(|c| c.name.as_str()).collect();
    let bytes = std::fs::read(replay).expect("replay reads");
    let mut loaded = broodling_load::game_setup_from_replay(&bytes).expect("replay loads");
    let raw = loaded.raw_commands().expect("commands read");
    let end = loaded.frames;
    let mut setup = PlaybackMode::ShieldBattery.apply(loaded.setup);
    setup.source = GameSource::Live;
    let (steps, broken) = match replay_turns(&raw) {
        Ok(r) => r,
        Err(e) => {
            failures.push(format!("{names:?}: {e}"));
            return failures;
        }
    };
    say!(
        log,
        "== {names:?}: {} frames with commands, {end} frames",
        steps.iter().filter(|s| !s.turns.is_empty()).count()
    );
    for (frame, step) in steps.iter().enumerate() {
        for l in &step.leaves {
            say!(
                log,
                "  frame {frame}: storm id {} leaves, reason {:#x}",
                l.slot,
                l.reason
            );
        }
    }
    for b in broken.iter().take(5) {
        failures.push(format!("{names:?}: the batch rule does not invert: {b}"));
    }
    // Every dump of every capture, in the order the run reaches them.
    let mut dumps: Vec<(&Capture, DumpName)> = caps
        .iter()
        .flat_map(|c| c.dump_names().into_iter().map(move |d| (*c, d)))
        .filter(|(_, d)| d.step > 2 && matches!(d.boundary.as_str(), "objects" | "frame_end"))
        .filter(|(c, d)| {
            LIVE_DIFFERS
                .iter()
                .all(|&(n, f, class, _)| n != c.name || class != "*" || d.frame <= f)
        })
        .collect();
    dumps.sort_by_key(|(_, d)| (d.frame, d.phase));
    let mut live = match LiveGame::start(&setup, TurnTiming::SHIELDBATTERY, Netcode::Rollback) {
        Ok(l) => l,
        Err(e) => {
            failures.push(format!("{names:?}: does not start: {e}"));
            return failures;
        }
    };
    let mut recorded = Vec::with_capacity(raw.len() + 0x100);
    let mut next = 0;
    let mut compared = 0;
    let mut differing = 0;
    let mut shown: BTreeMap<String, usize> = BTreeMap::new();
    let mut check =
        |game: &Game, boundary: &str, next: &mut usize, log: &mut String| -> (usize, usize) {
            let (mut n, mut bad) = (0, 0);
            while let Some((cap, d)) = dumps.get(*next) {
                if d.frame != game.frame || d.boundary != boundary {
                    break;
                }
                *next += 1;
                n += 1;
                let dump = Dump::load(&cap.stem(d)).expect("dump loads");
                let snap = Snapshot::read(&dump).expect("dump decodes");
                let tiles =
                    DumpTiles::read(&dump, setup.map.width, setup.map.height).expect("tiles");
                let c = compare(game, &snap, &tiles);
                let known = |class: &str| {
                    LIVE_DIFFERS
                        .iter()
                        .any(|&(n, f, k, _)| n == cap.name && d.frame > f && k == class)
                };
                let classes: Vec<String> = c
                    .by_class()
                    .into_iter()
                    .filter(|(class, _)| !known(class))
                    .map(|(class, diffs)| format!("{class} ({})", diffs.len()))
                    .collect();
                if !classes.is_empty() {
                    bad += 1;
                    let seen = shown.entry(cap.name.clone()).or_default();
                    *seen += 1;
                    if *seen <= 2 {
                        say!(
                            log,
                            "  {} f{} {boundary}: {}",
                            cap.name,
                            d.frame,
                            classes.join(", ")
                        );
                    }
                    if *seen == 1 {
                        for (class, diffs) in c.by_class().into_iter().filter(|(k, _)| !known(k)) {
                            for x in diffs.iter().take(3) {
                                let cut = |s: &str| s.chars().take(160).collect::<String>();
                                say!(
                                    log,
                                    "    {class} {}: game {}, engine {}",
                                    x.object,
                                    cut(&x.expected),
                                    cut(&x.actual)
                                );
                            }
                        }
                    }
                }
            }
            (n, bad)
        };
    let empty = ReplayStep::default();
    for frame in 0..end {
        let step = steps.get(frame as usize).unwrap_or(&empty);
        let turns: Vec<Turn<'_>> = step
            .turns
            .iter()
            .map(|(slot, commands)| Turn {
                slot: *slot,
                commands,
            })
            .collect();
        if std::env::var("BROODLING_LIVE_TRACE").is_ok_and(|f| f.parse() == Ok(frame)) {
            say!(log, "  trace f{frame}: leaves {:?}", step.leaves);
            for t in &turns {
                say!(log, "    slot {} {:02x?}", t.slot, t.commands);
            }
        }
        for (slot, cmd) in &step.injected {
            live.inject(*slot, cmd);
            recorded.extend_from_slice(live.replay_records());
        }
        let mut after = (0, 0);
        let report = live.step_turn_with(&step.leaves, &turns, |g| {
            let (n, bad) = check(g, "objects", &mut next, log);
            after.0 += n;
            after.1 += bad;
        });
        let (n, bad) = check(live.game(), "frame_end", &mut next, log);
        compared += after.0 + n;
        differing += after.1 + bad;
        recorded.extend_from_slice(live.replay_records());
        if report.frames != 1 {
            failures.push(format!(
                "{names:?}: frame {frame} stepped {} frames",
                report.frames
            ));
            break;
        }
    }
    if let Some((f, content)) = live.replay_open_record() {
        recorded.extend_from_slice(&f.to_le_bytes());
        recorded.push(content.len() as u8);
        recorded.extend_from_slice(content);
    }
    let same = raw.len() == recorded.len() && raw == recorded;
    let first_diff = raw.iter().zip(&recorded).position(|(a, b)| a != b);
    say!(
        log,
        "{names:?}: {compared} dumps compared, {differing} differ; replay section {} ({} bytes, \
         recorded {}{}); inexact {:?}",
        if same { "equal" } else { "DIFFERS" },
        raw.len(),
        recorded.len(),
        first_diff.map_or(String::new(), |i| format!(", first difference at byte {i}")),
        live.game().inexact()
    );
    if !same {
        failures.push(format!("{names:?}: the recorded replay section differs"));
    }
    if differing > 0 {
        failures.push(format!("{names:?}: {differing} of {compared} dumps differ"));
    }
    if next < dumps.len() {
        failures.push(format!(
            "{names:?}: {} dumps never reached",
            dumps.len() - next
        ));
    }
    failures
}

#[test]
fn shieldbattery_replays_round_trip_through_the_live_driver() {
    let only = std::env::var("BROODLING_CAPTURE").ok();
    let all = common::discover_all();
    common::table_on_disk(
        "ENROLLED",
        ENROLLED.iter().copied(),
        all.iter().map(|c| c.name.as_str()),
    );
    let caps: Vec<Capture> = all
        .into_iter()
        .filter(|c| c.mode == PlaybackMode::ShieldBattery && ENROLLED.contains(&c.name.as_str()))
        .collect();
    let mut by_replay: BTreeMap<Vec<u8>, (PathBuf, Vec<&Capture>)> = BTreeMap::new();
    for c in &caps {
        let bytes = std::fs::read(&c.replay)
            .unwrap_or_else(|e| panic!("{}: the replay reads: {e}", c.replay.display()));
        by_replay
            .entry(bytes)
            .or_insert_with(|| (c.replay.clone(), Vec::new()))
            .1
            .push(c);
    }
    let mut groups: Vec<(PathBuf, Vec<&Capture>)> = by_replay.into_values().collect();
    groups.retain(|(_, cs)| {
        only.as_ref()
            .is_none_or(|n| cs.iter().any(|c| c.name == *n))
    });
    assert!(
        !groups.is_empty(),
        "no enrolled ShieldBattery-mode capture{} in {}",
        only.as_ref()
            .map_or(String::new(), |n| format!(" named {n}")),
        oracle_dir().display()
    );
    let results = common::par_map(
        &groups,
        |(p, _)| std::fs::metadata(p).map_or(0, |m| m.len() as usize),
        |(path, cs)| {
            let mut log = String::new();
            let out = common::guarded(|| run(path, cs, &mut log));
            (out, log)
        },
    );
    let mut failures = Vec::new();
    for (out, log) in results {
        print!("{log}");
        match out {
            Ok(f) => failures.extend(f),
            Err(e) => failures.push(e),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
