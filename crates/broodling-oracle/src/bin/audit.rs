//! `audit <capture folder> [--stop-after <dumps>] [--log]`: plays a capture's replay in the
//! engine from its start and compares it with the real game at every dump, `init` and the early
//! steps included (`broodling_oracle::replay`, the comparison `tests/replay_run.rs` makes).
//!
//! Prints the dump frame the engine matches through, the first differing dump with its classes
//! and a few of its differences, how many dumps differ and whether the last one is equal again,
//! and the engine's first departure from the exact contract. `--log` also prints every dump's
//! line, `--stop-after` stops that many dumps after the first difference. The last line is
//! `result <outcome>` and `key=value` fields, for scripts (`tools/audit.ps1`); the outcome is
//! `matched` (every dump equal, the run exact), `diverged` (a dump differs while the run is
//! still exact), `unbuilt` (the run left the contract, reaching a path the engine does not build
//! yet, before any dump differed) or `empty`.
//! The exit code is 0 for `matched`, 1 for `diverged` or `unbuilt`, 2 for an error.

use broodling_oracle::captures::{Capture, PlaybackMode};
use broodling_oracle::replay::{self, Options};
use std::path::PathBuf;

const USAGE: &str = "usage: audit <capture folder> [--stop-after <dumps>] [--log]";

fn main() {
    match audit() {
        Ok(matched) => std::process::exit(if matched { 0 } else { 1 }),
        Err(e) => {
            eprintln!("{e}");
            println!("result error");
            std::process::exit(2);
        }
    }
}

fn audit() -> Result<bool, String> {
    let mut dir: Option<PathBuf> = None;
    let mut stop_after = None;
    let mut show_log = false;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--stop-after" => {
                let n = args.next().and_then(|n| n.parse().ok());
                stop_after = Some(n.ok_or(USAGE)?);
            }
            "--log" => show_log = true,
            _ if dir.is_none() => dir = Some(a.into()),
            _ => return Err(USAGE.into()),
        }
    }
    let dir = dir.ok_or(USAGE)?;
    let cap = Capture::open(&dir)
        .ok_or_else(|| format!("{}: no capture (one replay and dumps)", dir.display()))?;
    let opts = Options {
        early: true,
        after_first_diff: stop_after,
        until: None,
        known_gaps: &[],
    };
    let mut log = String::new();
    let run = replay::run(&cap, &opts, &mut log, &mut |_, _, _, _| {});
    if show_log {
        print!("{log}");
    }
    let Some(out) = run? else {
        // Nothing compared, or the engine does not start the game (which the log says).
        print!("{log}");
        println!("result empty");
        return Ok(false);
    };
    let mode = match cap.mode {
        PlaybackMode::Stock => "stock",
        PlaybackMode::ShieldBattery => "ShieldBattery",
    };
    let (last, last_equal) = out.last.unwrap_or((0, false));
    println!(
        "{}: {mode} playback, replay of {} frames, {} dumps compared to frame {last}",
        cap.name, out.replay_frames, out.compared
    );
    let through = out
        .matched_through
        .map_or("none".into(), |f| format!("f{f}"));
    println!("matched through: {through}");
    match &out.first_diff {
        None => println!("first difference: none"),
        Some(d) => {
            println!("first difference: {d}");
            for x in &d.examples {
                let cut = |s: &str| s.chars().take(160).collect::<String>();
                println!(
                    "    {} {}: game {}, engine {}",
                    x.class,
                    x.object,
                    cut(&x.expected),
                    cut(&x.actual)
                );
            }
            println!(
                "differing dumps: {} of {}; the last (f{last}) {}",
                out.differing,
                out.compared,
                if last_equal { "equal again" } else { "differs" }
            );
        }
    }
    println!(
        "inexact: {}",
        out.inexact
            .as_deref()
            .unwrap_or("none, the run stayed exact")
    );
    let outcome = match &out.first_diff {
        Some(_) if out.exact_at_first_diff => "diverged",
        Some(_) => "unbuilt",
        None if out.inexact.is_some() => "unbuilt",
        None => "matched",
    };
    let classes: Vec<&str> = out.first_diff.as_ref().map_or(Vec::new(), |d| {
        d.failing
            .iter()
            .map(|f| f.split(" (").next().unwrap_or(f))
            .collect()
    });
    let opt = |v: Option<u32>| v.map_or("-".to_string(), |f| f.to_string());
    println!(
        "result {outcome} matched_through={} first_diff={} classes={} inexact_frame={} \
         dumps={} differing={} last={last} last_equal={last_equal} frames={}",
        opt(out.matched_through),
        opt(out.first_diff.as_ref().map(|d| d.frame)),
        if classes.is_empty() {
            "-".to_string()
        } else {
            classes.join(";").replace(' ', "_")
        },
        opt(out.inexact_frame),
        out.compared,
        out.differing,
        out.replay_frames
    );
    Ok(outcome == "matched")
}
