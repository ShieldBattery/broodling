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

/// Sentinel for [`Sleep::held_facing`]: no cached folded facing index (`0..=32` are valid).
pub(crate) const NO_FACING: u8 = 0x3f;

/// [`Sleep::flags`]: the sprite has at least one `SPECIAL_OFFSET` image whose cached `held_facing`
/// depends on `main`'s special LO table remaining frameset-independent, so `begin_full_walk` must
/// invalidate `held_facing`.
pub(super) const SLEEP_HAS_SPECIAL_OFFSET: u8 = 0x80;

/// One sprite slot's sleep. Derived: an import starts every sprite awake with nothing slept.
///
/// Packed into 8 bytes so indexing `sleep[sprite.index()]` uses a single shifted address
/// without a multiply in the hot per-frame walk check, and `sleeper` rides in the same 8-byte
/// record for zero-extra-cache-line deep-sleep wakeups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sleep {
    /// How many of the sprite's coming walks are known to be drawing walks. Waking or touching
    /// the sprite zeroes it.
    left: u16,
    /// Walks skipped since the images were last caught up. Never more than `left` was.
    slept: u16,
    /// Folded facing index (`0..=32`) currently held by `drawing_main` and every directional
    /// image of the sprite (and matching every `SPECIAL_OFFSET` image's offset when
    /// `SLEEP_HAS_SPECIAL_OFFSET` is set), or [`NO_FACING`].
    pub(super) held_facing: u8,
    /// Bit flags (`SLEEP_HAS_SPECIAL_OFFSET`).
    pub(super) flags: u8,
    /// Deep-sleeping unit slot whose Pass 9 steps are deferred against this sprite's `left`/`slept`,
    /// or [`Slot::NONE`].
    pub(crate) sleeper: Slot,
}

const _: () = assert!(size_of::<Sleep>() == 8);

impl Sleep {
    /// Raw `left` counter before subtracting any deferred deep-sleep steps.
    #[inline]
    pub(crate) const fn left_raw(&self) -> u16 {
        self.left
    }

    /// Apply `dt` deferred deep-sleep walks to `left` and `slept`.
    #[inline]
    pub(crate) fn apply_deep_dt(&mut self, dt: u16) {
        debug_assert!(self.left >= dt);
        self.left -= dt;
        self.slept += dt;
    }
}

impl Default for Sleep {
    fn default() -> Self {
        Self {
            left: 0,
            slept: 0,
            held_facing: NO_FACING,
            flags: 0,
            sleeper: Slot::NONE,
        }
    }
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
    #[inline]
    pub(crate) fn sleep_slept(&self, sprite: Slot) -> u16 {
        let z = &self.sleep[sprite.index()];
        if let Some(u) = z.sleeper.get() {
            z.slept + (self.units.deep_dt_for(u) as u16)
        } else {
            z.slept
        }
    }

    /// Debug check before a raw read or write of a field drawing runs own (frameset, frame,
    /// direction, flip, script position, wait): the image's sprite has no skipped walks left to
    /// apply, so the record is the game's.
    #[inline]
    pub(crate) fn assert_caught_up(&self, image: Slot) {
        let sprite = self.images[image].parent;
        debug_assert_eq!(
            self.sleep_slept(sprite),
            0,
            "image {image:?} used with its sprite's walks not caught up"
        );
    }

    /// Zero the walks the sprite skipped and return them, for the catch-up that takes them.
    #[inline]
    pub(crate) fn take_slept(&mut self, sprite: Slot) -> u16 {
        let sleeper = self.sleep[sprite.index()].sleeper;
        if let Some(u) = sleeper.get() {
            self.materialize_sprite_sleeper(sprite, u);
        }
        let z = &mut self.sleep[sprite.index()];
        let slept = z.slept;
        if slept != 0 {
            z.slept = 0;
        }
        slept
    }

    /// A new sprite in `sprite`'s slot: awake, nothing slept.
    pub(crate) fn reset_sleep(&mut self, sprite: Slot) {
        let sleeper = self.sleep[sprite.index()].sleeper;
        if let Some(u) = sleeper.get() {
            self.materialize_sprite_sleeper(sprite, u);
        }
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

    /// Record that `sprite` holds folded facing `index` (`0..=32`) and set its sleep `flags`.
    #[inline]
    pub(crate) fn set_held_facing(&mut self, sprite: Slot, index: u8, flags: u8) {
        let z = &mut self.sleep[sprite.index()];
        z.held_facing = index;
        z.flags = flags;
    }

    /// Invalidate the cached facing index and flags for `sprite`.
    #[inline]
    pub(crate) fn clear_held_facing(&mut self, sprite: Slot) {
        let z = &mut self.sleep[sprite.index()];
        z.held_facing = NO_FACING;
        z.flags = 0;
    }

    /// Catch the sprite up and make its next walk a full one. Every write of an image's wait or
    /// script position, and every move of an image between sprites, comes after this.
    #[inline]
    pub(crate) fn wake_sprite(&mut self, sprite: Slot) {
        self.catch_up(sprite);
        let z = &mut self.sleep[sprite.index()];
        z.left = 0;
        z.held_facing = NO_FACING;
        z.flags = 0;
    }

    /// Skip the sprite's walk if it is known to be a drawing walk. True if it was skipped.
    #[inline]
    pub(crate) fn skip_quiet_walk(&mut self, sprite: Slot) -> bool {
        let z = &mut self.sleep[sprite.index()];
        debug_assert!(
            z.sleeper.is_none(),
            "skip_quiet_walk called on sprite {sprite:?} with active deep sleeper {:?}",
            z.sleeper
        );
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
        let z = &mut self.sleep[sprite.index()];
        z.left = u16::MAX;
        if z.flags & SLEEP_HAS_SPECIAL_OFFSET != 0 {
            z.held_facing = NO_FACING;
        }
        z.flags = 0;
    }

    /// End a full walk in which each image, after its step, said its sprite's coming drawing
    /// walks are at most `walks`. A wake or touch during the walk (an image created or ended, an
    /// animation started, a draw function changed) may have undone what an image stepped before
    /// it said, so then the images' state after the walk decides.
    #[inline]
    pub(crate) fn end_full_walk(&mut self, sprite: Slot, walks: u16) {
        debug_assert_eq!(
            self.sleep[sprite.index()].flags,
            0,
            "a special-offset facing cached on positions a full walk had yet to settle"
        );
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

    /// How many of the image's coming walks are drawing walks, its sprite's drawing main image
    /// being `main`. The sprite is caught up.
    #[inline]
    pub(crate) fn drawing_walks(&self, image: Slot, main: Option<Slot>) -> u16 {
        self.assert_caught_up(image);
        let i = &self.images[image];
        if transitioning(i.draw_function) {
            0
        } else {
            self.drawing_walks_non_trans(image, main)
        }
    }

    /// [`Self::drawing_walks`] for an image already known not to be transitioning.
    #[inline]
    pub(crate) fn drawing_walks_non_trans(&self, image: Slot, main: Option<Slot>) -> u16 {
        self.assert_caught_up(image);
        let i = &self.images[image];
        debug_assert!(!transitioning(i.draw_function));
        let wait = u16::from(i.iscript.wait);
        if main.is_none() {
            wait
        } else {
            wait.saturating_add(self.draw_runs.walks(i.iscript.pos))
        }
    }
}
