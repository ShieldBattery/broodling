//! Builds the local fuzz corpora under `assets/fuzz/corpus/<target>/` from the replays under
//! `assets/` (the enrolled captures' and the scenarios'), or with none there, from the games
//! checked in under `testdata/games`. Nothing it writes is tracked: the replays under `assets/`
//! may come from the owner's folder (`AGENTS.md`). The committed seeds are `seed_gen`'s.
//!
//! Run from the repository root: `cargo run --manifest-path fuzz/Cargo.toml --bin corpus_gen`.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use broodrep::{Replay, ReplaySection};

/// Replays above this are left out: the fuzzer's inputs stay small.
const MAX_REPLAY: usize = 160 * 1024;
/// A command stream seed's length.
const MAX_STREAM: usize = 8 * 1024;

/// The replays directly in `dir`.
fn replays_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "rep"))
        .collect()
}

fn replays(assets: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for dir in ["oracle", "scenarios"] {
        let root = assets.join(dir);
        let Ok(entries) = fs::read_dir(&root) else {
            continue;
        };
        out.extend(replays_in(&root));
        for e in entries.filter_map(Result::ok) {
            let p = e.path();
            if p.is_dir() {
                out.extend(replays_in(&p));
            }
        }
    }
    if out.is_empty() {
        out = replays_in(Path::new("testdata/games"));
    }
    out.sort();
    out.dedup_by(|a, b| fs::read(&*a).ok() == fs::read(&*b).ok());
    out
}

fn write(dir: &Path, name: &str, data: &[u8]) {
    let _ = fs::create_dir_all(dir);
    let _ = fs::write(dir.join(name), data);
}

fn main() {
    let assets = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "assets".into()));
    let out = assets.join("fuzz/corpus");
    let mut n = 0usize;
    for (i, path) in replays(&assets).iter().enumerate() {
        let Ok(bytes) = fs::read(path) else { continue };
        if bytes.len() > MAX_REPLAY {
            continue;
        }
        let name = format!("r{i:04}");
        // A game-playing target takes an input's first byte modulo the bases it has, so the
        // replay's position spreads the seeds over all of them, whatever folder they come from.
        let pick = (i % 256) as u8;
        write(&out.join("load_replay"), &name, &bytes);
        write(&out.join("start_game"), &name, &bytes);
        let Ok(mut replay) = Replay::new(Cursor::new(&bytes[..])) else {
            continue;
        };
        if let Ok(Some(chk)) = replay.read_raw_section(ReplaySection::MapData) {
            write(&out.join("read_map"), &name, &chk);
            for pick in 0u8..3 {
                let mut d = vec![pick];
                d.extend_from_slice(&chk);
                write(&out.join("chk_in_replay"), &format!("{name}-{pick}"), &d);
            }
        }
        if let Ok(Some(cmds)) = replay.read_raw_section(ReplaySection::Commands) {
            let cmds = &cmds[..cmds.len().min(MAX_STREAM)];
            write(&out.join("decode_commands"), &name, cmds);
            let mut d = vec![pick];
            d.extend_from_slice(cmds);
            write(&out.join("play_commands"), &name, &d);
            // Live turns: each batch's commands as one turn of slot 0, a step per batch. Kinds
            // 0 to 3 are records (`live_turns`), so any other kind ends the step.
            let mut l = vec![pick];
            let mut at = 0;
            while at + 5 <= cmds.len() && l.len() < MAX_STREAM {
                let size = usize::from(cmds[at + 4]);
                let body = &cmds[(at + 5).min(cmds.len())..(at + 5 + size).min(cmds.len())];
                l.extend_from_slice(&[0, 0, body.len().min(255) as u8]);
                l.extend_from_slice(&body[..body.len().min(255)]);
                l.push(4);
                at += 5 + size;
            }
            write(&out.join("live_turns"), &name, &l);
        }
        n += 1;
    }
    if let Ok(entries) = fs::read_dir("scenarios") {
        // The descriptions only: the folder also holds their digests (`digests.tsv`).
        let texts = entries
            .filter_map(Result::ok)
            .filter(|e| e.path().extension().is_some_and(|x| x == "txt"));
        for e in texts {
            if let Ok(text) = fs::read(e.path()) {
                write(
                    &out.join("scenario_text"),
                    &e.file_name().to_string_lossy(),
                    &text,
                );
            }
        }
    }
    println!("{n} replays into {}", out.display());
}
