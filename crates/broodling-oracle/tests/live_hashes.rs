//! The live driver's hashes against the real game's own (`live-play.md` 6, witnesses 2 and 3).
//!
//! brooddump writes into each dump of a capture (keys of the dump's csv): ShieldBattery's
//! `StateHash` computed over the game's memory by a port of ShieldBattery's own code
//! (`sb_state_hash*`), and the native sync hash as the game's `record_turn_sync_slot` computes it,
//! called twice at the dump and undone (`sync_call1_*`, `sync_call2_*`: the map row each used,
//! the ring slot, the kind and the 16-bit hash), with the local vision globals that term reads.
//! Every capture whose dumps have them is played through [`LiveGame`] from its replay's turn
//! stream, and at each dump the engine's `state_hash` and its sync hash for the same row and
//! kind must equal the game's.
//!
//! Two of the six RNG words the state hash reads are not simulation state and are taken from the
//! dump: the game's random seed (a live game holds the lobby's seed there, the single-player path
//! brooddump plays a replay on the time of day) and the enable flag (1 at a `frame_end` dump,
//! taken inside the trigger step; 0 after a whole step, where ShieldBattery takes the hash). The native hash's local vision
//! term is computed from the dump's globals; in a live game it is the same for every client.
//! `BROODLING_CAPTURE=<name>` runs one capture.

#[macro_use]
mod common;

use broodling_core::Game;
use broodling_core::live::{
    LiveGame, LiveStartError, Netcode, Turn, TurnTiming, global_hash, row_hash, units_hash,
};
use broodling_core::ruleset::GameSource;
use broodling_load::turns::{ReplayStep, replay_turns};
use broodling_oracle::Dump;
use broodling_oracle::captures::{Capture, DumpName, discover, oracle_dir};

/// A hex key of the dump's csv.
fn hex(dump: &Dump, key: &str) -> Option<u64> {
    u64::from_str_radix(dump.meta_value(key)?, 16).ok()
}

fn dec(dump: &Dump, key: &str) -> Option<u32> {
    dump.meta_value(key)?.parse().ok()
}

/// What one dump's witnesses say against the engine: `None` when the dump has none.
fn check(game: &Game, dump: &Dump) -> Option<Vec<String>> {
    let want = hex(dump, "sb_state_hash")?;
    let mut bad = Vec::new();
    let words: Vec<u32> = dump
        .meta_value("sb_state_hash_rng")?
        .split(':')
        .filter_map(|w| u32::from_str_radix(w, 16).ok())
        .collect();
    let h = game.state_hash(*words.get(1)?, *words.get(3)? != 0);
    let parts = [
        ("combined", want, h.combined()),
        (
            "frame_rng",
            hex(dump, "sb_state_hash_frame_rng")?,
            h.frame_rng,
        ),
        ("economy", hex(dump, "sb_state_hash_economy")?, h.economy),
        ("supply", hex(dump, "sb_state_hash_supply")?, h.supply),
        ("tech", hex(dump, "sb_state_hash_tech")?, h.tech),
        ("units", hex(dump, "sb_state_hash_units")?, h.units),
        ("bullets", hex(dump, "sb_state_hash_bullets")?, h.bullets),
        (
            "unit count",
            u64::from(dec(dump, "sb_state_hash_unit_count")?),
            u64::from(h.unit_count),
        ),
        (
            "bullet count",
            u64::from(dec(dump, "sb_state_hash_bullet_count")?),
            u64::from(h.bullet_count),
        ),
    ];
    for (name, game_value, ours) in parts {
        if game_value != ours {
            bad.push(format!(
                "state hash {name}: game {game_value:x}, engine {ours:x}"
            ));
        }
    }
    // brooddump writes the native sync witness on the 32-bit client only; a 64-bit dump's state
    // hash is still checked.
    let (Some(visions), Some(minimap), Some(player)) = (
        hex(dump, "sync_local_visions"),
        hex(dump, "sync_minimap_mask"),
        hex(dump, "sync_local_player"),
    ) else {
        return Some(bad);
    };
    let (visions, minimap, player) = (visions as u32, minimap as u32, player as u32);
    let v = (minimap ^ visions).wrapping_shl(8u32.wrapping_sub(player) & 31);
    for call in ["sync_call1", "sync_call2"] {
        let row = dec(dump, &format!("{call}_row"))?;
        let kind = dec(dump, &format!("{call}_kind"))?;
        let want = hex(dump, &format!("{call}_hash"))? as u16;
        let h = if kind == 1 {
            units_hash(game)
        } else {
            global_hash(game)
        };
        let x = v ^ row_hash(game, row) ^ h;
        let ours = ((x >> 16) ^ x) as u16;
        if ours != want {
            bad.push(format!(
                "sync hash kind {kind} row {row}: game {want:04x}, engine {ours:04x}"
            ));
        }
    }
    Some(bad)
}

/// One capture: `(dumps checked, failures)`, or `None` without witness keys.
fn run(cap: &Capture, log: &mut String) -> Option<(usize, Vec<String>)> {
    let dumps: Vec<DumpName> = cap
        .dump_names()
        .into_iter()
        .filter(|d| d.step > 2 && matches!(d.boundary.as_str(), "objects" | "frame_end"))
        .collect();
    let first = Dump::load(&cap.stem(dumps.first()?)).ok()?;
    first.meta_value("sb_state_hash")?;
    let bytes = std::fs::read(&cap.replay).expect("replay reads");
    let mut loaded = broodling_load::game_setup_from_replay(&bytes).expect("replay loads");
    let raw = loaded.raw_commands().expect("commands read");
    let (steps, _) = replay_turns(&raw).expect("turns invert");
    let mut setup = cap.setup(loaded.setup);
    if !setup.multiplayer {
        say!(
            log,
            "{}: a stock capture, which no live game reaches",
            cap.name
        );
        return None;
    }
    setup.source = GameSource::Live;
    // A start the engine refuses by name is not this test's to judge: a capture of something
    // unbuilt lands in the shared folder before the tree that builds it does.
    let mut live = match LiveGame::start(&setup, TurnTiming::SHIELDBATTERY, Netcode::Rollback) {
        Ok(live) => live,
        Err(LiveStartError::Start(e)) => {
            say!(
                log,
                "{}: skipped, the engine refuses the start ({e})",
                cap.name
            );
            return None;
        }
        Err(e) => panic!("the live game starts: {e}"),
    };
    let mut failures = Vec::new();
    let mut checked = 0;
    let mut next = 0;
    let empty = ReplayStep::default();
    let mut visit = |g: &Game, boundary: &str, next: &mut usize, log: &mut String| {
        while let Some(d) = dumps.get(*next) {
            if d.frame != g.frame || d.boundary != boundary {
                break;
            }
            *next += 1;
            let dump = Dump::load(&cap.stem(d)).expect("dump loads");
            let Some(bad) = check(g, &dump) else {
                continue;
            };
            checked += 1;
            if !bad.is_empty() {
                if failures.len() < 3 {
                    say!(log, "  f{} {boundary}: {}", d.frame, bad.join("; "));
                }
                failures.push(format!("{} f{} {boundary}", cap.name, d.frame));
            }
        }
    };
    while next < dumps.len() && live.game().frame <= dumps[dumps.len() - 1].frame {
        let frame = live.game().frame;
        let step = steps.get(frame as usize).unwrap_or(&empty);
        for (slot, cmd) in &step.injected {
            live.inject(*slot, cmd);
        }
        let turns: Vec<Turn<'_>> = step
            .turns
            .iter()
            .map(|(slot, commands)| Turn {
                slot: *slot,
                commands,
            })
            .collect();
        live.step_turn_with(&step.leaves, &turns, |g| {
            visit(g, "objects", &mut next, log)
        });
        visit(live.game(), "frame_end", &mut next, log);
    }
    say!(
        log,
        "{}: {checked} dumps' hashes checked, {} differ",
        cap.name,
        failures.len()
    );
    Some((checked, failures))
}

#[test]
fn the_live_drivers_hashes_equal_the_real_games() {
    let only = std::env::var("BROODLING_CAPTURE").ok();
    let mut caps = discover(&oracle_dir());
    caps.retain(|c| only.as_ref().is_none_or(|n| *n == c.name));
    let results = common::par_map(
        &caps,
        |c| c.dump_names().last().map_or(0, |d| d.frame as usize),
        |c| {
            let mut log = String::new();
            let out = common::guarded(|| run(c, &mut log));
            (out, log)
        },
    );
    let mut failures = Vec::new();
    let mut checked = 0;
    for (cap, (out, log)) in caps.iter().zip(results) {
        print!("{log}");
        match out {
            Ok(Some((n, f))) => {
                checked += n;
                failures.extend(f);
            }
            Ok(None) => {}
            Err(e) => failures.push(format!("{}: {e}", cap.name)),
        }
    }
    println!("{checked} dumps checked");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
