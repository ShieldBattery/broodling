//! The two early object steps against the real game: `Game::start` on each capture's replay,
//! then one object step compared with the capture's `s000001` dump and a second with `s000002`,
//! over the whole engine state (the frame-0 comparison's classes). Every capture under
//! `assets/oracle` with a replay and those dumps is run. Prints a summary by difference class
//! and the draw counts; run with `--nocapture`.
//!
//! Classes listed in [`KNOWN_GAPS`] may differ (each with its reason); every other class must
//! match exactly. Captures the engine does not start are listed in `frame0.rs`'s `OUT_OF_SCOPE`.
//! Only the [`ENROLLED`] captures can fail the test; see that list.

#[macro_use]
mod common;

use broodling_core::Game;
use broodling_oracle::Dump;
use broodling_oracle::captures::{Capture, discover, oracle_dir};
use broodling_oracle::compare::{DumpTiles, compare, draws_between, paths};
use broodling_oracle::snapshot::Snapshot;
use std::collections::BTreeSet;

/// `(run, step, class, reason)`: differences allowed on a run ("*" for all) at a step (0 for
/// both).
const KNOWN_GAPS: &[(&str, u32, &str, &str)] = &[];

/// The captures this test holds to it. Any other capture with the dumps it needs is run and
/// printed, a panic included, but cannot fail it; the enrollment run (`BROODLING_ENROLL=1`) adds
/// each one that passes.
const ENROLLED: &[&str] = &[
    "a2-1666",
    "a2-1666-f900",
    "a2-194",
    "a2-194-f800",
    "a2-220",
    "a2-2208",
    "a2-267",
    "a2-267-f3600",
    "a2-2791",
    "a2-2791-f900",
    "a2-2820",
    "a2-296",
    "a2-296-f2400",
    "a2-3641",
    "a2-3641-f1400",
    "a2-404",
    "a2-4325",
    "a2-535",
    "a2-603",
    "a2-603-f2400",
    "a2-817",
    "a2s-1066",
    "a2s-1714",
    "a2s-1813",
    "a2s-199",
    "a2s-2188",
    "a2s-2275",
    "a2s-2473",
    "a2s-2496",
    "a2s-268",
    "a2s-2725",
    "a2s-276",
    "a2s-2909",
    "a2s-3036",
    "a2s-3037",
    "a2s-3528",
    "a2s-3532",
    "a2s-3759",
    "a2s-3968",
    "a2s-422",
    "a2s-4257",
    "a2s-4274",
    "a2s-4275",
    "a2s-4290",
    "a2s-4293",
    "a2s-4304",
    "a2s-4313",
    "a2s-4414",
    "a2s-4428",
    "a2s-4468",
    "a2s-4473",
    "a2s-51",
    "a2s-913",
    "ai-1536",
    "ai-2495",
    "ai-2604",
    "ai-262",
    "ai-2906",
    "ai-3027",
    "ai-4138",
    "ai-832",
    "anthem-long",
    "anthem-zvp",
    "aud-24-f4000",
    "aud-24-f4201",
    "aud-2603-f500",
    "aud-28-f8500",
    "aud-28-f9203",
    "aud-3955-f500",
    "aud-4065-f4030",
    "aud-4065-f4500",
    "aud-4151-f5000",
    "aud-4151-f5451",
    "aud-4152-f4010",
    "aud-4152-f4500",
    "aud-4152-f5455",
    "aud-4154-f500",
    "aud-4172-f1500",
    "aud-4172-f1905",
    "aud-4196-f9238",
    "aud-4225-f0",
    "aud-4228-f6790",
    "aud-4228-f7000",
    "aud-4228-f9035",
    "aud-4314-f6720",
    "aud-4314-f7000",
    "aud-4314-f7875",
    "aud-4692-f9500",
    "aud-4692-f9781",
    "cv-long",
    "cxaddon-zero",
    "dlair-long",
    "dragons-lair-zvp",
    "ffa8-zero",
    "fighting-spirit-2v2",
    "fs2v2-long",
    "hallu-zero",
    "landq-zero",
    "mael-zero",
    "mapdmg-zero",
    "mapspr-zero",
    "notemplate-sb-full",
    "notemplate-sb-zero",
    "polestar-long",
    "polestar-sb-opening",
    "runA",
    "runB",
    "sbobs-f0",
    "sbteam-full",
    "sbteam-stock-zero",
    "sbteam2-flags",
    "team11-zero",
    "tvb6-zero",
    "tvp-zero",
    "ums-3854-zero",
    "ums-4223-trap",
    "ums-4224-trap",
    "ums-4227-zero",
    "ums-4617-zero",
    "ums-4653-zero",
    "ums-4666-full",
    "ums-4683-full",
    "ums-4830-run",
    "ums-4830-zero",
    "ums-4831-zero",
    "ums-4851-run",
    "ums-4910-full",
    "ums-4918-full",
    "ums-4918-zero",
    "ums-4931-run",
    "scn-replay-local-player",
    "scn-replay-viewer-start",
    "scn-defeat-vision",
    "scn-shared-control",
    "scn-neutral-idle",
    "scn-rescue",
    "scn-cloaked-scourge-death",
    "scn-hallucinated-hangar",
    "scn-query-generation",
    "scn-query-third-search",
    "scn-sap-first-run",
    "scn-stale-target-addon",
    "scn-cloak-targeted",
    "scn-hotkey-full-last",
    "scn-build-0x24",
    "scn-build-0x20",
    "scn-powerup-own",
    "scn-nuke-nonsilo",
    "scn-creep-stop",
    "scn-order-nothing",
    "scn-hangar-attack",
    "scn-turret-no-slot",
    "scn-hallucination-reaver",
    "scn-cancel-nuke-train",
    "scn-egg-twin-effects",
    "scn-waiting-worker-disabled",
    "scn-irradiate-loaded",
    "scn-infested-terran",
    "scn-infest",
    "scn-map-units",
    "scn-victory-none",
    "scn-ctf-game",
    "scn-sudden-death",
    "scn-slaughter",
    "scn-greed",
    "scn-powerup-triggers",
    "scn-powerups",
    "scn-ctf",
    "scn-doodad-turret",
    "cheat-corpus-3566",
    "cheat-corpus-2000",
    "scn-cheat-power",
    "scn-cheat-results",
    "scn-cheat-vision",
    "scn-cheat-requirements",
    "scn-cheat-gathering",
    "scn-cheat-cwal",
    "scn-cheat-grants",
    "scn-viewer-waits",
    "scn-move-building",
    "scn-doodad-state",
    "scn-resource-amount",
    "scn-cancel-nuke",
    "scn-restoration",
    "scn-creep-pool",
    "scn-nydus-no-room",
    "scn-nydus-exit-refused",
    "scn-cast-disabled",
    "scn-battery-disabled",
    "scn-burrow-effects",
    "scn-emp-hallucination",
    "scn-ensnare",
    "scn-mine-burrowed",
    "scn-medic-patrol",
    "scn-feedback",
    "scn-lockdown",
    "ums-4932-run",
    "ums-4938-run",
];

/// Kept equal to `frame0.rs`'s list.
const OUT_OF_SCOPE: &[&str] = &[];

/// Whether the capture has a dump of an early step.
fn has_early(cap: &Capture) -> bool {
    (1..=2).any(|step| cap.find(step, "objects").is_some())
}

fn run(cap: &Capture) -> Vec<String> {
    let name = cap.name.as_str();
    let bytes = std::fs::read(&cap.replay).expect("replay reads");
    let setup = cap.setup(
        broodling_load::game_setup_from_replay_with(&bytes, broodling_load::LoadOptions::CAPTURE)
            .expect("replay loads")
            .setup,
    );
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
    let mut passing = BTreeSet::new();
    for cap in &captures {
        if OUT_OF_SCOPE.contains(&cap.name.as_str()) {
            println!("{}: out of scope (see frame0.rs)", cap.name);
            continue;
        }
        if !has_early(cap) {
            continue;
        }
        let found =
            common::guarded(|| run(cap)).unwrap_or_else(|e| vec![format!("{}: {e}", cap.name)]);
        if found.is_empty() {
            passing.insert(cap.name.clone());
        } else if ENROLLED.contains(&cap.name.as_str()) {
            unexpected.extend(found);
        } else {
            println!(
                "{}: not enrolled, so not held to the test: {}",
                cap.name,
                found.join("; ")
            );
        }
    }
    if common::enrolling() && unexpected.is_empty() {
        common::write_names("early_steps.rs", "ENROLLED", &passing);
    }
    assert!(unexpected.is_empty(), "{}", unexpected.join("\n"));
}
