//! Sprite-level operations the simulation uses (sprites spec 6.6) and the draw-function writers
//! (6.4).

use super::{DrawParam, draw, image_flags, sprite_flags};
use crate::game::Game;
use crate::geom::Point;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::ImageId;
use broodling_rules::generated::images;

impl Game {
    /// Visit every image of a sprite in list order. The body must not add or remove images.
    fn for_each_image(&mut self, sprite: Slot, mut f: impl FnMut(&mut Self, Slot)) {
        let mut cur = self.sprites[sprite].images.head();
        while let Some(image) = cur.get() {
            f(self, image);
            cur = self.image_links[image.index()].next;
        }
    }

    /// `move_sprite`: write the position. Image offsets are untouched.
    /// later: the tile-row move and redraw marks (drawing only).
    pub fn move_sprite(&mut self, sprite: Slot, pos: Point) {
        self.sprites[sprite].pos = pos;
    }

    /// `hide_unit_sprite`: hidden, visible to nobody.
    pub fn hide_sprite(&mut self, sprite: Slot) {
        let s = &mut self.sprites[sprite];
        s.flags |= sprite_flags::HIDDEN;
        s.visibility = 0;
    }

    /// `unit_clear_sprite_hidden_flag`.
    pub fn clear_sprite_hidden(&mut self, sprite: Slot) {
        self.sprites[sprite].flags &= !sprite_flags::HIDDEN;
    }

    /// `set_sprite_visibility_mask`.
    pub fn set_sprite_visibility(&mut self, sprite: Slot, mask: u8) {
        self.sprites[sprite].visibility = mask;
    }

    /// `set_unit_sprite_elevation`.
    pub fn set_sprite_elevation(&mut self, sprite: Slot, elevation: u8) {
        self.sprites[sprite].elevation = elevation;
    }

    /// `unit_set_sprite_elevation_relative`: base plus a signed offset, wrapping at 8 bits.
    pub fn set_sprite_elevation_relative(&mut self, sprite: Slot, base: u8, offset: i8) {
        self.sprites[sprite].elevation = base.wrapping_add_signed(offset);
    }

    /// `unit_begin_unbreakable_iscript`: the unit and its sprite become not interruptible.
    pub fn begin_unbreakable(&mut self, unit: Slot) {
        self.units[unit].status_flags |= status::NO_BREAK;
        let sprite = self.units[unit].flingy.sprite;
        if sprite.is_none() {
            self.mark_inexact(crate::game::Inexact::NullContext("unit with no sprite"));
            return;
        }
        self.sprites[sprite].flags |= sprite_flags::NO_BREAK;
    }

    /// `mark_subunit_sprite_turret_flag`.
    pub fn mark_turret_sprite(&mut self, sprite: Slot) {
        self.sprites[sprite].flags |= sprite_flags::TURRET;
    }

    /// `sprite_set_shadow_image_y_offset`: the last image's y offset, only if it is a shadow.
    pub fn set_shadow_y_offset(&mut self, sprite: Slot, y: i8) {
        if let Some(last) = self.sprites[sprite].images.tail().get()
            && self.images[last].draw_function == draw::SHADOW
        {
            self.images[last].offset.1 = y;
        }
    }

    /// The last image's y offset, read by lift-off and landing (sprites spec 5.2).
    pub fn last_image_y_offset(&self, sprite: Slot) -> Option<i8> {
        let last = self.sprites[sprite].images.tail().get()?;
        Some(self.images[last].offset.1)
    }

    /// `set_burrow_image_flag`: flag 0x40 on the first image with id in 0x188..=0x194, else on
    /// the first in 0x3be..=0x3bf.
    pub fn set_burrow_image_flag(&mut self, sprite: Slot) {
        let find = |game: &Self, range: core::ops::RangeInclusive<u16>| {
            game.sprite_images(sprite)
                .find(|&i| range.contains(&game.images[i].id.0))
        };
        if let Some(image) = find(self, 0x188..=0x194).or_else(|| find(self, 0x3be..=0x3bf)) {
            self.images[image].flags |= image_flags::HIDDEN;
        }
    }

    /// Remove the first image with id `id` from a sprite (status overlays). True if one was
    /// found. later: the status-overlay callers decide which sprite (unit or subunit).
    pub fn remove_image_by_id(&mut self, sprite: Slot, id: ImageId) -> bool {
        let found = self
            .sprite_images(sprite)
            .find(|&i| self.images[i].id == id);
        if let Some(image) = found {
            self.end_image(image);
        }
        found.is_some()
    }

    /// `image_set_draw_function`.
    pub fn set_draw_function(&mut self, image: Slot, function: u8) {
        self.images[image].draw_function = function;
        self.reapply_draw_function(image);
    }

    /// `set_unit_images_draw_function`: images not drawn while cloaked get flag
    /// 0x40; then mode 1 turns draw function 0 into 2 and mode 2 into 4, with the given
    /// parameter, and mode 3 turns 0, 2 and 4 into 3.
    pub fn set_unit_images_draw_function(&mut self, sprite: Slot, mode: u8, level: u8, timer: u8) {
        self.for_each_image(sprite, |g, image| {
            let i = &mut g.images[image];
            if images::ALWAYS_VISIBLE[i.id.index()] == 0 {
                i.flags |= image_flags::HIDDEN;
            }
            let to = match (mode, i.draw_function) {
                (1, draw::NORMAL) => draw::CLOAKING,
                (2, draw::NORMAL) => draw::DECLOAKING,
                (3, draw::NORMAL | draw::CLOAKING | draw::DECLOAKING) => draw::CLOAKED,
                _ => return,
            };
            if mode != 3 {
                i.draw_param = DrawParam { level, timer };
            }
            g.set_draw_function(image, to);
        });
    }

    /// `reset_image_draw_functions`: draw functions 2..=7 become 0.
    pub fn reset_image_draw_functions(&mut self, sprite: Slot) {
        self.for_each_image(sprite, |g, image| {
            if (2..=7).contains(&g.images[image].draw_function) {
                g.set_draw_function(image, draw::NORMAL);
            }
        });
    }

    /// `sprite_set_hallucination_draw_mode`: draw functions 0 and 0x10 become 0x10.
    pub fn set_hallucination_draw_mode(&mut self, sprite: Slot) {
        self.for_each_image(sprite, |g, image| {
            if matches!(
                g.images[image].draw_function,
                draw::NORMAL | draw::HALLUCINATION
            ) {
                g.set_draw_function(image, draw::HALLUCINATION);
            }
        });
    }

    // later: `update_image_draw_functions` and `refresh_image_draw_functions_for_cloak_state`
    // move images between the 2..4 and 5..7 families by the local player's detection (sprites
    // spec 8.3); they need vision.
}
