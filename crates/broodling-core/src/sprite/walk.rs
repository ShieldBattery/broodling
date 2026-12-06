//! The per-frame walk over a sprite's images and the draw-function updates that run before each
//! script step (sprites spec 3.5 and 6.3).

use super::draw;
use crate::game::{FlingyRef, Game, Inexact};
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::iscript::Animation;

/// What stepping a sprite did to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpriteStep {
    /// The sprite still has images.
    Alive,
    /// Its last image ended during this walk, and the sprite was freed. The owner drops it.
    Freed,
    /// It had no images when the walk began: an inline animation request emptied it earlier.
    /// The game leaks such a sprite's slot (sprites spec 3.2); the owner drops it.
    Empty,
}

impl Game {
    /// `sprite_step_images_and_recycle_if_empty`: step each image in list order, choosing the
    /// next image before each step. An image the step creates is not stepped in this walk.
    ///
    /// The game frees the sprite as soon as its list empties and keeps walking from the saved
    /// next image, which if it was freed meanwhile leads into the image free list (sprites
    /// spec 3.6). That case is reported inexact and the walk stops.
    pub fn step_sprite(&mut self, sprite: Slot) -> SpriteStep {
        let mut cur = self.sprites[sprite].images.head();
        if cur.is_none() {
            return SpriteStep::Empty;
        }
        while let Some(image) = cur.get() {
            let next = self.image_links[image.index()].next;
            if !self.step_is_quiet(sprite, image)
                && let Some(end) = self.step_image_full(sprite, image, next)
            {
                return end;
            }
            cur = next;
        }
        SpriteStep::Alive
    }

    /// One image's draw-function update and script step with the walk's checks, given the next
    /// image the walk saved. `Some` ends the walk with that result.
    ///
    /// Once the list empties every image in it has ended, so the saved next is either none or
    /// freed, and the walk ends here either way.
    #[inline(never)]
    fn step_image_full(&mut self, sprite: Slot, image: Slot, next: Slot) -> Option<SpriteStep> {
        let next_generation = next.get().map(|n| self.images.generation(n));
        let generation = self.images.generation(image);
        self.update_draw_function(image);
        if self.images.generation(image) == generation {
            self.step_iscript(image);
        } else {
            // The update ended the image, and the game now steps the freed record.
            self.mark_inexact(Inexact::FreedImageWalk);
        }
        let freed = self.sprites[sprite].images.is_empty();
        if freed {
            // The game also unlinks it from its tile-row list, which is not kept (drawing
            // only).
            self.sprites.free(sprite);
            self.dangling.remove(sprite);
        }
        let next_freed = next_generation.is_some_and(|g| self.images.generation(next) != g);
        if next_freed {
            self.mark_inexact(Inexact::FreedImageWalk);
        }
        if freed {
            Some(SpriteStep::Freed)
        } else if next_freed {
            Some(SpriteStep::Alive)
        } else {
            None
        }
    }

    /// Take one walk step of `image` if it can change nothing but its own wait, and say whether
    /// it did. That is the case when its draw function has no transition (6.3) and its script
    /// either is waiting, so the step only counts the wait down, or sits in a follow loop (`Wait
    /// 1`, `FollowMainGraphic`, `Goto` back to the wait) with its frame and flip already equal to
    /// the main image's, so the follow copies nothing and the script stops where it started.
    /// Any other step goes the full way, with the walk's freed-image checks.
    #[inline]
    fn step_is_quiet(&mut self, sprite: Slot, image: Slot) -> bool {
        use broodling_rules::iscript::Instr;
        let i = &self.images[image];
        if matches!(
            i.draw_function,
            draw::CLOAKING
                | draw::CLOAKING_LOCAL
                | draw::DECLOAKING
                | draw::DECLOAKING_LOCAL
                | draw::WARP_FLASH
        ) {
            return false;
        }
        if i.iscript.wait != 0 {
            self.images[image].iscript.wait -= 1;
            return true;
        }
        let pos = usize::from(i.iscript.pos);
        let instrs = self.program.instrs;
        let follow_loop = matches!(instrs.get(pos), Some(Instr::FollowMainGraphic))
            && matches!(instrs.get(pos + 1), Some(&Instr::Goto(t)) if usize::from(t) + 1 == pos)
            && matches!(instrs[pos - 1], Instr::Wait(1));
        if !follow_loop {
            return false;
        }
        // The main image the follow reads, while it is the live record (sprites spec 3.4).
        let s = &self.sprites[sprite];
        let Some(main) = s.main_image.get().filter(|_| !s.main_image_ended) else {
            return false;
        };
        let m = &self.images[main];
        m.frame == i.frame && m.flipped() == i.flipped()
    }

    /// The draw-function update of one image (sprites spec 6.3). Each counts on the parameter's
    /// timer byte.
    pub(crate) fn update_draw_function(&mut self, image: Slot) {
        match self.images[image].draw_function {
            draw::CLOAKING | draw::CLOAKING_LOCAL => self.step_cloak(image),
            draw::DECLOAKING | draw::DECLOAKING_LOCAL => self.step_decloak(image),
            draw::WARP_FLASH => self.step_warp_flash(image),
            _ => {}
        }
    }

    /// Decrement the timer if it is running; true if it was.
    fn tick_timer(&mut self, image: Slot) -> bool {
        let p = &mut self.images[image].draw_param;
        if p.timer != 0 {
            p.timer -= 1;
            return true;
        }
        false
    }

    /// `image_step_cloak_transition`.
    fn step_cloak(&mut self, image: Slot) {
        if self.tick_timer(image) {
            return;
        }
        let i = &mut self.images[image];
        i.draw_param.level = i.draw_param.level.wrapping_add(1);
        i.draw_param.timer = 3;
        if i.draw_param.level >= 8 {
            i.draw_function += 1;
            self.reapply_draw_function(image);
            self.set_context_invisibility(3);
        }
    }

    /// `image_step_decloak_transition`. The binary decrements the level even when
    /// it was 0, so a finished decloak leaves level 0xFF.
    fn step_decloak(&mut self, image: Slot) {
        if self.tick_timer(image) {
            return;
        }
        let p = &mut self.images[image].draw_param;
        p.timer = 3;
        let old = p.level;
        p.level = old.wrapping_sub(1);
        if old == 0 {
            self.images[image].draw_function = draw::NORMAL;
            self.set_context_invisibility(0);
        }
    }

    /// The context unit's invisibility bits become `value` (no null check in the game).
    fn set_context_invisibility(&mut self, value: u32) {
        let Some(unit) = self.context_unit() else {
            self.mark_inexact(Inexact::NullContext("cloak transition without a unit"));
            return;
        };
        let u = &mut self.units[unit];
        u.status_flags = (u.status_flags & !status::INVISIBILITY) | (value << 8);
    }

    /// `image_step_draw_mode17_and_signal`: the warp flash. Once the level reaches
    /// 0x3F, every third update starts Death directly (no refusal rules) unless the image is
    /// already in Death, and sets bit 0 (value 1) of the context flingy's order signal.
    fn step_warp_flash(&mut self, image: Slot) {
        if self.tick_timer(image) {
            return;
        }
        let p = &mut self.images[image].draw_param;
        p.timer = 2;
        if p.level < 0x3f {
            p.level += 1;
            return;
        }
        if self.images[image].iscript.animation != Animation::Death as u8 {
            self.start_animation(image, Animation::Death);
        }
        self.or_context_signal(1);
    }

    /// Set bits of the context flingy's order signal (no null check in the game).
    pub(crate) fn or_context_signal(&mut self, bits: u8) {
        match self.context.flingy {
            FlingyRef::Unit(u) => self.units[u].flingy.order_signal |= bits,
            FlingyRef::Bullet(b) => self.bullets[b].flingy.order_signal |= bits,
            FlingyRef::None => self.mark_inexact(Inexact::NullContext("order signal")),
        }
    }

    /// Clear bits of the context flingy's order signal.
    pub(crate) fn clear_context_signal(&mut self, bits: u8) {
        match self.context.flingy {
            FlingyRef::Unit(u) => self.units[u].flingy.order_signal &= !bits,
            FlingyRef::Bullet(b) => self.bullets[b].flingy.order_signal &= !bits,
            FlingyRef::None => self.mark_inexact(Inexact::NullContext("order signal")),
        }
    }
}
