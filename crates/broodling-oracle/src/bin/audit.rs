//! `audit <capture folder> [--stop-after <dumps>] [--log]`: plays a capture's replay in the
//! engine from its start and compares it with the real game at every dump, `init` and the early
//! steps included (`broodling_oracle::replay`, the comparison `tests/replay_run.rs` makes).
//!
//! Prints the dump frame the engine matches through, the first differing dump with its classes
//! and a few of its differences, how many dumps differ and whether the last one is equal again,
//! and the engine's first departure from the exact contract, then the map's terrain (tile
//! flags, region table, contours) against the `init` and static dumps, which the state
//! comparison does not hold; a terrain difference is a difference at frame 0. `--log` also
//! prints every dump's line, `--stop-after` stops that many dumps after the first difference.
//! The last line is `result <outcome>` and `key=value` fields, for scripts (`tools/audit.ps1`);
//! the outcome is `matched` (every dump equal, the run exact and the terrain equal),
//! `diverged` (a dump or the terrain differs while the run is still exact), `unbuilt` (the
//! engine marked the run inexact before any dump differed, as for a case it does not
//! implement, non-stock data, an exhausted pool or a read of freed memory),
//! `noterrain` (every dump equal, but the capture has no `init` and static dump to check the
//! terrain against), `error` (the terrain check failed) or `empty`.
//! The exit code is 0 for `matched`, 2 when the run itself fails (a bare `result error`) and 1
//! for every other outcome.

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
        logic: None,
    };
    let mut log = String::new();
    let run = replay::run(&cap, &opts, &mut log, &mut |_, _, _, _| {});
    if show_log {
        print!("{log}");
    }
    let Some(out) = run? else {
        // Nothing compared, or the engine does not start the game (which the log says). The
        // terrain is the map's alone, so it is still checked.
        print!("{log}");
        // The engine built no game, so the map's terrain is built on its own.
        println!("terrain at init: built from the map alone, the engine does not start the game");
        let terrain = match terrain_differences(&cap, None) {
            None => "-",
            Some(Err(_)) => "error",
            Some(Ok(d)) if d.is_empty() => "equal",
            Some(Ok(d)) => {
                for (_, line) in &d {
                    println!("    {line}");
                }
                "differs"
            }
        };
        println!("terrain at init: {terrain}");
        println!("result empty terrain={terrain}");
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
    let terrain = terrain_differences(&cap, out.terrain.as_deref());
    let (terrain_field, terrain_classes) = match &terrain {
        None => {
            println!("terrain at init: not captured");
            ("-", Vec::new())
        }
        Some(Err(e)) => {
            println!("terrain at init: {e}");
            ("error", Vec::new())
        }
        Some(Ok(d)) if d.is_empty() => {
            println!("terrain at init: equal (tile flags, regions, contours)");
            ("equal", Vec::new())
        }
        Some(Ok(d)) => {
            println!("terrain at init: differs");
            for (_, line) in d {
                println!("    {line}");
            }
            let mut classes: Vec<&str> = d.iter().map(|(c, _)| *c).collect();
            classes.dedup();
            ("differs", classes)
        }
    };
    // Terrain is fixed from the start, so a difference there is a difference at frame 0
    // whatever the run did.
    let outcome = match &out.first_diff {
        _ if terrain_field == "error" => "error",
        _ if !terrain_classes.is_empty() => "diverged",
        Some(_) if out.exact_at_first_diff => "diverged",
        Some(_) => "unbuilt",
        None if out.inexact.is_some() => "unbuilt",
        // Every dump equal, but the terrain was not checked: no init or static dump.
        None if terrain_field == "-" => "noterrain",
        None => "matched",
    };
    let mut classes: Vec<&str> = terrain_classes;
    classes.extend(out.first_diff.as_ref().map_or(Vec::new(), |d| {
        d.failing
            .iter()
            .map(|f| f.split(" (").next().unwrap_or(f))
            .collect()
    }));
    let first_diff = if classes.len() > out.first_diff.as_ref().map_or(0, |d| d.failing.len()) {
        Some(0)
    } else {
        out.first_diff.as_ref().map(|d| d.frame)
    };
    let matched_through = if first_diff == Some(0) {
        None
    } else {
        out.matched_through
    };
    let opt = |v: Option<u32>| v.map_or("-".to_string(), |f| f.to_string());
    println!(
        "result {outcome} matched_through={} first_diff={} classes={} inexact_frame={} \
         dumps={} differing={} last={last} last_equal={last_equal} frames={} \
         terrain={terrain_field}",
        opt(matched_through),
        opt(first_diff),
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

/// The map's terrain against the capture's `init` and static dumps (`broodling_oracle::terrain`:
/// tile flags, the region table and the contours), which the state comparison does not hold.
/// The started game's own terrain (`ours`) is checked; with no game, the map's terrain is
/// built on its own. `None` when the capture has no such dumps; each difference with its class.
fn terrain_differences(
    cap: &Capture,
    ours: Option<&broodling_core::terrain::Terrain>,
) -> Option<Result<Vec<(&'static str, String)>, String>> {
    let has = |stem: &str| cap.dumps.join(format!("{stem}.bin")).is_file();
    if !has("state-f000000-s000000-b0-init") || !has("static-f000000-s000000-b0-init") {
        return None;
    }
    Some(
        match ours {
            Some(t) => broodling_oracle::terrain::check_terrain(&cap.dumps, t),
            None => broodling_oracle::terrain::check(&cap.dumps, &cap.replay),
        }
        .map(|c| {
            [
                ("terrain.tiles", &c.tiles),
                ("terrain.regions", &c.regions),
                ("terrain.contours", &c.contours),
            ]
            .into_iter()
            .flat_map(|(class, m)| m.lines.iter().map(move |l| (class, l.clone())))
            .collect()
        }),
    )
}
