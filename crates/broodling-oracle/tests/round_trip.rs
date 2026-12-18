//! Import, then compare with the same dump: zero differences in every class, on every dump of
//! every capture. The proof that the import and the comparison cover the same state.
//!
//! Prints the classes checked with their counts (`--nocapture`). Built with the `captures` feature
//! only. Fails when no capture is on disk or none loads, when none of [`DUMP_FLOOR`] is on disk
//! (a notice names those that are not), or when a capture holds fewer dumps than its floor (a
//! truncated folder). Only the captures with a floor are held to it: any
//! other is run and its result printed, a panic included, but it cannot fail the test, and an
//! enrollment run (`BROODLING_ENROLL=<name>[,<name>...]`, `README.md`) enrolls a named capture
//! only if it passes. Captures run in parallel (`BROODLING_TEST_THREADS` sets the workers). A
//! release build checks every dump; a debug build checks every tenth.
//! `BROODLING_ROUND_TRIP_STRIDE=n` checks every nth dump.

#[macro_use]
mod common;

use broodling_core::Game;
use broodling_oracle::compare::{Comparison, compare_all};
use broodling_oracle::import::state_image;
use broodling_oracle::{Dump, Snapshot};
use std::collections::BTreeMap;

/// The dumps each capture holds; a capture with fewer is incomplete on this disk.
const DUMP_FLOOR: &[(&str, usize)] = &[
    ("a2-1666", 35),
    ("a2-1666-f900", 29),
    ("a2-194", 74),
    ("a2-194-f800", 29),
    ("a2-220", 16),
    ("a2-2208", 26),
    ("a2-267", 40),
    ("a2-267-f3600", 22),
    ("a2-2791", 34),
    ("a2-2791-f900", 29),
    ("a2-2820", 24),
    ("a2-296", 33),
    ("a2-296-f2400", 29),
    ("a2-3641", 21),
    ("a2-3641-f1400", 29),
    ("a2-404", 21),
    ("a2-4325", 8),
    ("a2-535", 26),
    ("a2-603", 32),
    ("a2-603-f2400", 29),
    ("a2-817", 36),
    ("a2-900", 34),
    ("a2s-1066", 41),
    ("a2s-1714", 19),
    ("a2s-1813", 16),
    ("a2s-199", 15),
    ("a2s-2188", 19),
    ("a2s-2275", 16),
    ("a2s-2473", 18),
    ("a2s-2496", 42),
    ("a2s-268", 17),
    ("a2s-2725", 16),
    ("a2s-276", 22),
    ("a2s-2909", 20),
    ("a2s-3036", 27),
    ("a2s-3037", 28),
    ("a2s-3528", 19),
    ("a2s-3532", 24),
    ("a2s-3759", 16),
    ("a2s-3968", 26),
    ("a2s-422", 25),
    ("a2s-4257", 23),
    ("a2s-4274", 19),
    ("a2s-4275", 19),
    ("a2s-4290", 14),
    ("a2s-4293", 24),
    ("a2s-4304", 23),
    ("a2s-4313", 15),
    ("a2s-4414", 17),
    ("a2s-4428", 22),
    ("a2s-4468", 28),
    ("a2s-4473", 15),
    ("a2s-51", 22),
    ("a2s-913", 24),
    ("acid-f19400", 201),
    ("addon-f7950", 61),
    ("ai-1536", 85),
    ("ai-2165", 53),
    ("ai-2495", 147),
    ("ai-2604", 64),
    ("ai-262", 99),
    ("ai-265", 131),
    ("ai-2906", 62),
    ("ai-3027", 74),
    ("ai-4138", 69),
    ("ai-5105", 78),
    ("ai-832", 38),
    ("ai2840-f1100", 52),
    ("ai2840-f1168", 10),
    ("aiaudit-1061", 3),
    ("aiaudit-1434", 5),
    ("aiaudit-192", 4),
    ("aiaudit-2159", 4),
    ("aiaudit-2317", 4),
    ("aiaudit-2320", 4),
    ("aiaudit-2324", 4),
    ("aiaudit-2487", 4),
    ("aiaudit-2498", 10),
    ("aiaudit-2576", 5),
    ("aiaudit-2715", 4),
    ("aiaudit-2716", 12),
    ("aiaudit-2771", 6),
    ("aiaudit-2827", 9),
    ("aiaudit-2840", 15),
    ("aiaudit-3495", 7),
    ("aiaudit-3535", 4),
    ("aiaudit-3799", 6),
    ("aiaudit-3814", 6),
    ("aiaudit-3982", 4),
    ("aiaudit-400", 5),
    ("aiaudit-4018", 7),
    ("aiaudit-405", 9),
    ("aiaudit-4424", 11),
    ("aiaudit-4457", 14),
    ("aiaudit-76", 7),
    ("aiaudit-856", 4),
    ("aiaudit-918", 11),
    ("anthem-f10895", 106),
    ("anthem-f14195", 79),
    ("anthem-f2700", 233),
    ("anthem-f2900", 101),
    ("anthem-long", 225),
    ("anthem-sb-f14195", 79),
    ("anthem-windows", 164),
    ("anthem-zvp", 3),
    ("atk-18", 42),
    ("atk-22", 66),
    ("atk-3597", 35),
    ("atk-413", 35),
    ("atk-417", 35),
    ("atk-4173", 30),
    ("atk-4291", 25),
    ("atk-815", 22),
    ("aud-1663-f9670", 24),
    ("aud-18-f13150", 14),
    ("aud-185-f0", 43),
    ("aud-2076-f10650", 19),
    ("aud-2076-f6540", 40),
    ("aud-21-f9700", 14),
    ("aud-22-f18300", 24),
    ("aud-22-f18440", 14),
    ("aud-22-f26383", 29),
    ("aud-2259-f7850", 14),
    ("aud-24-f4000", 25),
    ("aud-24-f4201", 13),
    ("aud-2478-f14600", 14),
    ("aud-2603-f500", 133),
    ("aud-277-f15000", 14),
    ("aud-277-f17099", 13),
    ("aud-28-f8500", 54),
    ("aud-28-f9200", 14),
    ("aud-28-f9203", 71),
    ("aud-2865-f8365", 19),
    ("aud-2865-f9480", 24),
    ("aud-3404-f9300", 24),
    ("aud-3860-f5550", 35),
    ("aud-391-f4780", 64),
    ("aud-391-f4821", 28),
    ("aud-3943-f10910", 30),
    ("aud-3955-f500", 53),
    ("aud-4065-f4030", 14),
    ("aud-4065-f4500", 54),
    ("aud-4151-f5000", 50),
    ("aud-4151-f5451", 13),
    ("aud-4152-f4010", 14),
    ("aud-4152-f4500", 54),
    ("aud-4152-f5455", 95),
    ("aud-4152-f5460", 39),
    ("aud-4152-f5811", 57),
    ("aud-4154-f500", 53),
    ("aud-4172-f1500", 104),
    ("aud-4172-f1905", 15),
    ("aud-4173-f9380", 124),
    ("aud-4196-f9238", 123),
    ("aud-4225-f0", 74),
    ("aud-4228-f6790", 14),
    ("aud-4228-f7000", 54),
    ("aud-4228-f9035", 39),
    ("aud-4228-f9295", 29),
    ("aud-4314-f6720", 14),
    ("aud-4314-f7000", 54),
    ("aud-4314-f7875", 79),
    ("aud-4342-f19694", 11),
    ("aud-4342-f39290", 42),
    ("aud-4342-f39545", 39),
    ("aud-4342-f44310", 40),
    ("aud-4342-f49000", 24),
    ("aud-4342-f49600", 14),
    ("aud-4342-f49605", 11),
    ("aud-4342-f51000", 24),
    ("aud-4342-f51050", 64),
    ("aud-4342-f58000", 40),
    ("aud-4342-f58955", 37),
    ("aud-4342-f60000", 44),
    ("aud-4342-f60425", 37),
    ("aud-4342-f70249", 60),
    ("aud-4342-f73515", 33),
    ("aud-4408-f9720", 19),
    ("aud-4418-f18960", 65),
    ("aud-4692-f13000", 54),
    ("aud-4692-f13040", 24),
    ("aud-4692-f22000", 24),
    ("aud-4692-f22200", 29),
    ("aud-4692-f22239", 31),
    ("aud-4692-f24000", 24),
    ("aud-4692-f9500", 33),
    ("aud-4692-f9781", 13),
    ("aud-4711-f8800", 14),
    ("aud-5097-f11780", 25),
    ("aud-5105-f0", 63),
    ("aud-5105-f209", 36),
    ("aud-661-f4600", 58),
    ("aud-815-f8900", 105),
    ("aud-818-f5280", 14),
    ("aud-818-f6000", 24),
    ("aud-818-f6246", 8),
    ("aud-900-f0", 63),
    ("audit4901-f34900", 20),
    ("audit4973-f9500", 90),
    ("audit5063-f27740", 20),
    ("audit6-f11630", 12),
    ("audit746-f16000", 44),
    ("battery-f5500", 81),
    ("battery-f6570", 131),
    ("burrow-f20630", 201),
    ("cancel-f590", 31),
    ("cheat-corpus-2000", 24),
    ("cheat-corpus-3566", 32),
    ("cocoon-f14630", 201),
    ("cstop-f23390", 111),
    ("cv-ctx-f27400", 101),
    ("cv-f25330", 201),
    ("cv-f27400", 201),
    ("cv-f30440", 281),
    ("cv-long", 311),
    ("cxaddon-windows", 14),
    ("cxaddon-zero", 3),
    ("dlair-f10695", 105),
    ("dlair-long", 205),
    ("dlair-sb-end", 121),
    ("dragons-lair-zvp", 3),
    ("ffa7-f7340", 101),
    ("ffa7-long", 232),
    ("ffa7-sb-end", 121),
    ("ffa7-windows", 146),
    ("ffa8-f23655", 65),
    ("ffa8-f36800", 100),
    ("ffa8-long", 539),
    ("ffa8-windows", 303),
    ("ffa8-zero", 3),
    ("fighting-spirit-2v2", 3),
    ("fix3404-f1470", 61),
    ("fs2v2-f10745", 91),
    ("fs2v2-f5295", 106),
    ("fs2v2-f9795", 105),
    ("fs2v2-long", 191),
    ("fs2v2-sb-end", 121),
    ("fs2v2-windows", 93),
    ("hallu-windows", 34),
    ("hallu-zero", 3),
    ("hash-ffa7", 122),
    ("hash-pvz", 148),
    ("hash-sbteam", 226),
    ("landq-windows", 18),
    ("landq-zero", 3),
    ("lurkmorph-f48690", 201),
    ("mael-windows", 66),
    ("mael-zero", 3),
    ("mapdmg-zero", 3),
    ("mapspr-zero", 3),
    ("mix-f0001", 106),
    ("mix-f9495", 106),
    ("mix-long", 520),
    ("muzzle-long", 147),
    ("muzzle-long-stock", 147),
    ("noexit-f18490", 151),
    ("nostalgia-f7660", 201),
    ("notemplate-sb-full", 10),
    ("notemplate-sb-zero", 3),
    ("nydus-f27150", 151),
    ("nydus2-f16035", 278),
    ("nydus3-f18445", 233),
    ("polestar-ctx-f4395", 206),
    ("polestar-f1000", 101),
    ("polestar-f10495", 106),
    ("polestar-f11995", 105),
    ("polestar-f1290", 71),
    ("polestar-f13545", 255),
    ("polestar-f14095", 105),
    ("polestar-f14495", 81),
    ("polestar-f2200", 101),
    ("polestar-f250", 13),
    ("polestar-f3300", 101),
    ("polestar-f3700", 101),
    ("polestar-f3800", 101),
    ("polestar-f4395", 206),
    ("polestar-f4595", 206),
    ("polestar-f5095", 106),
    ("polestar-f6295", 106),
    ("polestar-f7095", 206),
    ("polestar-f9895", 106),
    ("polestar-long", 228),
    ("polestar-sb-f14495", 81),
    ("polestar-sb-f4395", 206),
    ("polestar-sb-opening", 83),
    ("polestar-windows", 205),
    ("power-f5432", 69),
    ("ptz-long", 204),
    ("ptz-sb-end", 121),
    ("ptz-windows", 174),
    ("pvp-long", 188),
    ("pvp-sb-end", 121),
    ("pvt-long", 346),
    ("pvt-sb-end", 121),
    ("pvz-f12170", 91),
    ("pvz-f9295", 306),
    ("pvz-long", 273),
    ("pvz-sb-end", 121),
    ("restore-f22690", 201),
    ("rstop-f16790", 81),
    ("runA", 21),
    ("runB", 21),
    ("sbobs-f0", 44),
    ("sbteam-full", 270),
    ("sbteam-stock-zero", 3),
    ("sbteam2-flags", 102),
    ("scarab-f10100", 151),
    ("scn-ai-abilities", 50),
    ("scn-ai-abilities-p2", 47),
    ("scn-ai-attack-campaign", 31),
    ("scn-ai-bunker-campaign", 39),
    ("scn-ai-camp-enemyres", 22),
    ("scn-ai-camp-help", 16),
    ("scn-ai-camp-money", 14),
    ("scn-ai-camp-nuke", 18),
    ("scn-ai-camp-watch", 15),
    ("scn-ai-cloak", 31),
    ("scn-ai-detection", 39),
    ("scn-ai-detection-scan", 44),
    ("scn-ai-guard-replace", 48),
    ("scn-ai-guard-return", 38),
    ("scn-ai-human-entr", 35),
    ("scn-ai-human-pb3f", 27),
    ("scn-ai-human-vision", 40),
    ("scn-ai-neutral-pickup", 50),
    ("scn-ai-nuke", 53),
    ("scn-ai-observer", 52),
    ("scn-ai-offmap", 49),
    ("scn-ai-script-area", 49),
    ("scn-ai-spells-m", 33),
    ("scn-ai-spells-mc", 46),
    ("scn-ai-spells-p", 36),
    ("scn-ai-spells-p2", 63),
    ("scn-ai-spells-q", 33),
    ("scn-ai-spells-r", 35),
    ("scn-ai-spells-s", 30),
    ("scn-ai-spells-t", 50),
    ("scn-ai-spells-t2", 64),
    ("scn-ai-spells-v", 45),
    ("scn-ai-spells-v2", 44),
    ("scn-ai-spells-z", 75),
    ("scn-ai-state9", 54),
    ("scn-ai-tank-military", 34),
    ("scn-ai-tank-retarget", 38),
    ("scn-ai-tank-siege", 38),
    ("scn-ai-tank-unsiege", 55),
    ("scn-ai-terran-town", 42),
    ("scn-ai-trigger-guard", 48),
    ("scn-ai-util-alliance", 21),
    ("scn-ai-util-movedt", 35),
    ("scn-ai-util-nuke", 41),
    ("scn-ai-util-patrol", 21),
    ("scn-ai-util-recall", 33),
    ("scn-ai-util-rescue", 18),
    ("scn-ai-util-value", 19),
    ("scn-ai-util-web", 27),
    ("scn-ai-wraith-detector", 38),
    ("scn-battery-disabled", 17),
    ("scn-build-0x20", 43),
    ("scn-build-0x24", 26),
    ("scn-burrow-effects", 23),
    ("scn-cancel-nuke", 28),
    ("scn-cancel-nuke-train", 28),
    ("scn-cast-disabled", 34),
    ("scn-cheat-cwal", 39),
    ("scn-cheat-gathering", 24),
    ("scn-cheat-grants", 19),
    ("scn-cheat-power", 32),
    ("scn-cheat-requirements", 27),
    ("scn-cheat-results", 20),
    ("scn-cheat-vision", 33),
    ("scn-cloak-targeted", 26),
    ("scn-cloaked-scourge-death", 32),
    ("scn-creep-pool", 31),
    ("scn-creep-stop", 20),
    ("scn-ctf", 34),
    ("scn-ctf-game", 39),
    ("scn-defeat-vision", 35),
    ("scn-doodad-state", 23),
    ("scn-doodad-turret", 33),
    ("scn-door-ai-reset", 21),
    ("scn-egg-twin-effects", 44),
    ("scn-emp-hallucination", 18),
    ("scn-ensnare", 38),
    ("scn-feedback", 24),
    ("scn-greed", 17),
    ("scn-hallucinated-hangar", 50),
    ("scn-hallucination-reaver", 60),
    ("scn-hangar-attack", 56),
    ("scn-hangar-full-pool", 7),
    ("scn-hotkey-full-last", 10),
    ("scn-infest", 52),
    ("scn-infested-terran", 71),
    ("scn-irradiate-loaded", 45),
    ("scn-lockdown", 39),
    ("scn-map-units", 10),
    ("scn-medic-patrol", 19),
    ("scn-mine-burrowed", 25),
    ("scn-move-building", 14),
    ("scn-neutral-idle", 55),
    ("scn-nuke-nonsilo", 12),
    ("scn-nydus-exit-refused", 6),
    ("scn-nydus-no-room", 13),
    ("scn-offmap-building", 7),
    ("scn-order-nothing", 26),
    ("scn-owned-units", 47),
    ("scn-owned-units-control", 47),
    ("scn-owned-units-shared", 25),
    ("scn-powerup-own", 12),
    ("scn-powerup-triggers", 14),
    ("scn-powerups", 26),
    ("scn-query-generation", 35),
    ("scn-query-third-search", 35),
    ("scn-r3-ai-tank-siege", 39),
    ("scn-r5-gather-refused", 28),
    ("scn-r5-lurker-supply", 16),
    ("scn-r5-probe-unload", 12),
    ("scn-replay-local-player", 15),
    ("scn-replay-viewer-start", 15),
    ("scn-rescue", 28),
    ("scn-resource-amount", 7),
    ("scn-restoration", 28),
    ("scn-robotic-target", 37),
    ("scn-sap-first-run", 54),
    ("scn-shared-control", 35),
    ("scn-slaughter", 21),
    ("scn-stale-target-addon", 40),
    ("scn-sudden-death", 24),
    ("scn-trig-eud-cmp12", 7),
    ("scn-trig-extreme-locations", 7),
    ("scn-trig-none", 30),
    ("scn-trigsplit-control-obj", 13),
    ("scn-trigsplit-empty-obj", 13),
    ("scn-trigsplit-three", 13),
    ("scn-trigsplit-two-obj", 13),
    ("scn-turret-no-slot", 23),
    ("scn-unstarted-morph", 31),
    ("scn-unstarted-morph-control", 31),
    ("scn-victory-none", 10),
    ("scn-viewer-waits", 9),
    ("scn-wait-rate", 21),
    ("scn-wait-rate-1x", 21),
    ("scn-wait-rate-tag", 21),
    ("scn-wait-rate-tag-sb", 21),
    ("scn-waiting-worker-disabled", 52),
    ("spore-f30300", 121),
    ("taucross-f6795", 156),
    ("team11-long", 413),
    ("team11-zero", 3),
    ("turret-f23760", 141),
    ("turret-f30430", 131),
    ("turret23-f17810", 10),
    ("turret23-f23360", 20),
    ("turret23-long", 46),
    ("turret30-f24870", 10),
    ("turret30-long", 59),
    ("tvb6-f47220", 40),
    ("tvb6-long", 553),
    ("tvb6-nuke", 69),
    ("tvb6-zero", 3),
    ("tvp-f20160", 231),
    ("tvp-long", 443),
    ("tvp-zero", 3),
    ("tvt-long", 364),
    ("tvt-windows", 142),
    ("tvz-f11495", 105),
    ("tvz-f13995", 84),
    ("tvz-f15530", 61),
    ("tvz-f16295", 105),
    ("tvz-f16790", 76),
    ("tvz-f8295", 106),
    ("tvz-f9110", 121),
    ("tvz-long", 265),
    ("tvz-sb-end", 121),
    ("tvz2-long", 386),
    ("tvz2-windows", 290),
    ("ums-3854-zero", 3),
    ("ums-4223-f500", 201),
    ("ums-4223-trap", 347),
    ("ums-4224-trap", 347),
    ("ums-4227-zero", 3),
    ("ums-4617-zero", 3),
    ("ums-4653-zero", 3),
    ("ums-4666-full", 62),
    ("ums-4683-full", 32),
    ("ums-4830-run", 59),
    ("ums-4830-zero", 3),
    ("ums-4831-zero", 3),
    ("ums-4851-run", 77),
    ("ums-4910-full", 76),
    ("ums-4918-full", 64),
    ("ums-4918-zero", 3),
    ("ums-4931-run", 317),
    ("ums-4932-run", 22),
    ("ums-4938-run", 349),
    ("unburrow-f17240", 201),
    ("yamato-f46390", 201),
    ("yamato-f46590", 201),
    ("yamato2-f57250", 201),
];

/// What one capture gave: its dumps checked, classes with counts, failures, and its log.
struct CaptureResult {
    dumps: usize,
    /// The dumps on disk, for enrollment.
    on_disk: usize,
    totals: BTreeMap<String, usize>,
    failures: Vec<String>,
    log: String,
}

fn check_capture(capture: &common::Capture, stride: usize) -> CaptureResult {
    let mut r = CaptureResult {
        dumps: 0,
        on_disk: 0,
        totals: BTreeMap::new(),
        failures: Vec::new(),
        log: String::new(),
    };
    let (setup, _) = capture.load();
    let terrain = common::terrain(&setup);
    let files = capture.dump_files();
    r.on_disk = files.len();
    if let Some(&(_, floor)) = DUMP_FLOOR.iter().find(|(n, _)| *n == capture.name)
        && files.len() < floor
    {
        r.failures.push(format!(
            "{}: {} dumps, fewer than {floor}",
            capture.name,
            files.len()
        ));
    }
    for file in files.iter().step_by(stride) {
        let dump = Dump::load(&file.stem).expect("dump loads");
        let snap = Snapshot::read(&dump).expect("dump decodes");
        let image = match state_image(&snap) {
            Ok(i) => i,
            Err(e) => {
                r.failures.push(format!("{}: {e}", file.stem.display()));
                continue;
            }
        };
        let mut game = match Game::import(&setup, Some(terrain.clone()), &image) {
            Ok(g) => g,
            Err(e) => {
                r.failures
                    .push(format!("{}: import: {e}", file.stem.display()));
                continue;
            }
        };
        // The viewer's mask is the dump's (`sprites.md` 8.3), not part of the state image.
        if let Some(v) = snap.local_visions {
            game.local_visions = v;
        }
        let c: Comparison = compare_all(&game, &snap);
        for (class, count) in &c.checked {
            *r.totals.entry(class.clone()).or_default() += count;
        }
        if !c.diffs.is_empty() {
            r.failures.push(format!(
                "{}:\n{}",
                file.stem.display(),
                c.summary(3)
                    .lines()
                    .filter(|l| !l.starts_with("pass:"))
                    .collect::<Vec<_>>()
                    .join("\n")
            ));
        }
        r.dumps += 1;
    }
    say!(r.log, "{}: {} dumps round-tripped", capture.name, r.dumps);
    r
}

#[test]
fn every_dump_survives_import_and_comparison() {
    let stride: usize = std::env::var("BROODLING_ROUND_TRIP_STRIDE")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(if cfg!(debug_assertions) { 10 } else { 1 })
        .max(1);
    assert!(
        common::enroll_names().is_empty() || stride == 1,
        "enroll in a release build, every dump checked"
    );
    let captures = common::captures();
    common::table_on_disk(
        "DUMP_FLOOR",
        DUMP_FLOOR.iter().map(|(n, _)| *n),
        captures.iter().map(|c| c.name.as_str()),
    );
    let results = common::par_map(
        &captures,
        |c| c.dump_files().len(),
        |c| common::guarded(|| check_capture(c, stride)),
    );
    let mut failures = Vec::new();
    let mut totals: BTreeMap<String, usize> = BTreeMap::new();
    let mut dumps = 0;
    let mut passing = BTreeMap::new();
    for (c, r) in captures.iter().zip(results) {
        let enrolled = DUMP_FLOOR.iter().any(|(n, _)| *n == c.name);
        let r = r.unwrap_or_else(|e| CaptureResult {
            dumps: 0,
            on_disk: 0,
            totals: BTreeMap::new(),
            failures: vec![format!("{}: {e}", c.name)],
            log: String::new(),
        });
        print!("{}", r.log);
        dumps += r.dumps;
        for (class, count) in r.totals {
            *totals.entry(class).or_default() += count;
        }
        if r.failures.is_empty() {
            passing.insert(c.name.clone(), r.on_disk);
        } else if enrolled {
            failures.extend(r.failures);
        } else {
            println!(
                "{}: not enrolled, so not held to the test: {} failures, the first {}",
                c.name,
                r.failures.len(),
                r.failures[0].lines().next().unwrap_or_default()
            );
        }
    }
    println!("{dumps} dumps, {} classes:", totals.len());
    for (class, count) in &totals {
        println!("    {class}: {count}");
    }
    for f in failures.iter().take(20) {
        println!("{f}");
    }
    common::enroll("round_trip.rs", "DUMP_FLOOR", &passing, failures.is_empty());
    assert!(dumps > 0, "captures are on disk but no dump was checked");
    assert!(failures.is_empty(), "{} failures", failures.len());
}
