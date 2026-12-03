//! Captures on disk: each directory under `assets/oracle` with a replay and state dumps.

#![allow(dead_code, unused_macros)] // Each test binary uses part of this module.

use broodling_core::setup::GameSetup;
use broodling_core::terrain::{MapTiles, Terrain};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Whether `assets/oracle` holds any capture directory with a replay: then a test that finds
/// no capture to check has a broken setup rather than nothing to do.
pub fn oracle_has_captures() -> bool {
    std::fs::read_dir(repo().join("assets/oracle")).is_ok_and(|entries| {
        entries.filter_map(Result::ok).any(|e| {
            std::fs::read_dir(e.path()).is_ok_and(|mut files| {
                files.any(|f| f.is_ok_and(|f| f.path().extension().is_some_and(|x| x == "rep")))
            })
        })
    })
}

/// Held out of the frame-0, early-step and whole-run tests until the engine draws a unit placed
/// cloaked with the replay's placement mask (`sprites.md` 8.3): with the draw function compared
/// exactly, each shows a placed cloaked unit of a player other than the local one drawn as
/// detected.
pub const HELD_FOR_PLACEMENT_MASK: &[&str] = &[
    "ai-5105",
    "aud-185-f0",
    "aud-5105-f0",
    "aud-5105-f209",
    "scn-cloaked-scourge-death",
    "scn-query-generation",
    "scn-query-third-search",
    "scn-turret-no-slot",
    "ums-4223-trap",
    "ums-4224-trap",
];

/// One capture: its name, dump directory and replay.
pub struct Capture {
    pub name: String,
    pub dumps: PathBuf,
    pub replay: PathBuf,
    /// How the real game played the replay; the engine plays it the same way.
    pub mode: broodling_oracle::captures::PlaybackMode,
    /// The replay speed the real game played at (`captures::speed_of`).
    pub speed: (u8, u32),
}

/// How to load a capture's replay: malformed or not, at the speed it was captured at.
pub fn load_options(speed: (u8, u32)) -> broodling_load::LoadOptions {
    broodling_load::LoadOptions {
        accept_malformed: true,
        replay_speed: Some(speed),
    }
}

/// One state dump of a capture.
#[derive(Clone, Debug)]
pub struct DumpFile {
    /// The path without extension.
    pub stem: PathBuf,
    pub frame: u32,
    /// The object step count (`s` in the name).
    pub step: u32,
    pub boundary: String,
}

/// Every capture with a replay and at least one state dump, by name.
pub fn captures() -> Vec<Capture> {
    let root = repo().join("assets/oracle");
    let Ok(entries) = std::fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut out: Vec<Capture> = entries
        .filter_map(Result::ok)
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let dir = e.path();
            let replay = std::fs::read_dir(&dir)
                .ok()?
                .filter_map(Result::ok)
                .map(|f| f.path())
                .find(|p| p.extension().is_some_and(|x| x == "rep"))?;
            let dumps = if dir.join("dumps").is_dir() {
                dir.join("dumps")
            } else {
                dir.clone()
            };
            Some(Capture {
                name: e.file_name().to_string_lossy().into_owned(),
                mode: broodling_oracle::captures::PlaybackMode::of(&dir),
                speed: broodling_oracle::captures::speed_of(&dir),
                dumps,
                replay,
            })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out.retain(|c| !c.dump_files().is_empty());
    out
}

impl Capture {
    /// The state dumps in frame order, `init` and the early boundaries first within a frame.
    pub fn dump_files(&self) -> Vec<DumpFile> {
        let Ok(entries) = std::fs::read_dir(&self.dumps) else {
            return Vec::new();
        };
        let mut out: Vec<DumpFile> = entries
            .filter_map(Result::ok)
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let stem = name.strip_suffix(".csv")?;
                // state-f000105-s000107-b1-objects
                let rest = stem.strip_prefix("state-f")?;
                let frame: u32 = rest.get(..6)?.parse().ok()?;
                let step: u32 = rest.get(8..14)?.parse().ok()?;
                let boundary = rest.rsplit('-').next()?.to_string();
                Some(DumpFile {
                    stem: self.dumps.join(stem),
                    frame,
                    step,
                    boundary,
                })
            })
            .collect();
        out.sort_by(|a, b| a.stem.cmp(&b.stem));
        out
    }

    /// The replay's setup and its commands.
    pub fn load(&self) -> (GameSetup, Vec<broodling_core::command::FrameCommands>) {
        let bytes = std::fs::read(&self.replay).expect("replay reads");
        let mut loaded =
            broodling_load::game_setup_from_replay_with(&bytes, load_options(self.speed))
                .expect("replay loads");
        let commands = loaded.commands().expect("commands decode");
        (self.mode.apply(loaded.setup), commands)
    }
}

/// The map's terrain, built once per capture.
pub fn terrain(setup: &GameSetup) -> Arc<Terrain> {
    Arc::new(Terrain::build(&MapTiles::from(&setup.map)).expect("terrain builds"))
}

/// Whether this run enrols the captures on disk (`BROODLING_ENROL=1`): the floor tables are
/// rewritten from what the run measured instead of checked.
pub fn enrolling() -> bool {
    std::env::var_os("BROODLING_ENROL").is_some()
}

/// Rewrites the table `const NAME: &[(&str, usize)] = &[ .. ];` in the test source `file`: one
/// row per capture, by name, each the higher of its old floor and `measured`. A capture not
/// measured (not on this disk) keeps its row.
pub fn write_floors(file: &str, name: &str, measured: &BTreeMap<String, usize>) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join(file);
    let src = std::fs::read_to_string(&path).expect("test source reads");
    let start = src
        .find(&format!("const {name}: &[(&str, usize)] = &["))
        .expect("the table is in the file");
    let end = start + src[start..].find("];").expect("the table ends") + 2;
    let mut rows: BTreeMap<String, usize> = src[start..end]
        .lines()
        .filter_map(|l| {
            let (n, v) = l.trim().strip_prefix("(\"")?.split_once("\", ")?;
            Some((n.to_string(), v.strip_suffix("),")?.parse().ok()?))
        })
        .collect();
    for (n, &v) in measured {
        let row = rows.entry(n.clone()).or_default();
        *row = (*row).max(v);
    }
    let mut table = format!("const {name}: &[(&str, usize)] = &[\n");
    for (n, v) in &rows {
        table.push_str(&format!("    (\"{n}\", {v}),\n"));
    }
    table.push_str("];");
    let out = format!("{}{table}{}", &src[..start], &src[end..]);
    std::fs::write(&path, out).expect("test source writes");
    println!(
        "enrolled: {name} in tests/{file} rewritten, {} rows",
        rows.len()
    );
}

/// Rewrites the list `const NAME: &[&str] = &[ .. ];` in the test source `file` with its names
/// and `add`, by name.
pub fn write_names(file: &str, name: &str, add: &BTreeSet<String>) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join(file);
    let src = std::fs::read_to_string(&path).expect("test source reads");
    let start = src
        .find(&format!("const {name}: &[&str] = &["))
        .expect("the list is in the file");
    let end = start + src[start..].find("];").expect("the list ends") + 2;
    let mut names: BTreeSet<String> = src[start..end]
        .split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect();
    names.extend(add.iter().cloned());
    let mut list = format!("const {name}: &[&str] = &[\n");
    for n in &names {
        list.push_str(&format!("    \"{n}\",\n"));
    }
    list.push_str("];");
    let out = format!("{}{list}{}", &src[..start], &src[end..]);
    std::fs::write(&path, out).expect("test source writes");
    println!(
        "enrolled: {name} in tests/{file} rewritten, {} names",
        names.len()
    );
}

/// Runs `f`, turning a panic into its message, so that one capture's crash is that capture's
/// result instead of the whole test's.
pub fn guarded<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).map_err(|p| {
        p.downcast_ref::<String>()
            .cloned()
            .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_string()))
            .map_or_else(|| "panicked".to_string(), |m| format!("panicked: {m}"))
    })
}

/// Appends a line to a capture's log, which is printed once the capture is done so that output
/// stays in capture order when captures run in parallel.
macro_rules! say {
    ($log:expr, $($arg:tt)*) => {{
        use std::fmt::Write as _;
        let _ = writeln!($log, $($arg)*);
    }};
}

/// Worker threads for [`par_map`]: `BROODLING_TEST_THREADS`, else the machine's parallelism.
pub fn workers() -> usize {
    std::env::var("BROODLING_TEST_THREADS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get()))
        .max(1)
}

/// `f` over every item on up to [`workers`] scoped threads, the heaviest by `weight` first, with
/// the results in the items' order: the output does not depend on scheduling.
pub fn par_map<I: Sync, T: Send>(
    items: &[I],
    weight: impl Fn(&I) -> usize,
    f: impl Fn(&I) -> T + Sync,
) -> Vec<T> {
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(weight(&items[i])));
    let next = AtomicUsize::new(0);
    let results: Vec<Mutex<Option<T>>> = items.iter().map(|_| Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..workers().min(items.len()) {
            s.spawn(|| {
                while let Some(&i) = order.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let r = f(&items[i]);
                    *results[i].lock().expect("no worker panicked holding it") = Some(r);
                }
            });
        }
    });
    results
        .into_iter()
        .map(|m| {
            m.into_inner()
                .expect("not poisoned")
                .expect("every item ran")
        })
        .collect()
}
