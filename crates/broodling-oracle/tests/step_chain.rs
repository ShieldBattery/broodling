//! Chained step conformance over every capture: each window of consecutive dumps is imported
//! once, at its first dump, and stepped through to its last, compared at every dump on the way.
//!
//! Where `step_conformance` imports afresh before each pair, so that a value the image carries
//! but the engine does not keep up is restored every step, this one keeps the engine's own state
//! across the window: it is what the image leaves out that the steps after an import need.
//!
//! A window stops at its first dump that differs or after a step that leaves the contract. The
//! count per capture is the dumps matched by chaining, summed over its windows; [`CHAIN_FLOOR`]
//! holds it as a ratchet that only moves up. The run lists the captures without a floor that
//! chain a dump without an error and the floors below what it measured;
//! `BROODLING_ENROLL=<name>[,<name>...]` (release, `README.md`) enrolls the named ones or raises
//! their floors. `BROODLING_STEP_CAPTURE=<name>` runs one capture. A debug build chains at most
//! [`DEBUG_STEPS`] steps per window and skips the floors.

#[macro_use]
mod common;

use broodling_core::Game;
use broodling_core::frame::ReplayCursor;
use broodling_oracle::compare::compare_all;
use broodling_oracle::conformance::{Point, Transition};
use broodling_oracle::import::state_image;
use broodling_oracle::{Dump, Snapshot};
use std::collections::BTreeMap;

/// Dumps matched by chaining, per capture.
const CHAIN_FLOOR: &[(&str, usize)] = &[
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
    ("anthem-f10895", 105),
    ("anthem-f14195", 78),
    ("anthem-f2700", 230),
    ("anthem-f2900", 100),
    ("anthem-long", 2),
    ("anthem-sb-f14195", 78),
    ("anthem-windows", 160),
    ("anthem-zvp", 2),
    ("aud-24-f4000", 2),
    ("aud-24-f4201", 9),
    ("aud-2603-f500", 3),
    ("aud-28-f8500", 2),
    ("aud-28-f9203", 2),
    ("aud-3955-f500", 2),
    ("aud-4065-f4030", 12),
    ("aud-4065-f4500", 2),
    ("aud-4151-f5000", 2),
    ("aud-4151-f5451", 5),
    ("aud-4152-f4010", 12),
    ("aud-4152-f4500", 2),
    ("aud-4152-f5455", 2),
    ("aud-4154-f500", 2),
    ("aud-4172-f1500", 2),
    ("aud-4172-f1905", 13),
    ("aud-4196-f9238", 2),
    ("aud-4225-f0", 62),
    ("aud-4228-f6790", 12),
    ("aud-4228-f7000", 2),
    ("aud-4228-f9035", 36),
    ("aud-4314-f6720", 12),
    ("aud-4314-f7000", 2),
    ("aud-4314-f7875", 2),
    ("aud-4692-f9500", 2),
    ("aud-4692-f9781", 7),
    ("aud-5105-f0", 1),
    ("aud-900-f0", 1),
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
    ("ffa7-sb-end", 120),
    ("ffa7-windows", 145),
    ("ffa8-f23655", 64),
    ("ffa8-f36800", 99),
    ("ffa8-windows", 300),
    ("ffa8-zero", 2),
    ("fighting-spirit-2v2", 2),
    ("fs2v2-f10745", 90),
    ("fs2v2-f5295", 105),
    ("fs2v2-f9795", 104),
    ("fs2v2-long", 2),
    ("fs2v2-sb-end", 120),
    ("fs2v2-windows", 90),
    ("hallu-windows", 33),
    ("hallu-zero", 2),
    ("landq-windows", 17),
    ("landq-zero", 2),
    ("lurkmorph-f48690", 200),
    ("mael-windows", 64),
    ("mael-zero", 2),
    ("mapdmg-zero", 2),
    ("mapspr-zero", 2),
    ("mix-f0001", 104),
    ("mix-f9495", 105),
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
    ("ptz-sb-end", 120),
    ("ptz-windows", 170),
    ("pvp-sb-end", 120),
    ("pvt-sb-end", 120),
    ("pvz-f12170", 90),
    ("pvz-f9295", 305),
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
    ("scn-order-nothing", 24),
    ("scn-powerup-own", 10),
    ("scn-powerup-triggers", 12),
    ("scn-powerups", 21),
    ("scn-query-generation", 32),
    ("scn-query-third-search", 0),
    ("scn-replay-local-player", 12),
    ("scn-replay-viewer-start", 12),
    ("scn-rescue", 23),
    ("scn-resource-amount", 6),
    ("scn-restoration", 25),
    ("scn-sap-first-run", 50),
    ("scn-shared-control", 12),
    ("scn-slaughter", 17),
    ("scn-stale-target-addon", 35),
    ("scn-sudden-death", 20),
    ("scn-turret-no-slot", 20),
    ("scn-victory-none", 8),
    ("scn-viewer-waits", 6),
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
    ("tvp-zero", 2),
    ("tvt-windows", 140),
    ("tvz-f11495", 104),
    ("tvz-f13995", 83),
    ("tvz-f15530", 60),
    ("tvz-f16295", 104),
    ("tvz-f16790", 75),
    ("tvz-f8295", 105),
    ("tvz-f9110", 120),
    ("tvz-sb-end", 120),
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

/// Steps chained per window in a debug build.
const DEBUG_STEPS: usize = 5;

fn point(f: &common::DumpFile) -> Point {
    Point {
        frame: f.frame,
        step: f.step,
        frame_end: f.boundary == "frame_end",
    }
}

/// What one capture gave.
struct ChainResult {
    matched: usize,
    failures: Vec<String>,
    log: String,
}

/// The windows of consecutive dumps: each dump with the transition that reaches it from the one
/// before (none for a window's first).
fn windows(files: Vec<common::DumpFile>) -> Vec<Vec<(common::DumpFile, Option<Transition>)>> {
    let mut out: Vec<Vec<(common::DumpFile, Option<Transition>)>> = Vec::new();
    for file in files {
        let t = out
            .last()
            .and_then(|w| w.last())
            .and_then(|(prev, _)| Transition::between(point(prev), point(&file)));
        match t {
            Some(_) => out.last_mut().expect("a window").push((file, t)),
            None => out.push(vec![(file, None)]),
        }
    }
    out.retain(|w| w.len() > 1);
    out
}

fn chain_capture(capture: &common::Capture, max_steps: usize) -> ChainResult {
    let mut out = ChainResult {
        matched: 0,
        failures: Vec::new(),
        log: String::new(),
    };
    let (setup, batches) = capture.load();
    let terrain = common::terrain(&setup);
    let read = |f: &common::DumpFile| {
        Snapshot::read(&Dump::load(&f.stem).expect("dump loads")).expect("dump decodes")
    };
    for window in windows(capture.dump_files()) {
        let (first, _) = &window[0];
        let start = read(first);
        let image = match state_image(&start) {
            Ok(mut i) => {
                i.players.cheat_flags =
                    broodling_core::cheats::word_before(&setup, &batches, first.frame);
                i
            }
            Err(e) => {
                out.failures
                    .push(format!("{} f{}: {e}", capture.name, first.frame));
                continue;
            }
        };
        let mut game = match Game::import(&setup, Some(terrain.clone()), &image) {
            Ok(g) => g,
            Err(e) => {
                out.failures
                    .push(format!("{} f{}: {e}", capture.name, first.frame));
                continue;
            }
        };
        if let Some(v) = start.local_visions {
            game.local_visions = v;
        }
        // The replay cursor as it stands before the first frame the window steps.
        let mut cursor = ReplayCursor::default();
        for f in 0..first.frame {
            let _ = cursor.take(&batches, f);
        }
        let last = window.last().map_or(first.frame, |(f, _)| f.frame);
        let mut matched = 0;
        let mut stop = None;
        for (i, (file, t)) in window.iter().enumerate().skip(1).take(max_steps) {
            let from_frame = window[i - 1].0.frame;
            match t.expect("a window's later dumps have a transition") {
                Transition::EarlyStep => game.step_objects(),
                Transition::Triggers => game.step_triggers(),
                Transition::Frame { triggers } => {
                    if triggers {
                        game.step_triggers();
                    }
                    let commands = cursor.take(&batches, from_frame).unwrap_or(&[]);
                    game.step_frame_objects(commands);
                }
            }
            if let Some(e) = game.inexact() {
                stop = Some(format!("left the contract at f{}: {:?}", e.frame, e.reason));
                break;
            }
            let c = compare_all(&game, &read(file));
            if !c.diffs.is_empty() {
                let classes: Vec<&str> = c.by_class().keys().copied().collect();
                stop = Some(format!("f{} differs: {}", file.frame, classes.join(", ")));
                break;
            }
            matched += 1;
        }
        say!(
            out.log,
            "{} f{}-f{last}: {matched} of {} dumps matched by chaining{}",
            capture.name,
            first.frame,
            window.len() - 1,
            stop.map_or(String::new(), |s| format!("; {s}"))
        );
        out.matched += matched;
    }
    out
}

#[test]
fn windows_step_like_the_real_game_from_one_import() {
    let only = std::env::var("BROODLING_STEP_CAPTURE").ok();
    let debug = cfg!(debug_assertions);
    assert!(
        common::enroll_names().is_empty() || !debug,
        "enroll in a release build, every window chained whole"
    );
    let max_steps = if debug { DEBUG_STEPS } else { usize::MAX };
    let mut captures = common::captures();
    captures.retain(|c| only.as_ref().is_none_or(|o| *o == c.name));
    let results = common::par_map(
        &captures,
        |c| c.dump_files().len(),
        |c| common::guarded(|| chain_capture(c, max_steps)),
    );
    let mut failures = Vec::new();
    let mut measured = BTreeMap::new();
    for (c, r) in captures.iter().zip(results) {
        let floor = CHAIN_FLOOR
            .iter()
            .find(|(n, _)| *n == c.name)
            .map(|&(_, f)| f);
        let r = match r {
            Ok(r) => r,
            Err(e) => {
                if floor.is_some() {
                    failures.push(format!("{}: {e}", c.name));
                }
                continue;
            }
        };
        print!("{}", r.log);
        if floor.is_some() {
            failures.extend(r.failures.iter().cloned());
        }
        if !debug
            && let Some(floor) = floor
            && r.matched < floor
        {
            failures.push(format!(
                "{}: {} dumps matched by chaining, below the floor of {floor}",
                c.name, r.matched
            ));
        }
        if r.failures.is_empty() && r.matched > 0 {
            measured.insert(c.name.clone(), r.matched);
        }
    }
    common::enroll(
        "step_chain.rs",
        "CHAIN_FLOOR",
        &measured,
        failures.is_empty(),
    );
    if common::oracle_has_captures() && only.is_none() {
        assert!(!captures.is_empty(), "captures are on disk but none loaded");
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
