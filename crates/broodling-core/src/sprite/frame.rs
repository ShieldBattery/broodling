//! Frame and direction arithmetic, and overlay-offset (LO) lookups (sprites spec 4 and 5).

use super::{draw, image_flags};
use crate::game::{Game, Inexact};
use crate::list::Slot;
use broodling_rules::generated::images;
use broodling_rules::lo::{self, LoKind};

/// Fold a 32-step direction index into `(direction, flipped)`: `d` if `d <= 16`, else `32 - d`
/// flipped (sprites spec 4.2). Index 32 gives direction 0 flipped.
pub(crate) const fn fold_direction(index: u8) -> (u8, bool) {
    if index <= 16 {
        (index, false)
    } else {
        (32u8.wrapping_sub(index), true)
    }
}

/// The direction index of an 8-bit facing: `(f + 4) >> 3`, so facings 252..=255 give 32.
pub(crate) const fn facing_index(facing: u8) -> u8 {
    ((facing as u16 + 4) >> 3) as u8
}

/// The LO kind numbered `kind` (0 to 4).
const fn lo_kind(kind: u8) -> Option<LoKind> {
    Some(match kind {
        0 => LoKind::Attack,
        1 => LoKind::Damage,
        2 => LoKind::Special,
        3 => LoKind::LandingDust,
        4 => LoKind::LiftOffDust,
        _ => return None,
    })
}

impl Game {
    /// The GRP frame count of an image id, `& 0x7FFF` as the game masks it.
    pub(crate) fn grp_frames(id: broodling_rules::ImageId) -> u16 {
        images::GRP_FRAMES[id.index()] & 0x7fff
    }

    /// `frame = frameset + direction` (16-bit), if different (sprites spec 4.1). The image's
    /// sprite is caught up (`sleep.rs`).
    pub(crate) fn refresh_frame(&mut self, image: Slot) {
        self.assert_caught_up(image);
        let i = &mut self.images[image];
        i.frame = i.frameset.wrapping_add(u16::from(i.direction));
    }

    /// `PlayFrame(f)`: if the frameset differs, set it and recompute the frame.
    pub(crate) fn play_frame(&mut self, image: Slot, frameset: u16) {
        if self.images[image].frameset != frameset {
            self.images[image].frameset = frameset;
            self.refresh_frame(image);
        }
    }

    /// Writing a draw function re-applies it, so a warp flash's parameter restarts at 0x0230
    /// (`image_set_draw_function`, sprites spec 6.4). The frame and direction writers below do
    /// this with the image's own draw function.
    pub(crate) fn reapply_draw_function(&mut self, image: Slot) {
        let i = &mut self.images[image];
        if i.draw_function == draw::WARP_FLASH {
            i.draw_param = draw::WARP_FLASH_PARAM;
        }
    }

    /// Set direction and flip, recompute the frame and re-apply the draw function, if either
    /// changes. True if something changed. The image's sprite is caught up.
    fn set_folded_direction(&mut self, image: Slot, direction: u8, flipped: bool) -> bool {
        self.assert_caught_up(image);
        let i = &self.images[image];
        if i.direction == direction && i.flipped() == flipped {
            return false;
        }
        let i = &mut self.images[image];
        i.direction = direction;
        i.flags =
            (i.flags & !image_flags::FLIPPED) | if flipped { image_flags::FLIPPED } else { 0 };
        self.refresh_frame(image);
        self.reapply_draw_function(image);
        true
    }

    /// `image_set_direction_index` (sprites spec 4.2): no effect without directional frames.
    /// The special offset is refreshed after a change.
    pub fn image_set_direction_index(&mut self, image: Slot, index: u8) {
        self.catch_up(self.images[image].parent);
        if self.images[image].flags & image_flags::DIRECTIONAL == 0 {
            return;
        }
        let (direction, flipped) = fold_direction(index);
        if self.set_folded_direction(image, direction, flipped)
            && self.images[image].flags & image_flags::SPECIAL_OFFSET != 0
        {
            self.update_special_offset(image);
        }
    }

    /// `image_set_facing_direction` (sprites spec 4.2): the special offset is refreshed first,
    /// then the direction from an 8-bit facing.
    pub fn image_set_facing_direction(&mut self, image: Slot, facing: u8) {
        self.catch_up(self.images[image].parent);
        if self.images[image].flags & image_flags::SPECIAL_OFFSET != 0 {
            self.update_special_offset(image);
        }
        if self.images[image].flags & image_flags::DIRECTIONAL == 0 {
            return;
        }
        let (direction, flipped) = fold_direction(facing_index(facing));
        self.set_folded_direction(image, direction, flipped);
    }

    /// Every image of a sprite takes the direction index (`sprite_set_images_direction_index`).
    pub fn sprite_set_direction_index(&mut self, sprite: Slot, index: u8) {
        self.catch_up(sprite);
        let mut cur = self.sprites[sprite].images.head();
        while let Some(image) = cur.get() {
            self.image_set_direction_index(image, index);
            cur = self.image_links[image.index()].next;
        }
    }

    /// Every image of a sprite takes the facing (`sprite_set_images_facing_direction`), each as
    /// by [`Self::image_set_facing_direction`], with the facing folded once.
    pub fn sprite_set_facing_direction(&mut self, sprite: Slot, facing: u8) {
        let (direction, flipped) = fold_direction(facing_index(facing));
        if self.facing_held(sprite, direction, flipped) {
            return;
        }
        self.catch_up(sprite);
        let mut cur = self.sprites[sprite].images.head();
        while let Some(image) = cur.get() {
            let flags = self.images[image].flags;
            if flags & image_flags::SPECIAL_OFFSET != 0 {
                self.update_special_offset(image);
            }
            if flags & image_flags::DIRECTIONAL != 0 {
                self.set_folded_direction(image, direction, flipped);
            }
            cur = self.image_links[image.index()].next;
        }
    }

    /// Copy frameset, direction and flip from another image and recompute the frame, as
    /// `FollowMainGraphic`, `EngineFrame` and `EngineSet` do (frameset given by the caller).
    /// The image's sprite is caught up.
    pub(crate) fn copy_direction_from(&mut self, image: Slot, from: Slot, frameset: u16) {
        self.assert_caught_up(image);
        self.assert_caught_up(from);
        let (direction, flipped) = (self.images[from].direction, self.images[from].flipped());
        let i = &mut self.images[image];
        i.frameset = frameset;
        i.direction = direction;
        i.flags =
            (i.flags & !image_flags::FLIPPED) | if flipped { image_flags::FLIPPED } else { 0 };
        self.reapply_draw_function(image);
        self.refresh_frame(image);
    }

    /// `get_image_overlay_offset` (sprites spec 5.1): the LO entry of `image` for `kind` at its
    /// current frame, x negated if it is flipped. A missing table or an out-of-range frame or
    /// index has no defined result; that is reported and gives `None`.
    pub(crate) fn overlay_offset(&mut self, image: Slot, kind: u8, index: i8) -> Option<(i8, i8)> {
        self.catch_up(self.images[image].parent);
        let i = &self.images[image];
        let found = match (lo_kind(kind), u8::try_from(index)) {
            (Some(kind), Ok(index)) => lo::overlay_offset(i.id, kind, i.frame, index),
            _ => None,
        };
        let Some((x, y)) = found else {
            self.mark_inexact(Inexact::NonStock("overlay offset with no entry"));
            return None;
        };
        Some((if i.flipped() { x.wrapping_neg() } else { x }, y))
    }

    /// `image_update_special_overlay_offset` (sprites spec 5.1): the offset becomes entry 0 of
    /// the special table of the sprite's main image at its frame, x negated by the main image's
    /// flip.
    pub(crate) fn update_special_offset(&mut self, image: Slot) {
        let sprite = self.images[image].parent;
        let Some(main) = self.main_image_for_read(sprite) else {
            return;
        };
        if let Some(offset) = self.overlay_offset(main, LoKind::Special as u8, 0) {
            self.images[image].offset = offset;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folding_mirrors_past_16_and_32_is_zero_flipped() {
        assert_eq!(fold_direction(0), (0, false));
        assert_eq!(fold_direction(16), (16, false));
        assert_eq!(fold_direction(17), (15, true));
        assert_eq!(fold_direction(31), (1, true));
        assert_eq!(fold_direction(32), (0, true));
    }

    #[test]
    fn facings_252_to_255_give_index_32() {
        for f in 252..=255u8 {
            assert_eq!(facing_index(f), 32);
            assert_eq!(fold_direction(facing_index(f)), (0, true));
        }
        assert_eq!(facing_index(248), 31);
        assert_eq!(facing_index(3), 0);
        assert_eq!(facing_index(4), 1);
    }
}
