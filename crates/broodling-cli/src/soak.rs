//! The corpus soak: every replay in a folder loaded, started and played to its end with no
//! oracle, in parallel, each guarded so that a panic stops only its own replay.
//!
//! The report names no replay or player: a replay is referred to by its stable index
//! (`manifest.rs`), so the output can be shared even when the folder is private.

use crate::names;
use crate::{ReplayFile, Session};
use broodling_core::Inexact;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

/// The refusal stage of a replay the loader finds malformed (`broodling_load::Malformed`): it
/// cannot hold the game that was played, so it is not counted with the replays the engine cannot
/// play yet.
const MALFORMED: &str = "malformed";

/// How one replay went.
#[derive(Clone, Debug)]
pub enum Outcome {
    /// The loader or `Game::start` refused it.
    Refused { stage: &'static str, why: String },
    /// It panicked, at `frame` if it had started; `inexact` if after the run left the contract.
    Panicked {
        frame: Option<u32>,
        inexact: bool,
        what: String,
    },
    /// Exact to its end.
    Exact,
    /// The first departure from the contract, its frame and the frames left after it.
    Inexact {
        first: String,
        frame: u32,
        remaining: u32,
    },
}

/// One replay's result.
#[derive(Clone, Debug)]
pub struct Played {
    /// The replay's stable index (`manifest.rs`).
    pub index: usize,
    pub frames: u64,
    pub outcome: Outcome,
    /// Every distinct reason the run left the contract for (up to the game's limit).
    pub reasons: Vec<String>,
    /// Whether the loader played it as ShieldBattery does (a replay with `Sbat`).
    pub shieldbattery: bool,
}

/// A reason in words specific enough to act on: an order or a command by id and name.
pub fn reason(r: Inexact) -> String {
    let order = |o: u8| {
        let name = names::ORDER.get(usize::from(o)).copied().unwrap_or("?");
        format!("{o:#04x} {name}")
    };
    let command = |id: u8| {
        let name = names::COMMAND
            .iter()
            .find(|(c, _)| *c == id)
            .map_or("?", |(_, n)| n);
        format!("{id:#04x} {name}")
    };
    match r {
        Inexact::Unsupported(s) => s.to_string(),
        Inexact::Order { site, order: o } => format!("order {} ({site})", order(o)),
        Inexact::Command { id, order: None } => format!("command {}", command(id)),
        Inexact::Command { id, order: Some(o) } => {
            format!("command {} ordering {}", command(id), order(o))
        }
        Inexact::PoolExhausted(p) => format!("{p:?} pool exhausted"),
        Inexact::NonStock(s) => format!("non-stock data: {s}"),
        Inexact::NullContext(s) => format!("a missing context object: {s}"),
        other => format!("{other:?}"),
    }
}

/// Every `.rep` under `dir`, by its stable index (`manifest.rs`): the index it was first seen
/// with, its position in the sorted listing for a folder seen for the first time.
pub fn replays_under(dir: &Path) -> Vec<ReplayFile> {
    fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.filter_map(Result::ok) {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("rep")) {
                out.push(p);
            }
        }
    }
    let mut paths = Vec::new();
    walk(dir, &mut paths);
    paths.sort();
    crate::manifest::index(dir, paths)
        .into_iter()
        .map(|(i, path)| ReplayFile {
            name: format!("#{i}"),
            path,
        })
        .collect()
}

/// A replay's stable index (`#<index>`, [`replays_under`]).
pub fn index_of(r: &ReplayFile) -> usize {
    r.name.trim_start_matches('#').parse().unwrap_or(usize::MAX)
}

/// A replay loaded and started as the soak plays it.
pub struct Opened {
    pub session: Session,
    /// Whether the loader plays it as ShieldBattery does (a replay with `Sbat`).
    pub shieldbattery: bool,
    /// Whether the loader finds it malformed (`broodling_load::Malformed`); only when accepted.
    pub malformed: bool,
    /// The file format, as `broodrep` names it (`Legacy`, `Modern`, `Modern121`).
    pub format: String,
    /// The build number in the replay's `GCFG` section, 0 without one.
    pub build: u32,
}

/// Why a replay was not started: the stage that refused it and why, and whether it loaded as
/// ShieldBattery playback (false if it did not load).
#[derive(Clone, Debug)]
pub struct Refusal {
    pub stage: &'static str,
    pub why: String,
    pub shieldbattery: bool,
}

/// Read, load and start a replay, as the soak decides which replays it plays. A malformed
/// replay is refused unless `accept_malformed`, when it is loaded as the game would play it.
pub fn open(path: &Path, accept_malformed: bool) -> Result<Opened, Refusal> {
    let refuse = |stage, why: String, shieldbattery| Refusal {
        stage,
        why,
        shieldbattery,
    };
    let bytes = std::fs::read(path).map_err(|e| refuse("read", e.kind().to_string(), false))?;
    let mut malformed = false;
    let loaded = match broodling_load::game_setup_from_replay(&bytes) {
        Err(broodling_load::LoadError::Malformed(_)) if accept_malformed => {
            malformed = true;
            broodling_load::game_setup_from_replay_with(
                &bytes,
                broodling_load::LoadOptions::ACCEPT_MALFORMED,
            )
        }
        r => r,
    };
    let mut loaded = loaded.map_err(|e| match e {
        broodling_load::LoadError::Malformed(m) => refuse(MALFORMED, m.to_string(), false),
        e => refuse("load", e.to_string(), false),
    })?;
    let batches = loaded
        .commands()
        .map_err(|e| refuse("commands", e.to_string(), false))?;
    let shieldbattery = loaded.setup.multiplayer;
    let format = format!("{:?}", loaded.replay.format());
    let build = match loaded.setup.source {
        broodling_core::ruleset::GameSource::Replay(v) => v.build,
        _ => 0,
    };
    let session = Session::start(loaded.setup, batches, loaded.frames)
        .map_err(|e| refuse("start", e, shieldbattery))?;
    Ok(Opened {
        session,
        shieldbattery,
        malformed,
        format,
        build,
    })
}

thread_local! {
    /// The last panic on this thread, as "message at file:line", from the hook.
    static LAST_PANIC: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Record panics instead of printing them: the soak reports each one itself.
fn install_hook() {
    std::panic::set_hook(Box::new(|info| {
        let msg = info
            .payload()
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| {
                info.payload()
                    .downcast_ref::<&str>()
                    .map(|s| (*s).to_string())
            })
            .unwrap_or_else(|| "panic".to_string());
        let at = info
            .location()
            .map(|l| format!(" at {}:{}", l.file().replace('\\', "/"), l.line()))
            .unwrap_or_default();
        LAST_PANIC.with(|p| *p.borrow_mut() = Some(format!("{msg}{at}")));
    }));
}

fn play(r: &ReplayFile, index: usize) -> Played {
    let mut played = Played {
        index,
        frames: 0,
        outcome: Outcome::Exact,
        reasons: Vec::new(),
        shieldbattery: false,
    };
    // Kept outside the guard so a panic still says where it was.
    let mut frame: Option<u32> = None;
    let mut inexact = false;
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Outcome {
        let mut s = match open(&r.path, false) {
            Ok(o) => {
                played.shieldbattery = o.shieldbattery;
                o.session
            }
            Err(e) => {
                played.shieldbattery = e.shieldbattery;
                return Outcome::Refused {
                    stage: e.stage,
                    why: e.why,
                };
            }
        };
        frame = Some(s.game.frame);
        while !s.done() {
            s.step();
            frame = Some(s.game.frame);
            inexact = inexact || s.game.inexact().is_some();
        }
        played.frames = u64::from(s.game.frame);
        played.reasons = s.game.inexact_reasons().map(reason).collect();
        match s.game.inexact() {
            None => Outcome::Exact,
            Some(e) => Outcome::Inexact {
                first: reason(e.reason),
                frame: e.frame,
                remaining: s.frames.saturating_sub(e.frame),
            },
        }
    }));
    played.outcome = run.unwrap_or_else(|_| {
        played.frames = u64::from(frame.unwrap_or(0));
        Outcome::Panicked {
            frame,
            inexact,
            what: LAST_PANIC
                .with(|p| p.borrow_mut().take())
                .unwrap_or_else(|| "panic".to_string()),
        }
    });
    played
}

/// Play every replay on `workers` threads; results in listing order.
pub fn run(replays: &[ReplayFile], workers: usize) -> Vec<Played> {
    install_hook();
    let next = AtomicUsize::new(0);
    let out: Mutex<Vec<Played>> = Mutex::new(Vec::with_capacity(replays.len()));
    std::thread::scope(|s| {
        for _ in 0..workers.max(1) {
            s.spawn(|| {
                while let Some(r) = replays.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let index = r.name.trim_start_matches('#').parse().unwrap_or(0);
                    let p = play(r, index);
                    if let Ok(mut v) = out.lock() {
                        v.push(p);
                    }
                }
            });
        }
    });
    let mut v = out.into_inner().unwrap_or_default();
    v.sort_by_key(|p| p.index);
    v
}

/// What the report is and how to regenerate it, so that `docs/soak.md` is written in one step.
const HEADER: &str = "# The corpus soak

Written by `broodling soak <dir>` (`crates/broodling-cli/src/soak.rs`): every replay in a folder
loaded, started and played to its end with no oracle, in parallel, each guarded so that a panic
stops only its own replay. It ranks what stops a whole replay from staying exact, which is how
the remaining build work is ordered. Regenerate with

```
cargo run --profile soak -p broodling-cli --bin broodling -- soak <dir> > docs/soak.md
```

`BROODLING_SOAK_WHERE=<text>` also prints to stderr, for each replay whose first departure
contains the text, its position and frame. The `soak` profile is release with overflow checks,
so an overflow is caught as a panic. The corpus below is a private folder of ";

/// The aggregate report, under its header: outcomes, reasons ranked two ways, refusals, panics
/// and throughput.
pub fn report(results: &[Played], wall: f64, workers: usize) -> String {
    let mut s = String::from(HEADER);
    let n = results.len();
    // Outcomes by how the loader plays the replay: ShieldBattery playback for a replay with
    // `Sbat`, stock playback for any other (refused replays are counted where they loaded).
    let mut by_outcome: BTreeMap<&str, [usize; 2]> = BTreeMap::new();
    for p in results {
        let k = match &p.outcome {
            Outcome::Refused {
                stage: MALFORMED, ..
            } => "refused as malformed",
            Outcome::Refused { .. } => "refused",
            Outcome::Panicked { .. } => "panicked",
            Outcome::Exact => "exact to the end",
            Outcome::Inexact { .. } => "left the contract",
        };
        by_outcome.entry(k).or_default()[usize::from(p.shieldbattery)] += 1;
    }
    let _ = writeln!(
        s,
        "{n} replays\n\n| outcome | stock playback | ShieldBattery playback |\n|---|---:|---:|"
    );
    for (k, [stock, sb]) in &by_outcome {
        let _ = writeln!(s, "| {k} | {stock} | {sb} |");
    }
    let started: Vec<&Played> = results
        .iter()
        .filter(|p| !matches!(p.outcome, Outcome::Refused { .. }))
        .collect();
    // First reasons: replays stopped, frames lost; any reason: replays touched.
    let mut first: BTreeMap<&str, (usize, u64, Vec<u32>)> = BTreeMap::new();
    let mut any: BTreeMap<&str, usize> = BTreeMap::new();
    for p in &started {
        if let Outcome::Inexact {
            first: f,
            frame,
            remaining,
        } = &p.outcome
        {
            let e = first.entry(f).or_default();
            e.0 += 1;
            e.1 += u64::from(*remaining);
            e.2.push(*frame);
        }
        for r in &p.reasons {
            *any.entry(r).or_default() += 1;
        }
    }
    let mut ranked: Vec<_> = first.into_iter().collect();
    ranked.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(a.0.cmp(b.0)));
    let _ = writeln!(
        s,
        "\nFirst departure, by replays it stops first ({} started):\n\n\
         | reason | replays stopped | median frame | frames after it |\n|---|---:|---:|---:|",
        started.len()
    );
    for (k, (c, lost, mut frames)) in ranked {
        frames.sort_unstable();
        let median = frames.get(frames.len() / 2).copied().unwrap_or(0);
        let _ = writeln!(s, "| {k} | {c} | {median} | {lost} |");
    }
    let mut any: Vec<_> = any.into_iter().collect();
    any.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let _ = writeln!(
        s,
        "\nEvery reason, by replays that reach it at all (a game keeps its first {}):\n\n\
         | reason | replays |\n|---|---:|",
        broodling_core::game::INEXACT_REASONS
    );
    for (k, c) in any {
        let _ = writeln!(s, "| {k} | {c} |");
    }
    let mut refusals: BTreeMap<String, usize> = BTreeMap::new();
    for p in results {
        if let Outcome::Refused { stage, why } = &p.outcome {
            // Which slot refused does not matter to the ranking: "player 3 is ..." is "player N".
            let why = match why.strip_prefix("player ").and_then(|r| r.split_once(' ')) {
                Some((n, rest)) if n.parse::<u8>().is_ok() => format!("player N {rest}"),
                _ => why.clone(),
            };
            *refusals.entry(format!("{stage}: {why}")).or_default() += 1;
        }
    }
    let _ = writeln!(s, "\nRefusals:\n\n| stage: reason | replays |\n|---|---:|");
    let mut refusals: Vec<_> = refusals.into_iter().collect();
    refusals.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    for (k, c) in refusals {
        let _ = writeln!(s, "| {k} | {c} |");
    }
    let mut panics: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for p in results {
        if let Outcome::Panicked {
            frame,
            inexact,
            what,
        } = &p.outcome
        {
            panics.entry(what).or_default().push(format!(
                "#{}{}{}",
                p.index,
                frame.map_or(" at load".to_string(), |f| format!(" frame {f}")),
                if *inexact {
                    " (after leaving the contract)"
                } else {
                    ""
                }
            ));
        }
    }
    let _ = writeln!(s, "\nPanics:\n");
    if panics.is_empty() {
        let _ = writeln!(s, "none");
    }
    for (what, at) in &panics {
        let shown: Vec<&str> = at.iter().take(5).map(String::as_str).collect();
        let _ = writeln!(
            s,
            "- {} replays: {what}\n  e.g. {}",
            at.len(),
            shown.join(", ")
        );
    }
    let frames: u64 = results.iter().map(|p| p.frames).sum();
    let _ = writeln!(
        s,
        "\n{frames} frames in {wall:.1} s on {workers} threads: {:.0} frames/s in all, \
         {:.0} per thread",
        frames as f64 / wall,
        frames as f64 / wall / workers as f64
    );
    s
}

/// Run the soak over `dir` and return the report.
pub fn soak(dir: &Path, workers: usize) -> String {
    let replays = replays_under(dir);
    let t = Instant::now();
    let results = run(&replays, workers);
    if let Ok(what) = std::env::var("BROODLING_SOAK_WHERE") {
        where_first(&results, &what);
    }
    report(&results, t.elapsed().as_secs_f64(), workers)
}

/// To stderr, each replay whose first departure contains `what`: its position and frame, so a
/// row of the report can be followed to a replay to capture.
fn where_first(results: &[Played], what: &str) {
    for p in results {
        if let Outcome::Inexact { first, frame, .. } = &p.outcome
            && first.contains(what)
        {
            eprintln!("#{} frame {frame}: {first}", p.index);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Outcome, Played, play, reason, report};
    use crate::ReplayFile;
    use broodling_core::Inexact;

    #[test]
    fn reasons_name_their_orders() {
        let r = reason(Inexact::Order {
            site: "gated",
            order: 0x3a,
        });
        assert!(
            r.starts_with("order 0x3a ") && r.ends_with(" (gated)"),
            "{r}"
        );
        let c = reason(Inexact::Command {
            id: 0x27,
            order: None,
        });
        assert!(c.starts_with("command 0x27 "), "{c}");
    }

    #[test]
    fn a_missing_file_is_refused_not_fatal() {
        let r = ReplayFile {
            name: "#0".into(),
            path: "no such replay.rep".into(),
        };
        assert!(matches!(
            play(&r, 0).outcome,
            Outcome::Refused { stage: "read", .. }
        ));
    }

    #[test]
    fn the_report_counts_outcomes() {
        let results = [
            Played {
                index: 0,
                frames: 10,
                outcome: Outcome::Exact,
                reasons: Vec::new(),
                shieldbattery: false,
            },
            Played {
                index: 1,
                frames: 20,
                outcome: Outcome::Inexact {
                    first: "x".into(),
                    frame: 5,
                    remaining: 15,
                },
                reasons: vec!["x".into(), "y".into()],
                shieldbattery: true,
            },
        ];
        let s = report(&results, 1.0, 1);
        assert!(s.starts_with("# The corpus soak\n"), "{s}");
        assert!(s.contains("a private folder of 2 replays\n"), "{s}");
        assert!(s.contains("| exact to the end | 1 | 0 |"), "{s}");
        assert!(s.contains("| left the contract | 0 | 1 |"), "{s}");
        assert!(s.contains("| x | 1 | 5 | 15 |"), "{s}");
        assert!(s.contains("| y | 1 |"), "{s}");
    }
}
