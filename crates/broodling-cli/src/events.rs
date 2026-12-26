//! `broodling events`: a replay's events, state snapshots and build order, written as a stream of
//! records (`docs/events.md`).
//!
//! `broodling events <replay or dir>... [--out <dir>] [--every <frames>] [--units] [--detail]
//! [--keep <filter>|all]... [--drop <filter>]... [--all] [--build-order] [--threads <n>]`
//!
//! Each replay makes one file, `<out>/<file stem>.events.pb` (`events` by default): the header,
//! the events, the build order and a summary per player every `--every` frames (24 by default,
//! about a second at Fastest) and at the last frame. `--units` adds every unit's state at each
//! summary, `--detail` the noisy events (`EventOptions::detail`). The default filters
//! (`broodling_events::filter`) leave data out unless `--keep` names one (or `all` of them),
//! `--drop` adds a filter, a name or a rule, and `--all` is `--units --detail --keep all`.
//! `--build-order` writes only the header and the build order. A folder stands for every replay
//! under it.

use crate::soak::replays_under;
use crate::{ReplayFile, Session};
use broodling_core::events::EventOptions;
use broodling_event_schema::{EXTENSION, v1 as pb};
use broodling_events::{Writer, filter};
use broodrep::{PlayerType, Race};
use std::fs::File;
use std::io::{self, BufWriter};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// What to write.
#[derive(Clone, Debug)]
pub struct Options {
    pub out: PathBuf,
    pub every: u32,
    pub units: bool,
    pub detail: bool,
    /// What the stream leaves out: names and rules (`broodling_events::filter`).
    pub filters: Vec<String>,
    /// Only the header and the build order.
    pub build_order: bool,
    pub threads: usize,
}

/// The replays named and the options, from the command's arguments.
pub fn parse(args: &[String]) -> Result<(Vec<ReplayFile>, Options), String> {
    let mut opts = Options {
        out: PathBuf::from("events"),
        every: 24,
        units: false,
        detail: false,
        filters: filter::DEFAULTS.map(String::from).to_vec(),
        build_order: false,
        threads: crate::workers(),
    };
    let mut replays = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--out" => opts.out = PathBuf::from(value()?),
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
            "--keep" => {
                let f = value()?;
                if f == "all" {
                    opts.filters.clear();
                } else if let Some(i) = opts.filters.iter().position(|g| *g == *f) {
                    opts.filters.remove(i);
                } else {
                    return Err(format!(
                        "--keep {f}: no such filter applies; they are {}",
                        opts.filters.join(", ")
                    ));
                }
            }
            "--drop" => {
                let f = value()?;
                filter::check(f).map_err(|e| format!("--drop {e}"))?;
                if !opts.filters.contains(f) {
                    opts.filters.push(f.clone());
                }
            }
            "--all" => {
                opts.units = true;
                opts.detail = true;
                opts.filters.clear();
            }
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
        return Err(
            "--build-order writes only the build order: drop --units, --detail and --all".into(),
        );
    }
    // Replays of one name in different folders each get their own file, a number added until
    // the name is free. Names differing only in case are one file on Windows and macOS.
    let mut taken = std::collections::BTreeSet::<String>::new();
    for r in &mut replays {
        let stem = r.name.clone();
        let mut n = 1;
        while !taken.insert(r.name.to_lowercase()) {
            n += 1;
            r.name = format!("{stem}-{n}");
        }
    }
    Ok((replays, opts))
}

/// What the stream starts with: the game as the replay's header has it, and what was asked for.
fn header(loaded: &broodling_load::LoadedReplay, opts: &Options) -> pb::Header {
    let r = &loaded.replay;
    let players = (0..)
        .zip(r.slots())
        .filter(|(_, p)| !p.is_empty())
        .map(|(player, p)| pb::Player {
            player,
            name: p.name.clone(),
            race: match p.race {
                Race::Zerg => pb::Race::Zerg,
                Race::Terran => pb::Race::Terran,
                Race::Protoss => pb::Race::Protoss,
                Race::Random => pb::Race::Unspecified,
            }
            .into(),
            team: u32::from(p.team),
            kind: match p.player_type {
                _ if p.is_observer() => pb::PlayerKind::Observer,
                PlayerType::Human => pb::PlayerKind::Human,
                PlayerType::Computer | PlayerType::ComputerControlled => pb::PlayerKind::Computer,
                PlayerType::RescuePassive => pb::PlayerKind::Rescuable,
                PlayerType::Neutral => pb::PlayerKind::Neutral,
                _ => pb::PlayerKind::Unspecified,
            }
            .into(),
        })
        .collect();
    let all = !opts.build_order;
    pb::Header {
        // The writer's to fill in.
        schema_version: String::new(),
        engine_version: env!("BROODLING_VERSION").to_string(),
        map: r.map_name().to_string(),
        title: r.game_title().to_string(),
        frames: loaded.frames,
        players,
        options: Some(pb::Options {
            events: all,
            detail: opts.detail,
            summary_interval: if all { opts.every } else { 0 },
            units: opts.units,
            filters: if all {
                opts.filters.clone()
            } else {
                Vec::new()
            },
        }),
    }
}

/// Play one replay and write its stream to `out`. Returns a line about it.
pub fn write_replay(path: &Path, out: &Path, opts: &Options) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut loaded = broodling_load::game_setup_from_replay(&bytes).map_err(|e| e.to_string())?;
    let header = header(&loaded, opts);
    let batches = loaded
        .commands(loaded.setup.dispatch)
        .map_err(|e| e.to_string())?;
    let mut s = Session::start(loaded.setup, batches, loaded.frames)?;
    s.game.enable_events(EventOptions {
        detail: opts.detail,
    });
    let failed = |e: io::Error| format!("{}: {e}", out.display());
    let file = File::create(out).map_err(failed)?;
    let mut writer = Writer::new(BufWriter::new(file), header).map_err(failed)?;
    loop {
        for r in s.game.drain_events() {
            writer.event(&r).map_err(failed)?;
        }
        let done = s.done();
        if !opts.build_order && (s.game.frame % opts.every == 0 || done) {
            writer.snapshot(&s.game).map_err(failed)?;
        }
        if done {
            break;
        }
        s.step();
    }
    let (events, items) = (writer.events(), writer.build_order_len());
    writer.finish().map_err(failed)?;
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
        out.display(),
        s.game.frame
    ))
}

/// Every replay named, in parallel; a line for each, in name order.
pub fn run(args: &[String]) -> Result<String, String> {
    let (replays, opts) = parse(args)?;
    std::fs::create_dir_all(&opts.out).map_err(|e| format!("{}: {e}", opts.out.display()))?;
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
                    let out = opts.out.join(format!("{}.{EXTENSION}", r.name));
                    let line = write_replay(&r.path, &out, &opts)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replays_of_one_name_each_get_a_file_of_their_own() {
        let args = ["a/x.rep", "b/x.rep", "c/x-2.rep", "d/X.rep"].map(String::from);
        let (replays, _) = parse(&args).expect("parsed");
        let names: Vec<&str> = replays.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["x", "x-2", "x-2-2", "X-3"]);
    }
}
