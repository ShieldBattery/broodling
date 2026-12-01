//! Captures on disk: each directory under `assets/oracle` with a replay and state dumps.

#![allow(dead_code)] // Each test binary uses part of this module.

use broodling_core::setup::GameSetup;
use broodling_core::terrain::{MapTiles, Terrain};
use std::path::{Path, PathBuf};
use std::sync::Arc;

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

/// One capture: its name, dump directory and replay.
pub struct Capture {
    pub name: String,
    pub dumps: PathBuf,
    pub replay: PathBuf,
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
        let mut loaded = broodling_load::game_setup_from_replay(&bytes).expect("replay loads");
        let commands = loaded.commands().expect("commands decode");
        (loaded.setup, commands)
    }
}

/// The map's terrain, built once per capture.
pub fn terrain(setup: &GameSetup) -> Arc<Terrain> {
    Arc::new(Terrain::build(&MapTiles::from(&setup.map)).expect("terrain builds"))
}
