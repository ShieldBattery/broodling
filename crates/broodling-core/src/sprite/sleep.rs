//! Sleeping sprites (sprites spec 11): a sprite whose coming walks are known to only count
//! waits down or make drawing runs is not walked at all; its images catch up when something
//! reads or writes them (`defer.rs`).
//!
//! A full walk records how many of the sprite's coming walks are drawing walks for every image:
//! its wait plus the drawing walks from its script position, none at all for an image in a
//! draw-function transition, and only its wait while the main image has ended (whose record the
//! runs would read). Until something changes what that rests on, those walks are skipped and
//! counted.
//!
//! What the count rests on is each image's script position, wait and draw function, the
//! sprite's list and its main image. Every writer of a wait or a script position wakes the
//! sprite first ([`Game::wake_sprite`]), and every writer of a draw function, the list or the
//! main image touches it ([`Game::touch_sprite`]); both catch the skipped walks up before the
//! write and make the next walk a full one. A writer of what drawing runs read or write
//! otherwise (a direction, a flip, a frame) only catches up ([`Game::catch_up`]): the count
//! still holds. A reader of those catches up or reads [`Game::materialized`].

use super::draw;
use crate::game::Game;
use crate::list::Slot;

/// One sprite slot's sleep. Derived: an import starts every sprite awake with nothing slept.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sleep {
    /// How many of the sprite's coming walks are known to be drawing walks. Waking or touching
    /// the sprite zeroes it.
    left: u16,
    /// Walks skipped since the images were last caught up. Never more than `left` was.
    slept: u16,
}

/// The most walks a sprite sleeps before it is walked in full again. A catch-up replays the
/// walks slept, skipping whole cycles of them, so this bounds what one step can pay for a
/// sprite whose images never come back to a state they held.
const LONGEST_SLEEP: u16 = 4095;

/// A draw function whose per-walk update (sprites spec 6.3) acts.
pub(crate) const fn transitioning(draw_function: u8) -> bool {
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
    /// An image's wait as the game holds it.
    pub fn image_wait(&self, image: Slot) -> u8 {
        self.materialized(image).iscript.wait
    }

    /// The walks the sprite skipped since its images were last caught up.
    pub(crate) fn sleep_slept(&self, sprite: Slot) -> u16 {
        self.sleep[sprite.index()].slept
    }

    /// Debug check before a raw read or write of a field drawing runs own (frameset, frame,
    /// direction, flip, script position, wait): the image's sprite has no skipped walks left to
    /// replay, so the record is the game's.
    #[inline]
    pub(crate) fn assert_caught_up(&self, image: Slot) {
        debug_assert_eq!(
            self.sleep_slept(self.images[image].parent),
            0,
            "image {image:?} used with its sprite's walks not caught up"
        );
    }

    /// Zero the walks the sprite skipped, returning them, for the catch-up that takes them.
    pub(crate) fn take_slept(&mut self, sprite: Slot) -> u16 {
        core::mem::take(&mut self.sleep[sprite.index()].slept)
    }

    /// A new sprite in `sprite`'s slot: awake, nothing slept.
    pub(crate) fn reset_sleep(&mut self, sprite: Slot) {
        self.sleep[sprite.index()] = Sleep::default();
    }

    /// The sprite's draw functions, list or main image are about to change: catch up, and make
    /// the next walk a full one.
    pub(crate) fn touch_sprite(&mut self, sprite: Slot) {
        self.wake_sprite(sprite);
    }

    /// [`Self::touch_sprite`] for the image's sprite.
    pub(crate) fn touch_image(&mut self, image: Slot) {
        let sprite = self.images[image].parent;
        self.touch_sprite(sprite);
    }

    /// Catch the sprite up and make its next walk a full one. Every write of an image's wait or
    /// script position, and every move of an image between sprites, comes after this.
    #[inline]
    pub(crate) fn wake_sprite(&mut self, sprite: Slot) {
        self.catch_up(sprite);
        self.sleep[sprite.index()].left = 0;
    }

    /// Whether the sprite's next walk is known to be a drawing walk, so that
    /// [`Self::step_sprite`] skips it. A skipped walk, and the replay that later takes it, writes
    /// only fields of the sprite's own images: no unit, list, pool or random number.
    #[inline]
    pub(crate) fn walk_will_be_skipped(&self, sprite: Slot) -> bool {
        self.sleep[sprite.index()].left != 0
    }

    /// Skip the sprite's walk if it is known to be a drawing walk. True if it was skipped.
    #[inline]
    pub(crate) fn skip_quiet_walk(&mut self, sprite: Slot) -> bool {
        let z = &mut self.sleep[sprite.index()];
        if z.left == 0 {
            return false;
        }
        z.left -= 1;
        z.slept += 1;
        true
    }

    /// Start a full walk: images caught up, and the count to be decided by the walk.
    #[inline]
    pub(crate) fn begin_full_walk(&mut self, sprite: Slot) {
        self.catch_up(sprite);
        self.sleep[sprite.index()].left = u16::MAX;
    }

    /// End a full walk in which each image, after its step, said its sprite's coming drawing
    /// walks are at most `walks`. A wake or touch during the walk (an image created or ended, an
    /// animation started, a draw function changed) may have undone what an image stepped before
    /// it said, so then the images' state after the walk decides.
    #[inline]
    pub(crate) fn end_full_walk(&mut self, sprite: Slot, walks: u16) {
        let woken = self.sleep[sprite.index()].left == 0;
        let left = if woken && walks != 0 {
            let main = self.drawing_main(sprite);
            self.sprite_images(sprite)
                .map(|image| self.drawing_walks(image, main))
                .min()
                .unwrap_or(0)
        } else {
            walks
        };
        self.sleep[sprite.index()].left = left.min(LONGEST_SLEEP);
    }

    /// Take the image's walk step without the interpreter if it only counts its wait down or
    /// re-runs a follow loop that copies nothing, returning its coming drawing walks; `None` if
    /// the step must go the full way. The sprite is caught up.
    #[inline]
    pub(crate) fn step_quiet(&mut self, sprite: Slot, image: Slot) -> Option<u16> {
        self.assert_caught_up(image);
        let i = &self.images[image];
        if transitioning(i.draw_function) {
            return None;
        }
        let main = self.drawing_main(sprite);
        if i.iscript.wait != 0 {
            self.images[image].iscript.wait -= 1;
            return Some(self.drawing_walks(image, main));
        }
        self.settled_follower(main, image)
            .then(|| self.drawing_walks(image, main))
    }

    /// How many of the image's coming walks are drawing walks, its sprite's drawing main image
    /// being `main`. The sprite is caught up.
    #[inline]
    pub(crate) fn drawing_walks(&self, image: Slot, main: Option<Slot>) -> u16 {
        self.assert_caught_up(image);
        let i = &self.images[image];
        let wait = u16::from(i.iscript.wait);
        if transitioning(i.draw_function) {
            0
        } else if main.is_none() {
            wait
        } else {
            wait.saturating_add(self.draw_runs.walks(i.iscript.pos))
        }
    }

    /// The image is stopped in a follow loop with its frame and flip equal to those of the
    /// live main image `main`, so its step copies nothing. Its stored wait is 0.
    #[inline]
    fn settled_follower(&self, main: Option<Slot>, image: Slot) -> bool {
        let i = &self.images[image];
        if !self.draw_runs.follow_loop(i.iscript.pos) {
            return false;
        }
        let Some(main) = main else {
            return false;
        };
        self.assert_caught_up(main);
        let m = &self.images[main];
        m.frame == i.frame && m.flipped() == i.flipped()
    }
}
