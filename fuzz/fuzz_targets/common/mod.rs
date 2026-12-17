//! What the game-playing targets share: the base games they start from, the counting allocator's
//! check around a step, and the slow-step log.
//!
//! The bases are replays read at start-up from the folder `BROODLING_FUZZ_BASES` names, else
//! from `assets/fuzz/bases` (not tracked) when it exists, else from the games checked in under
//! `testdata/games`. Each is started once, played on its own commands to a few points, and kept
//! as a snapshot there; an input picks one with its first byte and is played from a copy of it.

#![allow(dead_code)] // Each target uses part of this.

pub mod orders;

use broodling_cli::count_alloc;
use broodling_core::Game;
use broodling_core::command::FrameCommands;
use broodling_core::frame::ReplayCursor;
use broodling_core::game::Inexact;
use broodling_core::setup::GameSetup;
use broodling_load::UserMap;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Where a base game was snapshot along its own replay.
const POINTS: [u32; 3] = [0, 60, 1500];

/// A step this slow is logged: normal steps take well under a millisecond.
pub const SLOW: Duration = Duration::from_millis(25);

/// One base game at one point of its replay.
pub struct Base {
    pub name: String,
    pub setup: GameSetup,
    pub users: UserMap,
    pub game: Game,
    /// The game each input plays in, made from this base so that copying it back allocates
    /// nothing: a copy made from another base would not hold this one's reserves.
    pub scratch: std::sync::Mutex<Game>,
}

/// The folder the base replays are read from, relative to the repository root.
pub fn bases_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("BROODLING_FUZZ_BASES") {
        return PathBuf::from(dir);
    }
    let local = PathBuf::from("assets/fuzz/bases");
    if local.is_dir() {
        local
    } else {
        "testdata/games".into()
    }
}

fn read_bases() -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<_> = std::fs::read_dir(bases_dir())
        .map(|d| d.filter_map(Result::ok).map(|e| e.path()).collect())
        .unwrap_or_default();
    files.retain(|p| p.extension().is_some_and(|e| e == "rep"));
    files.sort();
    files
        .into_iter()
        .filter_map(|p| {
            let name = p.file_stem()?.to_string_lossy().into_owned();
            Some((name, std::fs::read(&p).ok()?))
        })
        .collect()
}

/// Every base replay played on its own commands, snapshot at each of [`POINTS`] it reaches.
pub fn bases() -> &'static [Base] {
    static BASES: OnceLock<Vec<Base>> = OnceLock::new();
    BASES.get_or_init(build_bases)
}

fn build_bases() -> Vec<Base> {
    let mut out = Vec::new();
    for (name, bytes) in read_bases() {
        let Ok(mut loaded) = broodling_load::game_setup_from_replay(&bytes) else {
            continue;
        };
        let Ok(batches) = loaded.commands(loaded.setup.dispatch) else {
            continue;
        };
        let users = UserMap::from_slots(loaded.replay.slots());
        let setup = loaded.setup;
        let Ok(mut game) = Game::start(&setup) else {
            continue;
        };
        game.run_early_steps();
        let mut cursor = ReplayCursor::default();
        for point in POINTS {
            while game.frame < point && game.frame < loaded.frames {
                let c = cursor.take(&batches, game.frame).unwrap_or(&[]);
                game.step_frame(c);
            }
            if game.frame < point {
                break;
            }
            out.push(Base {
                name: format!("{name}@{point}"),
                setup: setup.clone(),
                users: users.clone(),
                game: game.copy_buffer(),
                scratch: std::sync::Mutex::new(game.copy_buffer()),
            });
        }
    }
    eprintln!("fuzz bases: {}", out.len());
    out
}

/// This base's scratch game, reset to the base.
pub fn scratch(base: &Base) -> std::sync::MutexGuard<'_, Game> {
    let mut g = base
        .scratch
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    g.copy_from(&base.game);
    g
}

/// One step with the allocation and time checks: a step that starts and ends exact must not
/// touch the allocator (`AGENTS.md`); a slow one is logged with the input.
pub fn checked_step(
    game: &mut Game,
    commands: &[broodling_core::command::PlayerCommand],
    what: &str,
    input: &[u8],
) {
    let exact = game.inexact().is_none();
    let frame = game.frame;
    let t = Instant::now();
    count_alloc::arm();
    game.step_frame(commands);
    let calls = count_alloc::disarm();
    let took = t.elapsed();
    if exact && game.inexact().is_none() && calls > 0 {
        panic!("{what}: {calls} allocator calls in an exact step at frame {frame}");
    }
    if took >= SLOW {
        log_slow(what, frame, took, input);
    }
}

/// Appends a slow step to `assets/fuzz/slow/<target>.log` with the input's bytes in hex.
pub fn log_slow(what: &str, frame: u32, took: Duration, input: &[u8]) {
    let dir = std::env::var_os("BROODLING_FUZZ_SLOW")
        .map_or_else(|| "assets/fuzz/slow".into(), PathBuf::from);
    let _ = std::fs::create_dir_all(&dir);
    let target = what.split(' ').next().unwrap_or("fuzz");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(format!("{target}.log")))
    {
        let hex: String = input.iter().map(|b| format!("{b:02x}")).collect();
        let _ = writeln!(f, "{} ms\t{what}\tframe {frame}\t{hex}", took.as_millis());
    }
}

/// With `BROODLING_FUZZ_MARKS` set to a directory, appends a line to `<target>.log` there for
/// each inexactness reason the input reached that its base had not (`before`), with the input
/// in hex the first time this process sees the reason: the marks a command stream alone can
/// reach, counted by running a corpus once (`-runs=0`).
pub fn note_marks(before: &[Inexact], game: &Game, what: &str, input: &[u8]) {
    static SEEN: Mutex<Vec<Inexact>> = Mutex::new(Vec::new());
    let Some(dir) = std::env::var_os("BROODLING_FUZZ_MARKS").map(PathBuf::from) else {
        return;
    };
    let target = what.split(' ').next().unwrap_or("fuzz");
    let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(format!("{target}.log")))
    else {
        return;
    };
    let mut seen = SEEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for r in game.inexact_reasons().filter(|r| !before.contains(r)) {
        let hex: String = if seen.contains(&r) {
            String::new()
        } else {
            seen.push(r);
            input.iter().map(|b| format!("{b:02x}")).collect()
        };
        let _ = writeln!(f, "{r:?}\t{what}\t{hex}");
    }
}

/// The frames an input may step: enough for its commands to act, few enough to keep the
/// fuzzer fast.
pub const MAX_FRAMES: u32 = 240;

/// Plays `batches` on `game` from its frame for at most [`MAX_FRAMES`] frames, each step checked.
pub fn play(game: &mut Game, batches: &[FrameCommands], what: &str, input: &[u8]) {
    let start = game.frame;
    let mut cursor = ReplayCursor::default();
    // The input's frames count from the base's.
    let end = start.saturating_add(MAX_FRAMES);
    while game.frame < end {
        let rel = game.frame - start;
        let c = cursor.take(batches, rel).unwrap_or(&[]);
        checked_step(game, c, what, input);
    }
}
