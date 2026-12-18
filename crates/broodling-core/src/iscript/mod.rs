//! The iscript interpreter (`docs/spec/iscript.md`): one step of an image's script, every
//! instruction, animation requests, run-to-idle and test mode.
//!
//! This is the plain reference interpreter: it runs the decoded instructions as the game does,
//! including the drawing ones, so that frames, offsets and flags can be compared with real dumps.
//! Details the spec leaves open were read from the binary (build 13515); each is noted where it
//! is used.

mod anim;
mod create;
mod motion;
mod test_mode;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_flow;

use crate::game::{Game, Inexact};
use crate::list::Slot;
use crate::sprite::{MainRecord, NO_RETURN, image_flags};
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::iscript::Instr;

/// A run with no stopping instruction after this many is reported and cut short. No stock script
/// comes near it.
const RUNAWAY: u32 = 100_000;

/// What one instruction did to the run.
enum Flow {
    /// Continue without checking image generation (instruction cannot end `image` inline).
    Continue,
    /// Continue after verifying `image` was not ended inline.
    ContinueCheck,
    /// Stop the call, saving this position and wait.
    Stop { pos: u16, wait: u8 },
    /// The image ended.
    Ended,
}

/// Which weapon an attack instruction fires.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponSlot {
    Ground,
    Air,
}

impl Game {
    /// `step_iscript`, once per image per frame: count the wait down, or run
    /// instructions until one stops the call. True if the image is still alive.
    pub fn step_iscript(&mut self, image: Slot) -> bool {
        let sprite = self.images[image].parent;
        self.wake_sprite(sprite);
        self.step_iscript_now(image)
    }

    /// [`Self::step_iscript`] in a sprite whose waits are up to date.
    pub(crate) fn step_iscript_now(&mut self, image: Slot) -> bool {
        self.assert_caught_up(image);
        let state = &mut self.images[image].iscript;
        if state.wait != 0 {
            state.wait -= 1;
            return true;
        }
        self.run_script(image)
    }

    /// Run from the image's position until a stop. The position is kept locally and written
    /// back only when the call stops (iscript spec 3): if an instruction restarts this same
    /// image's animation inline, the new animation id sticks but this call's stop overwrites
    /// the position and wait.
    pub(crate) fn run_script(&mut self, image: Slot) -> bool {
        self.script_runs += 1;
        let alive = self.run_from_position(image);
        self.script_runs -= 1;
        alive
    }

    /// [`Self::run_script`] without the count of runs in progress.
    #[inline(always)]
    fn run_from_position(&mut self, image: Slot) -> bool {
        let generation = self.images.generation(image);
        let instrs = self.program.instrs;
        let mut pc = self.images[image].iscript.pos;
        for _ in 0..RUNAWAY {
            let Some(&instr) = instrs.get(usize::from(pc)) else {
                self.mark_inexact(Inexact::NonStock("script ran past the last instruction"));
                return true;
            };
            pc += 1;
            match self.execute(image, instr, &mut pc) {
                Flow::Continue => {
                    debug_assert_eq!(self.images.generation(image), generation);
                }
                Flow::ContinueCheck => {
                    if self.images.generation(image) != generation {
                        // Something run inline ended this image; the game keeps executing the freed
                        // record's script.
                        self.mark_inexact(Inexact::FreedImageWalk);
                        return false;
                    }
                }
                Flow::Stop { pos, wait } => {
                    let state = &mut self.images[image].iscript;
                    state.pos = pos;
                    state.wait = wait;
                    return true;
                }
                Flow::Ended => return false,
            }
        }
        self.mark_inexact(Inexact::NonStock("script runs without stopping"));
        true
    }

    /// One instruction in normal mode. `pc` already points past it.
    #[inline(always)]
    fn execute(&mut self, image: Slot, instr: Instr, pc: &mut u16) -> Flow {
        use Instr as I;
        match instr {
            I::PlayFrame(f) => self.play_frame(image, f),
            I::PlayFrameTile(f) => {
                let f = u16::from(self.tileset).wrapping_add(f);
                if f < Self::grp_frames(self.images[image].id) {
                    self.play_frame(image, f);
                }
            }
            I::SetHorizontalPosition(x) => self.images[image].offset.0 = x,
            I::SetVerticalPosition(y) => {
                // Skipped when the context unit, possibly stale, has invisibility flags.
                let hidden = self
                    .context_unit()
                    .is_some_and(|u| self.units[u].invisibility() != 0);
                if !hidden {
                    self.images[image].offset.1 = y;
                }
            }
            I::SetPosition { x, y } => self.images[image].offset = (x, y),
            I::Wait(n) => {
                return Flow::Stop {
                    pos: *pc,
                    wait: n.wrapping_sub(1),
                };
            }
            I::WaitRandom { min, max } => return self.wait_random(*pc, min, max),
            I::Goto(target) | I::Call(target) => {
                if matches!(instr, I::Call(_)) {
                    self.images[image].iscript.return_pos = *pc;
                }
                *pc = target;
            }
            I::Return => {
                let ret = self.images[image].iscript.return_pos;
                if ret == NO_RETURN {
                    self.mark_inexact(Inexact::NonStock("Return without Call"));
                    return Flow::Stop { pos: *pc, wait: 0 };
                }
                *pc = ret;
            }
            I::End => {
                self.end_image(image);
                return Flow::Ended;
            }
            I::SetFlipState(b) => self.set_flip_state(image, b),
            I::PlaySound(_) | I::ClearCursorMarker | I::Nop => {}
            I::PlaySoundRandom(count) => self.draw_sound_index(count),
            I::PlaySoundBetween { min, max } => {
                let span = u32::from(max).wrapping_sub(u32::from(min)).wrapping_add(1);
                self.rng.draw();
                if span == 0 {
                    self.mark_inexact(Inexact::NonStock("PlaySoundBetween with an empty range"));
                }
            }
            I::FollowMainGraphic => self.follow_main_graphic(image),
            I::EngineFrame(f) => self.engine_frame(image, u16::from(f), false),
            I::EngineSet(n) => self.engine_frame(image, u16::from(n), true),
            I::RandomConditionalJump { chance, target } => {
                *pc = self.random_jump(chance, target, *pc)
            }
            I::PowerupConditionalJump(target) => {
                if self.is_not_main_image(image) {
                    *pc = target;
                }
            }
            I::TempRemoveGraphicStart => self.images[image].flags |= image_flags::HIDDEN,
            I::TempRemoveGraphicEnd => self.images[image].flags &= !image_flags::HIDDEN,
            I::WarpOverlay(v) => {
                self.images[image].draw_param = crate::sprite::DrawParam::from_raw(v)
            }
            I::SignalOrder(m) => self.or_context_signal(m),
            I::OrderDone(m) => self.clear_context_signal(m),
            I::IgnoreRest => return self.ignore_rest(*pc),
            I::NoBreakCodeStart => {
                if let Some(unit) = self.unit_or_mark("NoBreakCodeStart") {
                    self.begin_unbreakable(unit);
                }
            }
            I::NoBreakCodeEnd => {
                self.end_unbreakable();
                return Flow::ContinueCheck;
            }
            I::UnusedFlingyUnstable(_) => {
                self.mark_inexact(Inexact::Unsupported(
                    "iscript opcode 0x12 (creates a flingy)",
                ));
            }
            _ => return self.execute_unit(image, instr, pc),
        }
        Flow::Continue
    }

    /// `RandomConditionalJump`: one draw (source 7), in test mode too; the next position is
    /// `target` if the draw's low byte is at most `chance`.
    pub(crate) fn random_jump(&mut self, chance: u8, target: u16, pc: u16) -> u16 {
        if self.rng.draw() & 0xff <= u16::from(chance) {
            target
        } else {
            pc
        }
    }

    /// `PlaySoundRandom`: one draw (source 4), whatever the count; the sound is not state.
    fn draw_sound_index(&mut self, count: u8) {
        self.rng.draw();
        if count == 0 {
            self.mark_inexact(Inexact::NonStock("PlaySoundRandom with no sounds"));
        }
    }

    /// `WaitRandom`: one draw (source 3); the wait is `(r & 0xFF) % (max - min + 1) + min - 1`
    /// in 8 bits, the remainder signed.
    fn wait_random(&mut self, pos: u16, min: u8, max: u8) -> Flow {
        let r = i32::from(self.rng.draw() & 0xff);
        let span = i32::from(max) - i32::from(min) + 1;
        if span == 0 {
            self.mark_inexact(Inexact::NonStock("WaitRandom with an empty range"));
            return Flow::Stop { pos, wait: 0 };
        }
        let wait = (r % span - 1 + i32::from(min)) as u8;
        Flow::Stop { pos, wait }
    }

    /// `SetFlipState(b)`: no change if the flip bit equals the raw operand (so 2 or more always
    /// writes `b & 1`). Re-applies the draw function and the special offset; the frame is not
    /// recomputed (binary 0x17 handler).
    fn set_flip_state(&mut self, image: Slot, b: u8) {
        self.assert_caught_up(image);
        if u8::from(self.images[image].flipped()) == b {
            return;
        }
        let sprite = self.images[image].parent;
        self.clear_held_facing(sprite);
        self.reapply_draw_function(image);
        let i = &mut self.images[image];
        i.flags = (i.flags & !image_flags::FLIPPED) | (u16::from(b & 1) << 1);
        if i.flags & image_flags::SPECIAL_OFFSET != 0 {
            self.update_special_offset(image);
        }
    }

    /// `FollowMainGraphic`: if the frame or flip differs from the main image's, copy frameset,
    /// direction and flip.
    fn follow_main_graphic(&mut self, image: Slot) {
        let sprite = self.images[image].parent;
        let Some(main) = self.main_image_for_read(sprite) else {
            return;
        };
        let (m, i) = (&self.images[main], &self.images[image]);
        if i.frame == m.frame && i.flipped() == m.flipped() {
            return;
        }
        let frameset = m.frameset;
        self.copy_direction_from(image, main, frameset);
    }

    /// `EngineFrame(f)`: frameset `f`; `EngineSet(n)`: frameset = main GRP frames * n + main
    /// frameset (16-bit). Both take direction and flip from the main image, unconditionally.
    fn engine_frame(&mut self, image: Slot, operand: u16, set: bool) {
        let sprite = self.images[image].parent;
        let Some(main) = self.main_image_for_read(sprite) else {
            return;
        };
        let frameset = if set {
            let m = &self.images[main];
            Self::grp_frames(m.id)
                .wrapping_mul(operand)
                .wrapping_add(m.frameset)
        } else {
            operand
        };
        self.copy_direction_from(image, main, frameset);
    }

    /// `PowerupConditionalJump`'s test: this image is not its sprite's main image. After the
    /// main image ended the game compares with the address of the record it left, which this
    /// image can have taken (sprites spec 3.4).
    fn is_not_main_image(&mut self, image: Slot) -> bool {
        let sprite = self.images[image].parent;
        if !self.sprites[sprite].main_image_ended {
            return self.sprites[sprite].main_image != image;
        }
        match self.dangling.get(sprite) {
            Some(MainRecord::Taken(occupant)) => occupant != image,
            Some(MainRecord::Free { .. }) => true,
            Some(MainRecord::Unknown) | None => {
                self.mark_inexact(Inexact::DanglingMainImage);
                true
            }
        }
    }

    /// The context unit, or, with none, a mark that the engine cannot know the outcome.
    pub(crate) fn unit_or_mark(&mut self, what: &'static str) -> Option<Slot> {
        let unit = self.context_unit();
        if unit.is_none() {
            self.mark_inexact(Inexact::NullContext(what));
        }
        unit
    }

    /// `IgnoreRest`: with an order target, wait 10 and repeat this instruction. Without, end
    /// the unbreakable section, run to idle and continue (binary: `unit_reset_unbreakable_iscript`).
    fn ignore_rest(&mut self, pc: u16) -> Flow {
        let Some(unit) = self.unit_or_mark("IgnoreRest") else {
            return Flow::Continue;
        };
        if self.units[unit].order_target.unit.is_some() {
            return Flow::Stop {
                pos: pc - 1,
                wait: 10,
            };
        }
        self.reset_unbreakable_iscript(unit);
        Flow::ContinueCheck
    }

    /// `NoBreakCodeEnd` (`unit_end_unbreakable_iscript`; orders spec 1.4): clear
    /// both marks; then, if an order is queued and order flag 1 is set, run to idle and activate
    /// the queued order. The unit is null-checked here.
    fn end_unbreakable(&mut self) {
        let Some(unit) = self.context_unit() else {
            return;
        };
        self.clear_unbreakable_marks(unit);
        let u = &self.units[unit];
        if !u.order_queue.is_empty() && u.order_flags & 1 != 0 {
            self.reset_unbreakable_iscript(unit);
            self.do_next_queued_order(unit);
        }
    }

    /// Clear unit flag 0x2000 and sprite flag 0x80.
    pub(crate) fn clear_unbreakable_marks(&mut self, unit: Slot) {
        self.units[unit].status_flags &= !status::NO_BREAK;
        let sprite = self.units[unit].flingy.sprite;
        if sprite.is_some() {
            self.sprites[sprite].flags &= !crate::sprite::sprite_flags::NO_BREAK;
        }
    }

    /// The weapon of a unit's type in a slot, if it has one.
    pub(crate) fn unit_weapon(&self, unit: Slot, slot: WeaponSlot) -> Option<u8> {
        let t = self.units[unit].unit_id.index();
        let w = match slot {
            WeaponSlot::Ground => *units::GROUND_WEAPON.get(t)?,
            WeaponSlot::Air => *units::AIR_WEAPON.get(t)?,
        };
        (usize::from(w) < self.weapon_forward_offset.len()).then_some(w)
    }
}
