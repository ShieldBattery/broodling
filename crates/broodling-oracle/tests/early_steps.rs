//! The two early object steps against the real game: `Game::start` on each capture's replay,
//! then one object step compared with the capture's `s000001` dump and a second with `s000002`,
//! over the whole engine state (the frame-0 comparison's classes). Prints a summary by
//! difference class and the draw counts; run with `--nocapture`.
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

/// `(run, step, class, reason)`: differences allowed on a run ("*" for all) at a step (0 for
/// both).
const KNOWN_GAPS: &[(&str, u32, &str, &str)] = &[(
    "*",
    0,
    "resource.area",
    "the AI's resource areas are not built (frame-0 gap, map-init.md 3.11)",
)];

fn run(name: &str, dir: &Path, replay: &Path) -> Vec<String> {
    let bytes = std::fs::read(replay).expect("replay reads");
    let setup = broodling_load::game_setup_from_replay(&bytes)
        .expect("replay loads")
        .setup;
    let mut game = Game::start(&setup).expect("game starts");
    let mut unexpected = Vec::new();
    for step in 1..=2u32 {
        game.step_objects();
        let file = format!("state-f000000-s{step:06}-b1-objects");
        let dump = Dump::load(&dir.join(file)).expect("dump loads");
        let snap = Snapshot::read(&dump).expect("dump decodes");
        let tiles = DumpTiles::read(&dump, setup.map.width, setup.map.height).expect("tiles");
        let mut c = compare(&game, &snap, &tiles);
        paths::compare(&mut c, &game, &snap, &dump).expect("paths decode");
        println!("== {name}, early step {step}");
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
            unexpected.push(format!("{name} step {step}: the run is inexact: {e:?}"));
        }
        let game_draws = draws_between(setup.seed, snap.rng_seed, 200_000);
        if game_draws.is_none() || game_draws != draws_between(setup.seed, game.rng.seed(), 200_000)
        {
            unexpected.push(format!("{name} step {step}: draw counts differ"));
        }
        for (class, diffs) in c.by_class() {
            println!("FAIL {class}: {} of {}", diffs.len(), c.checked[class]);
            for d in diffs.iter().take(6) {
                let cut = |s: &str| s.chars().take(200).collect::<String>();
                println!(
                    "    {}: game {}, engine {}",
                    d.object,
                    cut(&d.expected),
                    cut(&d.actual)
                );
            }
            let allowed = KNOWN_GAPS.iter().any(|&(r, s, cl, _)| {
                (r == name || r == "*") && (s == 0 || s == step) && cl == class
            });
            if !allowed {
                unexpected.push(format!(
                    "{name} step {step}: {class}: {} differences",
                    diffs.len()
                ));
            }
        }
        let passing: Vec<String> = c
            .passing()
            .into_iter()
            .map(|cl| format!("{cl} ({})", c.checked[cl]))
            .collect();
        println!("pass: {}", passing.join(", "));
    }
    unexpected
}

#[test]
fn the_early_steps_equal_the_real_game() {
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
