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
        let mut freed = false;
        while let Some(image) = cur.get() {
            let next = self.image_links[image.index()].next;
            let next_generation = next.get().map(|n| self.images.generation(n));
            let generation = self.images.generation(image);
            self.update_draw_function(image);
            if self.images.generation(image) == generation {
                self.step_iscript(image);
            } else {
                // The update ended the image, and the game now steps the freed record.
                self.mark_inexact(Inexact::FreedImageWalk);
            }
            if !freed && self.sprites[sprite].images.is_empty() {
                // later: unlink from the tile-row list (drawing only).
                self.sprites.free(sprite);
                self.dangling.remove(sprite);
                freed = true;
            }
            if let (Some(n), Some(g)) = (next.get(), next_generation)
                && self.images.generation(n) != g
            {
                self.mark_inexact(Inexact::FreedImageWalk);
                break;
            }
            cur = next;
        }
        if freed {
            SpriteStep::Freed
        } else {
            SpriteStep::Alive
        }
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
    /// it was 0, so a finished decloak leaves level 0xFF (the spec says the level stops at 0;
    /// only the parameter byte differs).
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
