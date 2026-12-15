//! The scenario digests (`scenarios/digests.tsv`): the engine's state digests of every scenario
//! under `scenarios/`, checked in so that the engine can be held to the state its captures
//! verified on a machine with only a StarCraft install (`docs/scenarios.md` 5).
//!
//! Each scenario's replay is built in memory from its text and the base map in the game's maps
//! folder ([`maps_folder`]), played to its end, and `Game::digest` sampled every [`EVERY`] frames
//! and at the last frame ([`crate::digests::samples`]). One line per scenario, by name,
//! tab-separated: the name, `verified` or `unverified` ([`UNVERIFIED`]), then the samples, or
//! `refused:<stage>` where the tool (`build`) or the engine refuses the replay. No path is
//! printed.

use crate::digests::{parallel_map, samples};
use crate::soak::open_bytes;
use broodling_scenario::BuildError;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Frames between digests: a difference is placed within this many frames.
pub const EVERY: u32 = 25;

/// The environment variable naming the game's maps folder.
pub const MAPS_VAR: &str = "BROODLING_MAPS";

/// The scenarios whose digests no capture of the real game backs, and why. Every other
/// scenario's capture is enrolled in the oracle tests and matches at every dump, which the oracle
/// crate's `scenario_frontiers` test holds the checked-in file to against `FRONTIERS`.
pub const UNVERIFIED: &[(&str, &str)] = &[
    (
        "destination-256",
        "its capture is not enrolled: the engine leaves the exact contract at the action",
    ),
    (
        "trigsplit-halves",
        "no capture: the real game loads no game from it, and the tool refuses it",
    ),
    (
        "trigsplit-odd",
        "no capture: the real game loads no game from it, and the tool refuses it",
    ),
];

/// The game's maps folder: [`MAPS_VAR`], else a standard install's.
pub fn maps_folder() -> PathBuf {
    std::env::var_os(MAPS_VAR).map_or_else(|| broodling_scenario::DEFAULT_MAPS.into(), Into::into)
}

/// The checked-in file's header.
pub fn header() -> String {
    let unverified: String = UNVERIFIED
        .iter()
        .map(|(name, why)| format!("  {name}: {why}\n"))
        .collect();
    let text = format!(
        "The engine's state digests of each scenario in this folder (docs/scenarios.md 5): its\n\
         replay built from its text and the game's bundled maps, played to its end, and\n\
         `Game::digest` taken every {EVERY} frames and at the last. One line a scenario, by\n\
         name: the name, `verified` where its capture from the real game is enrolled in the\n\
         oracle tests and matches at every dump, else `unverified`, then `frame=digest`. A run\n\
         that leaves the exact contract ends with `frame!inexact <first frame>: <reason>`.\n\
         Unverified, so regression pins only:\n\
         {unverified}\n\
         Checked by `cargo test -p broodling-cli --test scenario_digests` ({MAPS_VAR} names\n\
         the maps folder). Regenerate only once a change is verified against the real game's\n\
         captures:\n\
         \x20 cargo run --release -p broodling-cli --bin broodling -- scenario-digests \
         --out scenarios/digests.tsv\n"
    );
    text.lines()
        .map(|l| match l {
            "" => "#\n".to_string(),
            l => format!("# {l}\n"),
        })
        .collect()
}

/// The listing of the scenarios in `dir` (every `.txt`), in name order, on `workers` threads.
/// [`BuildError::Map`] names the first base map that could not be read; a scenario the tool
/// refuses is listed as such, and any other error is [`BuildError::Scenario`].
pub fn listing(dir: &Path, maps: &Path, workers: usize) -> Result<String, BuildError> {
    let io = |p: &Path, e: std::io::Error| BuildError::Scenario(format!("{}: {e}", p.display()));
    let mut texts: Vec<(String, PathBuf)> = std::fs::read_dir(dir)
        .map_err(|e| io(dir, e))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .filter_map(|p| Some((p.file_stem()?.to_str()?.to_string(), p)))
        .collect();
    texts.sort();
    let lines = parallel_map(&texts, workers, |(name, path)| {
        let text = std::fs::read_to_string(path).map_err(|e| io(path, e))?;
        let mark = if UNVERIFIED.iter().any(|(n, _)| n == name) {
            "unverified"
        } else {
            "verified"
        };
        let entries = match broodling_scenario::build_from_text(&text, maps) {
            Err(e @ BuildError::Map(_)) => return Err(e),
            Err(BuildError::Scenario(_)) => "refused:build".to_string(),
            Ok(replay) => match open_bytes(&replay, false) {
                Ok(mut o) => samples(&mut o.session, EVERY).join("	"),
                Err(e) => format!("refused:{}", e.stage),
            },
        };
        Ok(format!("{name}	{mark}	{entries}"))
    });
    let mut out = String::new();
    for line in lines {
        let _ = writeln!(out, "{}", line?);
    }
    Ok(out)
}

/// The differences between two listings, one line per scenario that differs: where its entries
/// part, from the last equal entry's frame to the first differing one's. Comment lines, blank
/// lines and line endings are ignored.
pub fn compare(expected: &str, actual: &str) -> Vec<String> {
    fn lines(s: &str) -> BTreeMap<&str, Vec<&str>> {
        s.trim_start_matches('\u{feff}')
            .lines()
            .map(str::trim_end)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(|l| {
                let mut fields = l.split('\t');
                (fields.next().unwrap_or(""), fields.collect())
            })
            .collect()
    }
    let (expected, actual) = (lines(expected), lines(actual));
    let names: BTreeSet<&str> = expected.keys().chain(actual.keys()).copied().collect();
    let mut out = Vec::new();
    for name in names {
        match (expected.get(name), actual.get(name)) {
            (Some(_), None) => out.push(format!("{name}: in the checked-in file, not played")),
            (None, Some(_)) => out.push(format!("{name}: played, not in the checked-in file")),
            (Some(e), Some(a)) if e != a => out.push(format!("{name}: {}", parting(e, a))),
            _ => {}
        }
    }
    out
}

/// Where two lines' fields part: the marker, or the window of the first differing entry.
pub(crate) fn parting(expected: &[&str], actual: &[&str]) -> String {
    if expected.first() != actual.first() {
        let mark = |f: &[&str]| f.first().copied().unwrap_or("").to_string();
        return format!("marked `{}`, now `{}`", mark(expected), mark(actual));
    }
    let (e, a) = (&expected[1..], &actual[1..]);
    let i = e.iter().zip(a).take_while(|(x, y)| x == y).count();
    let frame =
        |entry: &str| -> String { entry.chars().take_while(char::is_ascii_digit).collect() };
    let from = i.checked_sub(1).map_or_else(
        || "the start".to_string(),
        |j| format!("frame {}", frame(e[j])),
    );
    let first = e.get(i).or(a.get(i)).map_or_else(String::new, |x| frame(x));
    let show = |f: &[&str]| f.get(i).copied().unwrap_or("(nothing)").to_string();
    format!(
        "differs between {from} and frame {first}: checked in `{}`, now `{}`",
        show(e),
        show(a)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_difference_is_placed_between_the_last_equal_entry_and_the_first_differing_one() {
        let file = "# header\n\na\tverified\t25=01\t50=02\t60=03\r\nb\tverified\t25=0a\n";
        assert!(
            compare(
                file,
                "b\tverified\t25=0a\na\tverified\t25=01\t50=02\t60=03\n"
            )
            .is_empty()
        );
        let moved = "a\tverified\t25=01\t50=ff\t60=03\nb\tverified\t25=0a\n";
        assert_eq!(
            compare(file, moved),
            ["a: differs between frame 25 and frame 50: checked in `50=02`, now `50=ff`"]
        );
        let first = "a\tverified\t25=00\t50=02\t60=03\nb\tverified\t25=0a\n";
        assert!(compare(file, first)[0].starts_with("a: differs between the start and frame 25"));
        let inexact = "a\tverified\t25=01\t50!inexact 33: x\nb\tverified\t25=0a\n";
        assert_eq!(
            compare(file, inexact),
            [
                "a: differs between frame 25 and frame 50: checked in `50=02`, now `50!inexact 33: x`"
            ]
        );
        let shorter = "a\tverified\t25=01\t50=02\nb\tverified\t25=0a\n";
        assert_eq!(
            compare(file, shorter),
            ["a: differs between frame 50 and frame 60: checked in `60=03`, now `(nothing)`"]
        );
    }

    #[test]
    fn missing_scenarios_and_markers_are_named() {
        let file = "a\tverified\t25=01\nb\tverified\t25=0a\n";
        let now = "a\tunverified\t25=01\nc\tverified\t25=0a\n";
        assert_eq!(
            compare(file, now),
            [
                "a: marked `verified`, now `unverified`",
                "b: in the checked-in file, not played",
                "c: played, not in the checked-in file",
            ]
        );
    }

    #[test]
    fn the_header_is_ignored_and_names_the_unverified() {
        let h = header();
        assert!(h.lines().all(|l| l.starts_with('#')));
        assert!(UNVERIFIED.iter().all(|(n, _)| h.contains(n)));
        assert!(compare(&h, "").is_empty());
    }
}
