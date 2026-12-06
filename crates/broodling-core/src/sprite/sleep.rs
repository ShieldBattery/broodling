//! Sleeping sprites (sprites spec 11): a sprite whose coming walks are known to be quiet is not
//! walked at all, and its images' waits are counted down lazily.
//!
//! A walk step of an image is quiet when it can change nothing but the image's own wait: its
//! draw function has no transition (6.3), and its script either is waiting, so the step only
//! counts the wait down, or is stopped in a follow loop (`Wait 1`, `FollowMainGraphic`, `Goto`
//! back to the wait) with its frame and flip equal to the live main image's, so the follow copies
//! nothing and the script stops where it started. A full walk records how many of the sprite's
//! coming walks are quiet for every image; until something changes what that rests on, those
//! walks are skipped and only counted.
//!
//! What a quiet walk rests on is the images' waits, script positions, draw functions, frames and
//! flips, the sprite's list and its main image. Every writer of a wait or a script position wakes
//! the sprite first ([`Game::wake_sprite`]), and every other writer touches it
//! ([`Game::touch_sprite`]). A debug build checks each skipped walk against the images.

use super::draw;
use crate::game::Game;
use crate::list::Slot;

/// One sprite slot's sleep. Derived: an import starts every sprite awake with nothing slept.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sleep {
    /// How many of the sprite's coming walks are known to be quiet. Touching the sprite zeroes it.
    left: u8,
    /// Walks skipped since the stored waits were last brought up to date. An image's wait is its
    /// stored wait less this: never below 0 for a waiting image, since `left` never exceeded its
    /// wait, and a follow loop's stored 0 stays 0.
    slept: u8,
}

/// A draw function whose per-walk update (sprites spec 6.3) acts.
const fn transitioning(draw_function: u8) -> bool {
    matches!(
        draw_function,
        draw::CLOAKING
            | draw::CLOAKING_LOCAL
            | draw::DECLOAKING
            | draw::DECLOAKING_LOCAL
            | draw::WARP_FLASH
    )
}

impl Game {
    /// An image's wait as the game holds it: the stored wait less the walks its sprite slept.
    pub fn image_wait(&self, image: Slot) -> u8 {
        let i = &self.images[image];
        i.iscript
            .wait
            .saturating_sub(self.sleep[i.parent.index()].slept)
    }

    /// The walks the sprite skipped since its waits were last brought up to date.
    #[cfg(test)]
    pub(crate) fn walks_slept(&self, sprite: Slot) -> u8 {
        self.sleep[sprite.index()].slept
    }

    /// A new sprite in `sprite`'s slot: awake, nothing slept.
    pub(crate) fn reset_sleep(&mut self, sprite: Slot) {
        self.sleep[sprite.index()] = Sleep::default();
    }

    /// Something a quiet walk rests on changed (a frame, a flip, a draw function, the list or the
    /// main image): the sprite's next walk is a full one.
    pub(crate) fn touch_sprite(&mut self, sprite: Slot) {
        self.sleep[sprite.index()].left = 0;
    }

    /// [`Self::touch_sprite`] for the image's sprite.
    pub(crate) fn touch_image(&mut self, image: Slot) {
        let sprite = self.images[image].parent;
        self.touch_sprite(sprite);
    }

    /// Bring the sprite's stored waits up to date and make its next walk a full one. Every write
    /// of an image's wait or script position, and every move of an image between sprites, comes
    /// after this.
    #[inline]
    pub(crate) fn wake_sprite(&mut self, sprite: Slot) {
        let z = &mut self.sleep[sprite.index()];
        z.left = 0;
        let slept = core::mem::take(&mut z.slept);
        if slept != 0 {
            self.count_waits_down(sprite, slept);
        }
    }

    /// Take the walks the sprite slept off its images' stored waits.
    #[inline(never)]
    fn count_waits_down(&mut self, sprite: Slot, slept: u8) {
        let mut cur = self.sprites[sprite].images.head();
        while let Some(image) = cur.get() {
            let wait = &mut self.images[image].iscript.wait;
            *wait = wait.saturating_sub(slept);
            cur = self.image_links[image.index()].next;
        }
    }

    /// Whether the sprite's next walk is known to be quiet, so that [`Self::step_sprite`] skips
    /// it.
    #[inline]
    pub(crate) fn walk_will_be_skipped(&self, sprite: Slot) -> bool {
        self.sleep[sprite.index()].left != 0
    }

    /// Skip the sprite's walk if it is known to be quiet. True if it was skipped.
    #[inline]
    pub(crate) fn skip_quiet_walk(&mut self, sprite: Slot) -> bool {
        if self.sleep[sprite.index()].left == 0 {
            return false;
        }
        debug_assert!(
            self.walk_is_quiet(sprite),
            "sprite {sprite:?} slept through a change"
        );
        let z = &mut self.sleep[sprite.index()];
        z.left -= 1;
        z.slept += 1;
        true
    }

    /// Start a full walk: waits up to date, and every image yet to say how long it stays quiet.
    #[inline]
    pub(crate) fn begin_full_walk(&mut self, sprite: Slot) {
        self.wake_sprite(sprite);
        self.sleep[sprite.index()].left = u8::MAX;
    }

    /// After an image's step in a full walk: the sprite stays quiet no longer than `walks`.
    #[inline]
    pub(crate) fn note_quiet_walks(&mut self, sprite: Slot, walks: u8) {
        let z = &mut self.sleep[sprite.index()];
        z.left = z.left.min(walks);
    }

    /// Take the image's walk step if it is quiet, returning how many of its following walks are
    /// quiet; `None` if the step must go the full way. The sprite's waits are up to date.
    #[inline]
    pub(crate) fn step_quiet(&mut self, sprite: Slot, image: Slot) -> Option<u8> {
        let i = &self.images[image];
        if transitioning(i.draw_function) {
            return None;
        }
        if i.iscript.wait != 0 {
            let wait = &mut self.images[image].iscript.wait;
            *wait -= 1;
            return Some(*wait);
        }
        self.settled_follower(sprite, image).then_some(u8::MAX)
    }

    /// How many of the image's coming walks are quiet, after a full step. The sprite's waits are
    /// up to date.
    pub(crate) fn quiet_walks(&self, sprite: Slot, image: Slot) -> u8 {
        let i = &self.images[image];
        if transitioning(i.draw_function) {
            0
        } else if i.iscript.wait != 0 {
            i.iscript.wait
        } else if self.settled_follower(sprite, image) {
            u8::MAX
        } else {
            0
        }
    }

    /// The image is stopped in a follow loop with its frame and flip equal to those of the
    /// sprite's main image, which is the live record. Its stored wait is 0.
    #[inline]
    fn settled_follower(&self, sprite: Slot, image: Slot) -> bool {
        let i = &self.images[image];
        let pos = usize::from(i.iscript.pos);
        let follow_loop = self
            .follow_loops
            .get(pos / 64)
            .is_some_and(|bits| bits >> (pos % 64) & 1 != 0);
        if !follow_loop {
            return false;
        }
        let s = &self.sprites[sprite];
        let Some(main) = s.main_image.get().filter(|_| !s.main_image_ended) else {
            return false;
        };
        let m = &self.images[main];
        m.frame == i.frame && m.flipped() == i.flipped()
    }

    /// Every image's next walk step would be quiet: the check behind each skipped walk.
    fn walk_is_quiet(&self, sprite: Slot) -> bool {
        let slept = self.sleep[sprite.index()].slept;
        let mut any = false;
        for image in self.sprite_images(sprite) {
            any = true;
            let i = &self.images[image];
            let quiet = !transitioning(i.draw_function)
                && if i.iscript.wait == 0 {
                    self.settled_follower(sprite, image)
                } else {
                    i.iscript.wait > slept
                };
            if !quiet || self.images[image].parent != sprite {
                return false;
            }
        }
        any
    }
}
