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
    ///
    /// A walk known to be quiet for every image is skipped (`sleep.rs`).
    #[inline]
    pub fn step_sprite(&mut self, sprite: Slot) -> SpriteStep {
        if self.skip_quiet_walk(sprite) {
            return SpriteStep::Alive;
        }
        self.walk_sprite(sprite)
    }

    /// The full walk, which also records how many of the coming walks are drawing walks.
    #[inline(never)]
    fn walk_sprite(&mut self, sprite: Slot) -> SpriteStep {
        let s = &self.sprites[sprite];
        let mut cur = s.images.head();
        if cur.is_none() {
            return SpriteStep::Empty;
        }
        let mut main = s.main_image.get().filter(|_| !s.main_image_ended);
        self.begin_full_walk(sprite);
        debug_assert_eq!(main, self.drawing_main(sprite));
        let mut drawing = u16::MAX;
        while let Some(image) = cur.get() {
            let next = self.image_links[image.index()].next;
            let i = &mut self.images[image];
            let trans = super::sleep::transitioning(i.draw_function);
            let walks = if !trans {
                let wait = i.iscript.wait;
                let pos = i.iscript.pos;
                if wait != 0 {
                    let w = wait - 1;
                    i.iscript.wait = w;
                    if main.is_none() {
                        u16::from(w)
                    } else {
                        u16::from(w).saturating_add(self.draw_runs.walks(pos))
                    }
                } else {
                    let entry = self.draw_runs.entry(pos);
                    if entry.walks != 0
                        && let Some(m) = main
                    {
                        self.step_drawing_run_entry(image, m, entry)
                    } else {
                        match entry.fast_kind() {
                            0 => {
                                let generation = self.images.generation(image);
                                if let Some(end) = self.step_image_full(sprite, image, next, false)
                                {
                                    if end == SpriteStep::Alive {
                                        // Cut short: the images not reached said nothing.
                                        self.touch_sprite(sprite);
                                    }
                                    return end;
                                }
                                main = self.drawing_main(sprite);
                                if self.images.generation(image) == generation {
                                    self.drawing_walks(image, main)
                                } else {
                                    // It ended, which touched the sprite.
                                    u16::MAX
                                }
                            }
                            1 | 2 => {
                                let (play, d) = entry.move_args();
                                self.step_move_run(
                                    image,
                                    main,
                                    entry.next_pc,
                                    play,
                                    d,
                                    entry.wait_byte,
                                )
                            }
                            _ => self.step_compiled_run(image, main, entry),
                        }
                    }
                }
            } else {
                let generation = self.images.generation(image);
                if let Some(end) = self.step_image_full(sprite, image, next, true) {
                    if end == SpriteStep::Alive {
                        // Cut short: the images not reached said nothing.
                        self.touch_sprite(sprite);
                    }
                    return end;
                }
                main = self.drawing_main(sprite);
                if self.images.generation(image) == generation {
                    self.drawing_walks(image, main)
                } else {
                    // It ended, which touched the sprite.
                    u16::MAX
                }
            };
            drawing = drawing.min(walks);
            cur = next;
        }
        self.end_full_walk(sprite, drawing);
        SpriteStep::Alive
    }

    /// Execute a compiled `[PlayFrame(f)?] + Move(d) + Wait(n)` run for an image whose wait is 0
    /// and whose draw function is not transitioning. Returns its coming drawing walks.
    #[inline]
    fn step_move_run(
        &mut self,
        image: Slot,
        main: Option<Slot>,
        next_pc: u16,
        play_frame: Option<u16>,
        d: u8,
        wait: u8,
    ) -> u16 {
        self.assert_caught_up(image);
        #[cfg(debug_assertions)]
        let before = (
            self.images[image],
            self.rng,
            self.images.count(),
            self.save_inexact(),
            self.context_unit().map(|u| (u, self.units[u].flingy)),
            self.sleep[self.images[image].parent.index()],
        );
        let i = &mut self.images[image];
        if let Some(f) = play_frame
            && i.frameset != f
        {
            i.frameset = f;
            i.frame = f.wrapping_add(u16::from(i.direction));
        }
        i.iscript.pos = next_pc;
        i.iscript.wait = wait;
        if let Some(unit) = self.unit_or_mark("Move") {
            let s = self.modified_top_speed(unit, u32::from(d) << 8);
            self.units[unit].flingy.set_speed(s as i32);
        }
        #[cfg(debug_assertions)]
        {
            let (before_img, before_rng, before_imgs, before_inexact, before_flingy, before_sleep) =
                before;
            let fast_img = self.images[image];
            let fast_inexact_count = self.inexact_count();
            let fast_flingy = before_flingy.map(|(u, _)| self.units[u].flingy);
            let sprite = fast_img.parent;
            self.images[image] = before_img;
            self.restore_inexact(before_inexact);
            if let Some((u, fl)) = before_flingy {
                self.units[u].flingy = fl;
            }
            self.run_script(image);
            debug_assert_eq!(
                self.images[image], fast_img,
                "compiled Move run differs from interpreter"
            );
            debug_assert_eq!(
                before_flingy.map(|(u, _)| self.units[u].flingy),
                fast_flingy,
                "compiled Move run flingy differs from interpreter"
            );
            debug_assert_eq!(self.rng, before_rng, "compiled Move run drew from RNG");
            debug_assert_eq!(
                self.images.count(),
                before_imgs,
                "compiled Move run changed image count"
            );
            debug_assert_eq!(
                self.inexact_count(),
                fast_inexact_count,
                "compiled Move run inexact count differs from interpreter"
            );
            self.sleep[sprite.index()] = before_sleep;
        }
        if main.is_none() {
            u16::from(wait)
        } else {
            u16::from(wait).saturating_add(self.draw_runs.walks(next_pc))
        }
    }

    /// Execute a compiled `SetVerticalPosition` and/or `WaitRandom` run out-of-line so `walk_sprite`
    /// keeps its hot loop compact. Returns the image's coming drawing walks.
    #[inline(never)]
    fn step_compiled_run(
        &mut self,
        image: Slot,
        main: Option<Slot>,
        entry: super::draw_runs::RunEntry,
    ) -> u16 {
        use super::draw_runs::FastRun;
        self.assert_caught_up(image);
        #[cfg(debug_assertions)]
        let (before_img, before_rng, before_imgs, before_inexact, before_sleep) = (
            self.images[image],
            self.rng,
            self.images.count(),
            self.inexact_count(),
            self.sleep[self.images[image].parent.index()],
        );
        let next_pc = entry.next_pc;
        let Some(fast) = entry.fast_run() else {
            unreachable!();
        };
        let draw_wait = |rng: &mut crate::rng::Rng, min: u8, max: u8| -> u8 {
            let r = u32::from(rng.draw() & 0xff);
            let span = u32::from(max - min) + 1;
            let rem = if span == 3 { r % 3 } else { r % span };
            (rem as u8).wrapping_add(min).wrapping_sub(1)
        };
        let wait = match fast {
            FastRun::SetVertWait { play, y, wait } => {
                let hidden = self
                    .context_unit()
                    .is_some_and(|u| self.units[u].invisibility() != 0);
                let i = &mut self.images[image];
                if let Some(f) = play
                    && i.frameset != f
                {
                    i.frameset = f;
                    i.frame = f.wrapping_add(u16::from(i.direction));
                }
                if !hidden {
                    i.offset.1 = y;
                }
                i.iscript.pos = next_pc;
                i.iscript.wait = wait;
                wait
            }
            FastRun::SetVertWaitRand { y, min, max } => {
                let hidden = self
                    .context_unit()
                    .is_some_and(|u| self.units[u].invisibility() != 0);
                let wait = draw_wait(&mut self.rng, min, max);
                let i = &mut self.images[image];
                if !hidden {
                    i.offset.1 = y;
                }
                i.iscript.pos = next_pc;
                i.iscript.wait = wait;
                wait
            }
            FastRun::WaitRand { play, min, max } => {
                let wait = draw_wait(&mut self.rng, min, max);
                let i = &mut self.images[image];
                if let Some(f) = play
                    && i.frameset != f
                {
                    i.frameset = f;
                    i.frame = f.wrapping_add(u16::from(i.direction));
                }
                i.iscript.pos = next_pc;
                i.iscript.wait = wait;
                wait
            }
            FastRun::Move { .. } => unreachable!(),
        };
        #[cfg(debug_assertions)]
        {
            let fast_img = self.images[image];
            let fast_rng = self.rng;
            let sprite = fast_img.parent;
            self.images[image] = before_img;
            self.rng = before_rng;
            self.run_script(image);
            debug_assert_eq!(
                self.images[image], fast_img,
                "compiled non-drawing run differs from interpreter"
            );
            debug_assert_eq!(
                self.rng, fast_rng,
                "compiled non-drawing run RNG differs from interpreter"
            );
            debug_assert_eq!(
                self.images.count(),
                before_imgs,
                "compiled non-drawing run changed image count"
            );
            debug_assert_eq!(
                self.inexact_count(),
                before_inexact,
                "compiled non-drawing run marked inexact"
            );
            self.sleep[sprite.index()] = before_sleep;
        }
        if main.is_none() {
            u16::from(wait)
        } else {
            u16::from(wait).saturating_add(self.draw_runs.walks(next_pc))
        }
    }

    /// One image's draw-function update and script step with the walk's checks, given the next
    /// image the walk saved. `Some` ends the walk with that result.
    ///
    /// When `trans` is false, the draw-function update is a no-op and `image`'s wait is already 0,
    /// so execution jumps straight to [`Self::run_script`].
    ///
    /// Once the list empties every image in it has ended, so the saved next is either none or
    /// freed, and the walk ends here either way.
    #[inline(never)]
    fn step_image_full(
        &mut self,
        sprite: Slot,
        image: Slot,
        next: Slot,
        trans: bool,
    ) -> Option<SpriteStep> {
        let next_generation = next.get().map(|n| self.images.generation(n));
        if trans {
            let generation = self.images.generation(image);
            self.update_draw_function(image);
            if self.images.generation(image) == generation {
                self.step_iscript_now(image);
            } else {
                // The update ended the image, and the game now steps the freed record.
                self.mark_inexact(Inexact::FreedImageWalk);
            }
        } else {
            debug_assert!(!super::sleep::transitioning(
                self.images[image].draw_function
            ));
            debug_assert_eq!(self.images[image].iscript.wait, 0);
            self.run_script(image);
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
        self.units.wake_mover(unit);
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
