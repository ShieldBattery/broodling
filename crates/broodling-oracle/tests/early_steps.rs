//! The two early object steps against the real game: `Game::start` on each capture's replay,
//! then one object step compared with the capture's `s000001` dump and a second with `s000002`,
//! over the whole engine state (the frame-0 comparison's classes). Every capture under
//! `assets/oracle` with a replay and those dumps is run. Prints a summary by difference class
//! and the draw counts; run with `--nocapture`.
//!
//! Classes listed in [`KNOWN_GAPS`] may differ (each with its reason); every other class must
//! match exactly. Captures the engine does not start are listed in `frame0.rs`'s `OUT_OF_SCOPE`.

use broodling_core::Game;
use broodling_oracle::Dump;
use broodling_oracle::captures::{Capture, discover, oracle_dir};
use broodling_oracle::compare::{DumpTiles, compare, draws_between, paths};
use broodling_oracle::snapshot::Snapshot;

/// `(run, step, class, reason)`: differences allowed on a run ("*" for all) at a step (0 for
/// both).
const KNOWN_GAPS: &[(&str, u32, &str, &str)] = &[(
    "*",
    0,
    "resource.area",
    "the AI's resource areas are not built (frame-0 gap, map-init.md 3.11)",
)];

/// Kept equal to `frame0.rs`'s list.
const OUT_OF_SCOPE: &[&str] = &[];

fn run(cap: &Capture) -> Vec<String> {
    let name = cap.name.as_str();
    let bytes = std::fs::read(&cap.replay).expect("replay reads");
    let setup = broodling_load::game_setup_from_replay(&bytes)
        .expect("replay loads")
        .setup;
    let mut game = match Game::start(&setup) {
        Ok(g) => g,
        Err(e) => return vec![format!("{name}: the game does not start: {e}")],
    };
    let mut unexpected = Vec::new();
    for step in 1..=2u32 {
        game.step_objects();
        let Some(at) = cap.find(step, "objects") else {
            println!("{name}: no dump of early step {step}; skipping it");
            continue;
        };
        let dump = Dump::load(&cap.stem(&at)).expect("dump loads");
        let snap = Snapshot::read(&dump).expect("dump decodes");
        let tiles = DumpTiles::read(&dump, setup.map.width, setup.map.height).expect("tiles");
        let mut c = compare(&game, &snap, &tiles);
        paths::compare(&mut c, &game, &snap, &dump).expect("paths decode");
        println!("== {name}, early step {step}");
        let game_draws = draws_between(setup.seed, snap.rng_seed, 200_000);
        let our_draws = draws_between(setup.seed, game.rng.seed(), 200_000);
        println!("draws from the seed: game {game_draws:?}, engine {our_draws:?}");
        if let Some(e) = game.inexact() {
            println!(
                "inexact: {e:?} ({} departures in all)",
                game.inexact_count()
            );
            unexpected.push(format!("{name} step {step}: the run is inexact: {e:?}"));
        }
        if game_draws.is_none() || game_draws != our_draws {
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
    let captures = discover(&oracle_dir());
    if captures.is_empty() {
        println!("no captures on disk; skipping");
    }
    let mut unexpected = Vec::new();
    for cap in &captures {
        if OUT_OF_SCOPE.contains(&cap.name.as_str()) {
            println!("{}: out of scope (see frame0.rs)", cap.name);
            continue;
        }
        unexpected.extend(run(cap));
    }
    assert!(unexpected.is_empty(), "{}", unexpected.join("\n"));
}
