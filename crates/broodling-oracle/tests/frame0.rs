//! Frame 0 from a replay against the real game: `Game::start` on each capture's replay, compared
//! with the capture's `init` dump (after `init_game`, before the two early object steps) over
//! the whole engine state. Prints a summary by difference class; run with `--nocapture`.
//!
//! Classes listed in [`KNOWN_GAPS`] may differ (each with its reason); every other class must
//! match exactly. Skipped when the dumps or replays are not on disk.

use broodling_core::Game;
use broodling_oracle::Dump;
use broodling_oracle::compare::{DumpTiles, compare, draws_between, paths};
use broodling_oracle::snapshot::Snapshot;
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Difference classes that are allowed to differ on a run, with the reason.
const KNOWN_GAPS: &[(&str, &str, &str)] = &[(
    "*",
    "resource.area",
    "the AI's resource areas (`rebuild_resource_areas`, gathering.md 2.5) are not \
     built: they need the region search of pathfinding.md 1.4, and no simulation code reads them \
     in a human game",
)];

fn run(name: &str, dir: &Path, replay: &Path) -> Vec<String> {
    let bytes = std::fs::read(replay).expect("replay reads");
    let loaded = broodling_load::game_setup_from_replay(&bytes).expect("replay loads");
    let setup = loaded.setup;
    let game = Game::start(&setup).expect("game starts");
    let dump = Dump::load(&dir.join("state-f000000-s000000-b0-init")).expect("dump loads");
    let snap = Snapshot::read(&dump).expect("dump decodes");
    let tiles = DumpTiles::read(&dump, setup.map.width, setup.map.height).expect("tiles read");
    let mut c = compare(&game, &snap, &tiles);
    paths::compare(&mut c, &game, &snap, &dump).expect("paths decode");
    println!("== {name}");
    println!(
        "draws from the seed: game {:?}, engine {:?}",
        draws_between(setup.seed, snap.rng_seed, 200_000),
        draws_between(setup.seed, game.rng.seed(), 200_000)
    );
    if let Some(e) = game.inexact() {
        println!(
            "inexact: {e:?} ({} departures in all)",
            game.inexact_count()
        );
    }
    print!("{}", c.summary(4));
    let mut unexpected = Vec::new();
    for (class, diffs) in c.by_class() {
        let allowed = KNOWN_GAPS
            .iter()
            .any(|&(run, cl, _)| (run == name || run == "*") && cl == class);
        if !allowed {
            unexpected.push(format!("{name}: {class}: {} differences", diffs.len()));
        }
    }
    if game.inexact().is_some() && !KNOWN_GAPS.iter().any(|g| g.1 == "inexact") {
        unexpected.push(format!("{name}: the run is inexact: {:?}", game.inexact()));
    }
    unexpected
}

#[test]
fn frame_0_equals_the_real_game() {
    let pole_star = repo().join("../neobrood/assets/replays/TvP-1v1-Pole_Star_1.1-1775940490.rep");
    let anthem = repo().join("assets/oracle/anthem-zvp/ZvP-1v1-Anthem_0.910-1774561239.rep");
    let runs = [
        ("runA", "assets/oracle/runA", pole_star.clone()),
        ("runB", "assets/oracle/runB", pole_star),
        ("anthem", "assets/oracle/anthem-zvp/dumps", anthem),
    ];
    let mut unexpected = Vec::new();
    for (name, dir, replay) in runs {
        let dir = repo().join(dir);
        if !dir.is_dir() || !replay.exists() {
            println!("{name}: dumps or replay not on disk; skipping");
            continue;
        }
        unexpected.extend(run(name, &dir, &replay));
    }
    assert!(unexpected.is_empty(), "{}", unexpected.join("\n"));
}
