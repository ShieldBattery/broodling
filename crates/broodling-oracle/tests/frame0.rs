//! Frame 0 from a replay against the real game: `Game::start` on each capture's replay, compared
//! with the capture's `init` dump (after `init_game`, before the two early object steps) over
//! the whole engine state. Every capture under `assets/oracle` with a replay and an `init` dump
//! is run. Prints a summary by difference class; run with `--nocapture`.
//!
//! Classes listed in [`KNOWN_GAPS`] may differ (each with its reason); every other class must
//! match exactly. Captures the engine does not start are listed in [`OUT_OF_SCOPE`] by name.

use broodling_core::Game;
use broodling_oracle::Dump;
use broodling_oracle::captures::{Capture, discover, oracle_dir};
use broodling_oracle::compare::{DumpTiles, compare, draws_between, paths};
use broodling_oracle::snapshot::Snapshot;

/// Difference classes that are allowed to differ on a run, with the reason.
const KNOWN_GAPS: &[(&str, &str, &str)] = &[(
    "*",
    "resource.area",
    "the AI's resource areas (`rebuild_resource_areas`, gathering.md 2.5) are not \
     built: they need the region search of pathfinding.md 1.4, and no simulation code reads them \
     in a human game",
)];

/// `(capture, reason)`: captures `Game::start` refuses on purpose.
const OUT_OF_SCOPE: &[(&str, &str)] = &[];

fn run(cap: &Capture) -> Vec<String> {
    let name = cap.name.as_str();
    let Some(init) = cap.find(0, "init") else {
        println!("{name}: no init dump; skipping");
        return Vec::new();
    };
    let bytes = std::fs::read(&cap.replay).expect("replay reads");
    let loaded = broodling_load::game_setup_from_replay(&bytes).expect("replay loads");
    let setup = loaded.setup;
    let game = match Game::start(&setup) {
        Ok(g) => g,
        Err(e) => return vec![format!("{name}: the game does not start: {e}")],
    };
    let dump = Dump::load(&cap.stem(&init)).expect("dump loads");
    let snap = Snapshot::read(&dump).expect("dump decodes");
    let tiles = DumpTiles::read(&dump, setup.map.width, setup.map.height).expect("tiles read");
    let mut c = compare(&game, &snap, &tiles);
    paths::compare(&mut c, &game, &snap, &dump).expect("paths decode");
    println!("== {name}");
    let game_draws = draws_between(setup.seed, snap.rng_seed, 200_000);
    let our_draws = draws_between(setup.seed, game.rng.seed(), 200_000);
    println!("draws from the seed: game {game_draws:?}, engine {our_draws:?}");
    let mut unexpected = Vec::new();
    if game_draws.is_none() || game_draws != our_draws {
        unexpected.push(format!("{name}: draw counts differ"));
    }
    if let Some(e) = game.inexact() {
        println!(
            "inexact: {e:?} ({} departures in all)",
            game.inexact_count()
        );
        unexpected.push(format!("{name}: the run is inexact: {e:?}"));
    }
    print!("{}", c.summary(4));
    for (class, diffs) in c.by_class() {
        let allowed = KNOWN_GAPS
            .iter()
            .any(|&(run, cl, _)| (run == name || run == "*") && cl == class);
        if !allowed {
            unexpected.push(format!("{name}: {class}: {} differences", diffs.len()));
        }
    }
    unexpected
}

#[test]
fn frame_0_equals_the_real_game() {
    let captures = discover(&oracle_dir());
    if captures.is_empty() {
        println!("no captures on disk; skipping");
    }
    let mut unexpected = Vec::new();
    for cap in &captures {
        if let Some((_, why)) = OUT_OF_SCOPE.iter().find(|(n, _)| *n == cap.name) {
            println!("{}: out of scope: {why}", cap.name);
            continue;
        }
        unexpected.extend(run(cap));
    }
    assert!(unexpected.is_empty(), "{}", unexpected.join("\n"));
}
