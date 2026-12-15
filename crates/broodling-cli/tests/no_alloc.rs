//! The core does not allocate while stepping (`AGENTS.md`): every game under `testdata/games`
//! is started (allocation allowed) and then played to its end with a counting allocator armed
//! around each `step_frame`. Any allocation, reallocation or free fails the test.
//!
//! A replay is checked while the game is exact: a step that marks the run inexact
//! (`Game::inexact`) is not held to the rule, nor is anything after it. The test prints per
//! replay the frames checked and where checking stopped, and for each replay that allocated, the
//! first frame that did with the backtrace of its first call (found by playing it again; build
//! with `CARGO_PROFILE_RELEASE_DEBUG=line-tables-only` to symbolize it). `BROODLING_REPLAY=<name>`
//! (a file stem) checks one game. A game that does not load or start fails. A debug build plays
//! the first 2000 frames of each (`check_frames`).

use broodling_cli::count_alloc::{self, Counting};
use broodling_cli::{ReplayFile, Session, check_frames, games_to_check};

#[global_allocator]
static ALLOC: Counting = Counting;

/// What playing one replay found.
struct Found {
    name: String,
    checked: u32,
    /// Where checking stopped and why.
    end: String,
    /// `(frame, calls)` for each step that allocated, the counter as it was before the step.
    steps: Vec<(u32, u64)>,
    trace: Option<String>,
    /// Why the game was not played, if it was not.
    refused: Option<String>,
}

fn check(r: &ReplayFile) -> Found {
    let mut found = Found {
        name: r.name.clone(),
        checked: 0,
        end: String::new(),
        steps: Vec::new(),
        trace: None,
        refused: None,
    };
    let mut s = match Session::load(&r.path) {
        Ok(s) => s,
        Err(e) => {
            found.end = format!("nothing: refused: {e}");
            found.refused = Some(e);
            return found;
        }
    };
    // Played from a copy, as a snapshot, a fork or the relay's restore would be: a copy must keep
    // every reserve the started game made (the scratch buffers lost theirs once, found by the
    // `play_commands` fuzz target).
    s.game = s.game.copy_buffer();
    found.end = if check_frames() < s.frames {
        format!("frame {} (a debug build's limit)", check_frames())
    } else {
        format!("its end, frame {}", s.frames)
    };
    while !s.done() && s.game.frame < check_frames() {
        if let Some(e) = s.game.inexact() {
            found.end = format!("frame {}, inexact: {:?}", e.frame, e.reason);
            break;
        }
        let frame = s.game.frame;
        count_alloc::arm();
        s.step();
        let calls = count_alloc::disarm();
        if s.game.inexact().is_some() {
            continue;
        }
        found.checked += 1;
        if calls > 0 {
            found.steps.push((frame, calls));
        }
    }
    if let Some(&(first, _)) = found.steps.first() {
        found.trace = trace_at(r, first);
    }
    found
}

/// Play `r` again up to `frame` and trace the first allocator call of that step.
fn trace_at(r: &ReplayFile, frame: u32) -> Option<String> {
    let mut s = Session::load(&r.path).ok()?;
    s.game = s.game.copy_buffer();
    while s.game.frame < frame {
        s.step();
    }
    count_alloc::arm_tracing();
    s.step();
    count_alloc::disarm();
    count_alloc::take_trace()
}

/// The frames of a backtrace inside this workspace's crates, the allocator's own left out.
fn our_frames(trace: &str) -> String {
    trace
        .lines()
        .filter(|l| l.contains("broodling") && !l.contains("count_alloc"))
        .take(16)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn stepping_never_allocates() {
    let replays = games_to_check();
    // One thread per replay: the allocator counts per thread.
    let found: Vec<Found> = std::thread::scope(|s| {
        let handles: Vec<_> = replays.iter().map(|r| s.spawn(|| check(r))).collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("a replay's thread panicked"))
            .collect()
    });
    let mut failing = Vec::new();
    for f in &found {
        println!(
            "{}: {} steps checked, to {}; {} allocated",
            f.name,
            f.checked,
            f.end,
            f.steps.len()
        );
        if let Some(&(frame, calls)) = f.steps.first() {
            println!("    first at frame {frame} ({calls} calls)");
            if let Some(t) = &f.trace {
                println!("{}", our_frames(t));
            }
            failing.push(f.name.clone());
        }
        if f.refused.is_some() {
            failing.push(f.name.clone());
        }
    }
    assert!(
        failing.is_empty(),
        "allocated while stepping: {}",
        failing.join(", ")
    );
}
