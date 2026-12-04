//! Test mode (iscript spec 3.1): the interpreter run on a scratch copy of the main image's
//! state to measure movement, and its two callers. Details from the binary:
//! `unit_update_speed_iscript` and `predict_unit_movement_positions`.
//!
//! In test mode only `Wait`, `Goto`, `Call`, `Return`, `PowerupConditionalJump`, `Move` (which
//! reports a speed) and `RandomConditionalJump` (which still draws) act. `WaitRandom`, `End` and
//! `IgnoreRest` do not stop the call; everything else is skipped without drawing.

use crate::flingy::flags as fflags;
use crate::game::{Game, Inexact};
use crate::geom::{self, Point};
use crate::list::Slot;
use crate::sprite::{IscriptState, NO_RETURN};
use broodling_rules::iscript::{Animation, Instr};

/// Same guard as the normal interpreter's.
const RUNAWAY: u32 = 100_000;

impl Game {
    /// One test-mode step of `image`'s script on `state`. `Move` writes its speed to `report`
    /// (the last one wins); nothing else is written outside `state` and the RNG.
    ///
    /// The callers set the context unit around each step and restore it; `Move` reads the
    /// context unit.
    pub(crate) fn step_test(&mut self, image: Slot, state: &mut IscriptState, report: &mut i32) {
        if state.wait != 0 {
            state.wait -= 1;
            return;
        }
        let mut pc = state.pos;
        for _ in 0..RUNAWAY {
            let Some(&instr) = self.program.instrs.get(usize::from(pc)) else {
                self.mark_inexact(Inexact::NonStock("test mode ran past the last instruction"));
                return;
            };
            pc += 1;
            match instr {
                Instr::Wait(n) => {
                    state.pos = pc;
                    state.wait = n.wrapping_sub(1);
                    return;
                }
                Instr::Goto(t) => pc = t,
                Instr::Call(t) => {
                    state.return_pos = pc;
                    pc = t;
                }
                Instr::Return => {
                    if state.return_pos == NO_RETURN {
                        self.mark_inexact(Inexact::NonStock("Return without Call"));
                        return;
                    }
                    pc = state.return_pos;
                }
                Instr::PowerupConditionalJump(t) => {
                    let sprite = self.images[image].parent;
                    if self.sprites[sprite].main_image != image {
                        pc = t;
                    }
                }
                Instr::Move(d) => self.report_move(d, report),
                Instr::RandomConditionalJump { chance, target } => {
                    pc = self.random_jump(chance, target, pc);
                }
                _ => {}
            }
        }
        self.mark_inexact(Inexact::NonStock("test mode runs without stopping"));
    }

    /// Test-mode `Move`: report the modified speed instead of setting it.
    fn report_move(&mut self, d: u8, report: &mut i32) {
        if let Some(unit) = self.unit_or_mark("Move") {
            *report = self.modified_top_speed(unit, u32::from(d) << 8) as i32;
        }
    }

    /// One test step with the context unit set to `unit`, then restored.
    fn step_test_as(
        &mut self,
        unit: Slot,
        image: Slot,
        state: &mut IscriptState,
        report: &mut i32,
    ) {
        let saved = self.context.unit;
        self.context.unit = unit;
        self.step_test(image, state, report);
        self.context.unit = saved;
    }

    /// The unit's main image and a scratch copy of its state, for test mode.
    fn test_scratch(&mut self, unit: Slot) -> Option<(Slot, IscriptState)> {
        let sprite = self.units[unit].flingy.sprite;
        if sprite.is_none() {
            self.mark_inexact(Inexact::NullContext("unit with no sprite"));
            return None;
        }
        let main = self.main_image_for_read(sprite)?;
        Some((main, self.images[main].iscript))
    }

    /// `unit_update_speed_iscript`: for an iscript mover (movement type 2), run the Walking
    /// animation 32 steps in test mode, sum the speeds `Move` reports (each modified again by
    /// `unit_modified_iscript_speed`, a step without `Move` adding the modified 0), and set the
    /// top speed to the sum divided by 32, rounding toward zero.
    ///
    /// Nothing happens if the script has no Walking entry. (The binary also requires the
    /// header's type field to be at least 11; a script with a Walking entry has that.)
    pub fn update_unit_speed_iscript(&mut self, unit: Slot) {
        if self.units[unit].flingy.movement_type != 2 {
            return;
        }
        let Some((main, mut state)) = self.test_scratch(unit) else {
            return;
        };
        let Some(entry) = self.animation_entry(main, Animation::Walking) else {
            return;
        };
        state.animation = Animation::Walking as u8;
        state.pos = entry;
        state.return_pos = NO_RETURN;
        state.wait = 0;
        let mut sum = 0i32;
        for _ in 0..32 {
            let mut report = 0;
            self.step_test_as(unit, main, &mut state, &mut report);
            sum = sum.wrapping_add(self.modified_iscript_speed(unit, report));
        }
        self.units[unit].flingy.top_speed = (sum / 32) as u32;
    }

    /// `predict_unit_movement_positions` for an iscript mover: where the unit would be after
    /// each of `out.len()` runs of `frames_per_point` frames, walking towards its next waypoint.
    /// Only the scratch state and the RNG change.
    ///
    /// The scratch continues from the main image's state if it is already in Walking; otherwise
    /// it restarts at Walking and takes one step first. Each frame: turn towards the target
    /// direction; if facing it and moving at a non-zero speed, advance by the velocity, which is
    /// recomputed only after a turn; then the speed is what the next test step's `Move`
    /// reports.
    ///
    /// LEAD(openbw): unverified — the turn per frame is OpenBW's modified turn rate and its
    /// signed-byte clamp; whether a frame that is still turning also takes its test step was
    /// not settled (taken here: it does). Non-iscript movers are not supported (reported
    /// inexact).
    pub fn predict_unit_movement(&mut self, unit: Slot, frames_per_point: u32, out: &mut [Point]) {
        let f = self.units[unit].flingy;
        if f.movement_type != 2 {
            self.mark_inexact(Inexact::Unsupported(
                "movement prediction for non-iscript movers",
            ));
            out.fill(f.position);
            return;
        }
        let Some((main, mut state)) = self.test_scratch(unit) else {
            return;
        };
        let from = self.sprites[f.sprite].pos;
        let target_dir = geom::xy_direction(
            i32::from(f.next_waypoint.x) - i32::from(from.x),
            i32::from(f.next_waypoint.y) - i32::from(from.y),
        );
        let max_turn = self.modified_turn_rate(unit);
        let (mut x, mut y) = f.exact_position;
        let mut speed = f.next_speed;
        let mut dir = f.movement_direction;
        if state.animation != Animation::Walking as u8 {
            state.animation = Animation::Walking as u8;
            if let Some(entry) = self.animation_entry(main, Animation::Walking) {
                state.pos = entry;
                state.wait = 0;
                state.return_pos = NO_RETURN;
            }
            self.step_test_as(unit, main, &mut state, &mut speed);
        }
        let mut turned = true;
        let mut velocity = (0, 0);
        for point in out.iter_mut() {
            for _ in 0..frames_per_point {
                if dir != target_dir {
                    let diff = i32::from(target_dir.wrapping_sub(dir) as i8);
                    let m = i32::from(max_turn);
                    dir = dir.wrapping_add(diff.clamp(-m, m) as u8);
                    turned = true;
                }
                let moving = f.flags & fflags::MOVING != 0;
                if dir == target_dir && moving && speed != 0 {
                    if turned {
                        velocity = geom::velocity(dir, speed);
                        turned = false;
                    }
                    x = x.wrapping_add(velocity.0);
                    y = y.wrapping_add(velocity.1);
                }
                speed = 0;
                self.step_test_as(unit, main, &mut state, &mut speed);
            }
            *point = Point::new((x >> 8) as i16, (y >> 8) as i16);
        }
    }

    /// The turn rate with stim, speed upgrade and ensnare applied.
    /// LEAD(openbw): unverified — OpenBW `get_modified_unit_turn_rate`.
    fn modified_turn_rate(&self, unit: Slot) -> u8 {
        let u = &self.units[unit];
        let rate = u.flingy.turn_rate;
        let k = i32::from(u.stim_timer != 0)
            + i32::from(u.status_flags & crate::unit::status::SPEED_UPGRADE != 0)
            - i32::from(u.ensnare_timer != 0);
        match k {
            k if k > 0 => rate.wrapping_mul(2),
            k if k < 0 => rate - rate / 4,
            _ => rate,
        }
    }
}
