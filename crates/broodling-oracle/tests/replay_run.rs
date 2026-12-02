//! Whole replays against the real game: each capture with dumps past the early steps is played
//! from `Game::start` with the replay's commands, and compared at every dump in order (after the
//! object step for `objects`, after the trigger step for `frame_end`). Prints per dump the draw
//! counts from the seed for the game and the engine and the failing classes, then the first frame
//! the run was flagged inexact (with the reason) and the first dump that differs. Run with
//! `--release -- --nocapture`.
//!
//! [`FRONTIERS`] holds, per capture, the last dump frame that must match with no inexactness. It
//! only ever moves forward. The run stops a few dumps after the first difference unless
//! `BROODLING_ALL=1` is set; `BROODLING_UNTIL=<frame>` stops it at a frame, and
//! `BROODLING_CAPTURE=<name>` runs one capture. A capture without a frontier is run and printed
//! (a panic included) but cannot fail the test. Captures run in parallel, each printed whole in
//! name order (`BROODLING_TEST_THREADS` sets the workers).

#[macro_use]
mod common;

use broodling_core::Game;
use broodling_core::frame::ReplayCursor;
use broodling_oracle::Dump;
use broodling_oracle::captures::{Capture, discover, oracle_dir};
use broodling_oracle::compare::{DumpTiles, compare, draws_between, paths};
use broodling_oracle::snapshot::Snapshot;

/// `(capture, frame)`: every dump up to and including `frame` equals the real game, and nothing
/// before it left the exact contract.
const FRONTIERS: &[(&str, u32)] = &[
    ("polestar-long", 14500),
    ("polestar-f3700", 3800),
    ("polestar-f3800", 3900),
    ("polestar-f4395", 4600),
    ("polestar-f4595", 4800),
    ("polestar-f5095", 5200),
    ("polestar-f6295", 6400),
    ("polestar-f7095", 7300),
    ("polestar-f9895", 10000),
    ("polestar-f10495", 10600),
    ("polestar-f11995", 12099),
    ("polestar-f13545", 13799),
    ("polestar-f14095", 14199),
    ("polestar-f14495", 14575),
    ("fs2v2-long", 10800),
    ("fs2v2-f5295", 5400),
    ("fs2v2-f9795", 9899),
    ("fs2v2-f10745", 10835),
    ("dlair-long", 12200),
    ("dlair-f10695", 10799),
    ("anthem-long", 14200),
    ("anthem-f2900", 3000),
    ("anthem-f2700", 7500),
    ("anthem-f10895", 11000),
    ("anthem-f14195", 14273),
    ("tvz-long", 18400),
    ("tvz-f8295", 8400),
    ("tvz-f11495", 11599),
    ("tvz-f13995", 14078),
    ("tvz-f16295", 16399),
    ("tvz-f16790", 16865),
    ("pvz-long", 19200),
    ("tvz2-long", 30600),
    ("tvz2-windows", 30400),
    ("tvt-long", 28400),
    ("tvt-windows", 14060),
    ("ptz-long", 12400),
    ("ptz-windows", 11290),
    ("pvz-f12170", 12260),
    ("pvz-f9295", 9600),
    ("pvt-long", 26500),
    ("ffa7-long", 15200),
    ("ffa7-windows", 13900),
    ("pvp-long", 10700),
    ("mix-long", 43900),
    ("tvp-long", 36300),
    ("mix-f9495", 9600),
    ("mix-f0001", 105),
    ("ffa8-long", 45900),
    ("ffa8-windows", 17900),
    ("ffa8-f23655", 23719),
    ("ffa8-f36800", 36899),
    ("team11-long", 31300),
    ("polestar-sb-opening", 400),
    ("polestar-sb-f4395", 4600),
    ("polestar-sb-f14495", 14575),
    ("sbteam-full", 8700),
    ("sbteam2-flags", 130),
    ("dlair-sb-end", 12300),
    ("fs2v2-sb-end", 10836),
    ("ffa7-sb-end", 15300),
    ("tvz-sb-end", 18423),
    ("pvt-sb-end", 26500),
    ("pvz-sb-end", 19208),
    ("ptz-sb-end", 12471),
    ("pvp-sb-end", 10702),
    ("polestar-ctx-f4395", 4600),
    ("cv-ctx-f27400", 27500),
    ("anthem-sb-f14195", 14273),
    ("cv-long", 30800),
    ("cv-f25330", 25530),
    ("cv-f27400", 27600),
    ("cv-f30440", 30720),
    ("tvp-f20160", 20390),
    ("tvb6-long", 47300),
    ("mael-windows", 20609),
    ("hallu-windows", 20599),
    ("tvb6-nuke", 28959),
    ("cxaddon-windows", 6001),
    ("landq-windows", 4255),
    ("taucross-f6795", 6950),
    ("nostalgia-f7660", 7860),
    ("nydus-f27150", 27300),
    ("nydus3-f18445", 22480),
    ("noexit-f18490", 18640),
    ("turret23-long", 23000),
    ("turret23-f17810", 17819),
    ("turret23-f23360", 23379),
    ("turret-f23760", 23900),
    ("turret30-long", 29500),
    ("turret30-f24870", 24879),
    ("turret-f30430", 30560),
    ("tvb6-f47220", 47298),
    ("cocoon-f14630", 14830),
    ("acid-f19400", 19600),
    ("burrow-f20630", 20830),
    ("unburrow-f17240", 17440),
    ("lurkmorph-f48690", 48890),
    ("audit6-f11630", 11641),
    ("audit746-f16000", 16043),
    ("audit4973-f9500", 9589),
    ("audit5063-f27740", 27759),
    ("sbobs-f0", 883),
    ("audit4901-f34900", 34919),
    ("cancel-f590", 620),
    ("restore-f22690", 22890),
    ("yamato-f46390", 46590),
    ("yamato-f46590", 46790),
    ("yamato2-f57250", 57450),
    ("battery-f5500", 5580),
    ("battery-f6570", 6700),
    ("cstop-f23390", 23500),
    ("rstop-f16790", 16870),
    ("scarab-f10100", 10250),
    ("spore-f30300", 30420),
    ("hash-pvz", 19150),
    ("hash-ffa7", 15250),
    ("hash-sbteam", 1345),
    // Use Map Settings, whole replays (`map-settings.md` 6).
    ("ums-4683-full", 251),
    ("ums-4666-full", 561),
    ("ums-4910-full", 5640),
    ("ums-4918-full", 19130),
];

/// `(class, reason)`: classes allowed to differ at every dump.
const KNOWN_GAPS: &[(&str, &str)] = &[];

/// Dumps compared after the first differing one, unless `BROODLING_ALL` is set.
const AFTER_FIRST_DIFF: usize = 2;

/// Counts draws along a seed sequence without restarting from the seed at every dump.
struct DrawCounter {
    seed: u32,
    count: Option<u64>,
}

impl DrawCounter {
    fn advance(&mut self, to: u32) -> Option<u64> {
        let n = draws_between(self.seed, to, 2_000_000)?;
        self.seed = to;
        self.count = self.count.map(|c| c + u64::from(n));
        self.count
    }
}

/// One unit's order state in the game and the engine (`BROODLING_WATCH=<slot>`).
fn watch_unit(log: &mut String, game: &Game, snap: &Snapshot, slot: usize, frame: u32) {
    let Some(r) = snap.unit(slot) else {
        return;
    };
    let u = &game.units[broodling_core::list::Slot::new(slot)];
    let queue: Vec<u8> = game
        .order_queue(broodling_core::list::Slot::new(slot))
        .map(|o| o.order.0)
        .collect();
    say!(
        log,
        "    watch f{frame} game o{:02x}/{} t{} w{} {:?} q{:?} | engine o{:02x}/{} t{} w{} {:?} q{:?} pos {:?}",
        r.order,
        r.order_state,
        r.order_timer,
        r.order_wait,
        r.order_target,
        r.order_queue.len(),
        u.order.0,
        u.order_state,
        u.order_timer,
        u.order_wait,
        u.order_target,
        queue,
        u.flingy.position
    );
}

/// What one capture's run found.
struct Outcome {
    /// The last dump frame up to which every dump matched with the run exact.
    matched_through: Option<u32>,
    first_diff: Option<String>,
    inexact: Option<String>,
}

fn run(cap: &Capture, log: &mut String) -> Option<Outcome> {
    let dumps: Vec<_> = cap
        .dump_names()
        .into_iter()
        .filter(|d| d.step > 2 && matches!(d.boundary.as_str(), "objects" | "frame_end"))
        .collect();
    if dumps.is_empty() {
        return None;
    }
    let name = cap.name.as_str();
    let all = std::env::var_os("BROODLING_ALL").is_some();
    let until: Option<u32> = std::env::var("BROODLING_UNTIL")
        .ok()
        .and_then(|s| s.parse().ok());
    let watch: Option<usize> = std::env::var("BROODLING_WATCH")
        .ok()
        .and_then(|s| s.parse().ok());
    let bytes = std::fs::read(&cap.replay).expect("replay reads");
    let mut loaded =
        broodling_load::game_setup_from_replay_with(&bytes, broodling_load::LoadOptions::CAPTURE)
            .expect("replay loads");
    let batches = loaded.commands().expect("commands decode");
    let setup = cap.mode.apply(loaded.setup);
    let mut game = match Game::start(&setup) {
        Ok(g) => g,
        Err(e) => {
            say!(log, "{name}: does not start: {e}");
            return None;
        }
    };
    game.run_early_steps();
    let mut cursor = ReplayCursor::default();
    let mut game_draws = DrawCounter {
        seed: setup.seed,
        count: Some(0),
    };
    let mut our_draws = DrawCounter {
        seed: setup.seed,
        count: Some(0),
    };
    let mut out = Outcome {
        matched_through: None,
        first_diff: None,
        inexact: None,
    };
    // Whether the current frame's trigger step has run; the early steps have none.
    let mut triggered = true;
    let mut after_diff = 0;
    say!(log, "== {name}: {} dumps", dumps.len());
    for d in &dumps {
        if until.is_some_and(|u| d.frame > u) {
            break;
        }
        while game.frame < d.frame {
            if !triggered {
                game.step_triggers();
            }
            let commands = cursor.take(&batches, game.frame).unwrap_or(&[]);
            game.step_frame_objects(commands);
            triggered = false;
        }
        if d.boundary == "frame_end" && !triggered {
            game.step_triggers();
            triggered = true;
        }
        let dump = Dump::load(&cap.stem(d)).expect("dump loads");
        let snap = Snapshot::read(&dump).expect("dump decodes");
        let tiles = DumpTiles::read(&dump, setup.map.width, setup.map.height).expect("tiles");
        let mut c = compare(&game, &snap, &tiles);
        paths::compare(&mut c, &game, &snap, &dump).expect("paths decode");
        let gd = game_draws.advance(snap.rng_seed);
        let od = our_draws.advance(game.rng.seed());
        let mut failing = Vec::new();
        if gd.is_none() || gd != od {
            failing.push("draws".to_string());
        }
        for (class, diffs) in c.by_class() {
            if !KNOWN_GAPS.iter().any(|&(cl, _)| cl == class) {
                failing.push(format!("{class} ({})", diffs.len()));
            }
        }
        if let Some(slot) = watch {
            watch_unit(log, &game, &snap, slot, d.frame);
        }
        let inexact = game.inexact();
        say!(
            log,
            "f{:5} {:9} draws game {gd:?} engine {od:?}{}{}",
            d.frame,
            d.boundary,
            if inexact.is_some() { " [inexact]" } else { "" },
            if failing.is_empty() {
                String::new()
            } else {
                format!(" FAIL {}", failing.join(", "))
            }
        );
        if let Some(e) = inexact
            && out.inexact.is_none()
        {
            let s = format!(
                "frame {}: {:?} ({} departures by frame {})",
                e.frame,
                e.reason,
                game.inexact_count(),
                d.frame
            );
            say!(log, "    first inexact: {s}");
            out.inexact = Some(s);
        }
        if failing.is_empty() {
            if out.first_diff.is_none() && inexact.is_none() {
                out.matched_through = Some(d.frame);
            }
            continue;
        }
        for (class, diffs) in c.by_class() {
            if KNOWN_GAPS.iter().any(|&(cl, _)| cl == class) {
                continue;
            }
            for x in diffs.iter().take(4) {
                let cut = |s: &str| s.chars().take(200).collect::<String>();
                say!(
                    log,
                    "    {class} {}: game {}, engine {}",
                    x.object,
                    cut(&x.expected),
                    cut(&x.actual)
                );
            }
        }
        if out.first_diff.is_none() {
            out.first_diff = Some(format!(
                "f{} {}: {}",
                d.frame,
                d.boundary,
                failing.join(", ")
            ));
        } else {
            after_diff += 1;
        }
        if !all && after_diff >= AFTER_FIRST_DIFF {
            break;
        }
    }
    say!(
        log,
        "{name}: matched through {:?}; first difference {:?}; first inexact {:?}",
        out.matched_through,
        out.first_diff,
        out.inexact
    );
    Some(out)
}

#[test]
fn replays_equal_the_real_game_up_to_the_frontier() {
    let only = std::env::var("BROODLING_CAPTURE").ok();
    let mut caps = discover(&oracle_dir());
    caps.retain(|c| only.as_ref().is_none_or(|n| *n == c.name));
    // Weighted by the frame a run can reach: the longest replays start first.
    let results = common::par_map(
        &caps,
        |c| c.dump_names().last().map_or(0, |d| d.frame as usize),
        |c| {
            let mut log = String::new();
            let out = common::guarded(|| run(c, &mut log));
            (out, log)
        },
    );
    let mut unexpected = Vec::new();
    for (cap, (out, log)) in caps.iter().zip(results) {
        print!("{log}");
        let frontier = FRONTIERS.iter().find(|(n, _)| *n == cap.name);
        let out = match out {
            Ok(Some(out)) => out,
            Ok(None) => continue,
            Err(e) if frontier.is_some() => {
                unexpected.push(format!("{}: {e}", cap.name));
                continue;
            }
            Err(e) => {
                println!("{}: not enrolled, so not held to the test: {e}", cap.name);
                continue;
            }
        };
        if let Some(&(_, frontier)) = frontier {
            let reached = out.matched_through.unwrap_or(0);
            if reached < frontier {
                unexpected.push(format!(
                    "{}: matched only through frame {reached}, frontier {frontier}",
                    cap.name
                ));
            }
        }
    }
    assert!(unexpected.is_empty(), "{}", unexpected.join("\n"));
}
