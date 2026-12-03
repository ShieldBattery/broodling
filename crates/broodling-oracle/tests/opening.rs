//! The opening of a real replay against the real game: Pole Star (runA and runB, two captures of
//! the same replay) played from `Game::start` through the frame loop with the replay's commands,
//! compared after the object step (`b1-objects`) and after the trigger step (`b2-frame_end`) of
//! every frame from 96 to 104, over the whole engine state. Prints a summary by difference class
//! and the draw counts; run with `--nocapture`. `BROODLING_TRACE=1` also prints the workers'
//! orders and positions every frame.
//!
//! Classes listed in [`KNOWN_GAPS`] may differ (each with its reason); every other class must
//! match exactly, and the run must stay exact. Skipped when the dumps or the replay are missing.

use broodling_core::Game;
use broodling_core::frame::ReplayCursor;
use broodling_oracle::Dump;
use broodling_oracle::captures::PlaybackMode;
use broodling_oracle::compare::{Comparison, DumpTiles, compare, draws_between, paths};
use broodling_oracle::snapshot::Snapshot;
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `(class, reason)`: classes allowed to differ at every compared point.
const KNOWN_GAPS: &[(&str, &str)] = &[];

const FIRST: u32 = 96;
const LAST: u32 = 104;

fn trace(g: &Game) {
    let mut line = format!("f{:3} seed {:08x}", g.frame, g.rng.seed());
    for p in [0u8, 3] {
        for u in g.units.player_units(p) {
            let r = &g.units[u];
            if !matches!(r.unit_id.0, 7 | 0x40) {
                continue;
            }
            let f = &r.flingy;
            line.push_str(&format!(
                " | {} o{:02x}/{} w{} t{} ({},{}) m{}",
                u.index(),
                r.order.0,
                r.order_state,
                r.order_wait,
                r.order_timer,
                f.position.x,
                f.position.y,
                r.movement_state
            ));
        }
    }
    println!("{line}");
}

fn report(
    name: &str,
    at: &str,
    seed: u32,
    g: &Game,
    snap: &Snapshot,
    c: &Comparison,
) -> Vec<String> {
    let mut unexpected = Vec::new();
    let game_draws = draws_between(seed, snap.rng_seed, 400_000);
    let our_draws = draws_between(seed, g.rng.seed(), 400_000);
    println!("== {name} {at}: draws from the seed: game {game_draws:?}, engine {our_draws:?}");
    if game_draws.is_none() || game_draws != our_draws {
        unexpected.push(format!("{name} {at}: draw counts differ"));
    }
    for (class, diffs) in c.by_class() {
        println!("FAIL {class}: {} of {}", diffs.len(), c.checked[class]);
        for d in diffs.iter().take(6) {
            let cut = |s: &str| s.chars().take(240).collect::<String>();
            println!(
                "    {}: game {}, engine {}",
                d.object,
                cut(&d.expected),
                cut(&d.actual)
            );
        }
        if !KNOWN_GAPS.iter().any(|&(cl, _)| cl == class) {
            unexpected.push(format!("{name} {at}: {class}: {} differences", diffs.len()));
        }
    }
    println!(
        "pass: {} classes, {} checks",
        c.passing().len(),
        c.passing().iter().map(|cl| c.checked[*cl]).sum::<usize>()
    );
    unexpected
}

fn run(name: &str, dir: &Path, replay: &Path) -> Vec<String> {
    let bytes = std::fs::read(replay).expect("replay reads");
    let mut loaded =
        broodling_load::game_setup_from_replay_with(&bytes, broodling_load::LoadOptions::CAPTURE)
            .expect("replay loads");
    let batches = loaded.commands().expect("commands decode");
    // Every capture these read is of stock playback.
    let setup = PlaybackMode::Stock.apply(loaded.setup);
    let mut game = Game::start(&setup).expect("game starts");
    game.run_early_steps();
    let tracing = std::env::var_os("BROODLING_TRACE").is_some();
    let mut cursor = ReplayCursor::default();
    let mut unexpected = Vec::new();
    while game.frame < LAST {
        let commands = cursor.take(&batches, game.frame).unwrap_or(&[]);
        game.step_frame_objects(commands);
        let f = game.frame;
        if tracing {
            trace(&game);
        }
        if f >= FIRST {
            for boundary in ["b1-objects", "b2-frame_end"] {
                if boundary == "b2-frame_end" {
                    game.step_triggers();
                }
                let file = format!("state-f{f:06}-s{:06}-{boundary}", f + 2);
                let dump = Dump::load(&dir.join(file)).expect("dump loads");
                let snap = Snapshot::read(&dump).expect("dump decodes");
                let tiles =
                    DumpTiles::read(&dump, setup.map.width, setup.map.height).expect("tiles");
                let mut c = compare(&game, &snap, &tiles);
                paths::compare(&mut c, &game, &snap, &dump).expect("paths decode");
                unexpected.extend(report(
                    name,
                    &format!("f{f} {boundary}"),
                    setup.seed,
                    &game,
                    &snap,
                    &c,
                ));
            }
        } else {
            game.step_triggers();
        }
    }
    if let Some(e) = game.inexact() {
        unexpected.push(format!("{name}: the run is inexact: {e:?}"));
        println!(
            "inexact: {e:?} ({} departures in all)",
            game.inexact_count()
        );
    }
    unexpected
}

#[test]
fn the_opening_equals_the_real_game() {
    let pole_star = repo().join("../neobrood/assets/replays/TvP-1v1-Pole_Star_1.1-1775940490.rep");
    let mut unexpected = Vec::new();
    for (name, dir) in [
        ("runA", "assets/oracle/runA"),
        ("runB", "assets/oracle/runB"),
    ] {
        let dir = repo().join(dir);
        if !dir.is_dir() || !pole_star.exists() {
            println!("{name}: dumps or replay not on disk; skipping");
            continue;
        }
        unexpected.extend(run(name, &dir, &pole_star));
    }
    assert!(unexpected.is_empty(), "{}", unexpected.join("\n"));
}
