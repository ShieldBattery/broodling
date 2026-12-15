//! A unit's reveals and its sprite's visibility mask (vision.md 1.3 to 1.7), on the game's tile
//! flags.

use crate::game::{Game, Inexact};
use crate::list::Slot;
use crate::sprite::sprite_flags;
use crate::unit::status;
use crate::vision::{
    Elevation, Sampled, SightState, TileSamples, TileVision, Viewer, reveal_mask, sight_range,
    sight_upgrade,
};
use broodling_rules::generated::units;
use broodling_rules::{SpriteId, special_ability};

/// What a lone sprite created as `id` samples: its GRP size, and the visible bits for unit-like
/// ids or the explored bits for doodad ids.
fn lone_sample(id: SpriteId) -> ((i16, i16), Sampled) {
    let (w, h) = crate::sprite::created_size(id);
    let what = if (0x82..=0x181).contains(&id.0) || id.0 >= 0x1e1 {
        Sampled::Visible
    } else {
        Sampled::Explored
    };
    ((i16::from(w), i16::from(h)), what)
}

/// The tiles a box samples: a rectangle on the map (`x0, y0, x1, y1`, inclusive), a run of
/// rows that overhangs the map's right or bottom edge (`x0, y0, nx, ny`), or none.
enum Tiles {
    OnMap([u8; 4]),
    Overhang(i32, i32, i32, i32),
    None,
}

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
            &mut self.vision_stamps,
            (x, y),
            range,
            viewer,
            mask,
        );
    }

    /// `update_unit_visibility` (vision.md 1.7): the sprite's visibility mask from
    /// the tiles under its placement box, copied to a shown subunit. What follows a lost local
    /// visibility (selection, fog sprites) is local and not modeled, except that a possible fog
    /// sprite is noted for its effect on the shared pools.
    ///
    /// A unit without a subunit whose sample is still exact and already its sprite's mask would
    /// write the mask unchanged, and a hidden sprite is not written at all, so either way
    /// nothing changes: that is settled with the memo alone.
    #[inline(always)]
    pub(crate) fn update_unit_visibility(&mut self, unit: Slot) {
        let u = &self.units[unit];
        let (sprite, shape) = (u.flingy.sprite, TileSamples::unit_shape(u.unit_id.0));
        if sprite.is_none() {
            return;
        }
        if u.subunit.is_none() {
            let s = &self.sprites[sprite];
            let (pos, visibility) = ((s.pos.x, s.pos.y), s.visibility);
            if self
                .tile_samples
                .get(&self.vision_stamps, sprite.index(), pos, shape)
                == Some(visibility)
            {
                debug_assert!(
                    self.sprites[sprite].flags & sprite_flags::HIDDEN != 0
                        || self.read_tiles(pos, self.unit_box_size(unit), Sampled::Visible)
                            == Some(visibility),
                    "a unit's sampled mask differs from its tiles'"
                );
                return;
            }
        }
        self.update_unit_visibility_full(unit);
    }

    /// [`Self::update_unit_visibility`] in full.
    #[inline(never)]
    fn update_unit_visibility_full(&mut self, unit: Slot) {
        let sprite = self.units[unit].flingy.sprite;
        if self.sprites[sprite].flags & sprite_flags::HIDDEN != 0 {
            return;
        }
        let shape = TileSamples::unit_shape(self.units[unit].unit_id.0);
        let pos = self.sprites[sprite].pos;
        let size = self.unit_box_size(unit);
        if let Some(mask) = self.sample_tiles(sprite, (pos.x, pos.y), size, shape, Sampled::Visible)
        {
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

    /// The units.dat placement box size of the unit's type, which its sprite mask samples.
    fn unit_box_size(&self, unit: Slot) -> (i16, i16) {
        let [w, h] = units::PLACEBOX_SIZE[self.units[unit].unit_id.index()];
        (w, h)
    }

    /// Restart the vision change numbers before they run out, forgetting every number kept
    /// with them: the samples and which players each reach set was revealed to.
    pub(crate) fn restart_vision_numbers_if_due(&mut self) {
        if self.vision_stamps.needs_restart() {
            self.vision_stamps.restart();
            self.tile_samples.clear();
            self.sight_memo.forget_reveals();
        }
    }

    /// Whether a unit losing a viewer's vision gets a fog sprite (`update_unit_visibility`):
    /// a landed building or a map trap or door. Whether it is dying or removed is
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
    ///
    /// As for units, a still exact sample that is already the mask settles it with the memo.
    #[inline]
    pub(crate) fn update_lone_sprite_visibility(&mut self, sprite: Slot) {
        let s = &self.sprites[sprite];
        // A lone sprite keeps the id it was created with (`sprites.md` 2).
        let shape = TileSamples::lone_shape(s.id.0);
        let (pos, visibility) = ((s.pos.x, s.pos.y), s.visibility);
        if self
            .tile_samples
            .get(&self.vision_stamps, sprite.index(), pos, shape)
            == Some(visibility)
        {
            debug_assert!(
                self.sprites[sprite].flags & sprite_flags::HIDDEN != 0 || {
                    let (size, what) = lone_sample(self.sprites[sprite].id);
                    self.read_tiles(pos, size, what) == Some(visibility)
                },
                "a lone sprite's sampled mask differs from its tiles'"
            );
            return;
        }
        self.update_lone_sprite_visibility_full(sprite);
    }

    /// [`Self::update_lone_sprite_visibility`] in full.
    #[inline(never)]
    fn update_lone_sprite_visibility_full(&mut self, sprite: Slot) {
        let s = &self.sprites[sprite];
        if s.flags & sprite_flags::HIDDEN != 0 {
            return;
        }
        let shape = TileSamples::lone_shape(s.id.0);
        let (size, what) = lone_sample(s.id);
        let pos = (s.pos.x, s.pos.y);
        if let Some(mask) = self.sample_tiles(sprite, pos, size, shape, what) {
            self.sprites[sprite].visibility = mask;
        }
    }

    /// The mask of a `w` by `h` box centered on `pos`, for sprite slot `sprite` of `shape`: the
    /// OR of the `what` bits of the tiles it samples ([`Self::read_tiles`]). Kept per slot in
    /// [`TileSamples`] while the sampled tiles' vision bits are unchanged, and reused by a box
    /// that moved but samples the same tiles.
    fn sample_tiles(
        &mut self,
        sprite: Slot,
        pos: (i16, i16),
        size: (i16, i16),
        shape: u16,
        what: Sampled,
    ) -> Option<u8> {
        let slot = sprite.index();
        let stamps = &self.vision_stamps;
        let found = if let Some(m) = self.tile_samples.get(stamps, slot, pos, shape) {
            Some(m)
        } else {
            match self.tile_rect(pos, size, what) {
                Tiles::OnMap(rect) => {
                    let stamps = &self.vision_stamps;
                    let key = (pos, shape);
                    let moved = self.tile_samples.get_moved(stamps, slot, key, rect);
                    Some(moved.unwrap_or_else(|| {
                        let mask = self.and_of_rect(rect, what);
                        let stamps = &self.vision_stamps;
                        self.tile_samples.put(stamps, slot, key, what, rect, mask);
                        mask
                    }))
                }
                Tiles::Overhang(x0, y0, nx, ny) => Some(self.mask_of(x0, y0, nx, ny, what)),
                Tiles::None => return (what == Sampled::Explored).then_some(0),
            }
        };
        debug_assert_eq!(
            found,
            self.read_tiles(pos, size, what),
            "a sampled mask differs from its tiles'"
        );
        found
    }

    /// The mask of a `w` by `h` box centered on `(x, y)`: the OR of the `what` bits of the
    /// tiles it samples. For the visible bits (`compute_unit_sprite_visibility` steps 2 to 4),
    /// `None` when it samples no tile; for the explored bits (`compute_sprite_cell_bounds_32px`,
    /// whose clamp differs: `x0 < 0` shortens, else an overhang is cut), 0 then.
    fn read_tiles(&self, pos: (i16, i16), size: (i16, i16), what: Sampled) -> Option<u8> {
        match self.tile_rect(pos, size, what) {
            Tiles::OnMap(rect) => Some(self.and_of_rect(rect, what)),
            Tiles::Overhang(x0, y0, nx, ny) => Some(self.mask_of(x0, y0, nx, ny, what)),
            Tiles::None => (what == Sampled::Explored).then_some(0),
        }
    }

    /// The tiles a `w` by `h` box centered on `(x, y)` samples for `what` (see
    /// [`Self::read_tiles`]).
    fn tile_rect(&self, (x, y): (i16, i16), (w, h): (i16, i16), what: Sampled) -> Tiles {
        let (mw, mh) = (
            i32::from(self.world.width()),
            i32::from(self.world.height()),
        );
        let explored = what == Sampled::Explored;
        let axis = |c: i16, size: i16, limit: i32| {
            let (c, size) = (i32::from(c), i32::from(size));
            let mut start = (c - size / 2) / 32;
            let mut n = (size + 31) >> 5;
            if start < 0 {
                n += start;
                start = 0;
                if !explored {
                    n = n.min(limit);
                }
            } else {
                n = n.min(limit - start);
            }
            (start, n)
        };
        let ((x0, nx), (y0, ny)) = (axis(x, w, mw), axis(y, h, mh));
        if nx <= 0 || ny <= 0 {
            return Tiles::None;
        }
        let (x1, y1) = (x0 + nx - 1, y0 + ny - 1);
        if x1 < mw && y1 < mh && w >= 0 && h >= 0 {
            // A map is at most 256 tiles each way.
            Tiles::OnMap([x0, y0, x1, y1].map(|c| c as u8))
        } else {
            Tiles::Overhang(x0, y0, nx, ny)
        }
    }

    /// The OR of the inverted `what` bits of the tiles of `rect`, on the map.
    fn and_of_rect(&self, [x0, y0, x1, y1]: [u8; 4], what: Sampled) -> u8 {
        let (x0, y0) = (i32::from(x0), i32::from(y0));
        self.mask_of(x0, y0, i32::from(x1) + 1 - x0, i32::from(y1) + 1 - y0, what)
    }

    /// The OR of the inverted `what` bits of [`Self::and_of_tiles`]'s words.
    fn mask_of(&self, x0: i32, y0: i32, nx: i32, ny: i32, what: Sampled) -> u8 {
        // The OR of the inverted bits is the inverse of the AND of the words.
        let all = self.and_of_tiles(x0, y0, nx, ny);
        let mask = if what == Sampled::Explored {
            all >> 8
        } else {
            all
        };
        !mask as u8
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

#[cfg(test)]
mod tests {
    use crate::flingy::Target;
    use crate::geom::Point;
    use crate::list::Slot;

    /// Restarting the vision change numbers changes nothing: Wraiths and Mutalisks flying back
    /// and forth over Marines and Zerglings of two players end in the same state as without.
    #[test]
    fn restarting_the_vision_change_numbers_changes_nothing() {
        let mut a = crate::testkit::island_game();
        let place = |g: &mut crate::game::Game, id: u16, player: u8, x: i16, y: i16| {
            let u = g
                .create_unit(broodling_rules::UnitId(id), x, y, player)
                .expect("created");
            assert!(g.finish_unit(u), "placed");
            u
        };
        for i in 0..6 {
            let (id, player) = if i % 2 == 0 { (0x00, 0) } else { (0x25, 1) };
            place(&mut a, id, player, 300 + 250 * i, 900);
        }
        let workers: Vec<Slot> = (0..8)
            .map(|i| {
                let (id, player) = if i % 2 == 0 { (0x08, 0) } else { (0x2b, 1) };
                place(&mut a, id, player, 300 + 120 * i, 300)
            })
            .collect();
        let mut b = a.clone();
        let from = a.units[workers[0]].flingy.position;
        for frame in 0..600 {
            if frame % 150 == 0 {
                for g in [&mut a, &mut b] {
                    for (i, &u) in workers.iter().enumerate() {
                        let x = if frame % 300 == 0 { 1800 } else { 200 };
                        let to = Target {
                            pos: Point::new(x, 200 + 150 * i as i16),
                            unit: Slot::NONE,
                        };
                        let order = broodling_rules::OrderId(6);
                        g.issue_immediate_order(u, order, to, crate::orders::NO_FOW);
                    }
                }
            }
            // Numbers taken before a restart are larger than those after.
            if frame % 50 == 0 {
                b.vision_stamps.jump_near_restart(20);
            }
            a.step_frame(&[]);
            b.step_frame(&[]);
            assert!(a.export() == b.export(), "frame {frame}");
        }
        assert_ne!(
            a.units[workers[0]].flingy.position, from,
            "the flyers moved"
        );
    }
}
