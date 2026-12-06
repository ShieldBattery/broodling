//! Test mode (iscript spec 3.1): the interpreter run on a scratch copy of the main image's
//! state to measure movement, and its caller `unit_update_speed_iscript`. The
//! game's other caller, `predict_unit_movement_positions`, is not implemented.
//!
//! In test mode only `Wait`, `Goto`, `Call`, `Return`, `PowerupConditionalJump`, `Move` (which
//! reports a speed) and `RandomConditionalJump` (which still draws) act. `WaitRandom`, `End` and
//! `IgnoreRest` do not stop the call; everything else is skipped without drawing.

use crate::game::{Game, Inexact};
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
        self.assert_caught_up(main);
        let mut state = self.images[main].iscript;
        state.wait = self.image_wait(main);
        Some((main, state))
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
}
