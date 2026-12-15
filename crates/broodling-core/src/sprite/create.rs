//! Creating and removing sprites and images (sprites spec 3.1 to 3.4).

use super::{
    DrawParam, Image, IscriptState, MainRecord, NO_RETURN, Placement, Sprite, draw, image_flags,
    sprite_flags,
};
use crate::game::{Game, Inexact, Pool};
use crate::geom::Point;
use crate::list::{List, Slot};
use broodling_rules::generated::{images, sprites};
use broodling_rules::iscript::Animation;
use broodling_rules::{ImageId, SpriteId};

impl Game {
    /// `create_sprite_from_pool` (sprites spec 3.1): a sprite at `(x, y)` with its main image,
    /// whose Init runs inline. `None` if the pool is full (reported inexact), the position is
    /// off the map (exact: the coordinates are compared as unsigned 16-bit values, so a negative
    /// one fails), or no image slot is free (reported inexact). A creation that leaves fewer free
    /// slots than a viewer's fog sprites could hold is reported too: a client holding them would
    /// already be failing (sprites spec 8.2).
    pub fn create_sprite(&mut self, id: SpriteId, x: i32, y: i32, player: u8) -> Option<Slot> {
        let Some(slot) = self.sprites.alloc() else {
            self.mark_inexact(Inexact::PoolExhausted(Pool::Sprites));
            return None;
        };
        if self.sprites.count().free_count() < self.fog_reserve().0 {
            self.mark_inexact(Inexact::PoolExhausted(Pool::Sprites));
        }
        self.fog_reserve.sprite_created(slot.index());
        self.reset_sleep(slot);
        // The position is tested before sprites.dat is read (`initialize_sprite_from_dat`), so an
        // id past the table at a point off the map fails quietly: maps pad their THG2 sections with
        // all-0xFFFF sprite entries.
        let (ux, uy) = (x as u16, y as u16);
        if ux >= self.map_size.0 || uy >= self.map_size.1 {
            self.sprites.free(slot);
            return None;
        }
        if id.index() >= sprites::COUNT {
            self.sprites.free(slot);
            self.mark_inexact(Inexact::NonStock("sprite id out of range"));
            return None;
        }
        let mut sprite = Sprite {
            id,
            player,
            visibility: 0xff,
            elevation: 4,
            flags: 0,
            pos: Point::new(ux as i16, uy as i16),
            main_image: Slot::NONE,
            main_image_ended: false,
            images: List::EMPTY,
        };
        if sprites::VISIBLE[id.index()] == 0 {
            sprite.flags |= sprite_flags::HIDDEN;
            sprite.visibility = 0;
        }
        self.sprites[slot] = sprite;
        let image = ImageId(sprites::IMAGE[id.index()]);
        if self
            .add_image_relative(slot, image, (0, 0), Placement::AfterMain, 0)
            .is_none()
        {
            self.sprites.free(slot);
            return None;
        }
        // No tile-row list: only drawing and the order-independent sync checksum read it
        // (kernel spec 4).
        Some(slot)
    }

    /// `sprite_add_image_relative` / `sprite_insert_image_into_list` (sprites spec 3.3 step 4):
    /// create the image, run its Init, then set its direction index (which Init ran without).
    pub fn add_image_relative(
        &mut self,
        sprite: Slot,
        id: ImageId,
        offset: (i8, i8),
        place: Placement,
        direction_index: u8,
    ) -> Option<Slot> {
        let image = self.create_image(sprite, id, offset, place)?;
        if self.images.is_live(image) {
            self.image_set_direction_index(image, direction_index);
        }
        Some(image)
    }

    /// Steps 1 to 3 of image creation (sprites spec 3.3): take a slot, link it, initialize it
    /// and run Init inline. Every creation path starts here; `CreateGasOverlays` stops here.
    ///
    /// Returns the image even if its Init ended it (never with stock data, reported inexact),
    /// as the game does; callers check `is_live` before writing to it.
    pub(crate) fn create_image(
        &mut self,
        sprite: Slot,
        id: ImageId,
        offset: (i8, i8),
        place: Placement,
    ) -> Option<Slot> {
        if id.index() >= images::COUNT {
            self.mark_inexact(Inexact::NonStock("image id out of range"));
            return None;
        }
        let Some(image) = self.images.alloc() else {
            self.mark_inexact(Inexact::PoolExhausted(Pool::Images));
            return None;
        };
        if self.images.count().free_count() < self.fog_reserve().1 {
            self.mark_inexact(Inexact::PoolExhausted(Pool::Images));
        }
        self.dangling.on_alloc(image);
        self.link_image(sprite, image, place);
        self.initialize_image(sprite, image, id, offset);
        let generation = self.images.generation(image);
        self.image_set_animation(image, Animation::Init);
        if self.images.generation(image) != generation {
            self.mark_inexact(Inexact::NonStock("an image ended in its own Init"));
        }
        Some(image)
    }

    /// Link a new image per sprites spec 2.4.
    fn link_image(&mut self, sprite: Slot, image: Slot, place: Placement) {
        self.wake_sprite(sprite);
        self.fog_reserve.image_linked(sprite.index());
        let s = &mut self.sprites[sprite];
        if s.images.is_empty() {
            s.images.push_head(&mut self.image_links, image);
            s.main_image = image;
            s.main_image_ended = false;
            self.dangling.remove(sprite);
            return;
        }
        match place {
            Placement::Before(anchor) => {
                s.images.insert_before(&mut self.image_links, anchor, image)
            }
            Placement::After(anchor) => s.images.insert_after(&mut self.image_links, anchor, image),
            Placement::AfterMain => {
                let main = s.main_image;
                if s.main_image_ended {
                    // The game inserts after the freed record's links, which point into the
                    // image free list or into another sprite's list.
                    self.mark_inexact(Inexact::DanglingMainImage);
                    let tail = self.sprites[sprite].images.tail();
                    let s = &mut self.sprites[sprite];
                    s.images.insert_after(&mut self.image_links, tail, image);
                } else {
                    s.images.insert_after(&mut self.image_links, main, image);
                }
            }
        }
    }

    /// `initialize_image` then the non-script part of `initialize_image_draw_state`.
    fn initialize_image(&mut self, sprite: Slot, image: Slot, id: ImageId, offset: (i8, i8)) {
        let i = id.index();
        let mut flags = u16::from(images::HAS_DIRECTIONAL_FRAMES[i] & 1) << 3
            | u16::from(images::CLICKABLE[i] & 1) << 5;
        if images::USE_FULL_ISCRIPT[i] != 0 {
            flags |= image_flags::FULL_ISCRIPT;
        }
        let draw_function = images::RENDER_STYLE[i];
        let draw_param = match draw_function {
            draw::PLAYER_COLOR => DrawParam {
                level: self.sprites[sprite].player,
                timer: 0,
            },
            draw::REMAP => DrawParam {
                level: images::COLOR_SHIFT[i],
                timer: 0,
            },
            draw::WARP_FLASH => draw::WARP_FLASH_PARAM,
            _ => DrawParam::default(),
        };
        let script = self.script_index(images::ISCRIPT[i]).unwrap_or_else(|| {
            // The game stops with a fatal error.
            self.mark_inexact(Inexact::NonStock("image has no script"));
            0
        });
        self.images[image] = Image {
            id,
            flags,
            draw_function,
            draw_param,
            direction: 0,
            offset,
            frameset: 0,
            frame: 0,
            iscript: IscriptState {
                script,
                pos: 0,
                return_pos: NO_RETURN,
                animation: Animation::Init as u8,
                wait: 0,
            },
            parent: sprite,
        };
    }

    /// `End` and `free_image` (sprites spec 3.4): unlink and free. The sprite is not freed here,
    /// and its main image is not reassigned: if this was it, the sprite remembers that the
    /// reference now dangles, and where the record goes is followed from here.
    pub(crate) fn end_image(&mut self, image: Slot) {
        let sprite = self.images[image].parent;
        self.touch_sprite(sprite);
        let free_before = self.images.count().free_count();
        let left = self
            .dangling
            .on_free(image, &self.images[image], free_before);
        self.fog_reserve.image_ended(sprite.index());
        let s = &mut self.sprites[sprite];
        s.images.unlink(&mut self.image_links, image);
        if s.main_image == image {
            s.main_image_ended = true;
            self.dangling.insert(sprite, left);
        }
        self.images.free(image);
    }

    /// `destroy_sprite` (sprites spec 3.2): free every image in order, then the sprite.
    pub fn destroy_sprite(&mut self, sprite: Slot) {
        while let Some(image) = self.sprites[sprite].images.head().get() {
            self.end_image(image);
        }
        self.sprites.free(sprite);
        self.dangling.remove(sprite);
    }

    /// The main image, for a simulation read. If it ended while the sprite lives, the game reads
    /// the record it left: once another image has taken that record, it is that image, exactly. A
    /// record still free has no defined result for some of these readers, and an untracked one is
    /// unknown: both are reported, and the first image stands in for it (what OpenBW's repair
    /// would give), or `None` for an empty sprite.
    pub(crate) fn main_image_for_read(&mut self, sprite: Slot) -> Option<Slot> {
        self.catch_up(sprite);
        let s = &self.sprites[sprite];
        if !s.main_image_ended {
            return s.main_image.get();
        }
        if let Some(MainRecord::Taken(occupant)) = self.dangling.get(sprite) {
            // The record is another image's now, which may be in a sleeping sprite.
            self.catch_up(self.images[occupant].parent);
            return Some(occupant);
        }
        let first = self.sprites[sprite].images.head().get();
        self.mark_inexact(Inexact::DanglingMainImage);
        first
    }

    /// The main image's draw function and parameter (`add_overlay_iscript`'s cloak copy,
    /// sprites spec 3.3 step 5). These survive in a freed record, so a dangling main image is
    /// read exactly unless its record is unknown, which is reported with the first image
    /// standing in.
    pub(crate) fn main_draw_state(&mut self, sprite: Slot) -> Option<(u8, DrawParam)> {
        let s = &self.sprites[sprite];
        let main = if !s.main_image_ended {
            s.main_image.get()
        } else {
            match self.dangling.get(sprite) {
                Some(MainRecord::Taken(occupant)) => Some(occupant),
                Some(MainRecord::Free {
                    draw_function,
                    draw_param,
                    ..
                }) => return Some((draw_function, draw_param)),
                Some(MainRecord::Unknown) | None => {
                    let first = s.images.head().get();
                    self.mark_inexact(Inexact::DanglingMainImage);
                    first
                }
            }
        };
        main.map(|m| (self.images[m].draw_function, self.images[m].draw_param))
    }
}
