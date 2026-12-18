//! Single-step conformance over every capture: for each pair of consecutive dumps, import the
//! first, run the work between them, compare with the second (`broodling_oracle::conformance`).
//!
//! Prints, per window of consecutive pairs, how many were equal, inexact (with the most common
//! reason) or differing, then a report over all windows: inexact reasons and difference classes
//! by frequency, each with one example.
//!
//! It is a ratchet, and fails on a regression:
//! - a pair the engine did not mark inexact ("exact") may not differ, except the open bugs of
//!   [`KNOWN_DIFFERENCES`] and the pairs an import cannot reproduce of [`IMPORT_LIMITS`];
//! - each capture on disk must have at least its [`EQUAL_FLOOR`] of equal pairs. The floors only
//!   move up: raise one when more of its pairs come out equal.
//!
//! Both apply to the captures with a floor. A capture without one (newly recorded) is stepped and
//! reported only (errors and panics included), its differing exact pairs printed as
//! `KNOWN_DIFFERENCES` rows to add, and the run lists those that pass.
//! `BROODLING_ENROLL=<name>[,<name>...]` (release, `README.md`) enrolls each named capture that
//! passes, and raises a named enrolled capture's floor to the run's count.
//!
//! Built with the `captures` feature only; run with `--release --features captures --
//! --nocapture`. It fails when no capture is on disk, or none of [`EQUAL_FLOOR`] is, and names in
//! a notice those of [`EQUAL_FLOOR`] that are not. A debug build checks every tenth pair only and
//! skips the floors, so a debug run stays usable; `BROODLING_STEP_ALL=1` checks every pair in any
//! build. `BROODLING_STEP_CAPTURE=<name>` limits the run to one capture,
//! `BROODLING_STEP_REPORT=<file>` writes the report there, `BROODLING_STEP_TRACE=1` prints each
//! pair before it runs, `BROODLING_STEP_DETAIL=1` the differences of each differing exact pair.
//! Captures run in parallel, each printed whole in name order (`BROODLING_TEST_THREADS` sets the
//! workers).

#[macro_use]
mod common;

use broodling_oracle::conformance::{Point, Tally, Transition, step_and_compare};
use broodling_oracle::{Dump, Snapshot};

/// Exact pairs known to differ, by capture and first frame, each with what is known. They are
/// open bugs, listed so the ratchet guards every other pair; fix and remove.
const KNOWN_DIFFERENCES: &[(&str, u32, &str)] = &[];

/// Exact pairs an import cannot reproduce, by capture and first frame, each with the state the
/// dump does not hold. Not debt: a limit of the dump, which only the whole-game comparison
/// (`replay_run`) checks. The ratchet guards every other pair as it does for
/// [`KNOWN_DIFFERENCES`].
const IMPORT_LIMITS: &[(&str, u32, &str)] = &[
    (
        "scn-query-third-search",
        0,
        "the early step's border query misses a unit by the generation's stale marks, which a \
         dump does not hold, so an import starts with the window closed (unit-finder.md 4.6)",
    ),
    (
        "scn-cloaked-scourge-death",
        0,
        "the Arbiter's cloak scan is the third border query and misses sc1 by its stale mark 3 \
         (the two Observers' detection queries are the first two), which a dump does not hold, \
         so an import starts with the window closed (unit-finder.md 4.6)",
    ),
];

/// The fewest equal pairs each capture must give when every pair is checked. Only ever raised.
const EQUAL_FLOOR: &[(&str, usize)] = &[
    ("a2-1666", 2),
    ("a2-1666-f900", 2),
    ("a2-194", 2),
    ("a2-194-f800", 2),
    ("a2-220", 2),
    ("a2-2208", 2),
    ("a2-267", 2),
    ("a2-267-f3600", 2),
    ("a2-2791", 2),
    ("a2-2791-f900", 2),
    ("a2-2820", 2),
    ("a2-296", 2),
    ("a2-296-f2400", 2),
    ("a2-3641", 2),
    ("a2-3641-f1400", 2),
    ("a2-404", 2),
    ("a2-4325", 2),
    ("a2-535", 2),
    ("a2-603", 2),
    ("a2-603-f2400", 2),
    ("a2-817", 2),
    ("a2-900", 2),
    ("a2s-1066", 2),
    ("a2s-1714", 2),
    ("a2s-1813", 2),
    ("a2s-199", 2),
    ("a2s-2188", 2),
    ("a2s-2275", 2),
    ("a2s-2473", 2),
    ("a2s-2496", 2),
    ("a2s-268", 2),
    ("a2s-2725", 2),
    ("a2s-276", 2),
    ("a2s-2909", 2),
    ("a2s-3036", 2),
    ("a2s-3037", 2),
    ("a2s-3528", 2),
    ("a2s-3532", 2),
    ("a2s-3759", 2),
    ("a2s-3968", 2),
    ("a2s-422", 2),
    ("a2s-4257", 2),
    ("a2s-4274", 2),
    ("a2s-4275", 2),
    ("a2s-4290", 2),
    ("a2s-4293", 2),
    ("a2s-4304", 2),
    ("a2s-4313", 2),
    ("a2s-4414", 2),
    ("a2s-4428", 2),
    ("a2s-4468", 2),
    ("a2s-4473", 2),
    ("a2s-51", 2),
    ("a2s-913", 2),
    ("acid-f19400", 200),
    ("addon-f7950", 60),
    ("ai-1536", 32),
    ("ai-2165", 32),
    ("ai-2495", 32),
    ("ai-2604", 32),
    ("ai-262", 32),
    ("ai-265", 1),
    ("ai-2906", 32),
    ("ai-3027", 32),
    ("ai-4138", 33),
    ("ai-5105", 32),
    ("ai-832", 32),
    ("ai2840-f1168", 8),
    ("aiaudit-192", 2),
    ("anthem-f10895", 105),
    ("anthem-f14195", 78),
    ("anthem-f2700", 230),
    ("anthem-f2900", 100),
    ("anthem-long", 2),
    ("anthem-sb-f14195", 78),
    ("anthem-windows", 160),
    ("anthem-zvp", 2),
    ("atk-18", 2),
    ("atk-22", 2),
    ("atk-3597", 2),
    ("atk-413", 2),
    ("atk-417", 2),
    ("atk-4173", 2),
    ("atk-4291", 2),
    ("atk-815", 3),
    ("aud-1663-f9670", 22),
    ("aud-18-f13150", 2),
    ("aud-185-f0", 42),
    ("aud-2076-f10650", 17),
    ("aud-2076-f6540", 37),
    ("aud-21-f9700", 2),
    ("aud-22-f18300", 2),
    ("aud-22-f18440", 12),
    ("aud-22-f26383", 22),
    ("aud-2259-f7850", 2),
    ("aud-24-f4000", 2),
    ("aud-24-f4201", 11),
    ("aud-2478-f14600", 2),
    ("aud-2603-f500", 3),
    ("aud-277-f15000", 2),
    ("aud-277-f17099", 9),
    ("aud-28-f8500", 2),
    ("aud-28-f9200", 2),
    ("aud-28-f9203", 2),
    ("aud-2865-f8365", 17),
    ("aud-2865-f9480", 22),
    ("aud-3404-f9300", 22),
    ("aud-3860-f5550", 32),
    ("aud-391-f4780", 22),
    ("aud-391-f4821", 26),
    ("aud-3943-f10910", 27),
    ("aud-3955-f500", 2),
    ("aud-4065-f4030", 12),
    ("aud-4065-f4500", 2),
    ("aud-4151-f5000", 2),
    ("aud-4151-f5451", 11),
    ("aud-4152-f4010", 12),
    ("aud-4152-f4500", 2),
    ("aud-4152-f5455", 2),
    ("aud-4152-f5460", 2),
    ("aud-4152-f5811", 21),
    ("aud-4154-f500", 2),
    ("aud-4172-f1500", 2),
    ("aud-4172-f1905", 13),
    ("aud-4173-f9380", 122),
    ("aud-4196-f9238", 2),
    ("aud-4225-f0", 62),
    ("aud-4228-f6790", 12),
    ("aud-4228-f7000", 2),
    ("aud-4228-f9035", 37),
    ("aud-4228-f9295", 17),
    ("aud-4314-f6720", 12),
    ("aud-4314-f7000", 2),
    ("aud-4314-f7875", 2),
    ("aud-4342-f19694", 8),
    ("aud-4342-f39290", 38),
    ("aud-4342-f39545", 33),
    ("aud-4342-f44310", 27),
    ("aud-4342-f49000", 2),
    ("aud-4342-f49600", 2),
    ("aud-4342-f49605", 9),
    ("aud-4342-f51000", 2),
    ("aud-4342-f51050", 62),
    ("aud-4342-f58000", 2),
    ("aud-4342-f58955", 32),
    ("aud-4342-f60000", 2),
    ("aud-4342-f60425", 29),
    ("aud-4342-f70249", 57),
    ("aud-4342-f73515", 27),
    ("aud-4408-f9720", 17),
    ("aud-4418-f18960", 42),
    ("aud-4692-f13000", 2),
    ("aud-4692-f13040", 22),
    ("aud-4692-f22000", 2),
    ("aud-4692-f22200", 27),
    ("aud-4692-f22239", 22),
    ("aud-4692-f24000", 2),
    ("aud-4692-f9500", 2),
    ("aud-4692-f9781", 11),
    ("aud-4711-f8800", 2),
    ("aud-5097-f11780", 22),
    ("aud-5105-f0", 62),
    ("aud-5105-f209", 8),
    ("aud-661-f4600", 2),
    ("aud-815-f8900", 103),
    ("aud-818-f5280", 2),
    ("aud-818-f6000", 2),
    ("aud-818-f6246", 6),
    ("aud-900-f0", 62),
    ("audit4901-f34900", 19),
    ("audit4973-f9500", 89),
    ("audit5063-f27740", 19),
    ("audit6-f11630", 11),
    ("audit746-f16000", 43),
    ("battery-f5500", 80),
    ("battery-f6570", 130),
    ("burrow-f20630", 200),
    ("cancel-f590", 30),
    ("cheat-corpus-2000", 16),
    ("cheat-corpus-3566", 24),
    ("cocoon-f14630", 200),
    ("cstop-f23390", 110),
    ("cv-ctx-f27400", 100),
    ("cv-f25330", 200),
    ("cv-f27400", 200),
    ("cv-f30440", 280),
    ("cv-long", 2),
    ("cxaddon-windows", 13),
    ("cxaddon-zero", 2),
    ("dlair-f10695", 104),
    ("dlair-long", 2),
    ("dlair-sb-end", 120),
    ("dragons-lair-zvp", 2),
    ("ffa7-f7340", 100),
    ("ffa7-long", 0),
    ("ffa7-sb-end", 120),
    ("ffa7-windows", 145),
    ("ffa8-f23655", 64),
    ("ffa8-f36800", 99),
    ("ffa8-long", 0),
    ("ffa8-windows", 300),
    ("ffa8-zero", 2),
    ("fighting-spirit-2v2", 2),
    ("fix3404-f1470", 60),
    ("fs2v2-f10745", 90),
    ("fs2v2-f5295", 105),
    ("fs2v2-f9795", 104),
    ("fs2v2-long", 2),
    ("fs2v2-sb-end", 120),
    ("fs2v2-windows", 90),
    ("hallu-windows", 33),
    ("hallu-zero", 2),
    ("hash-sbteam", 113),
    ("landq-windows", 17),
    ("landq-zero", 2),
    ("lurkmorph-f48690", 200),
    ("mael-windows", 64),
    ("mael-zero", 2),
    ("mapdmg-zero", 2),
    ("mapspr-zero", 2),
    ("mix-f0001", 104),
    ("mix-f9495", 105),
    ("mix-long", 0),
    ("muzzle-long", 72),
    ("muzzle-long-stock", 72),
    ("noexit-f18490", 150),
    ("nostalgia-f7660", 200),
    ("notemplate-sb-full", 2),
    ("notemplate-sb-zero", 2),
    ("nydus-f27150", 150),
    ("nydus2-f16035", 275),
    ("nydus3-f18445", 230),
    ("polestar-ctx-f4395", 205),
    ("polestar-f1000", 100),
    ("polestar-f10495", 105),
    ("polestar-f11995", 104),
    ("polestar-f1290", 70),
    ("polestar-f13545", 254),
    ("polestar-f14095", 104),
    ("polestar-f14495", 80),
    ("polestar-f2200", 100),
    ("polestar-f250", 12),
    ("polestar-f3300", 100),
    ("polestar-f3700", 100),
    ("polestar-f3800", 100),
    ("polestar-f4395", 205),
    ("polestar-f4595", 205),
    ("polestar-f5095", 105),
    ("polestar-f6295", 105),
    ("polestar-f7095", 205),
    ("polestar-f9895", 105),
    ("polestar-long", 2),
    ("polestar-sb-f14495", 80),
    ("polestar-sb-f4395", 205),
    ("polestar-sb-opening", 2),
    ("polestar-windows", 200),
    ("power-f5432", 68),
    ("ptz-long", 0),
    ("ptz-sb-end", 120),
    ("ptz-windows", 170),
    ("pvp-long", 0),
    ("pvp-sb-end", 120),
    ("pvt-long", 0),
    ("pvt-sb-end", 120),
    ("pvz-f12170", 90),
    ("pvz-f9295", 305),
    ("pvz-long", 0),
    ("pvz-sb-end", 120),
    ("restore-f22690", 200),
    ("rstop-f16790", 80),
    ("runA", 19),
    ("runB", 19),
    ("sbobs-f0", 42),
    ("sbteam-full", 83),
    ("sbteam-stock-zero", 2),
    ("sbteam2-flags", 93),
    ("scarab-f10100", 150),
    ("scn-ai-abilities", 37),
    ("scn-ai-abilities-p2", 16),
    ("scn-ai-attack-campaign", 17),
    ("scn-ai-bunker-campaign", 11),
    ("scn-ai-camp-enemyres", 15),
    ("scn-ai-camp-help", 11),
    ("scn-ai-camp-money", 8),
    ("scn-ai-camp-nuke", 13),
    ("scn-ai-camp-watch", 9),
    ("scn-ai-cloak", 26),
    ("scn-ai-detection", 26),
    ("scn-ai-detection-scan", 21),
    ("scn-ai-guard-replace", 32),
    ("scn-ai-guard-return", 28),
    ("scn-ai-human-entr", 8),
    ("scn-ai-human-pb3f", 21),
    ("scn-ai-human-vision", 27),
    ("scn-ai-neutral-pickup", 32),
    ("scn-ai-nuke", 36),
    ("scn-ai-observer", 43),
    ("scn-ai-offmap", 30),
    ("scn-ai-script-area", 6),
    ("scn-ai-spells-m", 27),
    ("scn-ai-spells-mc", 36),
    ("scn-ai-spells-p", 31),
    ("scn-ai-spells-p2", 45),
    ("scn-ai-spells-q", 24),
    ("scn-ai-spells-r", 23),
    ("scn-ai-spells-s", 25),
    ("scn-ai-spells-t", 43),
    ("scn-ai-spells-t2", 44),
    ("scn-ai-spells-v", 27),
    ("scn-ai-spells-v2", 29),
    ("scn-ai-spells-z", 39),
    ("scn-ai-state9", 34),
    ("scn-ai-tank-military", 17),
    ("scn-ai-tank-retarget", 33),
    ("scn-ai-tank-siege", 32),
    ("scn-ai-tank-unsiege", 48),
    ("scn-ai-terran-town", 17),
    ("scn-ai-trigger-guard", 21),
    ("scn-ai-util-alliance", 15),
    ("scn-ai-util-movedt", 20),
    ("scn-ai-util-nuke", 31),
    ("scn-ai-util-patrol", 14),
    ("scn-ai-util-recall", 26),
    ("scn-ai-util-rescue", 12),
    ("scn-ai-util-value", 13),
    ("scn-ai-util-web", 21),
    ("scn-ai-wraith-detector", 33),
    ("scn-battery-disabled", 14),
    ("scn-build-0x20", 40),
    ("scn-build-0x24", 24),
    ("scn-burrow-effects", 20),
    ("scn-cancel-nuke", 24),
    ("scn-cancel-nuke-train", 25),
    ("scn-cast-disabled", 29),
    ("scn-cheat-cwal", 34),
    ("scn-cheat-gathering", 19),
    ("scn-cheat-grants", 17),
    ("scn-cheat-power", 28),
    ("scn-cheat-requirements", 23),
    ("scn-cheat-results", 16),
    ("scn-cheat-vision", 25),
    ("scn-cloak-targeted", 24),
    ("scn-cloaked-scourge-death", 27),
    ("scn-creep-pool", 28),
    ("scn-creep-stop", 18),
    ("scn-ctf", 25),
    ("scn-ctf-game", 33),
    ("scn-defeat-vision", 23),
    ("scn-doodad-state", 19),
    ("scn-doodad-turret", 27),
    ("scn-door-ai-reset", 18),
    ("scn-egg-twin-effects", 40),
    ("scn-emp-hallucination", 14),
    ("scn-ensnare", 34),
    ("scn-feedback", 22),
    ("scn-greed", 13),
    ("scn-hallucinated-hangar", 47),
    ("scn-hallucination-reaver", 56),
    ("scn-hangar-attack", 52),
    ("scn-hangar-full-pool", 5),
    ("scn-hotkey-full-last", 8),
    ("scn-infest", 46),
    ("scn-infested-terran", 66),
    ("scn-irradiate-loaded", 40),
    ("scn-lockdown", 35),
    ("scn-map-units", 8),
    ("scn-medic-patrol", 15),
    ("scn-mine-burrowed", 20),
    ("scn-move-building", 11),
    ("scn-neutral-idle", 45),
    ("scn-nuke-nonsilo", 10),
    ("scn-nydus-exit-refused", 4),
    ("scn-nydus-no-room", 11),
    ("scn-offmap-building", 5),
    ("scn-order-nothing", 24),
    ("scn-owned-units", 41),
    ("scn-owned-units-control", 41),
    ("scn-owned-units-shared", 21),
    ("scn-powerup-own", 10),
    ("scn-powerup-triggers", 12),
    ("scn-powerups", 21),
    ("scn-query-generation", 32),
    ("scn-query-third-search", 29),
    ("scn-r3-ai-tank-siege", 32),
    ("scn-r5-gather-refused", 2),
    ("scn-r5-lurker-supply", 14),
    ("scn-r5-probe-unload", 10),
    ("scn-replay-local-player", 12),
    ("scn-replay-viewer-start", 12),
    ("scn-rescue", 23),
    ("scn-resource-amount", 6),
    ("scn-restoration", 25),
    ("scn-robotic-target", 34),
    ("scn-sap-first-run", 50),
    ("scn-shared-control", 12),
    ("scn-slaughter", 17),
    ("scn-stale-target-addon", 35),
    ("scn-sudden-death", 20),
    ("scn-trig-eud-cmp12", 6),
    ("scn-trig-extreme-locations", 6),
    ("scn-trig-none", 22),
    ("scn-trigsplit-control-obj", 12),
    ("scn-trigsplit-empty-obj", 12),
    ("scn-trigsplit-three", 12),
    ("scn-trigsplit-two-obj", 12),
    ("scn-turret-no-slot", 20),
    ("scn-unstarted-morph", 27),
    ("scn-unstarted-morph-control", 27),
    ("scn-victory-none", 8),
    ("scn-viewer-waits", 6),
    ("scn-wait-rate", 18),
    ("scn-wait-rate-1x", 18),
    ("scn-wait-rate-tag", 18),
    ("scn-wait-rate-tag-sb", 18),
    ("scn-waiting-worker-disabled", 48),
    ("spore-f30300", 120),
    ("taucross-f6795", 155),
    ("team11-zero", 2),
    ("turret-f23760", 140),
    ("turret-f30430", 130),
    ("turret23-f17810", 9),
    ("turret23-f23360", 19),
    ("turret30-f24870", 9),
    ("tvb6-nuke", 65),
    ("tvb6-zero", 2),
    ("tvp-f20160", 230),
    ("tvp-long", 0),
    ("tvp-zero", 2),
    ("tvt-long", 0),
    ("tvt-windows", 140),
    ("tvz-f11495", 104),
    ("tvz-f13995", 83),
    ("tvz-f15530", 60),
    ("tvz-f16295", 104),
    ("tvz-f16790", 75),
    ("tvz-f8295", 105),
    ("tvz-f9110", 120),
    ("tvz-long", 0),
    ("tvz-sb-end", 120),
    ("tvz2-long", 0),
    ("tvz2-windows", 285),
    ("ums-3854-zero", 2),
    ("ums-4223-f500", 200),
    ("ums-4223-trap", 302),
    ("ums-4224-trap", 302),
    ("ums-4227-zero", 2),
    ("ums-4617-zero", 2),
    ("ums-4653-zero", 2),
    ("ums-4666-full", 43),
    ("ums-4683-full", 23),
    ("ums-4830-run", 2),
    ("ums-4830-zero", 2),
    ("ums-4831-zero", 2),
    ("ums-4851-run", 2),
    ("ums-4910-full", 45),
    ("ums-4918-full", 31),
    ("ums-4918-zero", 2),
    ("ums-4931-run", 302),
    ("ums-4932-run", 2),
    ("ums-4938-run", 302),
    ("unburrow-f17240", 200),
    ("yamato-f46390", 200),
    ("yamato-f46590", 200),
    ("yamato2-f57250", 200),
];

/// Pairs checked in a debug build: one in this many.
const DEBUG_STRIDE: usize = 10;

fn point(f: &common::DumpFile) -> Point {
    Point {
        frame: f.frame,
        step: f.step,
        frame_end: f.boundary == "frame_end",
    }
}

fn print_window(log: &mut String, capture: &str, first: u32, last: u32, t: &Tally) {
    let reason = t
        .reasons
        .iter()
        .max_by_key(|(_, e)| e.count)
        .map_or("-".to_string(), |(k, _)| k.clone());
    say!(
        log,
        "{capture} f{first}-f{last}: {} pairs, {} equal, {} inexact, {} differing while exact; \
         most common reason: {reason}",
        t.pairs,
        t.equal,
        t.inexact,
        t.differing_exact
    );
}

/// What one capture gave: its tally, failures and log.
struct CaptureResult {
    tally: Tally,
    /// Equal pairs, for enrollment.
    equal: usize,
    /// Exact pairs of a capture not enrolled that differ: `KNOWN_DIFFERENCES` rows to add.
    unlisted: Vec<String>,
    failures: Vec<String>,
    log: String,
}

fn check_capture(capture: &common::Capture, sampled: bool, trace: bool) -> CaptureResult {
    let detail = std::env::var_os("BROODLING_STEP_DETAIL").is_some();
    let stride = if sampled { DEBUG_STRIDE } else { 1 };
    let mut out = CaptureResult {
        tally: Tally::default(),
        equal: 0,
        unlisted: Vec::new(),
        failures: Vec::new(),
        log: String::new(),
    };
    let (setup, batches) = capture.load();
    let terrain = common::terrain(&setup);
    // A capture is held to the ratchet once it has a floor; until then (one just recorded by
    // another branch) its differences are reported, not failed.
    let enrolled = EQUAL_FLOOR.iter().any(|(n, _)| *n == capture.name);
    let read = |f: &common::DumpFile| {
        Snapshot::read(&Dump::load(&f.stem).expect("dump loads")).expect("dump decodes")
    };
    // The previous dump and, once needed, its snapshot.
    let mut prev: Option<(common::DumpFile, Option<Snapshot>)> = None;
    let mut window: Option<(u32, Tally)> = None;
    let mut equal = 0;
    let mut pair_index = 0;
    let mut last_frame = 0;
    for file in capture.dump_files() {
        let transition = prev
            .as_ref()
            .and_then(|(pf, _)| Transition::between(point(pf), point(&file)));
        if transition.is_none()
            && let Some((first, t)) = window.take()
        {
            print_window(&mut out.log, &capture.name, first, last_frame, &t);
        }
        last_frame = file.frame;
        let wanted = transition.is_some() && pair_index % stride == 0;
        pair_index += usize::from(transition.is_some());
        let (Some(t), true, Some((pf, ps))) = (transition, wanted, prev.as_mut()) else {
            prev = Some((file, None));
            continue;
        };
        let from = ps.get_or_insert_with(|| read(pf));
        let snap = read(&file);
        let at = format!("{} f{}->f{} {:?}", capture.name, pf.frame, file.frame, t);
        if trace {
            eprintln!("{at}");
        }
        match step_and_compare(&setup, &terrain, &batches, from, t, &snap) {
            Ok(r) => {
                let known = KNOWN_DIFFERENCES
                    .iter()
                    .chain(IMPORT_LIMITS)
                    .any(|&(n, fr, _)| n == capture.name && fr == pf.frame);
                if r.inexact.is_none() && !known {
                    let classes = r.comparison.by_class();
                    if detail && !classes.is_empty() {
                        say!(out.log, "{at}:\n{}", r.comparison.summary(4));
                    }
                    if !enrolled && !classes.is_empty() {
                        let names: Vec<&str> = classes.keys().copied().collect();
                        out.unlisted.push(format!(
                            "    (\"{}\", {}, \"{} differ\"),",
                            capture.name,
                            pf.frame,
                            names.join(", ")
                        ));
                    }
                    for class in classes.keys().filter(|_| enrolled) {
                        out.failures
                            .push(format!("{at}: {class} differs in an exact pair"));
                    }
                    if r.comparison.diffs.is_empty() {
                        equal += 1;
                    }
                }
                window
                    .get_or_insert((pf.frame, Tally::default()))
                    .1
                    .add(&at, &r);
                out.tally.add(&at, &r);
            }
            Err(e) => out.failures.push(format!("{at}: {e}")),
        }
        prev = Some((file, Some(snap)));
    }
    if let Some((first, t)) = window.take() {
        print_window(&mut out.log, &capture.name, first, last_frame, &t);
    }
    out.equal = equal;
    if !sampled
        && let Some(&(_, floor)) = EQUAL_FLOOR.iter().find(|(n, _)| *n == capture.name)
        && equal < floor
    {
        out.failures.push(format!(
            "{}: {equal} equal pairs, below the floor of {floor}",
            capture.name
        ));
    }
    out
}

#[test]
fn every_consecutive_pair_steps_like_the_real_game() {
    let only = std::env::var("BROODLING_STEP_CAPTURE").ok();
    let trace = std::env::var_os("BROODLING_STEP_TRACE").is_some();
    let sampled = cfg!(debug_assertions) && std::env::var_os("BROODLING_STEP_ALL").is_none();
    let mut captures = common::captures();
    common::table_on_disk(
        "EQUAL_FLOOR",
        EQUAL_FLOOR.iter().map(|(n, _)| *n),
        captures.iter().map(|c| c.name.as_str()),
    );
    captures.retain(|c| only.as_ref().is_none_or(|o| *o == c.name));
    assert!(
        !captures.is_empty(),
        "BROODLING_STEP_CAPTURE={}: not a capture on disk",
        only.as_deref().unwrap_or_default()
    );
    let results = common::par_map(
        &captures,
        |c| c.dump_files().len(),
        |c| common::guarded(|| check_capture(c, sampled, trace)),
    );
    assert!(
        common::enroll_names().is_empty() || !sampled,
        "enroll in a release build, every pair checked"
    );
    let mut total = Tally::default();
    let mut failures = Vec::new();
    let mut unlisted = Vec::new();
    let mut equal = std::collections::BTreeMap::new();
    for (c, r) in captures.iter().zip(results) {
        let enrolled = EQUAL_FLOOR.iter().any(|(n, _)| *n == c.name);
        let r = r.unwrap_or_else(|e| CaptureResult {
            tally: Tally::default(),
            equal: 0,
            unlisted: Vec::new(),
            failures: vec![format!("{}: {e}", c.name)],
            log: String::new(),
        });
        print!("{}", r.log);
        let stepped = r.tally.pairs > 0;
        total.merge(r.tally);
        if enrolled {
            failures.extend(r.failures);
            equal.insert(c.name.clone(), r.equal);
        } else if r.failures.is_empty() && r.unlisted.is_empty() {
            // A capture with no pair to step (no consecutive dumps) passes vacuously: not enrolled.
            if stepped {
                equal.insert(c.name.clone(), r.equal);
            }
        } else {
            println!(
                "{}: not enrolled, so not held to the test: {} errors, {} differing exact pairs{}",
                c.name,
                r.failures.len(),
                r.unlisted.len(),
                r.failures
                    .first()
                    .map_or(String::new(), |f| format!("; the first error {f}"))
            );
        }
        unlisted.extend(r.unlisted);
    }
    let report = total.report();
    println!("== the map of the unbuilt ==\n{report}");
    if let Ok(path) = std::env::var("BROODLING_STEP_REPORT") {
        let header = concat!(
            "# The map of the unbuilt\n\n",
            "Written by `tests/step_conformance.rs` over every capture on disk: for each pair of\n",
            "consecutive dumps, the inexact reasons (why the engine left the exact contract) and the\n",
            "classes that differ, by frequency, each with one example pair. Regenerate with\n",
            "`BROODLING_STEP_REPORT=<file> cargo test --release -p broodling-oracle\n",
            "--features captures --test step_conformance`. What is built but shown by no capture\n",
            "is listed by hand in `docs/unwitnessed.md`.\n\n```text\n",
        );
        std::fs::write(path, format!("{header}{report}```\n")).expect("report writes");
    }
    if !unlisted.is_empty() {
        println!(
            "exact pairs differing in captures not enrolled: once enrolled, each needs a \
             KNOWN_DIFFERENCES row (with what is known) or a fix:\n{}",
            unlisted.join("\n")
        );
    }
    common::enroll(
        "step_conformance.rs",
        "EQUAL_FLOOR",
        &equal,
        failures.is_empty(),
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
