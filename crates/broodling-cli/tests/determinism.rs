//! The engine is deterministic: every replay under `assets/oracle` is played three times, and
//! the state digests (`Game::digest`, over the exported state) at sampled frames and at the end
//! must be identical. The first two plays start from the replay; the third starts from it too but
//! is exported and imported into a fresh game halfway, so the import restores everything the
//! rest of the game depends on. The first two must also end with the same whole `Game`, every
//! field formatted (`Debug`) and hashed, scratch and engine-only state included.
//! `BROODLING_REPLAY=<name>` checks one replay. A replay this tree does not load or start (one
//! recorded for a kind of game another branch is building) is printed as skipped, not failed. A debug build plays the first 2000 frames of each
//! (`check_frames`).

use broodling_cli::{ReplayFile, Session, check_frames, oracle_replays};

/// Frames between sampled digests.
const SAMPLE: u32 = 1500;

/// FNV-1a over everything written to it.
struct Fnv(u64);

impl std::fmt::Write for Fnv {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        for b in s.bytes() {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
        Ok(())
    }
}

/// The digests of one play at each sampled frame and the end, then the whole game's hash at the
/// end as frame `u32::MAX`.
fn play(r: &ReplayFile, reimport_at: Option<u32>) -> Result<Vec<(u32, u64)>, String> {
    let mut s = Session::load(&r.path)?;
    let mut out = Vec::new();
    while !s.done() && s.game.frame < check_frames() {
        if reimport_at == Some(s.game.frame) {
            s.reimport()?;
        }
        s.step();
        if s.game.frame % SAMPLE == 0 || s.done() || s.game.frame >= check_frames() {
            out.push((s.game.frame, s.game.digest()));
        }
    }
    let mut whole = Fnv(0xcbf2_9ce4_8422_2325);
    std::fmt::Write::write_fmt(&mut whole, format_args!("{:?}", s.game))
        .map_err(|e| e.to_string())?;
    out.push((u32::MAX, whole.0));
    Ok(out)
}

/// Whether the three plays agree, or where they first do not. A replay this tree does not load
/// or start is skipped: a refusal is not a failure of determinism.
fn check(r: &ReplayFile) -> Result<String, String> {
    if let Err(e) = Session::load(&r.path) {
        return Ok(format!("skipped, refused: {e}"));
    }
    let a = play(r, None)?;
    let b = play(r, None)?;
    let end = a.iter().rev().nth(1).map_or(0, |&(f, _)| f);
    let half = end / 2;
    let c = play(r, Some(half))?;
    if let Some((x, y)) = a.iter().zip(&b).find(|(x, y)| x != y) {
        return Err(format!("two plays differ at frame {} ({x:?}, {y:?})", x.0));
    }
    if let Some((x, y)) = a
        .iter()
        .zip(&c)
        .find(|(x, y)| x.0 >= half && x.0 != u32::MAX && x != y)
    {
        return Err(format!(
            "imported at frame {half}, it differs at frame {} ({x:?}, {y:?})",
            x.0
        ));
    }
    Ok(format!(
        "{} digests and the whole game equal over {end} frames, imported at {half}",
        a.len() - 1
    ))
}

#[test]
fn replays_play_the_same_every_time() {
    let only = std::env::var("BROODLING_REPLAY").ok();
    let mut replays = oracle_replays();
    replays.retain(|r| only.as_ref().is_none_or(|o| *o == r.name));
    let results: Vec<_> = std::thread::scope(|s| {
        let handles: Vec<_> = replays.iter().map(|r| s.spawn(|| check(r))).collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("a replay's thread panicked"))
            .collect()
    });
    let mut failing = Vec::new();
    for (r, result) in replays.iter().zip(results) {
        match result {
            Ok(s) => println!("{}: {s}", r.name),
            Err(e) => {
                println!("{}: {e}", r.name);
                failing.push(r.name.clone());
            }
        }
    }
    assert!(
        failing.is_empty(),
        "not deterministic: {}",
        failing.join(", ")
    );
}
