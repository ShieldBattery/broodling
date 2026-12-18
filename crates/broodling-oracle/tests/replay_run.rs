//! Whole replays against the real game: each capture with dumps past the early steps is played
//! from `Game::start` with the replay's commands, and compared at every dump in order (after the
//! object step for `objects`, after the trigger step for `frame_end`). Prints per dump the draw
//! counts from the seed for the game and the engine and the failing classes, then the first frame
//! the run was flagged inexact (with the reason) and the first dump that differs. Built with the
//! `captures` feature only; run with `--release --features captures -- --nocapture`. It fails
//! when no capture is on disk. The run itself is `broodling_oracle::replay`, which the `audit`
//! binary shares.
//!
//! [`FRONTIERS`] (`tests/common/frontiers.rs`) holds, per capture, the last dump frame that must
//! match with no inexactness. It only ever moves forward. Its captures that are not on disk are
//! named in a notice, and the test fails when none is. The run stops a few dumps after the first
//! difference unless `BROODLING_ALL=1` is set; `BROODLING_UNTIL=<frame>` stops it at a frame, and
//! `BROODLING_CAPTURE=<name>` runs one capture. A capture without a frontier is run and printed
//! (a panic included) but cannot fail the test. Captures run in parallel, each printed whole in
//! name order (`BROODLING_TEST_THREADS` sets the workers).

#[macro_use]
mod common;

use broodling_core::Game;
use broodling_oracle::captures::Capture;
use broodling_oracle::replay::{self, Options, Outcome};
use broodling_oracle::snapshot::Snapshot;
use common::frontiers::FRONTIERS;

/// Dumps compared after the first differing one, unless `BROODLING_ALL` is set.
const AFTER_FIRST_DIFF: usize = 2;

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
        game.unit_order_timer(broodling_core::list::Slot::new(slot)),
        game.unit_order_wait(broodling_core::list::Slot::new(slot)),
        u.order_target,
        queue,
        u.flingy.position
    );
}

fn run(cap: &Capture, log: &mut String) -> Result<Option<Outcome>, String> {
    let opts = Options {
        early: false,
        after_first_diff: if std::env::var_os("BROODLING_ALL").is_some() {
            None
        } else {
            Some(AFTER_FIRST_DIFF)
        },
        until: std::env::var("BROODLING_UNTIL")
            .ok()
            .and_then(|s| s.parse().ok()),
        logic: None,
    };
    let watch: Option<usize> = std::env::var("BROODLING_WATCH")
        .ok()
        .and_then(|s| s.parse().ok());
    replay::run(cap, &opts, log, &mut |log, game, snap, frame| {
        if let Some(slot) = watch {
            watch_unit(log, game, snap, slot, frame);
        }
    })
}

#[test]
fn replays_equal_the_real_game_up_to_the_frontier() {
    let caps = common::discover_all();
    common::table_on_disk(
        "FRONTIERS",
        FRONTIERS.iter().map(|(n, _)| *n),
        caps.iter().map(|c| c.name.as_str()),
    );
    let caps = common::chosen(caps, "BROODLING_CAPTURE");
    // Weighted by the frame a run can reach: the longest replays start first.
    let results = common::par_map(
        &caps,
        |c| c.dump_names().last().map_or(0, |d| d.frame as usize),
        |c| {
            let mut log = String::new();
            let out = common::guarded(|| run(c, &mut log)).and_then(|r| r);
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
