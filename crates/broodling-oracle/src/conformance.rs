//! Single-step conformance (`subsystems.md`, validation ladder rung 4): import the real game's
//! state at one dump, run what the game ran between it and the next dump, and compare.
//!
//! Which work lies between two consecutive dumps depends on their boundaries (`commands.md` 1,
//! `game-start.md` 4):
//! - `init` or an early step to the next early step: one object step, no commands, no counter;
//! - an early step to frame 1, or `frame_end` of frame F to `objects` of F + 1: the commands
//!   tagged F (by the replay cursor's rule), the counter, the object step;
//! - `objects` of F to `frame_end` of F: the trigger step;
//! - `objects` of F to `objects` of F + 1: both.

use crate::compare::{Comparison, compare_all};
use crate::import::state_image;
use crate::snapshot::Snapshot;
use broodling_core::command::{FrameCommands, PlayerCommand};
use broodling_core::frame::ReplayCursor;
use broodling_core::setup::GameSetup;
use broodling_core::terrain::Terrain;
use broodling_core::{Game, Inexact, InexactEvent};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Where a dump was taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    pub frame: u32,
    /// Object steps made (the dump name's `s`).
    pub step: u32,
    /// After the trigger step (`frame_end`) rather than the object step.
    pub frame_end: bool,
}

/// The work between two dumps, if they are consecutive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transition {
    /// An early object step: no commands, no counter.
    EarlyStep,
    /// The trigger step only.
    Triggers,
    /// The commands of the frame, the counter and the object step; with the trigger step first
    /// when `triggers`.
    Frame { triggers: bool },
}

impl Transition {
    /// The work from `a` to `b`, or `None` if `b` does not directly follow `a`.
    pub fn between(a: Point, b: Point) -> Option<Self> {
        // Every frame-0 dump is an early step: the first loop iteration counts to 1 first.
        let regular = |p: Point| p.frame >= 1 && p.step == p.frame + 2;
        if !a.frame_end && b.frame_end {
            return (a.step == b.step && a.frame == b.frame).then_some(Self::Triggers);
        }
        if b.frame_end || b.step != a.step + 1 {
            return None;
        }
        if b.frame == a.frame && b.step <= 2 {
            return Some(Self::EarlyStep);
        }
        if b.frame != a.frame + 1 || !regular(b) {
            return None;
        }
        // The early steps are not followed by a trigger step.
        Some(Self::Frame {
            triggers: !a.frame_end && regular(a),
        })
    }
}

/// The commands the replay cursor runs on the step whose counter reads `frame`.
pub fn commands_at(batches: &[FrameCommands], frame: u32) -> &[PlayerCommand] {
    let mut cursor = ReplayCursor::default();
    let mut out: &[PlayerCommand] = &[];
    for f in 0..=frame {
        out = cursor.take(batches, f).unwrap_or(&[]);
    }
    out
}

/// What one step did.
#[derive(Clone, Debug)]
pub struct StepResult {
    pub comparison: Comparison,
    /// The first departure from the exact contract, if the step made one.
    pub inexact: Option<InexactEvent>,
    /// Every distinct reason, first first.
    pub reasons: Vec<Inexact>,
}

/// A reason as the tally's tables name it.
pub fn reason_name(r: Inexact) -> String {
    match r {
        Inexact::Unsupported(s) => s.to_string(),
        Inexact::Order { site, order } => format!("order {order:#04x} ({site})"),
        Inexact::Command { id, order: None } => format!("command {id:#04x}"),
        Inexact::Command { id, order: Some(o) } => format!("command {id:#04x} with order {o:#04x}"),
        other => format!("{other:?}"),
    }
}

/// Run on `game` the work `transition` names, from a dump taken at `frame`.
pub fn run_transition(
    game: &mut Game,
    batches: &[FrameCommands],
    frame: u32,
    transition: Transition,
) {
    match transition {
        Transition::EarlyStep => game.step_objects(),
        Transition::Triggers => game.step_triggers(),
        Transition::Frame { triggers } => {
            if triggers {
                game.step_triggers();
            }
            game.step_frame_objects(commands_at(batches, frame));
        }
    }
}

/// Import `from`, run `transition`, compare with `to`.
pub fn step_and_compare(
    setup: &GameSetup,
    terrain: &Arc<Terrain>,
    batches: &[FrameCommands],
    from: &Snapshot,
    transition: Transition,
    to: &Snapshot,
) -> Result<StepResult, String> {
    let mut image = state_image(from).map_err(|e| e.to_string())?;
    image.players.cheat_flags = broodling_core::cheats::word_before(setup, batches, from.frame);
    let mut game = Game::import(setup, Some(terrain.clone()), &image).map_err(|e| e.to_string())?;
    if let Some(v) = from.local_visions {
        game.local_visions = v;
    }
    run_transition(&mut game, batches, from.frame, transition);
    Ok(StepResult {
        comparison: compare_all(&game, to),
        inexact: game.inexact(),
        reasons: game.inexact_reasons().collect(),
    })
}

/// One example of a reason or difference class.
#[derive(Clone, Debug)]
pub struct Example {
    pub count: usize,
    /// `capture f<frame>`.
    pub at: String,
    pub detail: String,
}

/// Over many pairs of dumps: the inexact reasons and the difference classes, by frequency.
#[derive(Clone, Debug, Default)]
pub struct Tally {
    pub pairs: usize,
    pub equal: usize,
    pub inexact: usize,
    /// Differing pairs that stayed exact.
    pub differing_exact: usize,
    /// Every reason, counted once per pair it occurs in.
    pub reasons: BTreeMap<String, Example>,
    /// The first reason of each inexact pair.
    pub first_reasons: BTreeMap<String, Example>,
    /// Classes differing in pairs that stayed exact.
    pub exact_classes: BTreeMap<String, Example>,
    /// Classes differing in pairs that left the contract.
    pub inexact_classes: BTreeMap<String, Example>,
}

fn note(
    map: &mut BTreeMap<String, Example>,
    key: String,
    at: &str,
    detail: impl FnOnce() -> String,
) {
    let e = map.entry(key).or_insert_with(|| Example {
        count: 0,
        at: at.to_string(),
        detail: detail(),
    });
    e.count += 1;
}

impl Tally {
    /// Count one pair's result; `at` names it.
    pub fn add(&mut self, at: &str, r: &StepResult) {
        self.pairs += 1;
        let c = &r.comparison;
        if r.inexact.is_some() {
            self.inexact += 1;
            for &reason in &r.reasons {
                note(&mut self.reasons, reason_name(reason), at, String::new);
            }
            if let Some(&first) = r.reasons.first() {
                note(&mut self.first_reasons, reason_name(first), at, String::new);
            }
        } else if c.diffs.is_empty() {
            self.equal += 1;
        } else {
            self.differing_exact += 1;
        }
        let classes = if r.inexact.is_some() {
            &mut self.inexact_classes
        } else {
            &mut self.exact_classes
        };
        for (class, diffs) in c.by_class() {
            let d = diffs[0];
            note(classes, class.to_string(), at, || {
                let cut = |s: &str| s.chars().take(160).collect::<String>();
                format!(
                    "{} of {}; {}: game {}, engine {}",
                    diffs.len(),
                    c.checked[class],
                    d.object,
                    cut(&d.expected),
                    cut(&d.actual)
                )
            });
        }
    }

    /// Add another tally's counts; for a key both have, this one's example is kept, so merging
    /// in capture order gives the same examples as counting in that order.
    pub fn merge(&mut self, other: Tally) {
        self.pairs += other.pairs;
        self.equal += other.equal;
        self.inexact += other.inexact;
        self.differing_exact += other.differing_exact;
        for (mine, theirs) in [
            (&mut self.reasons, other.reasons),
            (&mut self.first_reasons, other.first_reasons),
            (&mut self.exact_classes, other.exact_classes),
            (&mut self.inexact_classes, other.inexact_classes),
        ] {
            for (k, e) in theirs {
                match mine.get_mut(&k) {
                    Some(m) => m.count += e.count,
                    None => {
                        mine.insert(k, e);
                    }
                }
            }
        }
    }

    /// The tally as text: totals, then each table by frequency.
    pub fn report(&self) -> String {
        let mut s = format!(
            "{} pairs: {} equal, {} inexact, {} differing while exact\n",
            self.pairs, self.equal, self.inexact, self.differing_exact
        );
        for (title, map) in [
            ("first inexact reason of each pair", &self.first_reasons),
            ("inexact reasons, every one per pair", &self.reasons),
            ("classes differing in exact pairs", &self.exact_classes),
            ("classes differing in inexact pairs", &self.inexact_classes),
        ] {
            s.push_str(&format!("{title}:\n"));
            let mut rows: Vec<_> = map.iter().collect();
            rows.sort_by(|a, b| b.1.count.cmp(&a.1.count).then(a.0.cmp(b.0)));
            for (k, e) in rows {
                s.push_str(&format!("  {:5}  {k}  [{}] {}\n", e.count, e.at, e.detail));
            }
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::{Point, Transition};

    const fn at(frame: u32, step: u32, frame_end: bool) -> Point {
        Point {
            frame,
            step,
            frame_end,
        }
    }

    #[test]
    fn work_between_dumps() {
        let early = Transition::between(at(0, 1, false), at(0, 2, false));
        assert_eq!(early, Some(Transition::EarlyStep));
        // The last early step is followed by frame 1's commands and object step, no triggers.
        let first = Transition::between(at(0, 2, false), at(1, 3, false));
        assert_eq!(first, Some(Transition::Frame { triggers: false }));
        let regular = Transition::between(at(1, 3, false), at(2, 4, false));
        assert_eq!(regular, Some(Transition::Frame { triggers: true }));
        let end = Transition::between(at(1, 3, false), at(1, 3, true));
        assert_eq!(end, Some(Transition::Triggers));
        assert_eq!(Transition::between(at(1, 3, false), at(3, 5, false)), None);
    }
}
