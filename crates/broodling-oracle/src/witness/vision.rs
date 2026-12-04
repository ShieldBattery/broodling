//! The tile rules of the vision spec (`docs/spec/vision.md` 1.2 to 1.6 and 1.10) against the
//! low 16 bits of `map_tile_flags` in a run's state dumps, recomputed with
//! `broodling_core::vision` from the replay's map and each dump's units.
//!
//! - **Init**: the vision bits before any object step equal the union of the reveals made while
//!   the starting units were created (buildings, unfinished: range 4) and shown (everything else,
//!   finished: full sight range), at the positions the dump shows.
//! - **Refresh steps** (the first early step, step 101, ...): the previous dump's bits with the
//!   visible byte reset, then every active unit's reveal at its position after the step.
//! - **Other steps**: the previous dump's bits plus a reveal by every active unit whose tile
//!   changed since that dump.
//! - Within a step, `objects` to `frame_end`: no change.
//!
//! Every comparison covers all 16 vision bits of every map tile. Assumptions the dumps cannot
//! show (no parasites, no blindness, no sight upgrades, no flag carriers; true for the opening of
//! a melee game) are stated where the model makes them.
//!
//! A last claim runs deliberately wrong versions of the rules over the same comparisons and
//! reports how many tiles each gets wrong, which says what these dumps can tell apart.

mod model;
mod variants;

use super::{Claim, Outcome, boundary_rank, load_state_dumps};
use crate::snapshot::Snapshot;
use crate::terrain::MapInput;
use broodling_core::terrain::Terrain;
use broodling_core::vision::{NOT_VISIBLE, TileVision, VISION_BITS};
use model::{Model, Reveal};
use std::collections::BTreeMap;
use std::path::Path;
use variants::Tally;

/// One state dump, decoded for vision.
pub struct Frame {
    pub label: String,
    pub step: u32,
    pub boundary: String,
    pub snap: Snapshot,
    /// Low 16 bits of each map tile's flag word, row-major.
    pub tiles: Vec<u16>,
    /// `Game` + 0xfc: the shared vision words.
    pub shared: [u32; 12],
    /// The `vision_updated` global: whether this step was a refresh step.
    pub vision_updated: u8,
}

const GAME_SHARED_VISION: u32 = 0xfc;

impl Frame {
    fn read(label: &str, dump: &crate::Dump, tiles: usize) -> Result<Self, String> {
        let e = |e: crate::DumpError| format!("{label}: {e}");
        let snap = Snapshot::read(dump).map_err(e)?;
        let r = dump.only("map_tile_flags").map_err(e)?;
        let bytes = dump.read(r, 0, (tiles * 4) as u32).map_err(e)?;
        let tiles = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let raw = dump.read_named("game", GAME_SHARED_VISION, 48).map_err(e)?;
        let mut shared = [0; 12];
        for (w, c) in shared.iter_mut().zip(raw.as_chunks::<4>().0) {
            *w = u32::from_le_bytes(*c);
        }
        let r = dump.only("vision_updated").map_err(e)?;
        let vision_updated = dump.read(r, 0, 1).map_err(e)?[0];
        let meta = dump.meta();
        Ok(Self {
            label: label.to_string(),
            step: meta.step_index,
            boundary: meta.boundary.clone(),
            snap,
            tiles,
            shared,
            vision_updated,
        })
    }
}

/// Check the vision spec's tile rules against every state dump in `dir`, played on the map in
/// `replay`.
pub fn witness_vision_dir(dir: &Path, replay: &Path) -> Result<Vec<Claim>, String> {
    let map = MapInput::from_replay(replay)?;
    let terrain = Terrain::build(&map.tiles()).map_err(|e| e.to_string())?;
    let model = Model::new(&map, &terrain);
    let n = usize::from(map.width) * usize::from(map.height);
    let loaded = load_state_dumps(dir).map_err(|e| e.to_string())?;
    let mut claims: Vec<Claim> = loaded
        .failed
        .iter()
        .map(|(l, e)| Claim::new(&format!("load {l}"), Outcome::Skipped(e.to_string())))
        .collect();
    let mut frames = Vec::new();
    for l in &loaded.loaded {
        match Frame::read(&l.label, &l.dump, n) {
            Ok(f) => frames.push(f),
            Err(e) => claims.push(Claim::new(
                &format!("read {}", l.label),
                Outcome::Skipped(e),
            )),
        }
    }
    frames.sort_by_key(|f| (f.step, boundary_rank(&f.boundary)));
    claims.push(shared_vision(&frames));
    let mut tally = Tally::default();
    if let Some(init) = frames.iter().find(|f| f.step == 0 && f.boundary == "init") {
        claims.push(Claim::new(
            "vision 1.10 init: creation and show reveals",
            init_claim(&model, init, &mut tally),
        ));
    }
    for pair in frames.windows(2) {
        claims.push(step_claim(&model, &pair[0], &pair[1], &mut tally));
    }
    claims.push(Claim::new(
        "vision witness sensitivity (wrong rules must disagree)",
        tally.outcome(),
    ));
    Ok(claims)
}

fn shared_vision(frames: &[Frame]) -> Claim {
    let bad: Vec<String> = frames
        .iter()
        .filter(|f| f.shared.iter().enumerate().any(|(p, &w)| w != 1 << p))
        .map(|f| format!("{}: {:x?}", f.label, f.shared))
        .collect();
    let outcome = if bad.is_empty() {
        Outcome::Pass(format!(
            "word p is 1 << p for p in 0..12 in all {} dumps",
            frames.len()
        ))
    } else {
        Outcome::Fail(bad.join("; "))
    };
    Claim::new("vision 1.5 initial shared vision words", outcome)
}

/// The vision bits after optionally resetting `start` and applying `reveals`.
pub(crate) fn predict(model: &Model, start: &[u16], reset: bool, reveals: &[Reveal]) -> Vec<u16> {
    let terrain = model.terrain_flags();
    let mut w: Vec<u32> = start
        .iter()
        .zip(terrain)
        .map(|(&v, &t)| (t & !VISION_BITS) | u32::from(v))
        .collect();
    if reset {
        TileVision::new(&mut w, model.width, model.height).reset_visibility();
    }
    // Reveals are idempotent clears, so the terrain-blind ones can run afterwards on the bare
    // vision bits.
    let (normal, blind): (Vec<&Reveal>, Vec<&Reveal>) =
        reveals.iter().partition(|r| !r.ignore_terrain);
    apply(model, &mut w, &normal);
    let mut bare: Vec<u32> = w.iter().map(|&v| v & VISION_BITS).collect();
    apply(model, &mut bare, &blind);
    bare.iter().map(|&v| v as u16).collect()
}

fn apply(model: &Model, w: &mut [u32], reveals: &[&Reveal]) {
    let mut v = TileVision::new(w, model.width, model.height);
    for r in reveals {
        if let Some(mask) = r.mask {
            v.reveal(r.x, r.y, r.range, r.viewer, mask);
        }
    }
}

/// Mask-carrying reveals by player: `p0 n` for each player with any.
fn by_player(reveals: &[Reveal]) -> String {
    let mut counts = [0; 8];
    for r in reveals {
        if let Some(m) = r.mask {
            for (p, c) in counts.iter_mut().enumerate() {
                *c += usize::from(m >> p & 1 != 0);
            }
        }
    }
    let shown: Vec<String> = counts
        .iter()
        .enumerate()
        .filter(|&(_, &c)| c > 0)
        .map(|(p, c)| format!("p{p} {c}"))
        .collect();
    let none = reveals.iter().filter(|r| r.mask.is_none()).count();
    let mut viewers = BTreeMap::new();
    for r in reveals.iter().filter(|r| r.mask.is_some()) {
        *viewers.entry(format!("{:?}", r.viewer)).or_insert(0) += 1;
    }
    format!(
        "{} (+{none} neutral, no reveal); viewers {viewers:?}",
        shown.join(", ")
    )
}

fn init_claim(model: &Model, init: &Frame, tally: &mut Tally) -> Outcome {
    let start = vec![VISION_BITS as u16; init.tiles.len()];
    let reveals = model.init_reveals(&init.snap, &init.shared);
    let want = predict(model, &start, false, &reveals);
    tally.init(model, init, &start, &reveals);
    compare(
        model,
        &want,
        init,
        &reveals,
        &format!("from all-hidden, reveals {}", by_player(&reveals)),
    )
}

fn step_claim(model: &Model, a: &Frame, b: &Frame, tally: &mut Tally) -> Claim {
    let name = format!("vision {} -> {}", a.label, b.label);
    if a.step == b.step {
        let diff = a.tiles.iter().zip(&b.tiles).filter(|(x, y)| x != y).count();
        let outcome = if diff == 0 {
            Outcome::Pass(format!(
                "no vision bit changes within the step ({} tiles)",
                a.tiles.len()
            ))
        } else {
            Outcome::Fail(format!("{diff} tiles changed within the step"))
        };
        return Claim::new(&format!("{name} (same step)"), outcome);
    }
    if b.step != a.step + 1 {
        return Claim::new(
            &name,
            Outcome::Skipped(format!(
                "steps {} and {} are not consecutive",
                a.step, b.step
            )),
        );
    }
    // kernel.md 3.6: the refresh steps are 1, 101, 201, ...
    let refresh = b.step % 100 == 1;
    if (b.vision_updated != 0) != refresh {
        return Claim::new(
            &name,
            Outcome::Fail(format!(
                "step {} has vision_updated {}, the countdown says refresh = {refresh}",
                b.step, b.vision_updated
            )),
        );
    }
    let reveals = model.step_reveals(&a.snap, &b.snap, &b.shared, refresh, false);
    let want = predict(model, &a.tiles, refresh, &reveals);
    tally.step(model, a, b, refresh, &reveals);
    let what = if refresh {
        format!(
            "refresh step (vision_updated set): reset, then reveals {}",
            by_player(&reveals)
        )
    } else {
        let explained = model.newly_cleared_explained(&a.tiles, &b.tiles, &reveals);
        format!(
            "{} tile-crossing or new-unit reveals; {explained}",
            reveals.len()
        )
    };
    Claim::new(
        &format!("{name} ({})", if refresh { "refresh" } else { "crossings" }),
        compare(model, &want, b, &reveals, &what),
    )
}

/// Compare all 16 vision bits of every tile and explain any difference.
fn compare(model: &Model, want: &[u16], got: &Frame, reveals: &[Reveal], what: &str) -> Outcome {
    let mut bad = Vec::new();
    let mut bits = 0;
    for (i, (&w, &g)) in want.iter().zip(&got.tiles).enumerate() {
        let d = w ^ g;
        if d != 0 {
            bits += d.count_ones();
            bad.push((i, w, g));
        }
    }
    let n = got.tiles.len();
    let visible = got
        .tiles
        .iter()
        .filter(|&&t| u32::from(t) & NOT_VISIBLE != NOT_VISIBLE)
        .count();
    let explored = got
        .tiles
        .iter()
        .filter(|&&t| u32::from(t) & !NOT_VISIBLE & VISION_BITS != !NOT_VISIBLE & VISION_BITS)
        .count();
    if bad.is_empty() {
        return Outcome::Pass(format!(
            "{what}; all 16 bits of {n} tiles ({} bits) equal; {visible} tiles visible and {explored} explored by someone",
            n * 16
        ));
    }
    let shown: Vec<String> = bad
        .iter()
        .take(6)
        .map(|&(i, w, g)| model.explain(i, w, g, reveals))
        .collect();
    Outcome::Fail(format!(
        "{what}; {} of {n} tiles differ ({bits} bits): {}",
        bad.len(),
        shown.join("; ")
    ))
}
