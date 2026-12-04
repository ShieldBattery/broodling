//! Frame 0 from a replay against the real game: `Game::start` on each capture's replay, compared
//! with the capture's `init` dump (after `init_game`, before the two early object steps) over
//! the whole engine state. Every capture under `assets/oracle` with a replay and an `init` dump
//! is run. Prints a summary by difference class; run with `--nocapture`.
//!
//! Classes listed in [`KNOWN_GAPS`] may differ (each with its reason); every other class must
//! match exactly. Captures the engine does not start are listed in [`OUT_OF_SCOPE`] by name.
//! Only the [`ENROLLED`] captures can fail the test; see that list.

#[macro_use]
mod common;

use broodling_core::Game;
use broodling_oracle::Dump;
use broodling_oracle::captures::{Capture, discover, oracle_dir};
use broodling_oracle::compare::{DumpTiles, compare, draws_between, paths};
use broodling_oracle::snapshot::Snapshot;
use std::collections::BTreeSet;

/// Difference classes that are allowed to differ on a run, with the reason.
const KNOWN_GAPS: &[(&str, &str, &str)] = &[];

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
    "ai-265",
    "ai-2906",
    "ai-3027",
    "ai-4138",
    "ai-5105",
    "ai-832",
    "ai2840-f1100",
    "ai2840-f1168",
    "aiaudit-1061",
    "aiaudit-1434",
    "aiaudit-192",
    "aiaudit-2159",
    "aiaudit-2317",
    "aiaudit-2320",
    "aiaudit-2324",
    "aiaudit-2487",
    "aiaudit-2498",
    "aiaudit-2576",
    "aiaudit-2715",
    "aiaudit-2716",
    "aiaudit-2771",
    "aiaudit-2827",
    "aiaudit-2840",
    "aiaudit-3495",
    "aiaudit-3535",
    "aiaudit-3799",
    "aiaudit-3814",
    "aiaudit-3982",
    "aiaudit-400",
    "aiaudit-4018",
    "aiaudit-405",
    "aiaudit-4424",
    "aiaudit-4457",
    "aiaudit-76",
    "aiaudit-856",
    "aiaudit-918",
    "aud-24-f4000",
    "aud-24-f4201",
    "aud-2603-f500",
    "aud-28-f8500",
    "aud-28-f9203",
    "aud-391-f4780",
    "aud-391-f4821",
    "aud-3860-f5550",
    "aud-3943-f10910",
    "aud-5097-f11780",
    "aud-4692-f13000",
    "aud-4692-f13040",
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
    "anthem-long",
    "anthem-zvp",
    "aud-4196-f9238",
    "aud-4225-f0",
    "aud-4228-f6790",
    "aud-4228-f7000",
    "aud-4228-f9035",
    "aud-4228-f9295",
    "aud-4314-f6720",
    "aud-4314-f7000",
    "aud-4314-f7875",
    "aud-4692-f9500",
    "aud-4692-f9781",
    "aud-5105-f0",
    "aud-661-f4600",
    "aud-900-f0",
    "aud-2478-f14600",
    "aud-18-f13150",
    "aud-21-f9700",
    "aud-277-f15000",
    "aud-22-f18300",
    "aud-22-f18440",
    "aud-2259-f7850",
    "aud-4711-f8800",
    "aud-28-f9200",
    "aud-818-f5280",
    "aud-818-f6000",
    "aud-818-f6246",
    "aud-185-f0",
    "aud-4692-f22000",
    "aud-4692-f22200",
    "aud-4692-f22239",
    "aud-4692-f24000",
    "aud-22-f26383",
    "aud-277-f17099",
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
    "scn-r5-probe-unload",
    "scn-r5-gather-refused",
    "scn-r5-lurker-supply",
    "aud-5105-f209",
    "scn-ai-script-area",
    "scn-ai-detection",
    "scn-ai-trigger-guard",
    "scn-ai-detection-scan",
    "scn-ai-terran-town",
    "scn-ai-bunker-campaign",
    "scn-ai-attack-campaign",
    "scn-ai-observer",
    "scn-ai-neutral-pickup",
    "scn-ai-nuke",
    "scn-ai-tank-siege",
    "scn-ai-tank-unsiege",
    "scn-ai-tank-retarget",
    "scn-ai-tank-military",
    "scn-ai-state9",
    "scn-ai-cloak",
    "scn-ai-wraith-detector",
    "scn-ai-util-alliance",
    "scn-ai-util-rescue",
    "scn-ai-util-movedt",
    "scn-ai-util-value",
    "scn-ai-util-patrol",
    "scn-ai-util-nuke",
    "scn-ai-util-recall",
    "scn-ai-util-web",
    "scn-ai-camp-nuke",
    "scn-ai-camp-money",
    "scn-ai-camp-help",
    "scn-ai-camp-enemyres",
    "scn-ai-camp-watch",
    "scn-ai-human-vision",
    "scn-ai-human-entr",
    "scn-ai-human-pb3f",
    "scn-ai-offmap",
    "atk-18",
    "atk-22",
    "atk-3597",
    "atk-413",
    "atk-417",
    "atk-4173",
    "atk-4291",
    "atk-815",
    "aud-4173-f9380",
    "aud-815-f8900",
    "aud-4418-f18960",
    "aud-2076-f6540",
    "aud-2865-f8365",
    "aud-4408-f9720",
    "aud-1663-f9670",
    "aud-2865-f9480",
    "aud-3404-f9300",
    "aud-2076-f10650",
    "cv-long",
    "cxaddon-zero",
    "dlair-long",
    "dragons-lair-zvp",
    "ffa8-zero",
    "fighting-spirit-2v2",
    "fix3404-f1470",
    "fs2v2-long",
    "hallu-zero",
    "landq-zero",
    "mael-zero",
    "mapdmg-zero",
    "mapspr-zero",
    "mix-f0001",
    "mix-long",
    "notemplate-sb-full",
    "notemplate-sb-zero",
    "polestar-long",
    "polestar-sb-opening",
    "pvp-long",
    "pvt-long",
    "pvz-long",
    "runA",
    "runB",
    "sbobs-f0",
    "sbteam-full",
    "sbteam-stock-zero",
    "sbteam2-flags",
    "team11-zero",
    "tvb6-zero",
    "tvp-zero",
    "tvz-long",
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
    "scn-robotic-target",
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
    "scn-ai-guard-replace",
    "scn-ai-guard-return",
    "scn-ai-abilities",
    "scn-ai-abilities-p2",
    "scn-ai-spells-t",
    "scn-ai-spells-t2",
    "scn-ai-spells-p",
    "scn-ai-spells-p2",
    "scn-ai-spells-z",
    "scn-ai-spells-v",
    "scn-ai-spells-v2",
    "scn-ai-spells-q",
    "scn-ai-spells-mc",
    "scn-ai-spells-m",
    "scn-ai-spells-s",
    "scn-ai-spells-r",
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
    "scn-hangar-full-pool",
    "scn-offmap-building",
    "scn-doodad-state",
    "scn-resource-amount",
    "scn-trig-eud-cmp12",
    "scn-trig-none",
    "scn-trigsplit-control-obj",
    "scn-trigsplit-empty-obj",
    "scn-trigsplit-three",
    "scn-trigsplit-two-obj",
    "scn-trig-extreme-locations",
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

/// `(capture, reason)`: captures `Game::start` refuses on purpose.
const OUT_OF_SCOPE: &[(&str, &str)] = &[];

/// The game's resource-area table (`map-init.md` 3.11) against the engine's rebuild of it. The
/// engine keeps the table only in a game with computer AI (only the AI reads it), so it is rebuilt
/// here on a copy of the started game, which reproduces the one `Game::start` built. The dump's
/// range is the same in both builds: 250 records of 0x30 bytes, the count, then the statistics
/// countdown.
fn area_table_differences(game: &Game, dump: &Dump) -> Vec<String> {
    const RECORD: usize = 0x30;
    let range = dump
        .only("resource_areas")
        .expect("the dump has the area table");
    let t = dump.bytes(range).expect("the area table reads");
    let u32_at = |o: usize| u32::from_le_bytes(t[o..o + 4].try_into().expect("4 bytes"));
    let i16_at = |o: usize| i16::from_le_bytes([t[o], t[o + 1]]);
    let ours = game.clone().rebuild_resource_areas();
    let mut out = Vec::new();
    let (count, countdown) = (u32_at(250 * RECORD), u32_at(250 * RECORD + 4));
    if count as usize != ours.len() || countdown != 0 {
        out.push(format!(
            "count {count} countdown {countdown}, engine {}",
            ours.len()
        ));
    }
    for a in 0..250 {
        let r = a * RECORD;
        let game_area = (
            (i16_at(r), i16_at(r + 2)),
            (t[r + 4], t[r + 5], t[r + 6], t[r + 7]),
            (u32_at(r + 8), u32_at(r + 12)),
        );
        let engine_area = a.checked_sub(1).and_then(|i| ours.get(i)).map_or(
            ((0, 0), (0, 0, 0, 0), (0, 0)),
            |e| {
                (
                    (e.center.x, e.center.y),
                    (
                        e.mineral_fields,
                        e.geysers,
                        u8::from(e.start_location),
                        u8::from(e.occupied),
                    ),
                    (e.minerals, e.gas),
                )
            },
        );
        if game_area != engine_area {
            out.push(format!(
                "area {a}: game {game_area:?}, engine {engine_area:?}"
            ));
        }
        if t[r + 16..r + RECORD].iter().any(|&b| b != 0) {
            out.push(format!("area {a}: AI fields set at init"));
        }
    }
    out
}

/// Whether the capture has the dump this test compares.
fn has_init(cap: &Capture) -> bool {
    cap.find(0, "init").is_some()
}

fn run(cap: &Capture) -> Vec<String> {
    let name = cap.name.as_str();
    let Some(init) = cap.find(0, "init") else {
        println!("{name}: no init dump; skipping");
        return Vec::new();
    };
    let bytes = std::fs::read(&cap.replay).expect("replay reads");
    let loaded =
        broodling_load::game_setup_from_replay_with(&bytes, broodling_load::LoadOptions::CAPTURE)
            .expect("replay loads");
    let setup = cap.setup(loaded.setup);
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
    let areas = area_table_differences(&game, &dump);
    println!("resource area table: {} differences", areas.len());
    unexpected.extend(
        areas
            .into_iter()
            .map(|d| format!("{name}: resource areas: {d}")),
    );
    unexpected
}

#[test]
fn frame_0_equals_the_real_game() {
    let captures = discover(&oracle_dir());
    if captures.is_empty() {
        println!("no captures on disk; skipping");
    }
    let mut unexpected = Vec::new();
    let mut passing = BTreeSet::new();
    for cap in &captures {
        if let Some((_, why)) = OUT_OF_SCOPE.iter().find(|(n, _)| *n == cap.name) {
            println!("{}: out of scope: {why}", cap.name);
            continue;
        }
        if !has_init(cap) {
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
        common::write_names("frame0.rs", "ENROLLED", &passing);
    }
    assert!(unexpected.is_empty(), "{}", unexpected.join("\n"));
}
