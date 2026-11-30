//! Lone sprites (sprites spec 7.1 and 6.5): sprites with no unit or bullet, such as map
//! doodads, the cursor marker and the sprites iscript creates.
//!
//! Their pool is synced and separate from the fog sprites', so running out of lone sprite
//! records is exact behaviour (creation silently fails), unlike sprite and image exhaustion.
//! The active list's order is observable (it is the step order, and scripts draw), so it is a
//! real list; record slots are free.

use crate::game::Game;
use crate::list::{ChooseBefore, Slot};
use crate::sprite::SpriteStep;
use broodling_rules::SpriteId;

impl Game {
    /// `create_lone_sprite`: a lone sprite at `(x, y)`, each truncated to 16
    /// bits. On success the record goes to the second position of the active list. Returns the
    /// sprite.
    pub fn create_lone_sprite(&mut self, id: SpriteId, x: i32, y: i32, player: u8) -> Option<Slot> {
        let record = self.lone.alloc()?;
        let Some(sprite) = self.create_sprite(id, i32::from(x as i16), i32::from(y as i16), player)
        else {
            self.lone.free(record);
            return None;
        };
        self.lone[record] = sprite;
        self.lone_active.insert_second(&mut self.lone_links, record);
        Some(sprite)
    }

    /// `create_unit_attached_lone_sprite`, used by iscript: at the creator's sprite
    /// position plus its image offset plus `(dx, dy)`, in 32 bits; player 0; then the given
    /// elevation.
    pub(crate) fn create_attached_lone_sprite(
        &mut self,
        creator: Slot,
        id: SpriteId,
        dx: i32,
        dy: i32,
        elevation: u8,
    ) -> Option<Slot> {
        let image = &self.images[creator];
        let pos = self.sprites[image.parent].pos;
        let x = i32::from(pos.x) + i32::from(image.offset.0) + dx;
        let y = i32::from(pos.y) + i32::from(image.offset.1) + dy;
        let sprite = self.create_lone_sprite(id, x, y, 0)?;
        self.sprites[sprite].elevation = elevation;
        // later: `update_visibility_point` writes the visibility mask (vision); no simulation
        // code reads a lone sprite's mask.
        Some(sprite)
    }

    /// The lone sprite step (`update_lone_sprite_visibility`, sprites spec 6.5): each active
    /// lone sprite in list order, next chosen before. A record whose sprite is freed or was
    /// already empty goes back to the pool; an already-empty sprite stays leaked.
    pub fn step_lone_sprites(&mut self) {
        let mut walk = ChooseBefore::new(&self.lone_active);
        while let Some(record) = walk.advance(&self.lone_links) {
            // later: visibility of the sprite (drawing only, sprites spec 6.5 step 1).
            let sprite = self.lone[record];
            if self.step_sprite(sprite) != SpriteStep::Alive {
                self.lone_active.unlink(&mut self.lone_links, record);
                self.lone.free(record);
            }
        }
    }
}
