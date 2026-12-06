//! A unit's reveals and its sprite's visibility mask (vision.md 1.3 to 1.7), on the game's tile
//! flags.

use crate::game::{Game, Inexact};
use crate::list::Slot;
use crate::sprite::sprite_flags;
use crate::unit::status;
use crate::vision::{
    Elevation, SightState, TileVision, Viewer, reveal_mask, sight_range, sight_upgrade,
};
use broodling_rules::generated::units;
use broodling_rules::{SpriteId, special_ability};

/// Sprite 195, the Scout placeholder of 17 unused or marker unit types, whose Init draws from the
/// synced generator (`sprites.md` 7.2; the `fog_eligible_types_whose_sprite_init_draws` test).
pub(crate) const SCOUT_PLACEHOLDER: SpriteId = SpriteId(195);

impl Game {
    /// `get_sight_range` (vision.md 1.4) for a reveal, which never ignores blindness.
    pub(crate) fn unit_sight_range(&self, unit: Slot) -> u8 {
        self.get_sight_range(unit, false)
    }

    /// `get_sight_range(unit, ignore_blindness)` (vision.md 1.4), in tiles.
    pub(crate) fn get_sight_range(&self, unit: Slot, ignore_blindness: bool) -> u8 {
        let u = &self.units[unit];
        let flags = u.status_flags;
        let state = SightState {
            unfinished_building: flags & status::GROUNDED_BUILDING != 0
                && flags & status::COMPLETED == 0
                && !self.is_morphing_zerg_building(unit),
            blind: !ignore_blindness && u.blind != 0,
            sight_upgraded: sight_upgrade(u.unit_id)
                .is_some_and(|up| self.players.upgrade_level(u.player, up.0) != 0),
        };
        sight_range(u.unit_id, state)
    }

    /// `reveal_unit_area` (vision.md 1.3, 1.5): reveal the unit's sight around its
    /// position to the players its mask names.
    pub(crate) fn reveal_unit_area(&mut self, unit: Slot) {
        let u = &self.units[unit];
        let Some(mask) = reveal_mask(
            u.unit_id,
            u.order,
            u.player,
            u.parasites,
            &self.players.shared_vision,
            self.carries_flag_or_transports_one(unit),
        ) else {
            return;
        };
        let range = u32::from(self.unit_sight_range(unit));
        self.reveal_around(unit, mask, range);
    }

    /// Reveal `range` tiles around the unit's position to the players in `mask`, seen from the
    /// unit's height (`reveal_fog_area`, vision.md 1.3).
    pub(crate) fn reveal_around(&mut self, unit: Slot, mask: u32, range: u32) {
        let u = &self.units[unit];
        let pos = u.flingy.position;
        let (x, y) = (i32::from(pos.x), i32::from(pos.y));
        let viewer = if u.status_flags & status::FLYING != 0 {
            Viewer::Air
        } else {
            let Some(terrain) = self.world.terrain() else {
                self.mark_inexact(Inexact::Unsupported("a reveal on a game with no map"));
                return;
            };
            // The elevation read uses the map-load megatile (the creep original's), which is
            // what the terrain keeps.
            let m = self
                .world
                .tile_at(x, y)
                .map_or(0, |i| terrain.megatiles()[i]);
            Viewer::Ground(Elevation::at(terrain.tileset(), m, x, y))
        };
        let (w, h) = (self.world.width(), self.world.height());
        TileVision::new(&mut self.world.flags, w, h).reveal_with(
            &mut self.sight_memo,
            x,
            y,
            range,
            viewer,
            mask,
        );
    }

    /// `update_unit_visibility` (vision.md 1.7): the sprite's visibility mask from
    /// the tiles under its placement box, copied to a shown subunit. What follows a lost local
    /// visibility (selection, fog sprites) is local and not modeled, except that a possible fog
    /// sprite is noted for its effect on the shared pools.
    pub(crate) fn update_unit_visibility(&mut self, unit: Slot) {
        let sprite = self.units[unit].flingy.sprite;
        if sprite.is_none() || self.sprites[sprite].flags & sprite_flags::HIDDEN != 0 {
            return;
        }
        let id = self.units[unit].unit_id;
        let pos = self.sprites[sprite].pos;
        let [w, h] = units::PLACEBOX_SIZE[id.index()].map(i32::from);
        if let Some(mask) = self.tile_visibility_mask(i32::from(pos.x), i32::from(pos.y), w, h) {
            let lost = self.sprites[sprite].visibility & !mask;
            self.sprites[sprite].visibility = mask;
            if lost != 0 && self.may_leave_a_fog_sprite(unit) && !self.fog_sprites_private() {
                // Some viewer may now create a fog sprite, which takes image slots, and a Scout
                // placeholder's (sprite 195) runs an Init that draws from the synced generator.
                self.fog_sprites_possible = true;
                self.dangling.forget_free(1);
                if self.sprites[sprite].id == SCOUT_PLACEHOLDER {
                    self.mark_inexact(Inexact::Unsupported(
                        "a viewer's fog sprite drawing from the synced generator",
                    ));
                }
            }
        }
        let sub = self.units[unit].subunit;
        if sub.is_some()
            && units::SPECIAL_ABILITY_FLAGS[self.units[sub].unit_id.index()]
                & special_ability::SUBUNIT
                != 0
        {
            let s = self.units[sub].flingy.sprite;
            if s.is_some() && self.sprites[s].flags & sprite_flags::HIDDEN == 0 {
                self.sprites[s].visibility = self.sprites[sprite].visibility;
            }
        }
    }

    /// Whether a unit losing a viewer's vision gets a fog sprite (`update_unit_visibility`):
    ///a landed building or a map trap or door. Whether it is dying or removed is
    /// not tested, which errs towards a fog sprite.
    pub(crate) fn may_leave_a_fog_sprite(&self, unit: Slot) -> bool {
        let u = &self.units[unit];
        u.status_flags & status::GROUNDED_BUILDING != 0 || (0xcb..=0xd5).contains(&u.unit_id.0)
    }

    /// Whether ShieldBattery's `startingFog` setting can give this game fog sprites from frame 0
    /// (`game_thread.rs`): a game without the map's settings with a neutral landed building. Each
    /// such sprite is freed when its building is first seen, a vision gain. Never under
    /// `ClientOnlySpritePool`, whose fog sprites keep to their own pool.
    pub(crate) fn fog_frees_possible_from_start(&self, ums: bool) -> bool {
        !ums && !self.fog_sprites_private()
            && self.units.walk(self.units.active).any(|u| {
                self.units[u].player == 11
                    && self.units[u].status_flags & status::GROUNDED_BUILDING != 0
            })
    }

    /// Whether ShieldBattery's starting fog can give a Scout placeholder (sprite 195) a fog
    /// sprite at the start, whose Init draws from the synced generator on that client: a
    /// neutral one landed in a game without the map's settings, without `ClientOnlySpritePool`.
    pub(crate) fn starting_fog_draws(&self, ums: bool) -> bool {
        !ums && !self.fog_sprites_private()
            && self.units.walk(self.units.active).any(|u| {
                let s = self.units[u].flingy.sprite;
                self.units[u].player == 11
                    && self.units[u].status_flags & status::GROUNDED_BUILDING != 0
                    && s.is_some()
                    && self.sprites[s].id == SCOUT_PLACEHOLDER
            })
    }

    /// The lone sprite step's mask update (`update_lone_sprite_visibility`, read
    /// from the binary; sprites spec 6.5 step 1), with the sprite's size: the GRP header's, at
    /// most 255 (`initialize_sprite_from_dat`). Unit-like ids take the visible bits under that
    /// box; doodad ids (`compute_sprite_cell_bounds_32px`) the **explored** bits,
    /// and 0 when the box samples no tile. Nothing is written for a hidden sprite. The replay
    /// viewer's "entire map" option, which forces doodads to 0xFF, is local and not modeled.
    pub(crate) fn update_lone_sprite_visibility(&mut self, sprite: Slot) {
        let s = &self.sprites[sprite];
        if s.flags & sprite_flags::HIDDEN != 0 {
            return;
        }
        let id = s.id.0;
        // A lone sprite keeps the id it was created with (`sprites.md` 2).
        let (w, h) = crate::sprite::created_size(s.id);
        let (w, h) = (i32::from(w), i32::from(h));
        let (x, y) = (i32::from(s.pos.x), i32::from(s.pos.y));
        let mask = if (0x82..=0x181).contains(&id) || id >= 0x1e1 {
            match self.tile_visibility_mask(x, y, w, h) {
                Some(m) => m,
                None => return,
            }
        } else {
            self.explored_mask(x, y, w, h)
        };
        self.sprites[sprite].visibility = mask;
    }

    /// `compute_sprite_cell_bounds_32px`'s mask: the OR of the explored bits of the tiles the
    /// box samples, with its own clamp (`x0 < 0` shortens, else an overhang is cut).
    fn explored_mask(&self, x: i32, y: i32, w: i32, h: i32) -> u8 {
        let (mw, mh) = (
            i32::from(self.world.width()),
            i32::from(self.world.height()),
        );
        let axis = |c: i32, size: i32, limit: i32| {
            let mut start = (c - size / 2) / 32;
            let mut n = (size + 31) >> 5;
            if start < 0 {
                n += start;
                start = 0;
            } else if start + n > limit {
                n = limit - start;
            }
            (start, n)
        };
        let (x0, nx) = axis(x, w, mw);
        let (y0, ny) = axis(y, h, mh);
        if nx <= 0 || ny <= 0 {
            return 0;
        }
        // The OR of the inverted bits is the inverse of the AND of the words.
        !(self.and_of_tiles(x0, y0, nx, ny) >> 8) as u8
    }

    /// `compute_unit_sprite_visibility` steps 2 to 4: the OR of the visible bits of the tiles a
    /// `w` by `h` box centered on `(x, y)` samples, or `None` when it samples no tile.
    fn tile_visibility_mask(&self, x: i32, y: i32, w: i32, h: i32) -> Option<u8> {
        let (mw, mh) = (
            i32::from(self.world.width()),
            i32::from(self.world.height()),
        );
        let axis = |c: i32, size: i32, limit: i32| {
            let mut start = (c - size / 2) / 32;
            let mut n = (size + 31) >> 5;
            if start < 0 {
                n += start;
                start = 0;
            }
            n = n.min(limit - start);
            (n > 0).then_some((start, n))
        };
        let (x0, nx) = axis(x, w, mw)?;
        let (y0, ny) = axis(y, h, mh)?;
        Some(!self.and_of_tiles(x0, y0, nx, ny) as u8)
    }

    /// The AND of the tile words of `ny` rows of `nx` words from tile `(x0, y0)`, each row
    /// starting a map width after the last (a run that overhangs a row reads on into the next,
    /// as the game's index does). The counts are positive and the origin is not negative.
    fn and_of_tiles(&self, x0: i32, y0: i32, nx: i32, ny: i32) -> u32 {
        let mw = usize::from(self.world.width());
        let nx = nx as usize;
        let mut start = y0 as usize * mw + x0 as usize;
        let mut all = u32::MAX;
        for _ in 0..ny {
            all = self.world.flags[start..start + nx]
                .iter()
                .fold(all, |a, &f| a & f);
            start += mw;
        }
        all
    }
}
