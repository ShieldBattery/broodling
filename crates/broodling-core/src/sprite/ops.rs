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
        if let Some(image) = self.carried_image(sprite) {
            self.images[image].flags |= image_flags::HIDDEN;
        }
    }

    /// `unit_has_image_type_in_range`: the first image, from the head, with id in `range`.
    pub(crate) fn first_image_in(
        &self,
        sprite: Slot,
        range: core::ops::RangeInclusive<u16>,
    ) -> Option<Slot> {
        self.sprite_images(sprite)
            .find(|&i| range.contains(&self.images[i].id.0))
    }

    /// The carried-object image: the first in 0x188..=0x194 (cargo, powerups), else the first
    /// in 0x3be..=0x3bf.
    pub(crate) fn carried_image(&self, sprite: Slot) -> Option<Slot> {
        self.first_image_in(sprite, 0x188..=0x194)
            .or_else(|| self.first_image_in(sprite, 0x3be..=0x3bf))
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

    /// Images not drawn while cloaked (images.dat) are hidden or shown.
    fn hide_uncloakable(&mut self, image: Slot, hide: bool) {
        let i = &mut self.images[image];
        if images::ALWAYS_VISIBLE[i.id.index()] == 0 {
            if hide {
                i.flags |= image_flags::HIDDEN;
            } else {
                i.flags &= !image_flags::HIDDEN;
            }
        }
    }

    /// `set_draw_if_cloaked_flag_on_image_chain`, a cloak starting: images not
    /// drawn while cloaked are hidden, and draw functions 0, 4 and 7 start the cloak at level 0,
    /// timer 3 (a running decloak restarts).
    pub(crate) fn start_cloak_images(&mut self, sprite: Slot) {
        self.for_each_image(sprite, |g, image| {
            g.hide_uncloakable(image, true);
            let i = &mut g.images[image];
            if matches!(i.draw_function, 0 | 4 | 7) {
                i.draw_function = draw::CLOAKING;
                i.draw_param = DrawParam { level: 0, timer: 3 };
            }
        });
    }

    /// `refresh_cloaked_sprite_draw_flags`, a decloak starting: draw functions 2
    /// and 3 become 4, 5 and 6 become 7, at level 8, timer 3; hidden images are shown again.
    pub(crate) fn start_decloak_images(&mut self, sprite: Slot) {
        self.for_each_image(sprite, |g, image| {
            let i = &mut g.images[image];
            let to = match i.draw_function {
                2 | 3 => Some(draw::DECLOAKING),
                5 | 6 => Some(draw::DECLOAKING_LOCAL),
                _ => None,
            };
            if let Some(to) = to {
                i.draw_function = to;
                i.draw_param = DrawParam { level: 8, timer: 3 };
            }
            g.hide_uncloakable(image, false);
        });
    }

    /// `restore_image_draw_flags_after_cloak`: hidden images are shown again.
    /// an unnamed function: images not drawn while cloaked are hidden.
    pub(crate) fn hide_uncloakable_images(&mut self, sprite: Slot) {
        self.for_each_image(sprite, |g, image| g.hide_uncloakable(image, true));
    }

    pub(crate) fn show_uncloakable_images(&mut self, sprite: Slot) {
        self.for_each_image(sprite, |g, image| g.hide_uncloakable(image, false));
    }

    /// `update_image_draw_functions`, the local player detects the unit: on a
    /// burrowed sprite draw functions 2..=7 become 0; otherwise 2..=4 move to 5..=7 and 0
    /// becomes 6.
    pub(crate) fn draw_detected(&mut self, sprite: Slot) {
        let burrowed = self.sprites[sprite].flags & sprite_flags::BURROWED != 0;
        self.for_each_image(sprite, |g, image| {
            let f = g.images[image].draw_function;
            let to = match f {
                2..=7 if burrowed => draw::NORMAL,
                2..=4 => f + 3,
                0 if !burrowed => 6,
                _ => return,
            };
            g.set_draw_function(image, to);
        });
    }

    /// `refresh_image_draw_functions_for_cloak_state`, the local player does not
    /// detect the unit: a burrowed sprite is drawn cloaked as by mode 3; otherwise 5..=7 move
    /// back to 2..=4.
    pub(crate) fn draw_undetected(&mut self, sprite: Slot) {
        if self.sprites[sprite].flags & sprite_flags::BURROWED != 0 {
            return self.set_unit_images_draw_function(sprite, 3, 0, 0);
        }
        self.for_each_image(sprite, |g, image| {
            let f = g.images[image].draw_function;
            if (5..=7).contains(&f) {
                g.set_draw_function(image, f - 3);
            }
        });
    }
}
