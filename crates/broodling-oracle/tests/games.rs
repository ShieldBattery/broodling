//! The checked-in games (`testdata/games`) held to the captures of the real game. Built with the
//! `captures` feature only; run with `--release --features captures --test games`.
//!
//! A row of `verified.tsv` (`file`, `mode`, `frame`) claims that up to and including `frame` the
//! engine's state equaled every dump of the real game playing that replay in that mode, with no
//! inexactness before. For each row this test
//!
//! 1. finds the captures on disk of exactly that replay, in that mode, on the 32-bit client at
//!    a replay speed that plays it as the digests do ([`plays_as_the_digests`]), and requires
//!    the greatest [`FRONTIERS`] frame among them to be at least the row's frame;
//! 2. plays the replay of the capture with that frontier as `replay_run` plays it, without the
//!    dumps, and requires `Game::digest` at every multiple of [`EVERY`] frames up to the row's
//!    frame to equal the entry `digests.tsv` holds for it. Those digests are made from the
//!    loader's default setup, on the 64-bit client, so equal digests show that they are of the
//!    very run the dumps checked. The run goes on to the frontier, and a notice names the rows
//!    whose digests stay equal that far, which could be raised to it. A row whose digests part
//!    before the frontier is as high as it can be: the two clients differ from there;
//! 3. requires `digests.tsv` to mark the game and mode `verified=<frame>`, with the row's frame.
//!
//! A row whose game has no such capture on disk is named in a notice, and the test fails when no
//! row can be checked. Rows run in parallel (`BROODLING_TEST_THREADS` sets the workers).

mod common;

use broodling_core::Game;
use broodling_core::frame::ReplayCursor;
use broodling_core::ruleset::ClientBuild;
use broodling_oracle::captures::{Capture, PlaybackMode, oracle_dir};
use broodling_oracle::replay;
use common::frontiers::FRONTIERS;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Frames between the digests `digests.tsv` holds.
const EVERY: u32 = 500;

/// The replay speed of the captures a row is held to, unless the game's state depends on the
/// speed: the default, Fastest at 16x.
const SPEED: (u8, u32) = (6, 16);

/// Whether a capture in `mode` at replay speed `speed` plays a game as its digests do. The
/// digests are of the loader's default setup, which gives a Use Map Settings game the trigger
/// frame time `live_ms` it was played at (`docs/spec/map-settings.md` 6). ShieldBattery playback
/// counts the trigger waits down by that at every speed; stock playback counts them by the
/// replay speed, so only a stock capture at a speed with that frame time is of the same run.
/// Nothing else in a game follows the speed, and every other game is held to the default.
fn plays_as_the_digests(live_ms: Option<u32>, mode: PlaybackMode, speed: (u8, u32)) -> bool {
    match (live_ms, mode) {
        (Some(_), PlaybackMode::ShieldBattery) => true,
        (Some(ms), PlaybackMode::Stock) => broodling_load::replay_frame_ms(speed.0, speed.1) == ms,
        (None, _) => speed == SPEED,
    }
}

/// The trigger frame time the loader's default setup gives the game in `bytes`: `None` for a
/// game that is not Use Map Settings, or that does not load.
fn live_trigger_ms(bytes: &[u8]) -> Option<u32> {
    let options = broodling_load::LoadOptions::ACCEPT_MALFORMED;
    let loaded = broodling_load::game_setup_from_replay_with(bytes, options).ok()?;
    loaded.setup.ums.as_ref().map(|u| u.trigger_frame_ms)
}

fn games() -> PathBuf {
    common::repo().join("testdata/games")
}

/// A checked-in table's rows: comment and blank lines dropped, each line split at its tabs.
fn table(name: &str) -> Vec<Vec<String>> {
    let path = games().join(name);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{}: does not read: {e}", path.display()));
    text.trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.split('\t').map(str::to_string).collect())
        .collect()
}

/// One row of `verified.tsv`.
struct Row {
    file: String,
    mode: String,
    frame: u32,
}

impl Row {
    fn playback(&self) -> PlaybackMode {
        match self.mode.as_str() {
            "sb" => PlaybackMode::ShieldBattery,
            "stock" => PlaybackMode::Stock,
            m => panic!(
                "verified.tsv: {}: the mode `{m}` is not `sb` or `stock`",
                self.file
            ),
        }
    }
}

impl std::fmt::Display for Row {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.file, self.mode)
    }
}

/// One game and mode of `digests.tsv`: its verified marker, and its entries by frame.
struct Digests {
    mark: String,
    entries: BTreeMap<u32, String>,
}

fn digests() -> BTreeMap<(String, String), Digests> {
    let mut out = BTreeMap::new();
    for fields in table("digests.tsv") {
        let [file, mode, mark, entries @ ..] = &fields[..] else {
            panic!("digests.tsv: a line with fewer than three fields: {fields:?}");
        };
        let entries = entries
            .iter()
            .filter_map(|e| {
                let digits: String = e.chars().take_while(char::is_ascii_digit).collect();
                Some((digits.parse().ok()?, e.clone()))
            })
            .collect();
        let d = Digests {
            mark: mark.clone(),
            entries,
        };
        out.insert((file.clone(), mode.clone()), d);
    }
    out
}

/// `Game::digest` at every multiple of [`EVERY`] up to frame `last`, the capture's replay `bytes`
/// played as `replay_run` plays it: [`replay::load`], `Game::start`, the two early object steps,
/// then each frame's commands, object step and trigger step. A run that leaves the exact contract
/// stops with an error.
fn play(cap: &Capture, bytes: &[u8], last: u32) -> Result<Vec<(u32, u64)>, String> {
    let (setup, batches, _) = replay::load(cap, bytes)?;
    let mut game = Game::start(&setup).map_err(|e| format!("the game does not start: {e}"))?;
    game.step_objects();
    game.step_objects();
    let mut cursor = ReplayCursor::default();
    let mut out = Vec::new();
    let end = last - last % EVERY;
    while game.frame < end {
        let commands = cursor.take(&batches, game.frame).unwrap_or(&[]);
        game.step_frame_objects(commands);
        game.step_triggers();
        if let Some(e) = game.inexact() {
            return Err(format!(
                "the run left the exact contract at frame {}: {:?}",
                e.frame, e.reason
            ));
        }
        if game.frame.is_multiple_of(EVERY) {
            out.push((game.frame, game.digest()));
        }
    }
    Ok(out)
}

/// A row to play: the capture with the greatest frontier among the row's, and its replay.
struct Job<'a> {
    row: &'a Row,
    cap: &'a Capture,
    /// The capture's frontier, at least the row's frame.
    reached: u32,
    bytes: &'a [u8],
    expected: &'a Digests,
}

/// What a job found against `digests.tsv`: the digests compared up to the row's frame and
/// whether they stay equal on to the capture's frontier, or the reason the row fails.
fn check(job: &Job<'_>) -> Result<(usize, bool), String> {
    let (row, cap) = (job.row, &job.cap.name);
    let lower = "the row must be lowered or the game dropped";
    let ours = play(job.cap, job.bytes, job.reached)
        .map_err(|e| format!("{row}, played as capture {cap}: {e}; {lower}"))?;
    let mut compared = 0;
    for &(frame, digest) in &ours {
        let want = job.expected.entries.get(&frame);
        let have = format!("{frame}={digest:016x}");
        if frame > row.frame {
            if want != Some(&have) {
                return Ok((compared, false));
            }
            continue;
        }
        compared += 1;
        if want != Some(&have) {
            return Err(format!(
                "{row} frame {frame}: digests.tsv holds {}, the run that capture {cap} checked \
                 reaches `{have}`; {lower}",
                want.map_or_else(|| "nothing".to_string(), |w| format!("`{w}`"))
            ));
        }
    }
    Ok((compared, true))
}

#[test]
fn the_verified_games_are_the_runs_the_captures_checked() {
    let rows: Vec<Row> = table("verified.tsv")
        .into_iter()
        .map(|fields| {
            let [file, mode, frame] = &fields[..] else {
                panic!("verified.tsv: not `file`, `mode` and `frame`: {fields:?}");
            };
            let frame = frame.parse().unwrap_or_else(|_| {
                panic!("verified.tsv: {file}: the frame `{frame}` is not a number")
            });
            Row {
                file: file.clone(),
                mode: mode.clone(),
                frame,
            }
        })
        .collect();
    let digests = digests();
    let games: BTreeMap<&str, Vec<u8>> = rows
        .iter()
        .map(|r| {
            let path = games().join(&r.file);
            let bytes = std::fs::read(&path)
                .unwrap_or_else(|e| panic!("{}: does not read: {e}", path.display()));
            (r.file.as_str(), bytes)
        })
        .collect();
    let live_ms: BTreeMap<&str, Option<u32>> = games
        .iter()
        .map(|(&file, bytes)| (file, live_trigger_ms(bytes)))
        .collect();
    // The 32-bit captures whose replay is as long as a game's, with it.
    let caps: Vec<(Capture, Vec<u8>)> = common::discover_all()
        .into_iter()
        .filter(|c| c.client == ClientBuild::Bits32)
        .filter(|c| {
            std::fs::metadata(&c.replay)
                .is_ok_and(|m| games.values().any(|g| g.len() as u64 == m.len()))
        })
        .map(|c| {
            let bytes = std::fs::read(&c.replay)
                .unwrap_or_else(|e| panic!("{}: does not read: {e}", c.replay.display()));
            (c, bytes)
        })
        .collect();
    let frontier = |name: &str| FRONTIERS.iter().find(|(n, _)| *n == name).map(|&(_, f)| f);
    let mut failures = Vec::new();
    let mut unmatched = Vec::new();
    let mut raisable = Vec::new();
    let mut jobs = Vec::new();
    let mut checked = 0;
    for row in &rows {
        let game = &games[row.file.as_str()];
        let mine: Vec<&(Capture, Vec<u8>)> = caps
            .iter()
            .filter(|(c, b)| b == game && c.mode == row.playback())
            .filter(|(c, _)| plays_as_the_digests(live_ms[row.file.as_str()], c.mode, c.speed))
            .collect();
        if mine.is_empty() {
            unmatched.push(row.to_string());
            continue;
        }
        checked += 1;
        let names: Vec<&str> = mine.iter().map(|(c, _)| c.name.as_str()).collect();
        let best = mine
            .iter()
            .filter_map(|(c, b)| Some((frontier(&c.name)?, c, b)))
            .max_by_key(|&(f, ..)| f);
        let Some(expected) = digests.get(&(row.file.clone(), row.mode.clone())) else {
            failures.push(format!("{row}: no line in digests.tsv"));
            continue;
        };
        let mark = format!("verified={}", row.frame);
        if expected.mark != mark {
            failures.push(format!(
                "{row}: digests.tsv marks it `{}`, verified.tsv says `{mark}`",
                expected.mark
            ));
        }
        let Some((reached, cap, bytes)) = best else {
            failures.push(format!(
                "{row}: verified to frame {}, but none of its captures has a frontier ({})",
                row.frame,
                names.join(", ")
            ));
            continue;
        };
        if reached < row.frame {
            failures.push(format!(
                "{row}: verified to frame {}, but its captures' greatest frontier is {reached} \
                 ({}); the row must be lowered",
                row.frame, cap.name
            ));
        }
        jobs.push(Job {
            row,
            cap,
            reached: reached.max(row.frame),
            bytes,
            expected,
        });
    }
    let results = common::par_map(
        &jobs,
        |j| j.reached as usize,
        |j| common::guarded(|| check(j)).and_then(|r| r),
    );
    let mut compared = 0;
    for (job, r) in jobs.iter().zip(results) {
        match r {
            Ok((n, equal_to_frontier)) => {
                compared += n;
                if equal_to_frontier && job.reached > job.row.frame {
                    raisable.push(format!(
                        "{} {} to {} ({})",
                        job.row, job.row.frame, job.reached, job.cap.name
                    ));
                }
                println!(
                    "{}: {n} digests to frame {} equal, played as capture {}",
                    job.row, job.row.frame, job.cap.name
                );
            }
            Err(e) => failures.push(e),
        }
    }
    println!("{checked} rows checked, {compared} digests compared");
    if !unmatched.is_empty() {
        common::notice(&format!(
            "verified.tsv: {} rows have no capture of their game and mode on disk (32-bit client, \
             the digests' replay speed), so not checked: {}",
            unmatched.len(),
            unmatched.join(", ")
        ));
    }
    if !raisable.is_empty() {
        common::notice(&format!(
            "verified.tsv: {} rows could be raised to their captures' frontier: {}",
            raisable.len(),
            raisable.join(", ")
        ));
    }
    assert!(
        checked > 0,
        "no row of verified.tsv has a capture of its game and mode in {}",
        oracle_dir().display()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
