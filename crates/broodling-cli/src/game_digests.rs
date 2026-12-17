//! The game digests (`testdata/games/digests.tsv`): the engine's state digests of every whole game
//! checked in under `testdata/games`, so that the engine can be held to them from a bare clone.
//!
//! Each replay is played in the modes it has ([`Mode`]) to its end, or to a frame limit, and
//! `Game::digest` sampled every [`EVERY`] frames and at the last frame
//! ([`crate::digests::samples_to`]). One line per replay and mode, sorted by file name and then
//! `sb` before `stock`, tab-separated: the file name, the mode, `verified=<frame>` or
//! `unverified` from `testdata/games/verified.tsv`, then the samples, or `refused:<stage>` where
//! the replay does not load or start. No path is printed.

use crate::digests::{parallel_map, samples_to};
use crate::scenario_digests::parting;
use crate::{Session, repo};
use broodling_core::setup::Dispatch;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Frames between digests.
pub const EVERY: u32 = 500;

/// The checked-in games and their digests, under the repository root.
pub const FOLDER: &str = "testdata/games";

/// The name of the table of what the real game checked, in the games folder.
pub const VERIFIED: &str = "verified.tsv";

/// The name of the checked-in digests, in the games folder.
pub const DIGESTS: &str = "digests.tsv";

/// How a replay is played.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mode {
    /// A ShieldBattery replay as ShieldBattery plays it: the setup as the loader gives it.
    Sb,
    /// Any replay as the unmodified game plays it.
    Stock,
}

impl Mode {
    /// The mode's name in the files.
    pub fn name(self) -> &'static str {
        match self {
            Self::Sb => "sb",
            Self::Stock => "stock",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "sb" => Some(Self::Sb),
            "stock" => Some(Self::Stock),
            _ => None,
        }
    }
}

/// The games folder of this repository.
pub fn games_folder() -> PathBuf {
    repo().join(FOLDER)
}

/// The checked-in file's header.
pub fn header() -> String {
    let text = format!(
        "The engine's state digests of each whole game in this folder: its replay played to its\n\
         end, and `Game::digest` taken every {EVERY} frames and at the last. One line a game and\n\
         mode, by file name (`sb` before `stock`): the file, the mode, the verified marker, then\n\
         `frame=digest`. A game that does not load or start is `refused:<stage>`; a run that\n\
         leaves the exact contract ends with `frame!inexact <first frame>: <reason>`.\n\
         \n\
         Modes: `sb` plays a ShieldBattery replay as ShieldBattery plays it, with the setup\n\
         exactly as the loader gives it. `stock` plays any replay as the unmodified game does:\n\
         for a ShieldBattery replay, its setup with the ShieldBattery behavior taken out. A\n\
         replay that is not a ShieldBattery replay has only a `stock` line.\n\
         \n\
         `verified=<frame>` means the real game checked the run up to and including that frame\n\
         ({VERIFIED} says what that means and holds the frame). The entries past it, and the\n\
         `unverified` lines, are regression pins only: they hold the engine to what it does\n\
         now, not to what the real game does.\n\
         \n\
         Checked by `cargo test -p broodling-cli --test game_digests`: a debug build checks the\n\
         first 2000 frames of each game, `--release` checks every game to its end. Regenerate\n\
         only once a change is verified against the real game:\n\
         \x20 cargo run --release -p broodling-cli --bin broodling -- game-digests \
         --out {FOLDER}/{DIGESTS}\n"
    );
    text.lines()
        .map(|l| match l {
            "" => "#\n".to_string(),
            l => format!("# {l}\n"),
        })
        .collect()
}

/// The rows of a verified table: the frame each file and mode was checked to. Comment lines and
/// blank lines are ignored; a row that is not `file`, `mode`, `frame`, with a known mode and a
/// number for the frame, or that repeats an earlier one, is an error.
pub fn parse_verified(text: &str) -> Result<BTreeMap<(String, Mode), u32>, String> {
    let mut rows = BTreeMap::new();
    let lines = text
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim_end);
    for (i, line) in lines.enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let bad = |why: &str| format!("{VERIFIED} line {}: {why}: `{line}`", i + 1);
        let fields: Vec<&str> = line.split('\t').collect();
        let [file, mode, frame] = fields[..] else {
            return Err(bad("expected `file`, `mode` and `frame`, tab-separated"));
        };
        let mode = Mode::parse(mode).ok_or_else(|| bad("the mode is not `sb` or `stock`"))?;
        let frame = frame
            .parse::<u32>()
            .map_err(|_| bad("the frame is not a number"))?;
        if rows.insert((file.to_string(), mode), frame).is_some() {
            return Err(bad("the file and mode repeat an earlier row"));
        }
    }
    Ok(rows)
}

/// A replay loaded, in `mode`, and started: the stage that refused it if it was.
fn open(bytes: &[u8], mode: Mode) -> Result<Session, &'static str> {
    let mut loaded = broodling_load::game_setup_from_replay(bytes).map_err(|e| match e {
        broodling_load::LoadError::Malformed(_) => "malformed",
        _ => "load",
    })?;
    let dispatch = match mode {
        Mode::Sb => loaded.setup.dispatch,
        Mode::Stock => Dispatch::Stock,
    };
    let batches = loaded.commands(dispatch).map_err(|_| "commands")?;
    let setup = match mode {
        Mode::Sb => loaded.setup,
        Mode::Stock => loaded.setup.into_stock_playback(),
    };
    Session::start(setup, batches, loaded.frames).map_err(|_| "start")
}

/// The modes a replay is played in: both for a ShieldBattery replay, `stock` alone for any other,
/// and for one that does not load.
fn modes(bytes: &[u8]) -> Vec<Mode> {
    match broodling_load::game_setup_from_replay(bytes) {
        Ok(loaded) if loaded.setup.multiplayer => vec![Mode::Sb, Mode::Stock],
        _ => vec![Mode::Stock],
    }
}

/// The listing of the replays in `dir` (every `.rep`), in file name order, `sb` before `stock`,
/// on `workers` threads, each game played to its end or to frame `limit` (`u32::MAX` for none).
/// The verified marks come from `dir`'s `verified.tsv`, which must be valid and name only games
/// and modes the listing has.
pub fn listing(dir: &Path, limit: u32, workers: usize) -> Result<String, String> {
    let io = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(|e| io(dir, e))? {
        let path = entry.map_err(|e| io(dir, e))?.path();
        if path.extension().is_some_and(|x| x == "rep")
            && let Some(name) = path.file_name().and_then(|n| n.to_str())
        {
            files.push((
                name.to_string(),
                std::fs::read(&path).map_err(|e| io(&path, e))?,
            ));
        }
    }
    files.sort();
    let verified_path = dir.join(VERIFIED);
    let verified = parse_verified(
        &std::fs::read_to_string(&verified_path).map_err(|e| io(&verified_path, e))?,
    )?;
    let mut jobs: Vec<(&str, &[u8], Mode)> = Vec::new();
    for (name, bytes) in &files {
        jobs.extend(
            modes(bytes)
                .into_iter()
                .map(|m| (name.as_str(), &bytes[..], m)),
        );
    }
    for (file, mode) in verified.keys() {
        if !files.iter().any(|(n, _)| n == file) {
            return Err(format!("{VERIFIED}: `{file}` is not a game in the folder"));
        }
        if !jobs.iter().any(|(n, _, m)| n == file && m == mode) {
            return Err(format!(
                "{VERIFIED}: `{file}` has no `{}` line to verify",
                mode.name()
            ));
        }
    }
    let lines = parallel_map(&jobs, workers, |&(name, bytes, mode)| {
        let entries = match open(bytes, mode) {
            Ok(mut s) => samples_to(&mut s, EVERY, limit).join("\t"),
            Err(stage) => format!("refused:{stage}"),
        };
        let mark = verified
            .get(&(name.to_string(), mode))
            .map_or_else(|| "unverified".to_string(), |f| format!("verified={f}"));
        format!("{name}\t{}\t{mark}\t{entries}", mode.name())
    });
    let mut out = String::new();
    for line in lines {
        let _ = writeln!(out, "{line}");
    }
    Ok(out)
}

/// The leading frame number of an entry, if it has one.
fn frame_of(entry: &str) -> Option<u32> {
    let digits: String = entry.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// The differences between a checked-in listing and a played one, one line per game and mode that
/// differs: where its entries part, from the last equal entry's frame to the first differing one's,
/// or its changed verified marker. Comment lines, blank lines and line endings are ignored. With a
/// `limit` of a run that stopped early, only entries at or below that frame are compared.
pub fn compare(expected: &str, actual: &str, limit: u32) -> Vec<String> {
    type Key<'a> = (&'a str, &'a str);
    fn lines(s: &str, limit: u32) -> BTreeMap<Key<'_>, Vec<&str>> {
        s.trim_start_matches('\u{feff}')
            .lines()
            .map(str::trim_end)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(|l| {
                let mut fields = l.split('\t');
                let key = (fields.next().unwrap_or(""), fields.next().unwrap_or(""));
                let mark = fields.next();
                let rest = mark
                    .into_iter()
                    .chain(fields.filter(|e| frame_of(e).is_none_or(|f| f <= limit)));
                (key, rest.collect())
            })
            .collect()
    }
    let (expected, actual) = (lines(expected, limit), lines(actual, limit));
    let keys: BTreeSet<Key<'_>> = expected.keys().chain(actual.keys()).copied().collect();
    let mut out = Vec::new();
    for key in keys {
        let name = format!("{} ({})", key.0, key.1);
        match (expected.get(&key), actual.get(&key)) {
            (Some(_), None) => out.push(format!("{name}: in the checked-in file, not played")),
            (None, Some(_)) => out.push(format!("{name}: played, not in the checked-in file")),
            (Some(e), Some(a)) if e != a => out.push(format!("{name}: {}", parting(e, a))),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_modes_of_one_game_are_compared_apart() {
        let file =
            "g.rep\tsb\tunverified\t500=01\t900=02\ng.rep\tstock\tunverified\t500=01\t900=02\n";
        let moved =
            "g.rep\tsb\tunverified\t500=01\t900=02\ng.rep\tstock\tunverified\t500=01\t900=ff\n";
        assert!(compare(file, file, u32::MAX).is_empty());
        assert_eq!(
            compare(file, moved, u32::MAX),
            [
                "g.rep (stock): differs between frame 500 and frame 900: checked in `900=02`, now `900=ff`"
            ]
        );
        let sb_only = "g.rep\tsb\tunverified\t500=01\t900=02\n";
        assert_eq!(
            compare(file, sb_only, u32::MAX),
            ["g.rep (stock): in the checked-in file, not played"]
        );
        assert_eq!(
            compare(sb_only, file, u32::MAX),
            ["g.rep (stock): played, not in the checked-in file"]
        );
    }

    #[test]
    fn a_limited_run_is_held_to_the_entries_up_to_its_limit() {
        let file = "# header\n\ng.rep\tstock\tunverified\t500=01\t1000=02\t1200=03\r\n";
        let limited = "g.rep\tstock\tunverified\t500=01\t1000=02\n";
        assert!(compare(file, limited, 1000).is_empty());
        assert_eq!(
            compare(file, limited, u32::MAX),
            [
                "g.rep (stock): differs between frame 1000 and frame 1200: checked in `1200=03`, now `(nothing)`"
            ]
        );
        let changed = "g.rep\tstock\tunverified\t500=01\t1000=ff\n";
        assert_eq!(
            compare(file, changed, 1000),
            [
                "g.rep (stock): differs between frame 500 and frame 1000: checked in `1000=02`, now `1000=ff`"
            ]
        );
        let stops = "g.rep\tstock\tunverified\t500=01\n";
        assert_eq!(compare(file, stops, 1000).len(), 1);
        let refused = "g.rep\tstock\tunverified\trefused:start\n";
        assert_eq!(compare(refused, refused, 500), [] as [String; 0]);
        assert_eq!(compare(file, refused, 500).len(), 1);
    }

    #[test]
    fn a_changed_verified_marker_is_reported() {
        let file = "g.rep\tsb\tverified=900\t500=01\n";
        let now = "g.rep\tsb\tunverified\t500=01\n";
        assert_eq!(
            compare(file, now, u32::MAX),
            ["g.rep (sb): marked `verified=900`, now `unverified`"]
        );
    }

    #[test]
    fn the_verified_table_is_read_strictly() {
        let ok = "# note\n\na.rep\tsb\t12\r\na.rep\tstock\t7\n";
        let rows = parse_verified(ok).unwrap();
        assert_eq!(rows[&("a.rep".to_string(), Mode::Sb)], 12);
        assert_eq!(rows[&("a.rep".to_string(), Mode::Stock)], 7);
        for bad in [
            "a.rep\tsb\n",
            "a.rep\tlive\t3\n",
            "a.rep\tsb\tsoon\n",
            "a.rep\tsb\t3\textra\n",
            "a.rep\tsb\t3\na.rep\tsb\t4\n",
        ] {
            assert!(parse_verified(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_header_is_ignored_and_names_no_games() {
        let h = header();
        assert!(h.lines().all(|l| l.starts_with('#')));
        assert!(compare(&h, "", u32::MAX).is_empty());
    }
}
