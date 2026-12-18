//! The two early object steps against the real game: `Game::start` on each capture's replay,
//! then one object step compared with the capture's `s000001` dump and a second with `s000002`,
//! over the whole engine state (the frame-0 comparison's classes). Every capture under
//! `assets/oracle` with a replay and those dumps is run. Prints a summary by difference class
//! and the draw counts; run with `--nocapture`.
//!
//! Every class must match exactly. Only the [`ENROLLED`] captures can fail the test; see that
//! list. Built with the `captures` feature only; fails when no capture is on disk, or none of
//! [`ENROLLED`] is, and names in a notice those of [`ENROLLED`] that are not.

#[macro_use]
mod common;

use broodling_core::Game;
use broodling_oracle::Dump;
use broodling_oracle::captures::Capture;
use broodling_oracle::compare::{DumpTiles, compare, draws_between};
use broodling_oracle::snapshot::Snapshot;
use std::collections::BTreeMap;

/// The captures this test holds to it. Any other capture with the dumps it needs is run and
/// printed, a panic included, but cannot fail it, and the run lists those that pass. An
/// enrollment run (`BROODLING_ENROLL=<name>[,<name>...]`, `README.md`) adds each named capture
/// that passes.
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
    "a2-900",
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
    "ai-5105",
    "ai-832",
    "aiaudit-192",
    "anthem-long",
    "anthem-zvp",
    "atk-18",
    "atk-22",
    "atk-3597",
    "atk-413",
    "atk-417",
    "atk-4173",
    "atk-4291",
    "atk-815",
    "aud-1663-f9670",
    "aud-18-f13150",
    "aud-185-f0",
    "aud-2076-f10650",
    "aud-2076-f6540",
    "aud-21-f9700",
    "aud-22-f18300",
    "aud-22-f18440",
    "aud-22-f26383",
    "aud-2259-f7850",
    "aud-24-f4000",
    "aud-24-f4201",
    "aud-2478-f14600",
    "aud-2603-f500",
    "aud-277-f15000",
    "aud-277-f17099",
    "aud-28-f8500",
    "aud-28-f9200",
    "aud-28-f9203",
    "aud-2865-f8365",
    "aud-2865-f9480",
    "aud-3404-f9300",
    "aud-3860-f5550",
    "aud-391-f4780",
    "aud-391-f4821",
    "aud-3943-f10910",
    "aud-3955-f500",
    "aud-4065-f4030",
    "aud-4065-f4500",
    "aud-4151-f5000",
    "aud-4151-f5451",
    "aud-4152-f4010",
    "aud-4152-f4500",
    "aud-4152-f5455",
    "aud-4152-f5460",
    "aud-4152-f5811",
    "aud-4154-f500",
    "aud-4172-f1500",
    "aud-4172-f1905",
    "aud-4173-f9380",
    "aud-4196-f9238",
    "aud-4225-f0",
    "aud-4228-f6790",
    "aud-4228-f7000",
    "aud-4228-f9035",
    "aud-4228-f9295",
    "aud-4314-f6720",
    "aud-4314-f7000",
    "aud-4314-f7875",
    "aud-4342-f19694",
    "aud-4342-f39290",
    "aud-4342-f39545",
    "aud-4342-f44310",
    "aud-4342-f49000",
    "aud-4342-f49600",
    "aud-4342-f49605",
    "aud-4342-f51000",
    "aud-4342-f51050",
    "aud-4342-f58000",
    "aud-4342-f58955",
    "aud-4342-f60000",
    "aud-4342-f60425",
    "aud-4342-f70249",
    "aud-4342-f73515",
    "aud-4408-f9720",
    "aud-4418-f18960",
    "aud-4692-f13000",
    "aud-4692-f13040",
    "aud-4692-f22000",
    "aud-4692-f22200",
    "aud-4692-f22239",
    "aud-4692-f24000",
    "aud-4692-f9500",
    "aud-4692-f9781",
    "aud-4711-f8800",
    "aud-5097-f11780",
    "aud-5105-f0",
    "aud-5105-f209",
    "aud-661-f4600",
    "aud-815-f8900",
    "aud-818-f5280",
    "aud-818-f6000",
    "aud-818-f6246",
    "aud-900-f0",
    "cheat-corpus-2000",
    "cheat-corpus-3566",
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
    "muzzle-long",
    "muzzle-long-stock",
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
    "scn-ai-abilities",
    "scn-ai-abilities-p2",
    "scn-ai-attack-campaign",
    "scn-ai-bunker-campaign",
    "scn-ai-cloak",
    "scn-ai-detection",
    "scn-ai-detection-scan",
    "scn-ai-guard-replace",
    "scn-ai-guard-return",
    "scn-ai-neutral-pickup",
    "scn-ai-observer",
    "scn-ai-offmap",
    "scn-ai-script-area",
    "scn-ai-spells-m",
    "scn-ai-spells-mc",
    "scn-ai-spells-p",
    "scn-ai-spells-p2",
    "scn-ai-spells-q",
    "scn-ai-spells-r",
    "scn-ai-spells-s",
    "scn-ai-spells-t",
    "scn-ai-spells-t2",
    "scn-ai-spells-v",
    "scn-ai-spells-v2",
    "scn-ai-spells-z",
    "scn-ai-state9",
    "scn-ai-terran-town",
    "scn-ai-trigger-guard",
    "scn-ai-wraith-detector",
    "scn-battery-disabled",
    "scn-build-0x20",
    "scn-build-0x24",
    "scn-burrow-effects",
    "scn-cancel-nuke",
    "scn-cancel-nuke-train",
    "scn-cast-disabled",
    "scn-cheat-cwal",
    "scn-cheat-gathering",
    "scn-cheat-grants",
    "scn-cheat-power",
    "scn-cheat-requirements",
    "scn-cheat-results",
    "scn-cheat-vision",
    "scn-cloak-targeted",
    "scn-cloaked-scourge-death",
    "scn-creep-pool",
    "scn-creep-stop",
    "scn-ctf",
    "scn-ctf-game",
    "scn-defeat-vision",
    "scn-doodad-state",
    "scn-doodad-turret",
    "scn-door-ai-reset",
    "scn-egg-twin-effects",
    "scn-emp-hallucination",
    "scn-ensnare",
    "scn-feedback",
    "scn-greed",
    "scn-hallucinated-hangar",
    "scn-hallucination-reaver",
    "scn-hangar-attack",
    "scn-hotkey-full-last",
    "scn-infest",
    "scn-infested-terran",
    "scn-irradiate-loaded",
    "scn-lockdown",
    "scn-map-units",
    "scn-medic-patrol",
    "scn-mine-burrowed",
    "scn-move-building",
    "scn-neutral-idle",
    "scn-nuke-nonsilo",
    "scn-nydus-exit-refused",
    "scn-nydus-no-room",
    "scn-order-nothing",
    "scn-owned-units",
    "scn-owned-units-control",
    "scn-owned-units-shared",
    "scn-powerup-own",
    "scn-powerup-triggers",
    "scn-powerups",
    "scn-query-generation",
    "scn-query-third-search",
    "scn-r3-ai-tank-siege",
    "scn-r5-gather-refused",
    "scn-r5-lurker-supply",
    "scn-r5-probe-unload",
    "scn-replay-local-player",
    "scn-replay-viewer-start",
    "scn-rescue",
    "scn-resource-amount",
    "scn-restoration",
    "scn-robotic-target",
    "scn-sap-first-run",
    "scn-shared-control",
    "scn-slaughter",
    "scn-stale-target-addon",
    "scn-sudden-death",
    "scn-trig-eud-cmp12",
    "scn-trig-extreme-locations",
    "scn-trig-none",
    "scn-trigsplit-control-obj",
    "scn-trigsplit-empty-obj",
    "scn-trigsplit-three",
    "scn-trigsplit-two-obj",
    "scn-turret-no-slot",
    "scn-unstarted-morph",
    "scn-unstarted-morph-control",
    "scn-victory-none",
    "scn-viewer-waits",
    "scn-wait-rate",
    "scn-wait-rate-1x",
    "scn-wait-rate-tag",
    "scn-wait-rate-tag-sb",
    "scn-waiting-worker-disabled",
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
    "ums-4932-run",
    "ums-4938-run",
];

/// Whether the capture has a dump of an early step.
fn has_early(cap: &Capture) -> bool {
    (1..=2).any(|step| cap.find(step, "objects").is_some())
}

fn run(cap: &Capture) -> Vec<String> {
    let name = cap.name.as_str();
    let bytes = std::fs::read(&cap.replay).expect("replay reads");
    let setup = cap.setup(
        broodling_load::game_setup_from_replay_with(&bytes, cap.load_options())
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
        let c = compare(&game, &snap, &tiles);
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
            unexpected.push(format!(
                "{name} step {step}: {class}: {} differences",
                diffs.len()
            ));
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
    let captures = common::discover_all();
    common::table_on_disk(
        "ENROLLED",
        ENROLLED.iter().copied(),
        captures.iter().map(|c| c.name.as_str()),
    );
    let mut unexpected = Vec::new();
    let mut passing = BTreeMap::new();
    for cap in &captures {
        if !has_early(cap) {
            continue;
        }
        let found =
            common::guarded(|| run(cap)).unwrap_or_else(|e| vec![format!("{}: {e}", cap.name)]);
        if found.is_empty() {
            passing.insert(cap.name.clone(), 0);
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
    common::enroll(
        "early_steps.rs",
        "ENROLLED",
        &passing,
        unexpected.is_empty(),
    );
    assert!(unexpected.is_empty(), "{}", unexpected.join("\n"));
}
