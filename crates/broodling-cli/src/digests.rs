//! State digests over a corpus, for comparing two engine commits without the real game: every
//! replay the soak starts (and each malformed one, as the game plays it) is played to its end,
//! and `Game::digest` is printed every [`EVERY`] frames and at the last frame.
//!
//! One line per replay, by stable index (`manifest.rs`), tab-separated: the index,
//! then `refused:<stage>`, or `human` or `computer` (whether a slot is a computer player) and
//! the [`samples`]. No file or player name is printed. Two listings differ first at the window
//! ending at the first differing entry.

use crate::Session;
use crate::soak::{index_of, open, reason, replays_under};
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Frames between digests.
pub const EVERY: u32 = 500;

/// The listing of `dir`, on `workers` threads, in index order.
pub fn digests(dir: &Path, workers: usize) -> String {
    let replays = replays_under(dir);
    let lines = parallel_map(&replays, workers, |r| {
        format!("{}\t{}", index_of(r), play(&r.path))
    });
    let mut out = String::new();
    for l in lines {
        let _ = writeln!(out, "{l}");
    }
    out
}

/// `f` of each item, on `workers` threads, in the items' order.
pub fn parallel_map<T: Sync, R: Send>(
    items: &[T],
    workers: usize,
    f: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let out: Vec<Mutex<Option<R>>> = items.iter().map(|_| Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..workers.clamp(1, items.len().max(1)) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(i) else {
                        break;
                    };
                    let r = f(item);
                    if let Ok(mut slot) = out[i].lock() {
                        *slot = Some(r);
                    }
                }
            });
        }
    });
    // A panic in `f` ends the scope with that panic, so every slot is filled here.
    out.into_iter()
        .filter_map(|m| m.into_inner().ok().flatten())
        .collect()
}

/// A session played to its end: `frame=digest` every `every` frames and at the last frame. A run
/// that leaves the exact contract ends with `frame!inexact <first frame>: <reason>` at the
/// sample after it, and nothing more; a panic ends it with `frame!panic`.
pub fn samples(s: &mut Session, every: u32) -> Vec<String> {
    samples_to(s, every, u32::MAX)
}

/// [`samples`] stopping at the end of the game or at frame `limit`, whichever comes first: the
/// entries are those of a full run for the frames up to `limit`, so they are a prefix of a full
/// run's. `u32::MAX` plays to the end.
pub fn samples_to(s: &mut Session, every: u32, limit: u32) -> Vec<String> {
    let mut entries = Vec::new();
    let mut frame = s.game.frame;
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        while !s.done() && s.game.frame < limit {
            s.step();
            frame = s.game.frame;
            if !frame.is_multiple_of(every) && !s.done() {
                continue;
            }
            if let Some(e) = s.game.inexact() {
                entries.push(format!("{frame}!inexact {}: {}", e.frame, reason(e.reason)));
                break;
            }
            entries.push(format!("{frame}={:016x}", s.game.digest()));
        }
    }));
    if run.is_err() {
        entries.push(format!("{frame}!panic"));
    }
    if entries.is_empty() {
        entries.push("empty".to_string());
    }
    entries
}

/// One replay's entries.
fn play(path: &Path) -> String {
    let mut s = match open(path, true) {
        Ok(o) => o.session,
        Err(e) => return format!("refused:{}", e.stage),
    };
    let computer = s
        .setup
        .players
        .iter()
        .any(|p| p.kind == broodling_core::setup::player_kind::COMPUTER);
    let kind = if computer { "computer" } else { "human" };
    format!("{kind}\t{}", samples(&mut s, EVERY).join("\t"))
}
