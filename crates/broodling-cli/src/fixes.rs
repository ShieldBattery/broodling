//! Where ShieldBattery's logic fixes act: every replay with a logic version is played twice in
//! the engine, as loaded and with the logic version taken away, and the replays whose state
//! digests part are listed with the first sampled frame that differs and the exact frame they
//! part at (found by playing that sample's window again, digesting every frame). Those are the
//! replays to capture in both modes, so `mode_diff` can witness the fix. Replays are named by
//! their stable index (`manifest.rs`).

use crate::soak::replays_under;
use crate::{ReplayFile, Session};
use broodling_core::setup::LogicVersion;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Frames between compared digests.
const SAMPLE: u32 = 250;

/// What two plays of a replay showed.
enum Outcome {
    /// No logic version: nothing to compare.
    Skipped,
    /// A logic version, but the replay does not load or start, so its fixes go unmeasured.
    NotStarted,
    /// Played in both modes to the end, at this logic version, without the digests parting.
    Same(u16),
    /// The first sampled frame the digests part at, and the exact first frame.
    Parts(u16, u32, u32),
}

/// Play `r` with its logic version and without.
fn play(r: &ReplayFile) -> Outcome {
    let Ok(bytes) = std::fs::read(&r.path) else {
        return Outcome::NotStarted;
    };
    let Ok(loaded) = broodling_load::game_setup_from_replay(&bytes) else {
        return Outcome::NotStarted;
    };
    if loaded.setup.logic.version == 0 {
        return Outcome::Skipped;
    }
    parting(loaded).unwrap_or(Outcome::NotStarted)
}

fn parting(mut loaded: broodling_load::LoadedReplay) -> Option<Outcome> {
    let logic = loaded.setup.logic;
    let batches = loaded.commands(loaded.setup.dispatch).ok()?;
    let mut without = loaded.setup.clone();
    without.logic = LogicVersion::default();
    let pair = || {
        let a = Session::start(loaded.setup.clone(), batches.clone(), loaded.frames).ok()?;
        let b = Session::start(without.clone(), batches.clone(), loaded.frames).ok()?;
        Some((a, b))
    };
    let (mut a, mut b) = pair()?;
    while !a.done() {
        a.step();
        b.step();
        if (a.game.frame % SAMPLE == 0 || a.done()) && a.game.digest() != b.game.digest() {
            let sampled = a.game.frame;
            // Again from the start, digesting every frame of the last window.
            let (mut a, mut b) = pair()?;
            while a.game.frame < sampled {
                a.step();
                b.step();
                if a.game.frame + SAMPLE > sampled && a.game.digest() != b.game.digest() {
                    break;
                }
            }
            return Some(Outcome::Parts(logic.version, sampled, a.game.frame));
        }
    }
    Some(Outcome::Same(logic.version))
}

/// The report for every replay under `dir`.
pub fn fixes(dir: &Path, workers: usize) -> String {
    let replays = replays_under(dir);
    let next = AtomicUsize::new(0);
    let found: Mutex<Vec<(usize, u16, u32, u32)>> = Mutex::new(Vec::new());
    let same = Mutex::new([0usize; 16]);
    let unstarted = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..workers.max(1) {
            s.spawn(|| {
                while let Some((i, r)) = {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    replays.get(i).map(|r| (crate::soak::index_of(r), r))
                } {
                    match play(r) {
                        Outcome::Skipped => {}
                        Outcome::NotStarted => {
                            unstarted.fetch_add(1, Ordering::Relaxed);
                        }
                        Outcome::Same(version) => {
                            if let Ok(mut n) = same.lock() {
                                n[usize::from(version).min(15)] += 1;
                            }
                        }
                        Outcome::Parts(version, sampled, exact) => {
                            if let Ok(mut f) = found.lock() {
                                f.push((i, version, sampled, exact));
                            }
                        }
                    }
                }
            });
        }
    });
    let mut found = found.into_inner().unwrap_or_default();
    found.sort_unstable();
    let same = same.into_inner().unwrap_or_default();
    let played = found.len() + same.iter().sum::<usize>();
    let mut s = format!(
        "{} of {played} replays with a logic version change with the fixes \
         (by {SAMPLE}-frame samples):\n",
        found.len()
    );
    let unstarted = unstarted.into_inner();
    if unstarted != 0 {
        let _ = writeln!(
            s,
            "not measured: {unstarted} with a logic version that do not load or start"
        );
    }
    for (version, n) in same.iter().enumerate().filter(|&(_, &n)| n != 0) {
        let _ = writeln!(s, "unchanged at logic version {version}: {n}");
    }
    for (i, version, sampled, exact) in found {
        let _ = writeln!(
            s,
            "#{i}: logic version {version}, first parts by frame {sampled}, at frame {exact}"
        );
    }
    s
}
