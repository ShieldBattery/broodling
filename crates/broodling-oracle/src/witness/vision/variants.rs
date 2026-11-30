//! Deliberately wrong versions of the vision rules, run over the same comparisons as the real
//! ones. A variant that matches the dumps as well as the spec does is a rule these dumps cannot
//! tell apart, and is reported as such.

use super::model::{GROUNDED_BUILDING, Model, Reveal};
use super::{Frame, predict};
use crate::witness::Outcome;
use broodling_core::vision::{Elevation, SightState, Viewer, sight_range};
use broodling_rules::UnitId;
use std::collections::BTreeMap;

/// Per variant: comparisons run and tiles that differed from the dump.
#[derive(Default)]
pub struct Tally {
    rows: BTreeMap<&'static str, (usize, usize)>,
}

fn map(reveals: &[Reveal], f: impl Fn(&mut Reveal)) -> Vec<Reveal> {
    reveals
        .iter()
        .cloned()
        .map(|mut r| {
            f(&mut r);
            r
        })
        .collect()
}

/// Variants that change how each reveal propagates; they apply to every comparison.
fn shape_variants(model: &Model, reveals: &[Reveal]) -> Vec<(&'static str, Vec<Reveal>)> {
    let ground = |r: &Reveal| matches!(r.viewer, Viewer::Ground(_));
    let set = |e| {
        move |r: &mut Reveal| {
            if ground(r) {
                r.viewer = Viewer::Ground(e);
            }
        }
    };
    vec![
        (
            "ground reveals ignore line of sight",
            map(reveals, |r| r.ignore_terrain = ground(r)),
        ),
        (
            "air reveals cover the whole shape",
            map(reveals, |r| {
                if r.air {
                    r.viewer = Viewer::Ground(Elevation::High);
                    r.ignore_terrain = true;
                }
            }),
        ),
        (
            "air units reveal with ground line of sight",
            map(reveals, |r| {
                if r.air {
                    r.viewer = model.ground_viewer(r.x, r.y);
                }
            }),
        ),
        (
            "every ground viewer is low",
            map(reveals, set(Elevation::Low)),
        ),
        (
            "every ground viewer is middle",
            map(reveals, set(Elevation::Middle)),
        ),
        (
            "every ground viewer is high",
            map(reveals, set(Elevation::High)),
        ),
        (
            "range one less",
            map(reveals, |r| r.range = r.range.saturating_sub(1)),
        ),
    ]
}

impl Tally {
    fn add(&mut self, name: &'static str, want: &[u16], got: &[u16]) {
        let row = self.rows.entry(name).or_default();
        row.0 += 1;
        row.1 += want.iter().zip(got).filter(|(a, b)| a != b).count();
    }

    pub fn init(&mut self, model: &Model, init: &Frame, start: &[u16], reveals: &[Reveal]) {
        let mut runs = shape_variants(model, reveals);
        runs.push((
            "unfinished buildings reveal at full range",
            map(reveals, |r| {
                if init
                    .snap
                    .unit(r.slot)
                    .is_some_and(|u| u.flags & GROUNDED_BUILDING != 0)
                {
                    r.range = u32::from(sight_range(UnitId(r.unit_id), SightState::default()));
                }
            }),
        ));
        // Non-buildings also revealing where they were created, at their owner's start
        // location (the main building's position), before placement.
        let mut at_start = reveals.to_vec();
        for r in reveals {
            let main = init.snap.units.iter().find(|u| {
                u.player == r.player && u.flags & GROUNDED_BUILDING != 0 && u.slot != r.slot
            });
            if let Some(m) = main.filter(|_| r.mask.is_some() && r.why == "shown") {
                let mut extra = r.clone();
                (extra.x, extra.y) = (
                    i32::from(m.flingy.position.x),
                    i32::from(m.flingy.position.y),
                );
                if !extra.air {
                    extra.viewer = model.ground_viewer(extra.x, extra.y);
                }
                at_start.push(extra);
            }
        }
        runs.push((
            "non-buildings also reveal at the start location when created",
            at_start,
        ));
        for (name, v) in runs {
            self.add(name, &predict(model, start, false, &v), &init.tiles);
        }
    }

    pub fn step(&mut self, model: &Model, a: &Frame, b: &Frame, refresh: bool, reveals: &[Reveal]) {
        for (name, v) in shape_variants(model, reveals) {
            self.add(name, &predict(model, &a.tiles, refresh, &v), &b.tiles);
        }
        if refresh {
            let no_reset = predict(model, &a.tiles, false, reveals);
            self.add("refresh does not reset", &no_reset, &b.tiles);
            let crossings = model.step_reveals(&a.snap, &b.snap, &b.shared, false, false);
            let not_refresh = predict(model, &a.tiles, false, &crossings);
            self.add("refresh step is an ordinary step", &not_refresh, &b.tiles);
        } else {
            self.add(
                "no crossing reveals",
                &predict(model, &a.tiles, false, &[]),
                &b.tiles,
            );
            let old = model.step_reveals(&a.snap, &b.snap, &b.shared, false, true);
            self.add(
                "crossing reveals at the position before the step",
                &predict(model, &a.tiles, false, &old),
                &b.tiles,
            );
            let all = model.step_reveals(&a.snap, &b.snap, &b.shared, true, false);
            self.add(
                "every step is a refresh",
                &predict(model, &a.tiles, true, &all),
                &b.tiles,
            );
        }
    }

    /// Informational: lists each variant's differing tiles. Variants that never differ are
    /// rules these dumps do not exercise.
    pub fn outcome(&self) -> Outcome {
        let (caught, missed): (Vec<_>, Vec<_>) = self.rows.iter().partition(|(_, r)| r.1 > 0);
        let caught: Vec<String> = caught
            .iter()
            .map(|(n, (c, t))| format!("{n}: {t} tiles over {c} comparisons"))
            .collect();
        let missed: Vec<String> = missed
            .iter()
            .map(|(n, (c, _))| format!("{n} ({c} comparisons)"))
            .collect();
        Outcome::Pass(format!(
            "told apart: {}; NOT told apart by these dumps: [{}]",
            caught.join("; "),
            missed.join("; ")
        ))
    }
}
