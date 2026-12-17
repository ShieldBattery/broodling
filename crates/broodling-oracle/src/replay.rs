//! A capture's replay played in the engine from `Game::start` with the replay's commands and
//! compared with the real game at every dump in order: after the object step for `objects`,
//! after the trigger step for `frame_end`, and optionally the `init` dump and the two early
//! steps' before the frame loop. The comparison is [`crate::compare::compare`] with the draw
//! counts from the seed, the one `tests/replay_run.rs` and the `audit` binary share.

use crate::Dump;
use crate::captures::Capture;
use crate::compare::{Diff, DumpTiles, compare, draws_between};
use crate::snapshot::Snapshot;
use broodling_core::Game;
use broodling_core::command::FrameCommands;
use broodling_core::frame::ReplayCursor;
use broodling_core::setup::GameSetup;
use std::fmt::Write as _;

/// How a run goes.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Also compare the `init` dump and the two early steps' dumps.
    pub early: bool,
    /// Dumps compared after the first differing one; `None` compares every dump.
    pub after_first_diff: Option<usize>,
    /// No dump past this frame is compared.
    pub until: Option<u32>,
    /// A logic version to play with in place of the replay's: for a fix the oracle cannot
    /// capture, checked against a capture whose outcome it should not change.
    pub logic: Option<broodling_core::setup::LogicVersion>,
}

/// The first dump that differs.
#[derive(Clone, Debug)]
pub struct FirstDiff {
    pub frame: u32,
    pub boundary: String,
    /// Each failing class with its count (`draws` when the draw counts differ).
    pub failing: Vec<String>,
    /// Up to four differences of each failing class.
    pub examples: Vec<Diff>,
}

impl std::fmt::Display for FirstDiff {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "f{} {}: {}",
            self.frame,
            self.boundary,
            self.failing.join(", ")
        )
    }
}

/// What one capture's run found.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    /// The frames the replay holds commands for.
    pub replay_frames: u32,
    /// The last dump frame up to which every dump matched with the run exact.
    pub matched_through: Option<u32>,
    pub first_diff: Option<FirstDiff>,
    /// The first departure from the exact contract, as printed.
    pub inexact: Option<String>,
    /// Its frame.
    pub inexact_frame: Option<u32>,
    /// Whether the run was still exact at the first differing dump.
    pub exact_at_first_diff: bool,
    /// Dumps compared, and how many of them differed.
    pub compared: usize,
    pub differing: usize,
    /// The last dump compared, and whether it was equal.
    pub last: Option<(u32, bool)>,
    /// The terrain the started game holds, for checking against the init dumps.
    pub terrain: Option<std::sync::Arc<broodling_core::terrain::Terrain>>,
}

/// Appends a line to the run's log.
macro_rules! say {
    ($log:expr, $($arg:tt)*) => {{
        let _ = writeln!($log, $($arg)*);
    }};
}

/// Counts draws along a seed sequence without restarting from the seed at every dump.
struct DrawCounter {
    seed: u32,
    count: Option<u64>,
}

impl DrawCounter {
    fn advance(&mut self, to: u32) -> Option<u64> {
        let n = draws_between(self.seed, to, 2_000_000)?;
        self.seed = to;
        self.count = self.count.map(|c| c + u64::from(n));
        self.count
    }
}

/// The replay `bytes` of `cap` as every run of it is played: loaded at the replay speed the
/// capture was taken at (its `speed` file; trigger waits count down by it), and a malformed
/// replay too, since the game plays it, on the capture's setup ([`Capture::setup`]). Returns the
/// setup, the commands and the frames the replay holds commands for.
pub fn load(cap: &Capture, bytes: &[u8]) -> Result<(GameSetup, Vec<FrameCommands>, u32), String> {
    let mut loaded = broodling_load::game_setup_from_replay_with(
        bytes,
        broodling_load::LoadOptions {
            accept_malformed: true,
            replay_speed: Some(cap.speed),
        },
    )
    .map_err(|e| format!("replay loads: {e}"))?;
    // brooddump keeps SC:R's reader in sb-playback captures too (`live-vs-replay.md` 4).
    let batches = loaded
        .commands_read_by(broodling_load::Reader::Stock)
        .map_err(|e| format!("commands decode: {e}"))?;
    Ok((cap.setup(loaded.setup), batches, loaded.frames))
}

/// Plays `cap` and compares it at every dump, writing per dump the draw counts and the failing
/// classes to `log`. `watch` is called at each dump before its line is written. `Ok(None)` when
/// there is nothing to compare or the engine does not start the game (said in `log`).
pub fn run(
    cap: &Capture,
    opts: &Options,
    log: &mut String,
    watch: &mut dyn FnMut(&mut String, &Game, &Snapshot, u32),
) -> Result<Option<Outcome>, String> {
    let dumps: Vec<_> = cap
        .dump_names()
        .into_iter()
        .filter(|d| match (d.step, d.boundary.as_str()) {
            (0..=2, "init" | "objects") => opts.early,
            (3.., "objects" | "frame_end") => true,
            _ => false,
        })
        .collect();
    if dumps.is_empty() {
        return Ok(None);
    }
    let name = cap.name.as_str();
    let bytes = std::fs::read(&cap.replay).map_err(|e| format!("replay reads: {e}"))?;
    let (mut setup, batches, replay_frames) = load(cap, &bytes)?;
    if let Some(logic) = opts.logic {
        setup.logic = logic;
    }
    let mut game = match Game::start(&setup) {
        Ok(g) => g,
        Err(e) => {
            say!(log, "{name}: does not start: {e}");
            return Ok(None);
        }
    };
    let mut early_steps = 0;
    let mut cursor = ReplayCursor::default();
    let mut game_draws = DrawCounter {
        seed: setup.seed,
        count: Some(0),
    };
    let mut our_draws = DrawCounter {
        seed: setup.seed,
        count: Some(0),
    };
    let mut out = Outcome {
        replay_frames,
        terrain: game.terrain(),
        ..Outcome::default()
    };
    // Whether the current frame's trigger step has run; the early steps have none.
    let mut triggered = true;
    let mut after_diff = 0;
    say!(log, "== {name}: {} dumps", dumps.len());
    for d in &dumps {
        if opts.until.is_some_and(|u| d.frame > u) {
            break;
        }
        let early_to = d.step.min(2);
        while early_steps < early_to {
            game.step_objects();
            early_steps += 1;
        }
        while game.frame < d.frame {
            if !triggered {
                game.step_triggers();
            }
            let commands = cursor.take(&batches, game.frame).unwrap_or(&[]);
            game.step_frame_objects(commands);
            triggered = false;
        }
        if d.boundary == "frame_end" && !triggered {
            game.step_triggers();
            triggered = true;
        }
        let dump = Dump::load(&cap.stem(d)).map_err(|e| format!("{}: {e}", d.stem))?;
        let snap = Snapshot::read(&dump).map_err(|e| format!("{} decodes: {e}", d.stem))?;
        let tiles = DumpTiles::read(&dump, setup.map.width, setup.map.height)
            .map_err(|e| format!("{} tiles: {e}", d.stem))?;
        let c = compare(&game, &snap, &tiles);
        let gd = game_draws.advance(snap.rng_seed);
        let od = our_draws.advance(game.rng.seed());
        let mut failing = Vec::new();
        if gd.is_none() || gd != od {
            failing.push("draws".to_string());
        }
        for (class, diffs) in c.by_class() {
            failing.push(format!("{class} ({})", diffs.len()));
        }
        watch(log, &game, &snap, d.frame);
        let inexact = game.inexact();
        say!(
            log,
            "f{:5} {:9} draws game {gd:?} engine {od:?}{}{}",
            d.frame,
            d.boundary,
            if inexact.is_some() { " [inexact]" } else { "" },
            if failing.is_empty() {
                String::new()
            } else {
                format!(" FAIL {}", failing.join(", "))
            }
        );
        if let Some(e) = inexact
            && out.inexact.is_none()
        {
            let s = format!(
                "frame {}: {:?} ({} departures by frame {})",
                e.frame,
                e.reason,
                game.inexact_count(),
                d.frame
            );
            say!(log, "    first inexact: {s}");
            out.inexact = Some(s);
            out.inexact_frame = Some(e.frame);
        }
        out.compared += 1;
        out.last = Some((d.frame, failing.is_empty()));
        if failing.is_empty() {
            if out.first_diff.is_none() && inexact.is_none() {
                out.matched_through = Some(d.frame);
            }
            continue;
        }
        out.differing += 1;
        let mut examples = Vec::new();
        for (class, diffs) in c.by_class() {
            for x in diffs.iter().take(4) {
                // `BROODLING_WIDE=1` prints each value whole.
                let wide = std::env::var_os("BROODLING_WIDE").is_some();
                let cut = |s: &str| {
                    s.chars()
                        .take(if wide { usize::MAX } else { 200 })
                        .collect::<String>()
                };
                say!(
                    log,
                    "    {class} {}: game {}, engine {}",
                    x.object,
                    cut(&x.expected),
                    cut(&x.actual)
                );
                examples.push((*x).clone());
            }
        }
        if out.first_diff.is_none() {
            out.exact_at_first_diff = inexact.is_none();
            out.first_diff = Some(FirstDiff {
                frame: d.frame,
                boundary: d.boundary.clone(),
                failing,
                examples,
            });
        } else {
            after_diff += 1;
        }
        if opts.after_first_diff.is_some_and(|n| after_diff >= n) {
            break;
        }
    }
    say!(
        log,
        "{name}: matched through {:?}; first difference {:?}; first inexact {:?}",
        out.matched_through,
        out.first_diff.as_ref().map(ToString::to_string),
        out.inexact
    );
    Ok(Some(out))
}
