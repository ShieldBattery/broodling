//! Claims about the step-counted globals (kernel spec 3.1, 3.6 and 3.7, game-start spec 4).

use super::snap::Snap;
use super::{Claim, Outcome, listed, verdict};
use broodling_core::cadence::{VisionCountdown, WalkCountdown};

const VISION: &str = "kernel 3.6 vision_update_counter";
const MAIN_ORDER: &str = "kernel 3.7 order_timer_reset";
const SECONDARY: &str = "kernel 3.7 secondary_order_timer_reset";
const FRAME: &str = "kernel 3.1 frame counter vs step_index";
const CADENCE: &str = "core cadence reproduces the countdowns";

pub fn claims(snaps: &[Snap]) -> Vec<Claim> {
    vec![
        Claim::new(
            VISION,
            countdown(
                snaps,
                |s| s.vision,
                vision_after,
                "1 at init, 0 after step 1, 99 after step 2, then down by one (100 steps per cycle)",
            ),
        ),
        Claim::new(
            MAIN_ORDER,
            countdown(
                snaps,
                |s| s.order_timer,
                main_order_after,
                "10 at init, down by one per step, 150 after step 10 and every 150 steps",
            ),
        ),
        Claim::new(
            SECONDARY,
            countdown(
                snaps,
                |s| s.secondary_timer,
                secondary_after,
                "150 at init, down by one per step, 300 after step 150 and every 300 steps",
            ),
        ),
        Claim::new(FRAME, frame_counter(snaps)),
        Claim::new(CADENCE, cadence(snaps)),
    ]
}

/// Spec 3.6 and game-start 4: value after `n` object steps.
fn vision_after(n: u32) -> u32 {
    match n {
        0 => 1,
        1 => 0,
        // Reads 99 after step 2 and falls by one per step, wrapping from 0 back to 99.
        _ => (101 - i64::from(n)).rem_euclid(100) as u32,
    }
}

/// Spec 3.7: value after `n` object steps. The walk fires on step 10 and reloads to 150.
fn main_order_after(n: u32) -> u32 {
    if n < 10 { 10 - n } else { 150 - (n - 10) % 150 }
}

/// Spec 3.7: starts at 150, fires on step 150 and reloads to 300.
fn secondary_after(n: u32) -> u32 {
    if n < 150 {
        150 - n
    } else {
        300 - (n - 150) % 300
    }
}

fn countdown(
    snaps: &[Snap],
    observed: fn(&Snap) -> u32,
    expected: fn(u32) -> u32,
    rule: &str,
) -> Outcome {
    let problems: Vec<String> = snaps
        .iter()
        .filter(|s| observed(s) != expected(s.step))
        .map(|s| {
            format!(
                "{} (step {}): observed {}, spec says {}",
                s.label,
                s.step,
                observed(s),
                expected(s.step)
            )
        })
        .collect();
    let samples: Vec<String> = snaps
        .iter()
        .filter(|s| s.boundary != "frame_end")
        .map(|s| format!("{}:{}", s.step, observed(s)))
        .collect();
    verdict(
        &problems,
        format!(
            "{} dumps match [{rule}]; step:value {}",
            snaps.len(),
            listed(&samples, 14)
        ),
    )
}

/// `sim_frame` in the csv, the counter in the game's bytes and `step_index - 2` all agree.
fn frame_counter(snaps: &[Snap]) -> Outcome {
    let problems: Vec<String> = snaps
        .iter()
        .filter_map(|s| {
            let want = s.step.saturating_sub(2);
            (s.meta_frame != want || s.game_frame != want).then(|| {
                format!(
                    "{} (step {}, {}): csv sim_frame {}, game+0x14c {}, step_index-2 clamped is {want}",
                    s.label, s.step, s.boundary, s.meta_frame, s.game_frame
                )
            })
        })
        .collect();
    let objects = snaps.iter().filter(|s| s.boundary == "objects").count();
    verdict(
        &problems,
        format!(
            "{} dumps ({objects} `objects`): sim_frame == game+0x14c == max(step_index - 2, 0)",
            snaps.len()
        ),
    )
}

/// Drive `broodling_core::cadence` for `step` object steps from its initial values.
fn cadence(snaps: &[Snap]) -> Outcome {
    let mut problems = Vec::new();
    for s in snaps {
        let mut vision = VisionCountdown::new();
        let mut main = WalkCountdown::main_order();
        let mut secondary = WalkCountdown::secondary_order();
        for _ in 0..s.step {
            vision.step();
            main.step();
            secondary.step();
        }
        let model = (vision.raw(), main.raw(), secondary.raw());
        let seen = (s.vision, s.order_timer, s.secondary_timer);
        if model != seen {
            problems.push(format!(
                "{} (step {}): cadence (vision, main, secondary) {model:?}, observed {seen:?}",
                s.label, s.step
            ));
        }
    }
    verdict(
        &problems,
        format!(
            "{} dumps: VisionCountdown and both WalkCountdowns stepped `step_index` times equal the observed values",
            snaps.len()
        ),
    )
}
