//! Animation requests on an image and on a sprite, and run-to-idle (iscript spec 6).

use crate::flingy::flags as fflags;
use crate::game::{FlingyRef, Game, Inexact};
use crate::list::Slot;
use crate::sprite::{NO_RETURN, image_flags, sprite_flags};
use broodling_rules::SpriteId;
use broodling_rules::iscript::Animation;

/// The sprite whose SpecialState1 runs to WalkingToIdle (0x1e9, the Medic).
const SPECIAL_STATE_SPRITE: SpriteId = SpriteId(0x1e9);
/// The sprites whose AlmostBuilt runs to GndAttkToIdle (0xef, 0x8c, 0xc2: SCV, Drone, Probe).
const WORKER_SPRITES: [SpriteId; 3] = [SpriteId(0xef), SpriteId(0x8c), SpriteId(0xc2)];

impl Game {
    /// The first instruction of `anim` in the image's script, if the script has one.
    pub(crate) fn animation_entry(&self, image: Slot, anim: Animation) -> Option<u16> {
        self.program
            .scripts
            .get(usize::from(self.images[image].iscript.script))?
            .anims[anim as usize]
    }

    /// Where `anim` starts when the script's header entry for it is 0: the file's offset 0
    /// (iscript spec 6.1). Kept apart from [`Self::animation_entry`], which the test mode reads as
    /// "the script has this animation".
    fn zero_entry(&self, image: Slot, anim: Animation) -> Option<u16> {
        let script = self
            .program
            .scripts
            .get(usize::from(self.images[image].iscript.script))?;
        if script.zeros & (1 << anim as u32) == 0 {
            return None;
        }
        broodling_rules::generated::iscript::ZERO_ENTRY
    }

    /// `image_set_iscript_animation` (iscript spec 6.1): refuse, redirect or start
    /// `anim`. True if the image is still alive afterwards.
    pub fn image_set_animation(&mut self, image: Slot, anim: Animation) -> bool {
        use Animation as A;
        let i = &self.images[image];
        let current = i.iscript.animation;
        let refused = (anim == A::Death && current == A::Death as u8)
            || (i.flags & image_flags::FULL_ISCRIPT == 0 && anim > A::Death)
            || (anim as u8 == current && matches!(anim, A::Walking | A::IsWorking));
        if refused {
            return true;
        }
        let anim = match anim {
            A::GndAttkRpt if current != A::GndAttkRpt as u8 && current != A::GndAttkInit as u8 => {
                A::GndAttkInit
            }
            A::AirAttkRpt if current != A::AirAttkRpt as u8 && current != A::AirAttkInit as u8 => {
                A::AirAttkInit
            }
            other => other,
        };
        self.start_animation(image, anim)
    }

    /// Start `anim` with no refusal rules: set the animation, its position, zero the wait and
    /// return position, and step once inline. The warp flash starts Death this way.
    ///
    /// A script with no entry for `anim` makes the game run the bytes its header's slot past the
    /// count names (iscript spec 6.1); the generator decodes those it can for Disable and Enable,
    /// and any other is reported and the image left with the new animation id and no step.
    pub(crate) fn start_animation(&mut self, image: Slot, anim: Animation) -> bool {
        let entry = self
            .animation_entry(image, anim)
            .or_else(|| self.zero_entry(image, anim));
        let sprite = self.images[image].parent;
        self.wake_sprite(sprite);
        self.assert_caught_up(image);
        let state = &mut self.images[image].iscript;
        state.animation = anim as u8;
        state.wait = 0;
        state.return_pos = NO_RETURN;
        let Some(pos) = entry else {
            self.mark_inexact(Inexact::Unsupported(
                "an animation past its script's count that is not decoded",
            ));
            return true;
        };
        self.images[image].iscript.pos = pos;
        self.run_script(image)
    }

    /// `sprite_set_iscript_animation` (iscript spec 6.2): request `anim` on every
    /// image from first to last. Unless `force`, an image is skipped while the sprite is not
    /// interruptible, re-read per image. Callers requesting Death pass `force`.
    ///
    /// The next image is read after the inline step. If that step ended the image, the game
    /// follows the freed record's link into the image free list: with fewer than two other free
    /// images it stops there (exact); otherwise the run is reported inexact and the walk stops.
    pub fn sprite_set_animation(&mut self, sprite: Slot, anim: Animation, force: bool) {
        let mut cur = self.sprites[sprite].images.head();
        while let Some(image) = cur.get() {
            if force || self.sprites[sprite].flags & sprite_flags::NO_BREAK == 0 {
                #[cfg(debug_assertions)]
                let generation = self.images.generation(image);
                let alive = self.image_set_animation(image, anim);
                #[cfg(debug_assertions)]
                debug_assert_eq!(alive, self.images.generation(image) == generation);
                if !alive {
                    // The End inserted it into a free list that already held `free - 1`.
                    if self.images.count().free_count() > 2 {
                        self.mark_inexact(Inexact::FreedImageWalk);
                    }
                    return;
                }
            }
            cur = self.image_links[image.index()].next;
        }
    }

    /// `sprite_apply_animation_reset_policy` (orders spec 1.4 step 9): pick an
    /// animation from the main image's current one and apply it to every image, forced.
    pub(crate) fn run_to_idle(&mut self, sprite: Slot) {
        use Animation as A;
        let Some(main) = self.main_image_for_read(sprite) else {
            return;
        };
        let id = self.sprites[sprite].id;
        let current = self.images[main].iscript.animation;
        let to = match current {
            c if c == A::GndAttkInit as u8 || c == A::GndAttkRpt as u8 => A::GndAttkToIdle,
            c if c == A::AirAttkInit as u8 || c == A::AirAttkRpt as u8 => A::AirAttkToIdle,
            c if c == A::CastSpell as u8 => A::WalkingToIdle,
            c if c == A::SpecialState1 as u8 && id == SPECIAL_STATE_SPRITE => A::WalkingToIdle,
            c if c == A::AlmostBuilt as u8 && WORKER_SPRITES.contains(&id) => A::GndAttkToIdle,
            _ => return,
        };
        self.sprite_set_animation(sprite, to, true);
    }

    /// `unit_reset_unbreakable_iscript`: clear the not-interruptible marks, then
    /// with the unit as both context unit and context flingy run to idle and clear flingy flag
    /// 0x8, then restore the two contexts.
    pub(crate) fn reset_unbreakable_iscript(&mut self, unit: Slot) {
        self.clear_unbreakable_marks(unit);
        let saved = (self.context.unit, self.context.flingy);
        self.context.unit = unit;
        self.context.flingy = FlingyRef::Unit(unit);
        let sprite = self.units[unit].flingy.sprite;
        if sprite.is_some() {
            self.run_to_idle(sprite);
        }
        self.units[unit].flingy.flags &= !fflags::NO_WALK_ANIM_OR_ATTACKING;
        (self.context.unit, self.context.flingy) = saved;
    }
}
