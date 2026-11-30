//! Witnesses: checks of the specs' claims against dumps of the real game.
//!
//! Each claim becomes one [`Claim`] with an [`Outcome`]. A FAIL is a finding about the spec (or
//! about how this tool reads the dump), never something to tune away; a SKIPPED says what was
//! missing.

mod countdown;
mod creep;
mod finder;
mod init;
mod lists;
mod rng;
mod snap;
#[cfg(test)]
mod tests;
mod vision;

use crate::dump::Dump;
use crate::error::DumpError;
pub use creep::witness_creep_dir;
use snap::Snap;
use std::fmt;
use std::path::Path;
pub use vision::witness_vision_dir;

/// What a check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The claim held; the text says what was compared.
    Pass(String),
    /// The claim did not hold; the text says what the dump shows.
    Fail(String),
    /// The claim could not be checked; the text says why.
    Skipped(String),
}

/// One line of the witness output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claim {
    /// The claim, with the spec section it comes from.
    pub name: String,
    pub outcome: Outcome,
}

impl Claim {
    pub(crate) fn new(name: &str, outcome: Outcome) -> Self {
        Self {
            name: name.to_string(),
            outcome,
        }
    }

    /// True for a FAIL.
    pub const fn failed(&self) -> bool {
        matches!(self.outcome, Outcome::Fail(_))
    }
}

impl fmt::Display for Claim {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (tag, text) = match &self.outcome {
            Outcome::Pass(t) => ("PASS   ", t),
            Outcome::Fail(t) => ("FAIL   ", t),
            Outcome::Skipped(t) => ("SKIPPED", t),
        };
        write!(f, "{tag} {}: {text}", self.name)
    }
}

/// A dump with the name it was loaded under.
#[derive(Debug)]
pub struct Loaded {
    pub label: String,
    pub dump: Dump,
}

/// The result of loading a directory: the dumps that parsed and those that did not.
#[derive(Debug)]
pub struct LoadedDir {
    pub loaded: Vec<Loaded>,
    /// File stem and the reason, for each dump that failed to load.
    pub failed: Vec<(String, DumpError)>,
}

/// Load every state dump in `dir` (not recursive): each `<stem>.csv` with a `.bin` beside it,
/// skipping static dumps. Dumps that fail to parse are returned with their error rather than
/// aborting the rest.
pub fn load_state_dumps(dir: &Path) -> Result<LoadedDir, DumpError> {
    let io = |source| DumpError::Io {
        path: dir.to_path_buf(),
        source,
    };
    let mut stems = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(io)? {
        let path = entry.map_err(io)?.path();
        if path.extension().is_some_and(|e| e == "csv")
            && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
            && !stem.starts_with("static-")
        {
            stems.push(stem.to_string());
        }
    }
    stems.sort();
    let mut loaded = Vec::new();
    let mut failed = Vec::new();
    for stem in stems {
        match Dump::load(&dir.join(&stem)) {
            Ok(dump) if dump.meta().kind.as_deref() == Some("static") => {}
            Ok(dump) => loaded.push(Loaded { label: stem, dump }),
            Err(e) => failed.push((stem, e)),
        }
    }
    Ok(LoadedDir { loaded, failed })
}

/// Check the kernel spec against every dump in `dir`.
pub fn witness_kernel_dir(dir: &Path) -> Result<Vec<Claim>, DumpError> {
    let LoadedDir { loaded, failed } = load_state_dumps(dir)?;
    let mut claims: Vec<Claim> = failed
        .into_iter()
        .map(|(label, e)| Claim::new(&format!("load {label}"), Outcome::Skipped(e.to_string())))
        .collect();
    claims.extend(witness_kernel(&loaded));
    Ok(claims)
}

fn boundary_rank(boundary: &str) -> u8 {
    match boundary {
        "init" => 0,
        "frame_end" => 3,
        "objects" => 2,
        _ => 1,
    }
}

/// Check the kernel spec (`docs/spec/kernel.md`, with `game-start.md` for the early steps)
/// against `dumps`, in any order. One claim per line of output.
pub fn witness_kernel(dumps: &[Loaded]) -> Vec<Claim> {
    let mut claims = Vec::new();
    let mut snaps = Vec::new();
    for l in dumps {
        match Snap::read(&l.label, &l.dump) {
            Ok(s) => snaps.push(s),
            Err(e) => claims.push(Claim::new(
                &format!("read {}", l.label),
                Outcome::Skipped(format!("could not read the unit pool or globals: {e}")),
            )),
        }
    }
    snaps.sort_by(|a, b| {
        (a.step, boundary_rank(&a.boundary), &a.label).cmp(&(
            b.step,
            boundary_rank(&b.boundary),
            &b.label,
        ))
    });
    if snaps.is_empty() {
        claims.push(Claim::new(
            "kernel witness",
            Outcome::Skipped("no readable state dumps".into()),
        ));
        return claims;
    }
    claims.extend(init::claims(&snaps));
    claims.extend(lists::claims(&snaps));
    claims.extend(countdown::claims(&snaps));
    claims.extend(rng::claims(&snaps));
    claims
}

/// Join up to `max` items, noting how many were left out.
pub(crate) fn listed<T: fmt::Display>(items: &[T], max: usize) -> String {
    let shown: Vec<String> = items.iter().take(max).map(ToString::to_string).collect();
    if items.len() > max {
        format!("{} (+{} more)", shown.join(", "), items.len() - max)
    } else {
        shown.join(", ")
    }
}

/// PASS with `pass` if there are no `problems`, otherwise FAIL listing them.
pub(crate) fn verdict(problems: &[String], pass: String) -> Outcome {
    if problems.is_empty() {
        Outcome::Pass(pass)
    } else {
        Outcome::Fail(listed(problems, 4))
    }
}

/// Check the unit finder spec (`docs/spec/unit-finder.md`) against the state dumps of one run in
/// `dir`: static consistency of every dump, the insertion order at `init` and the moves between
/// consecutive steps.
pub fn witness_finder_dir(dir: &Path) -> Result<Vec<Claim>, DumpError> {
    let LoadedDir { loaded, failed } = load_state_dumps(dir)?;
    let mut claims: Vec<Claim> = failed
        .into_iter()
        .map(|(label, e)| Claim::new(&format!("load {label}"), Outcome::Skipped(e.to_string())))
        .collect();
    claims.extend(finder::claims(&loaded));
    Ok(claims)
}
