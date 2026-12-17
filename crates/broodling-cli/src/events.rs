//! `broodling events`: a replay's event stream and state snapshots, written as tables
//! (`docs/events.md`).
//!
//! `broodling events <replay or dir>... [--out <dir>] [--format jsonl|csv|parquet]
//! [--every <frames>] [--units] [--detail] [--build-order] [--threads <n>]`
//!
//! Each replay goes to `<out>/<file stem>/` (`events` by default): the `game` table, the event
//! stream, the build order and a summary per player every `--every` frames (24 by default,
//! about a second at Fastest) and at the last frame. `--units` adds a row per unit at each
//! summary, `--detail` the noisy events (`EventOptions::detail`). `--build-order` writes only the
//! `game` table and the build order. A folder stands for every replay under it.

use crate::soak::replays_under;
use crate::{ReplayFile, Session};
use broodling_core::events::EventOptions;
use broodling_events::{Format, GameInfo, Output, PlayerInfo};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// What to write.
#[derive(Clone, Debug)]
pub struct Options {
    pub out: PathBuf,
    pub format: Format,
    pub every: u32,
    pub units: bool,
    pub detail: bool,
    /// Only the `game` table and the build order.
    pub build_order: bool,
    pub threads: usize,
}

/// The replays named and the options, from the command's arguments.
pub fn parse(args: &[String]) -> Result<(Vec<ReplayFile>, Options), String> {
    let mut opts = Options {
        out: PathBuf::from("events"),
        format: Format::JsonLines,
        every: 24,
        units: false,
        detail: false,
        build_order: false,
        threads: crate::workers(),
    };
    let mut replays = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--out" => opts.out = PathBuf::from(value()?),
            "--format" => {
                opts.format = match value()?.as_str() {
                    "jsonl" | "json" => Format::JsonLines,
                    "csv" => Format::Csv,
                    "parquet" => Format::Parquet,
                    f => return Err(format!("unknown format {f}: jsonl, csv or parquet")),
                }
            }
            "--every" => {
                opts.every = value()?
                    .parse()
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or("--every needs a positive number of frames")?;
            }
            "--threads" => {
                opts.threads = value()?
                    .parse()
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or("--threads needs a positive number")?;
            }
            "--units" => opts.units = true,
            "--detail" => opts.detail = true,
            "--build-order" => opts.build_order = true,
            path => {
                let p = Path::new(path);
                if p.is_dir() {
                    // By file name rather than the soak's index.
                    replays.extend(replays_under(p).into_iter().map(|r| {
                        ReplayFile {
                            name: r
                                .path
                                .file_stem()
                                .map_or(r.name, |s| s.to_string_lossy().into_owned()),
                            path: r.path,
                        }
                    }));
                } else {
                    let name = p
                        .file_stem()
                        .map_or_else(|| path.to_string(), |s| s.to_string_lossy().into_owned());
                    replays.push(ReplayFile {
                        name,
                        path: p.to_path_buf(),
                    });
                }
            }
        }
    }
    if replays.is_empty() {
        return Err("name a replay or a folder of replays".to_string());
    }
    if opts.build_order && (opts.units || opts.detail) {
        return Err("--build-order writes only the build order: drop --units and --detail".into());
    }
    // Replays of one name in different folders each get their own output folder.
    let mut seen = std::collections::BTreeMap::<String, usize>::new();
    for r in &mut replays {
        let n = seen.entry(r.name.clone()).or_default();
        *n += 1;
        if *n > 1 {
            r.name = format!("{}-{n}", r.name);
        }
    }
    Ok((replays, opts))
}

/// The replay header's player slots.
fn game_info(loaded: &broodling_load::LoadedReplay) -> GameInfo {
    let r = &loaded.replay;
    let players = r
        .slots()
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.is_empty())
        .map(|(i, p)| PlayerInfo {
            player: i as u8,
            name: p.name.clone(),
            race: format!("{:?}", p.race),
            team: p.team,
            kind: if p.is_observer() {
                "Observer".to_string()
            } else {
                format!("{:?}", p.player_type)
            },
        })
        .collect();
    GameInfo {
        map: r.map_name().to_string(),
        title: r.game_title().to_string(),
        frames: loaded.frames,
        players,
    }
}

/// Play one replay and write its tables into `dir`. Returns a line about it.
pub fn write_replay(path: &Path, dir: &Path, opts: &Options) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut loaded = broodling_load::game_setup_from_replay(&bytes).map_err(|e| e.to_string())?;
    let info = game_info(&loaded);
    let batches = loaded
        .commands(loaded.setup.dispatch)
        .map_err(|e| e.to_string())?;
    let mut s = Session::start(loaded.setup, batches, loaded.frames)?;
    s.game.enable_events(EventOptions {
        detail: opts.detail,
    });
    let io = |e: std::io::Error| format!("{}: {e}", dir.display());
    let mut out = Output::create(dir, opts.format, !opts.build_order).map_err(io)?;
    out.game(&info).map_err(io)?;
    let mut events = 0u64;
    loop {
        for r in s.game.drain_events() {
            events += 1;
            out.event(&r).map_err(io)?;
        }
        let done = s.done();
        if !opts.build_order && (s.game.frame % opts.every == 0 || done) {
            out.snapshot(&s.game, opts.units).map_err(io)?;
        }
        if done {
            break;
        }
        s.step();
    }
    let items = out.build_order_len();
    out.finish().map_err(io)?;
    let inexact = s.game.inexact().map_or(String::new(), |i| {
        format!(", inexact from frame {}", i.frame)
    });
    let what = if opts.build_order {
        format!("{items} build order items")
    } else {
        format!("{events} events, {items} build order items")
    };
    Ok(format!(
        "{}: {} frames, {what}{inexact}",
        dir.display(),
        s.game.frame
    ))
}

/// Every replay named, in parallel; a line for each, in name order.
pub fn run(args: &[String]) -> Result<String, String> {
    let (replays, opts) = parse(args)?;
    let next = AtomicUsize::new(0);
    let lines: Mutex<Vec<(usize, String)>> = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..opts.threads.min(replays.len()) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(r) = replays.get(i) else {
                        break;
                    };
                    let dir = opts.out.join(&r.name);
                    let line = write_replay(&r.path, &dir, &opts)
                        .unwrap_or_else(|e| format!("{}: {e}", r.name));
                    if let Ok(mut l) = lines.lock() {
                        l.push((i, line));
                    }
                }
            });
        }
    });
    let mut lines = lines.into_inner().map_err(|e| e.to_string())?;
    lines.sort();
    Ok(lines.into_iter().map(|(_, l)| l + "\n").collect())
}
