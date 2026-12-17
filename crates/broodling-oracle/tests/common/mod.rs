//! Captures on disk: each directory under `assets/oracle` with a replay and state dumps. A test
//! that looks for captures and finds none fails, naming the folder it looked in.

#![allow(dead_code, unused_macros)] // Each test binary uses part of this module.

pub mod frontiers;

use broodling_core::setup::GameSetup;
use broodling_core::terrain::{MapTiles, Terrain};
use broodling_oracle::captures::{discover, oracle_dir};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Writes `text` straight to standard error: the test harness captures `println!` and
/// `eprintln!` of a passing test, and a notice must show in a plain `cargo test`.
pub fn notice(text: &str) {
    use std::io::Write as _;
    let _ = writeln!(std::io::stderr(), "{text}");
}

/// Fails, naming `root`, when it holds no capture.
fn require_some(root: &Path, found: usize) {
    assert!(
        found > 0,
        "no captures in {}: this test compares the engine with captures of the real game, which \
         are not in the repository",
        root.display()
    );
}

/// Every capture on disk ([`discover`] over `assets/oracle`), failing when there is none.
pub fn discover_all() -> Vec<broodling_oracle::captures::Capture> {
    let root = oracle_dir();
    let caps = discover(&root);
    require_some(&root, caps.len());
    caps
}

/// `caps`, or only the capture the environment variable `var` names when it is set, failing when
/// that is not one of them.
pub fn chosen(
    mut caps: Vec<broodling_oracle::captures::Capture>,
    var: &str,
) -> Vec<broodling_oracle::captures::Capture> {
    if let Ok(name) = std::env::var(var) {
        caps.retain(|c| c.name == name);
        assert!(
            !caps.is_empty(),
            "{var}={name}: not a capture in {}",
            oracle_dir().display()
        );
    }
    caps
}

/// Holds a table of enrolled captures (`rows`, by name) to the captures on disk (`on_disk`): one
/// notice names the table's captures that are not on disk, and the test fails when none is.
pub fn table_on_disk<'a, 'b>(
    table: &str,
    rows: impl IntoIterator<Item = &'a str>,
    on_disk: impl IntoIterator<Item = &'b str>,
) {
    let on_disk: BTreeSet<&str> = on_disk.into_iter().collect();
    let rows: BTreeSet<&str> = rows.into_iter().collect();
    let missing: Vec<&str> = rows
        .iter()
        .copied()
        .filter(|n| !on_disk.contains(n))
        .collect();
    assert!(
        missing.len() < rows.len(),
        "none of the {} captures {table} lists is in {}",
        rows.len(),
        oracle_dir().display()
    );
    if !missing.is_empty() {
        notice(&format!(
            "{table}: {} of its {} captures are not on disk, so not checked: {}",
            missing.len(),
            rows.len(),
            missing.join(", ")
        ));
    }
}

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

/// Every capture directly under `assets/oracle` with a replay and at least one state dump, by
/// name, failing when there is none.
pub fn captures() -> Vec<Capture> {
    let root = repo().join("assets/oracle");
    let entries = std::fs::read_dir(&root).into_iter().flatten();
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
    require_some(&root, out.len());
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
        // brooddump keeps SC:R's reader in sb-playback captures too (`live-vs-replay.md` 4).
        let commands = loaded
            .commands_read_by(broodling_load::Reader::Stock)
            .expect("commands decode");
        (self.mode.apply(loaded.setup), commands)
    }
}

/// The map's terrain, built once per capture.
pub fn terrain(setup: &GameSetup) -> Arc<Terrain> {
    Arc::new(Terrain::build(&MapTiles::from(&setup.map)).expect("terrain builds"))
}

/// The captures this run enrolls, named by `BROODLING_ENROLL=<name>[,<name>...]` (a 64-bit
/// capture as `x64/<name>`); empty when the variable is unset. Panics on a name that is not a
/// capture on disk, so that a typo or a bare `1` enrolls nothing.
pub fn enroll_names() -> BTreeSet<String> {
    let Some(value) = std::env::var_os("BROODLING_ENROLL") else {
        return BTreeSet::new();
    };
    let value = value.to_string_lossy();
    let names: BTreeSet<String> = value
        .split(',')
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string)
        .collect();
    let on_disk: BTreeSet<String> =
        broodling_oracle::captures::discover(&broodling_oracle::captures::oracle_dir())
            .into_iter()
            .map(|c| c.name)
            .collect();
    let unknown: Vec<&String> = names.iter().filter(|n| !on_disk.contains(*n)).collect();
    assert!(
        !names.is_empty() && unknown.is_empty(),
        "BROODLING_ENROLL names the captures to enroll, comma-separated, each a folder under \
         assets/oracle (x64/<name> for a 64-bit one); not captures on disk: {unknown:?}"
    );
    names
}

/// Ends a test's run against its table `const TABLE` in the test source `file`, a list of names
/// (`&[&str]`) or of floors (`&[(&str, usize)]`). `passing` holds every capture that passed this
/// run, with its measured floor (ignored for a list); `sound` is whether every enrolled capture
/// held.
///
/// Prints the passing captures the table does not hold and this run does not name, and the
/// floors below what was measured.
/// When the run enrolls ([`enroll_names`]) and is sound, writes the named captures that passed
/// into the table: a new row at its place by name, an enrolled row's floor raised to what was
/// measured. Every other line of the file stays as it is. A named capture that did not pass is
/// printed and left out.
pub fn enroll(file: &str, table: &str, passing: &BTreeMap<String, usize>, sound: bool) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join(file);
    let src = std::fs::read_to_string(&path).expect("test source reads");
    let mut lines: Vec<&str> = src.split('\n').collect();
    let start = lines
        .iter()
        .position(|l| l.starts_with(&format!("const {table}: &[")))
        .expect("the table is in the file");
    let floors = lines[start].contains("(&str, usize)");
    let end = table_end(&lines, start);
    let rows: BTreeMap<String, Option<usize>> = lines[start + 1..end]
        .iter()
        .filter_map(|l| parse_row(l))
        .map(|(n, v)| (n.to_string(), v))
        .collect();
    let names = enroll_names();
    let unenrolled: Vec<&str> = passing
        .keys()
        .filter(|n| !rows.contains_key(*n) && !names.contains(*n))
        .map(String::as_str)
        .collect();
    if !unenrolled.is_empty() {
        println!(
            "{table}: {} captures pass but are not enrolled (BROODLING_ENROLL=<name> enrolls \
             one): {}",
            unenrolled.len(),
            unenrolled.join(", ")
        );
    }
    let below: Vec<String> = passing
        .iter()
        .filter_map(|(n, &v)| match rows.get(n) {
            Some(&Some(floor)) if floor < v => Some(format!("{n} ({floor} to {v})")),
            _ => None,
        })
        .collect();
    if !below.is_empty() {
        println!(
            "{table}: {} floors below this run (BROODLING_ENROLL=<name> raises one): {}",
            below.len(),
            below.join(", ")
        );
    }
    if names.is_empty() {
        return;
    }
    if !sound {
        println!("{table}: not written, since enrolled captures fail");
        return;
    }
    let mut new_lines: Vec<String> = Vec::new();
    let mut changed = Vec::new();
    for name in &names {
        let Some(&value) = passing.get(name) else {
            println!("{table}: nothing written for {name}: it failed, or has no dumps this reads");
            continue;
        };
        let row = if floors {
            format!("    (\"{name}\", {value}),")
        } else {
            format!("    \"{name}\",")
        };
        match rows.get(name) {
            Some(old) if old.is_none_or(|f| f >= value) => {}
            Some(_) => {
                changed.push(format!("{name} raised to {value}"));
                new_lines.push(row);
            }
            None => {
                changed.push(format!("{name} added"));
                new_lines.push(row);
            }
        }
    }
    for row in &new_lines {
        let name = parse_row(row).expect("a row").0;
        let end = table_end(&lines, start);
        // The first row at or after the name: the row itself, or the one to insert before.
        let at = (start + 1..end)
            .find(|&i| parse_row(lines[i]).is_some_and(|(n, _)| n >= name))
            .unwrap_or(end);
        if parse_row(lines[at]).is_some_and(|(n, _)| n == name) {
            lines[at] = row.as_str();
        } else {
            lines.insert(at, row.as_str());
        }
    }
    if !changed.is_empty() {
        std::fs::write(&path, lines.join("\n")).expect("test source writes");
    }
    println!(
        "{table} in tests/{file}: {}",
        if changed.is_empty() {
            "unchanged".to_string()
        } else {
            changed.join(", ")
        }
    );
}

/// The line that closes the table opened at line `start`.
fn table_end(lines: &[&str], start: usize) -> usize {
    start
        + lines[start..]
            .iter()
            .position(|l| *l == "];")
            .expect("the table ends")
}

/// A table row's capture name and floor: `    "name",` or `    ("name", 12),`.
fn parse_row(line: &str) -> Option<(&str, Option<usize>)> {
    let t = line.trim();
    if let Some(name) = t.strip_prefix('"') {
        return Some((name.strip_suffix("\",")?, None));
    }
    let (name, floor) = t.strip_prefix("(\"")?.split_once("\", ")?;
    Some((name, Some(floor.strip_suffix("),")?.parse().ok()?)))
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
