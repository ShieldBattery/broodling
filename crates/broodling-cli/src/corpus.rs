//! The corpus listing the audit runner (`tools/audit.ps1`) works from: every replay of a folder
//! by its stable index (`soak::replays_under`, `manifest.rs`), whether the
//! soak starts it (`soak::open`), how the loader plays it, its file format, its build and its
//! frame count. Nothing is played. A malformed replay, which the soak refuses, is loaded anyway
//! as the game plays it, and listed as `malformed` when it starts.
//!
//! One tab-separated line per replay: `index`, `start`, `malformed` or `refused:<stage>`, `sb`
//! or `stock`, the format, the build (0 for none), the frames, the path, a digest of the map's
//! region table as the engine builds it (`-` if the map does not build), for telling which maps
//! a change to the region build reaches, and the template's game type and team count (shared
//! control is a game type with teams, under ShieldBattery playback). The path is the only private field; the runner
//! keeps the listing beside its captures, out of the repository.

use crate::soak::{index_of, open, replays_under};
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The listing of `dir`, loaded on `workers` threads, in index order.
pub fn list(dir: &Path, workers: usize) -> String {
    let replays = replays_under(dir);
    let next = AtomicUsize::new(0);
    let lines: Vec<Mutex<String>> = replays.iter().map(|_| Mutex::new(String::new())).collect();
    std::thread::scope(|s| {
        for _ in 0..workers.max(1) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(r) = replays.get(i) else {
                        break;
                    };
                    let line = format!(
                        "{}\t{}\t{}\t{}",
                        index_of(r),
                        describe(&r.path),
                        r.path.display(),
                        map_columns(&r.path)
                    );
                    if let Ok(mut l) = lines[i].lock() {
                        *l = line;
                    }
                }
            });
        }
    });
    let mut out = String::new();
    for l in lines {
        let _ = writeln!(out, "{}", l.into_inner().unwrap_or_default());
    }
    out
}

/// `start`, `malformed` or `refused:<stage>`, the playback mode, format, build and frames of
/// one replay.
fn describe(path: &Path) -> String {
    let opened = std::panic::catch_unwind(|| open(path, true));
    match opened {
        Ok(Ok(o)) => format!(
            "{}\t{}\t{}\t{}\t{}",
            if o.malformed { "malformed" } else { "start" },
            if o.shieldbattery { "sb" } else { "stock" },
            o.format.to_lowercase(),
            o.build,
            o.session.frames
        ),
        Ok(Err(e)) => format!(
            "refused:{}\t{}\t-\t0\t0",
            e.stage,
            if e.shieldbattery { "sb" } else { "stock" }
        ),
        Err(_) => "refused:panic\tstock\t-\t0\t0".to_string(),
    }
}

/// FNV-1a over the debug form of the map's region table (`Terrain::regions`: every tile's
/// entry, every region, split and neighbour list), loaded as the game would play the replay,
/// then the game type and team count.
fn map_columns(path: &Path) -> String {
    let digest = std::panic::catch_unwind(|| {
        let bytes = std::fs::read(path).ok()?;
        let loaded = broodling_load::game_setup_from_replay_with(
            &bytes,
            broodling_load::LoadOptions::ACCEPT_MALFORMED,
        )
        .ok()?;
        let t = &loaded.setup.template;
        let kind = format!("{}\t{}", t.game_type, t.num_teams);
        let map = broodling_core::terrain::MapTiles::from(&loaded.setup.map);
        let Ok(terrain) = broodling_core::terrain::Terrain::build(&map) else {
            return Some(format!("-\t{kind}"));
        };
        let text = format!("{:?}", terrain.regions());
        let d = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        });
        Some(format!("{d:016x}\t{kind}"))
    });
    match digest {
        Ok(Some(d)) => d,
        _ => "-\t-\t-".to_string(),
    }
}
