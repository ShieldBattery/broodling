//! `broodling`: plays replays headless.
//!
//! - `broodling bench [<replay>...]`: plays each replay to its end (every game under
//!   `testdata/games` when none is named) and prints a table: frames, wall time, steps per second,
//!   microseconds per step (mean, 99th percentile, the mean of the worst 1%, the worst), the heap
//!   a started game holds (with its replay's commands) and the peak heap while it plays. Build
//!   with `--release`.
//! - `broodling soak <dir>`: every replay under `dir` loaded, started and played to its end with
//!   no oracle, in parallel, each guarded; prints counts by outcome, the reasons runs leave the
//!   contract ranked, every distinct panic and the throughput, naming replays only by their
//!   stable index (`manifest.rs`). Build with `--profile soak` to also catch overflows.
//! - `broodling corpus <dir>`: every replay under `dir` by its soak index, whether the soak starts
//!   it, its playback mode, format, build and frames, for the audit runner (`corpus.rs`).
//! - `broodling digests <dir> [--threads <n>]`: every replay under `dir` by its soak index, played
//!   to its end with the state digest every 500 frames and at the last, for comparing two engine
//!   commits over a corpus (`digests.rs`, `tools/digests.ps1`).
//! - `broodling scenario-digests [--out <file>]`: every scenario under `scenarios/` built from
//!   its text and the maps in `BROODLING_MAPS` (a standard install's by default) and played to
//!   its end, with the state digest every 25 frames and at the last, headed as the checked-in
//!   `scenarios/digests.tsv` (`scenario_digests.rs`); to the file named, else to standard output.
//! - `broodling game-digests [--out <file>]`: every game under `testdata/games` played to its end
//!   in each mode it has (`sb`, `stock`), with the state digest every 500 frames and at the last,
//!   headed as the checked-in `testdata/games/digests.tsv` (`game_digests.rs`); to the file named,
//!   else to standard output.
//! - `broodling fixes <dir>`: the replays under `dir` whose game ShieldBattery's logic fixes
//!   change, found by playing each twice in the engine (`fixes.rs`).
//! - `broodling profile <replay>`: where one replay's time goes without a profiler: the object
//!   step against the trigger step, a least-squares fit of the step time to the live units,
//!   bullets and commands of each frame, and the slowest frames with those counts. Both take
//!   each step's least time over `BROODLING_BENCH_RUNS` plays (default 3).
//! - `broodling sizes [<replay>]`: the size of the main records and of `Game`, and the heap a
//!   game holds at the legacy and the extended pool limits.
//! - `broodling events <replay or dir>... [--out <dir>] [--every <frames>] [--units] [--detail]
//!   [--keep <filter>|all]... [--drop <filter>]... [--all] [--build-order]`: each replay's
//!   events, build order, a
//!   summary per player every `--every` frames and with `--units` every unit's state, as a
//!   stream of records in `<out>/<file stem>.events.pb`, leaving out what each filter not kept
//!   names; with `--build-order` only the build order (`events.rs`, `docs/events.md`).

use broodling_cli::count_alloc::{self, Counting};
use broodling_cli::{ReplayFile, Session, games, workers};
use broodling_core::Game;
use broodling_core::limits::PoolLimits;
use std::path::PathBuf;
use std::time::Instant;

#[global_allocator]
static ALLOC: Counting = Counting;

const USAGE: &str = "usage: broodling bench [<replay>...] | broodling sizes [<replay>] \
                     | broodling profile <replay> | broodling soak <dir> | broodling fixes <dir> \
                     | broodling corpus <dir> | broodling digests <dir> [--threads <n>] \
                     | broodling scenario-digests [--out <file>] \
                     | broodling game-digests [--out <file>] \
                     | broodling anonymize <replay> <out> \
                     | broodling events <replay or dir>... [--out <dir>] \
                     [--every <frames>] [--units] [--detail] [--keep <filter>|all]... \
                     [--drop <filter>]... [--all] \
                     [--build-order]";

fn main() {
    let mut args = std::env::args().skip(1);
    let cmd = args.next();
    let rest: Vec<String> = args.collect();
    let replays = || -> Vec<ReplayFile> {
        if rest.is_empty() {
            games()
        } else {
            rest.iter()
                .map(|p| ReplayFile {
                    name: PathBuf::from(p)
                        .file_stem()
                        .map_or_else(|| p.clone(), |s| s.to_string_lossy().into_owned()),
                    path: PathBuf::from(p),
                })
                .collect()
        }
    };
    let result = match cmd.as_deref() {
        Some("bench") => {
            bench(&replays());
            Ok(())
        }
        Some("sizes") => sizes(replays().first()),
        Some("fixes") => match rest.first() {
            Some(dir) => {
                let workers = workers();
                print!(
                    "{}",
                    broodling_cli::fixes::fixes(std::path::Path::new(dir), workers)
                );
                Ok(())
            }
            None => Err(USAGE.to_string()),
        },
        Some("digests") => match rest.first() {
            Some(dir) => {
                // `--threads <n>` after the folder; every hardware thread by default.
                let workers = rest
                    .iter()
                    .position(|a| a == "--threads")
                    .and_then(|i| rest.get(i + 1))
                    .and_then(|n| n.parse().ok())
                    .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get()));
                print!(
                    "{}",
                    broodling_cli::digests::digests(std::path::Path::new(dir), workers)
                );
                Ok(())
            }
            None => Err(USAGE.to_string()),
        },
        Some("scenario-digests") => scenario_digests(&rest),
        Some("events") => broodling_cli::events::run(&rest).map(|text| print!("{text}")),
        Some("game-digests") => game_digests(&rest),
        // A replay without its players' names, chat and ids, to check in (`testdata/README.md`).
        Some("anonymize") => match (rest.first(), rest.get(1)) {
            (Some(input), Some(out)) => std::fs::read(input)
                .map_err(|e| e.to_string())
                .and_then(|file| broodling_scenario::anonymize::anonymize(&file))
                .and_then(|file| std::fs::write(out, file).map_err(|e| e.to_string()))
                .map_err(|e| format!("{input}: {e}")),
            _ => Err(USAGE.to_string()),
        },
        Some("corpus") => match rest.first() {
            Some(dir) => {
                let workers = std::thread::available_parallelism().map_or(1, |n| n.get());
                print!(
                    "{}",
                    broodling_cli::corpus::list(std::path::Path::new(dir), workers)
                );
                Ok(())
            }
            None => Err(USAGE.to_string()),
        },
        Some("soak") => match rest.first() {
            Some(dir) => {
                let workers = workers();
                print!(
                    "{}",
                    broodling_cli::soak::soak(std::path::Path::new(dir), workers)
                );
                Ok(())
            }
            None => Err(USAGE.to_string()),
        },
        Some("profile") => replays()
            .first()
            .ok_or_else(|| USAGE.to_string())
            .and_then(profile),
        _ => Err(USAGE.to_string()),
    };
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(2);
    }
}

fn mib(bytes: usize) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

/// One replay's timing.
struct Timing {
    frames: u32,
    wall: f64,
    mean_us: f64,
    p99_us: f64,
    worst_1pct_us: f64,
    max_us: f64,
    start_heap: usize,
    peak_heap: usize,
    exact_to: Option<u32>,
}

/// Plays per replay: each step's time is its least over the plays and the wall time the least,
/// which keeps out what other work on the machine adds (`BROODLING_BENCH_RUNS`, default 3).
fn runs() -> usize {
    std::env::var("BROODLING_BENCH_RUNS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(3)
        .max(1)
}

fn time_replay(r: &ReplayFile) -> Result<Timing, String> {
    let mut steps: Vec<u32> = Vec::new();
    let (mut wall, mut start_heap, mut peak_heap, mut exact_to, mut frames) =
        (f64::MAX, 0, 0, None, 0);
    for run in 0..runs() {
        let before = count_alloc::live();
        let mut s = Session::load(&r.path)?;
        start_heap = count_alloc::live().saturating_sub(before);
        if run == 0 {
            steps = vec![u32::MAX; s.frames as usize];
        }
        // The peak while playing; loading has transient buffers of its own.
        count_alloc::reset_peak();
        exact_to = None;
        let t0 = Instant::now();
        let mut i = 0;
        while !s.done() {
            let t = Instant::now();
            s.step();
            let ns = t.elapsed().as_nanos() as u32;
            if let Some(x) = steps.get_mut(i) {
                *x = (*x).min(ns);
            }
            i += 1;
            if exact_to.is_none()
                && let Some(e) = s.game.inexact()
            {
                exact_to = Some(e.frame);
            }
        }
        wall = wall.min(t0.elapsed().as_secs_f64());
        peak_heap = count_alloc::peak().saturating_sub(before);
        frames = s.game.frame;
        steps.truncate(i);
    }
    // A replay whose game ends before its first step has nothing to time.
    if steps.is_empty() {
        return Err("plays no step; skipped".into());
    }
    let n = steps.len();
    let mean_us = steps.iter().map(|&x| f64::from(x)).sum::<f64>() / n as f64 / 1000.0;
    steps.sort_unstable();
    let p99 = steps[(n * 99 / 100).min(n - 1)];
    let tail = &steps[(n * 99 / 100).min(n - 1)..];
    let worst = tail.iter().map(|&x| f64::from(x)).sum::<f64>() / tail.len() as f64;
    Ok(Timing {
        frames,
        wall,
        mean_us,
        p99_us: f64::from(p99) / 1000.0,
        worst_1pct_us: worst / 1000.0,
        max_us: f64::from(*steps.last().unwrap_or(&0)) / 1000.0,
        start_heap,
        peak_heap,
        exact_to,
    })
}

fn bench(replays: &[ReplayFile]) {
    println!(
        "| replay | frames | exact to | wall s | steps/s | µs/step mean | p99 | worst 1% | max | heap at start MiB | peak heap MiB |"
    );
    println!("|---|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|");
    let (mut frames, mut wall) = (0u64, 0f64);
    for r in replays {
        match time_replay(r) {
            Ok(t) => {
                frames += u64::from(t.frames);
                wall += t.wall;
                println!(
                    "| {} | {} | {} | {:.2} | {:.0} | {:.1} | {:.1} | {:.1} | {:.0} | {:.1} | {:.1} |",
                    r.name,
                    t.frames,
                    t.exact_to.map_or("end".to_string(), |f| format!("f{f}")),
                    t.wall,
                    f64::from(t.frames) / t.wall,
                    t.mean_us,
                    t.p99_us,
                    t.worst_1pct_us,
                    t.max_us,
                    mib(t.start_heap),
                    mib(t.peak_heap),
                );
            }
            Err(e) => println!("| {} | {e} |", r.name),
        }
    }
    println!(
        "| all | {frames} | | {wall:.2} | {:.0} | {:.1} | | | | | |",
        frames as f64 / wall,
        wall * 1e6 / frames as f64
    );
}

fn sizes(replay: Option<&ReplayFile>) -> Result<(), String> {
    use std::mem::size_of;
    println!("| record | bytes |");
    println!("|---|---:|");
    for (name, size) in [
        ("Unit", size_of::<broodling_core::unit::Unit>()),
        ("Bullet", size_of::<broodling_core::bullet::Bullet>()),
        ("Sprite", size_of::<broodling_core::sprite::Sprite>()),
        ("Image", size_of::<broodling_core::sprite::Image>()),
        ("PathRecord", size_of::<broodling_core::path::PathRecord>()),
        (
            "Link (per slot, per list a unit can be on)",
            size_of::<broodling_core::list::Link>(),
        ),
        ("Game (inline)", size_of::<Game>()),
    ] {
        println!("| {name} | {size} |");
    }
    let Some(r) = replay else {
        return Ok(());
    };
    let bytes = std::fs::read(&r.path).map_err(|e| e.to_string())?;
    let loaded = broodling_load::game_setup_from_replay(&bytes).map_err(|e| e.to_string())?;
    let mut setup = loaded.setup;
    let before = count_alloc::live();
    let terrain = broodling_core::terrain::Terrain::build(
        &broodling_core::terrain::MapTiles::from(&setup.map),
    )
    .map_err(|e| e.to_string())?;
    let terrain_heap = count_alloc::live() - before;
    drop(terrain);
    println!();
    println!(
        "{} ({}x{} tiles): terrain {:.2} MiB, shared by every game on the map",
        r.name,
        setup.map.width,
        setup.map.height,
        mib(terrain_heap)
    );
    println!();
    println!("| limits | game heap MiB (with its terrain) | without terrain |");
    println!("|---|---:|---:|");
    for (name, limits) in [
        ("legacy", PoolLimits::LEGACY),
        ("extended", PoolLimits::EXTENDED),
    ] {
        setup.limits = limits;
        let before = count_alloc::live();
        let game = Game::start(&setup).map_err(|e| e.to_string())?;
        let heap = count_alloc::live() - before;
        drop(game);
        println!(
            "| {name} | {:.2} | {:.2} |",
            mib(heap),
            mib(heap.saturating_sub(terrain_heap))
        );
    }
    Ok(())
}

/// One frame of a profiled play.
struct Frame {
    frame: u32,
    objects: u64,
    triggers: u64,
    units: usize,
    bullets: usize,
    commands: usize,
}

fn profile(r: &ReplayFile) -> Result<(), String> {
    let mut frames: Vec<Frame> = Vec::new();
    for run in 0..runs() {
        let mut s = Session::load(&r.path)?;
        let mut i = 0;
        while !s.done() {
            let frame = s.game.frame;
            let (commands, objects, triggers) = s.step_timed();
            let u = &s.game.units;
            let f = Frame {
                frame,
                objects,
                triggers,
                units: u.active.len(&u.links) + u.hidden.len(&u.links),
                bullets: s.game.bullets.count as usize,
                commands,
            };
            if run == 0 {
                frames.push(f);
            } else if let Some(m) = frames.get_mut(i) {
                m.objects = m.objects.min(f.objects);
                m.triggers = m.triggers.min(f.triggers);
            }
            i += 1;
        }
    }
    let n = frames.len() as f64;
    let total: u64 = frames.iter().map(|f| f.objects + f.triggers).sum();
    let trig: u64 = frames.iter().map(|f| f.triggers).sum();
    println!(
        "{}: {} frames, {:.1} µs/step: object step {:.1}, trigger step {:.2}",
        r.name,
        frames.len(),
        total as f64 / n / 1000.0,
        (total - trig) as f64 / n / 1000.0,
        trig as f64 / n / 1000.0
    );
    // Least squares: time = a + b·units + c·bullets + d·commands, by the normal equations.
    let rows: Vec<[f64; 4]> = frames
        .iter()
        .map(|f| [1.0, f.units as f64, f.bullets as f64, f.commands as f64])
        .collect();
    let y: Vec<f64> = frames.iter().map(|f| f.objects as f64 / 1000.0).collect();
    let mut a = [[0.0f64; 5]; 4];
    for (x, &v) in rows.iter().zip(&y) {
        for i in 0..4 {
            for j in 0..4 {
                a[i][j] += x[i] * x[j];
            }
            a[i][4] += x[i] * v;
        }
    }
    for i in 0..4 {
        let p = (i..4)
            .max_by(|&p, &q| a[p][i].abs().total_cmp(&a[q][i].abs()))
            .unwrap_or(i);
        a.swap(i, p);
        for k in 0..4 {
            if k != i && a[i][i] != 0.0 {
                let f = a[k][i] / a[i][i];
                for j in i..5 {
                    a[k][j] -= f * a[i][j];
                }
            }
        }
    }
    let c: Vec<f64> = (0..4)
        .map(|i| {
            if a[i][i] == 0.0 {
                0.0
            } else {
                a[i][4] / a[i][i]
            }
        })
        .collect();
    let mean = |g: fn(&Frame) -> usize| frames.iter().map(|f| g(f) as f64).sum::<f64>() / n;
    println!(
        "object step ≈ {:.1} µs + {:.3} µs per unit + {:.3} per bullet + {:.2} per command \
         (means: {:.0} units, {:.1} bullets, {:.2} commands)",
        c[0],
        c[1],
        c[2],
        c[3],
        mean(|f| f.units),
        mean(|f| f.bullets),
        mean(|f| f.commands)
    );
    let mut slow: Vec<&Frame> = frames.iter().collect();
    slow.sort_by_key(|f| std::cmp::Reverse(f.objects + f.triggers));
    println!("| frame | µs | units | bullets | commands |");
    println!("|---:|---:|---:|---:|---:|");
    for f in slow.iter().take(12) {
        println!(
            "| {} | {:.0} | {} | {} | {} |",
            f.frame,
            (f.objects + f.triggers) as f64 / 1000.0,
            f.units,
            f.bullets,
            f.commands
        );
    }
    let with: Vec<&Frame> = frames.iter().filter(|f| f.commands > 0).collect();
    let without = frames.len() - with.len();
    let sum = |v: &mut dyn Iterator<Item = &Frame>| v.map(|f| f.objects).sum::<u64>() as f64;
    println!(
        "frames with commands: {} at {:.1} µs; without: {} at {:.1} µs",
        with.len(),
        sum(&mut with.iter().copied()) / with.len().max(1) as f64 / 1000.0,
        without,
        sum(&mut frames.iter().filter(|f| f.commands == 0)) / without.max(1) as f64 / 1000.0
    );
    Ok(())
}

/// `broodling scenario-digests [--out <file>]`.
fn scenario_digests(rest: &[String]) -> Result<(), String> {
    use broodling_cli::scenario_digests::{header, listing, maps_folder};
    let out = match rest {
        [] => None,
        [flag, file] if flag == "--out" => Some(file),
        _ => return Err(USAGE.to_string()),
    };
    let scenarios = broodling_cli::repo().join("scenarios");
    let listed = listing(&scenarios, &maps_folder(), workers()).map_err(|e| e.to_string())?;
    let text = header() + &listed;
    match out {
        Some(file) => std::fs::write(file, text).map_err(|e| format!("{file}: {e}")),
        None => {
            print!("{text}");
            Ok(())
        }
    }
}

/// `broodling game-digests [--out <file>]`.
fn game_digests(rest: &[String]) -> Result<(), String> {
    use broodling_cli::game_digests::{games_folder, header, listing};
    let out = match rest {
        [] => None,
        [flag, file] if flag == "--out" => Some(file),
        _ => return Err(USAGE.to_string()),
    };
    let listed = listing(&games_folder(), u32::MAX, workers())?;
    let text = header() + &listed;
    match out {
        Some(file) => std::fs::write(file, text).map_err(|e| format!("{file}: {e}")),
        None => {
            print!("{text}");
            Ok(())
        }
    }
}
