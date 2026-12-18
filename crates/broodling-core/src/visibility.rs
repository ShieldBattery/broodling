//! A unit's reveals and its sprite's visibility mask (vision.md 1.3 to 1.7), on the game's tile
//! flags.

use crate::game::{Game, Inexact};
use crate::list::{ChooseAfter, Slot};
use crate::sprite::sprite_flags;
use crate::unit::status;
use crate::vision::{Elevation, Sampled, TileSamples, Viewer, reveal_mask, sight_upgrade};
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

/// The tiles a box samples: a rectangle on the map (`x0, y0, x1, y1`, inclusive) together with
/// the `(min_x, min_y)` origin of the 32x32 pixel region that yields the same rectangle, a run of
/// rows that overhangs the map's right or bottom edge (`x0, y0, nx, ny`), or none.
enum Tiles {
    OnMap([u8; 4], (i32, i32)),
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
        let unfinished_grounded_building = flags & (status::GROUNDED_BUILDING | status::COMPLETED)
            == status::GROUNDED_BUILDING
            && !self.is_morphing_zerg_building(unit);
        let upgraded = sight_upgrade(u.unit_id)
            .is_some_and(|up| self.players.upgrade_level(u.player, up.0) != 0);
        crate::vision::sight_range(
            u.unit_id,
            crate::vision::SightState {
                unfinished_building: unfinished_grounded_building,
                blind: !ignore_blindness && u.blind != 0,
                sight_upgraded: upgraded,
            },
        )
    }

    /// `reveal_unit_area` (vision.md 1.3, 1.5): reveal the unit's sight around its
    /// position to the players its mask names.
    pub(crate) fn reveal_unit_area(&mut self, unit: Slot) {
        let u = &self.units[unit];
        let (id, player, parasites) = (u.unit_id, u.player, u.parasites);
        if (player >= 8 && parasites == 0) || id.0 == 0x0e {
            return;
        }
        let Some(mask) = reveal_mask(
            id,
            u.order,
            player,
            parasites,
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
        let (tx, ty) = if (x | y) >= 0 {
            (x >> 5, y >> 5)
        } else {
            (x / 32, y / 32)
        };
        let viewer = if u.status_flags & status::FLYING != 0 {
            Viewer::Air
        } else {
            let Some(elev) = self.ground_viewer_elevation(x, y) else {
                self.mark_inexact(Inexact::Unsupported("a reveal on a game with no map"));
                return;
            };
            Viewer::Ground(elev)
        };
        self.world.vision.reveal_tile_with(
            &self.world.flags,
            &mut self.sight_memo,
            &mut self.vision_stamps,
            (tx, ty),
            range,
            viewer,
            mask,
        );
    }

    /// The height a ground viewer at pixel `(x, y)` sees from: the class of the minitile there in
    /// the map-load megatile (the creep original's, which is what the terrain keeps), or in
    /// megatile 0 off the map, where a negative pixel coordinate is even if its tile coordinate
    /// truncates to 0. `None` without a map.
    fn ground_viewer_elevation(&mut self, x: i32, y: i32) -> Option<Elevation> {
        let terrain = self.world.terrain()?;
        Some(match self.world.tile_at(x, y) {
            Some(i) => self.sight_memo.elevation_at(terrain, i, x, y),
            None => Elevation::at(terrain.tileset(), 0, x, y),
        })
    }

    /// For a movement-inert active unit, the top-left 8x8 vision block (`0..1024`) of its
    /// visible placement box, or [`crate::unit::NO_INERT_BLOCK`] when it has no sprite. Returns
    /// `None` if the box overhangs the map or spans more than two 8x8 blocks on either axis.
    pub(crate) fn inert_vis_block(&self, unit: Slot) -> Option<u16> {
        let sprite = self.units[unit].flingy.sprite;
        if sprite.is_none() {
            return Some(crate::unit::NO_INERT_BLOCK);
        }
        let pos = self.sprites[sprite].pos;
        let size = self.unit_box_size(unit);
        let Tiles::OnMap([x0, y0, x1, y1], _) =
            self.tile_rect((pos.x, pos.y), size, Sampled::Visible)
        else {
            return None;
        };
        let (bx0, by0, bx1, by1) = (x0 >> 3, y0 >> 3, x1 >> 3, y1 >> 3);
        if bx1 - bx0 > 1 || by1 - by0 > 1 {
            return None;
        }
        Some((u16::from(by0) << 5) | u16::from(bx0))
    }

    /// Pass 8 incremental helper: update visibility for inert active units whose 2x2 block
    /// neighborhood intersects the dirty 8x8 visible blocks in `raw_dirty` (`summary != 0`).
    #[inline]
    pub(crate) fn update_dirty_inert_visibility(&mut self, raw_dirty: &[u64; 16], summary: u16) {
        let last_vis = self.vision_stamps.last_visible();
        let now = self.vision_stamps.now();
        // A unit parked in block (bx, by) can span up to (bx+1, by+1), so a dirty block at
        // (dx, dy) affects buckets (dx, dy), (dx-1, dy), (dx, dy-1), and (dx-1, dy-1).
        let mut words = summary | (summary >> 1);
        while words != 0 {
            let w = words.trailing_zeros() as usize;
            words &= words - 1;
            let cur = raw_dirty[w];
            let next_lo = if w + 1 < 16 {
                raw_dirty[w + 1] as u32
            } else {
                0
            };
            let r0 = cur as u32;
            let r1 = (cur >> 32) as u32;
            let h0 = r0 | (r0 >> 1);
            let h1 = r1 | (r1 >> 1);
            let h2 = next_lo | (next_lo >> 1);
            let dilated = u64::from(h0 | h1) | (u64::from(h1 | h2) << 32);
            let mut hits = dilated & self.units.inert_nonempty[w];
            while hits != 0 {
                let bit = hits.trailing_zeros() as usize;
                hits &= hits - 1;
                let block = (w << 6) | bit;
                let mut cur_u = self.units.inert_blocks[block].head();
                while let Some(u) = cur_u.get() {
                    cur_u = self.units.mover_links[u.index()].next;
                    let unit = &self.units[u];
                    let sprite = unit.flingy.sprite;
                    if sprite.is_none() {
                        continue;
                    }
                    let shape = TileSamples::unit_shape(unit.unit_id.0);
                    let s = &self.sprites[sprite];
                    let (pos, visibility) = ((s.pos.x, s.pos.y), s.visibility);
                    if !self.tile_samples.matches_visible_hoisted(
                        &self.vision_stamps,
                        (last_vis, now),
                        sprite.index(),
                        pos,
                        shape,
                        visibility,
                    ) {
                        self.update_unit_visibility_full(u);
                    }
                    debug_assert_eq!(now, self.vision_stamps.now());
                    debug_assert_eq!(last_vis, self.vision_stamps.last_visible());
                }
            }
        }
    }

    #[cfg(debug_assertions)]
    pub(crate) fn assert_unit_visibility_matches_tiles(&self, unit: Slot) {
        let sprite = self.units[unit].flingy.sprite;
        if sprite.is_none() || self.sprites[sprite].flags & sprite_flags::HIDDEN != 0 {
            return;
        }
        let s = &self.sprites[sprite];
        let pos = (s.pos.x, s.pos.y);
        debug_assert_eq!(
            self.read_tiles(pos, self.unit_box_size(unit), Sampled::Visible),
            Some(s.visibility),
            "skipped inert unit {unit:?} has stale visibility in Pass 8"
        );
    }

    /// Pass 8 incremental helper: update visibility and cloak cadence for all units on
    /// `active_movers`, falling back to `active` if the active list mutates mid-pass.
    #[inline]
    pub(crate) fn step_movers_visibility(&mut self) {
        let last_vis = self.vision_stamps.last_visible();
        let now = self.vision_stamps.now();
        let ver = self.units.active_version;
        let mut walk = ChooseAfter::new(&self.units.active_movers);
        while let Some(u) = walk.advance(&self.units.mover_links) {
            let unit = &self.units[u];
            let (sprite, shape, sub, invis) = (
                unit.flingy.sprite,
                TileSamples::unit_shape(unit.unit_id.0),
                unit.subunit,
                unit.status_flags & status::INVISIBILITY != 0,
            );
            if sprite.is_some() {
                let s = &self.sprites[sprite];
                let (pos, visibility) = ((s.pos.x, s.pos.y), s.visibility);
                let ok = self.tile_samples.matches_visible_hoisted(
                    &self.vision_stamps,
                    (last_vis, now),
                    sprite.index(),
                    pos,
                    shape,
                    visibility,
                ) && self.subunit_visibility_synced(sub, visibility);
                if !ok {
                    self.update_unit_visibility_full(u);
                } else {
                    debug_assert!(
                        self.sprites[sprite].flags & sprite_flags::HIDDEN != 0
                            || self.read_tiles(pos, self.unit_box_size(u), Sampled::Visible)
                                == Some(visibility),
                        "a unit's sampled mask differs from its tiles'"
                    );
                }
            }
            if invis {
                self.step_cloak_wait(u);
                if self.units.active_version != ver || self.units.movers_dirty {
                    let mut rest = ChooseAfter::starting_at(self.units.links[u.index()].next);
                    while let Some(next) = rest.advance(&self.units.links) {
                        self.update_unit_visibility(next);
                        if self.units[next].status_flags & status::INVISIBILITY != 0 {
                            self.step_cloak_wait(next);
                        }
                    }
                    self.units.pass8_full_needed = true;
                    break;
                }
            }
            debug_assert_eq!(now, self.vision_stamps.now());
            debug_assert_eq!(last_vis, self.vision_stamps.last_visible());
        }
    }

    /// Pass 8 (`step_units`): update every active unit's sprite visibility mask and tick cloak
    /// detection cadence for invisible units.
    #[inline]
    pub(crate) fn step_visibility_pass(&mut self) {
        // Neither `update_unit_visibility_full` nor `step_cloak_wait` modifies `vision_stamps`.
        let last_vis = self.vision_stamps.last_visible();
        let now = self.vision_stamps.now();
        let mut walk = ChooseAfter::new(&self.units.active);
        while let Some(u) = walk.advance(&self.units.links) {
            let unit = &self.units[u];
            let (sprite, shape, sub, invis) = (
                unit.flingy.sprite,
                TileSamples::unit_shape(unit.unit_id.0),
                unit.subunit,
                unit.status_flags & status::INVISIBILITY != 0,
            );
            if sprite.is_some() {
                let s = &self.sprites[sprite];
                let (pos, visibility) = ((s.pos.x, s.pos.y), s.visibility);
                let ok = self.tile_samples.matches_visible_hoisted(
                    &self.vision_stamps,
                    (last_vis, now),
                    sprite.index(),
                    pos,
                    shape,
                    visibility,
                ) && self.subunit_visibility_synced(sub, visibility);
                if !ok {
                    self.update_unit_visibility_full(u);
                } else {
                    debug_assert!(
                        self.sprites[sprite].flags & sprite_flags::HIDDEN != 0
                            || self.read_tiles(pos, self.unit_box_size(u), Sampled::Visible)
                                == Some(visibility),
                        "a unit's sampled mask differs from its tiles'"
                    );
                }
            }
            if invis {
                self.step_cloak_wait(u);
            }
            debug_assert_eq!(now, self.vision_stamps.now());
            debug_assert_eq!(last_vis, self.vision_stamps.last_visible());
        }
    }

    /// `update_unit_visibility` (vision.md 1.7): the sprite's visibility mask from
    /// the tiles under its placement box, copied to a shown subunit. What follows a lost local
    /// visibility (selection, fog sprites) is local and not modeled, except that a possible fog
    /// sprite is noted for its effect on the shared pools.
    ///
    /// A unit whose sample is still exact and already its sprite's mask (and whose subunit, if
    /// any, already shares that mask) would write nothing new, and a hidden sprite is not written
    /// at all, so either way nothing changes: that is settled with the memo alone.
    #[inline(always)]
    pub(crate) fn update_unit_visibility(&mut self, unit: Slot) {
        let u = &self.units[unit];
        let (sprite, shape, sub) = (
            u.flingy.sprite,
            TileSamples::unit_shape(u.unit_id.0),
            u.subunit,
        );
        if sprite.is_none() {
            return;
        }
        let s = &self.sprites[sprite];
        let (pos, visibility) = ((s.pos.x, s.pos.y), s.visibility);
        if self.tile_samples.matches_visible(
            &self.vision_stamps,
            sprite.index(),
            pos,
            shape,
            visibility,
        ) && self.subunit_visibility_synced(sub, visibility)
        {
            debug_assert!(
                self.sprites[sprite].flags & sprite_flags::HIDDEN != 0
                    || self.read_tiles(pos, self.unit_box_size(unit), Sampled::Visible)
                        == Some(visibility),
                "a unit's sampled mask differs from its tiles'"
            );
            return;
        }
        self.update_unit_visibility_full(unit);
    }

    /// Whether `sub` needs no visibility copy from its parent whose mask is `visibility`.
    #[inline(always)]
    fn subunit_visibility_synced(&self, sub: Slot, visibility: u8) -> bool {
        if sub.is_none() {
            return true;
        }
        let ss = self.units[sub].flingy.sprite;
        ss.is_some() && self.sprites[ss].visibility == visibility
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
        if let Some(mask) =
            self.sample_tiles_miss(sprite, (pos.x, pos.y), size, shape, Sampled::Visible)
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
            .matches(&self.vision_stamps, sprite.index(), pos, shape, visibility)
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
        if let Some(mask) = self.sample_tiles_miss(sprite, pos, size, shape, what) {
            self.sprites[sprite].visibility = mask;
        }
    }

    /// Sample a `w` by `h` box centered on `pos` for sprite slot `sprite` of `shape` after a memo
    /// miss, recording the result in [`TileSamples`] when on the map.
    fn sample_tiles_miss(
        &mut self,
        sprite: Slot,
        pos: (i16, i16),
        size: (i16, i16),
        shape: u16,
        what: Sampled,
    ) -> Option<u8> {
        let slot = sprite.index();
        let found = match self.tile_rect(pos, size, what) {
            Tiles::OnMap(rect, min_pos) => {
                let mask = self.and_of_rect(rect, what);
                let stamps = &self.vision_stamps;
                self.tile_samples
                    .put(stamps, slot, (pos, min_pos, shape), what, rect, mask);
                Some(mask)
            }
            Tiles::Overhang(x0, y0, nx, ny) => Some(self.mask_of(x0, y0, nx, ny, what)),
            Tiles::None => return (what == Sampled::Explored).then_some(0),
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
            Tiles::OnMap(rect, _) => Some(self.and_of_rect(rect, what)),
            Tiles::Overhang(x0, y0, nx, ny) => Some(self.mask_of(x0, y0, nx, ny, what)),
            Tiles::None => (what == Sampled::Explored).then_some(0),
        }
    }

    /// The tiles a `w` by `h` box centered on `(x, y)` samples for `what` (see
    /// [`Self::read_tiles`]).
    #[inline]
    fn tile_rect(&self, (x, y): (i16, i16), (w, h): (i16, i16), what: Sampled) -> Tiles {
        let (mw, mh) = (
            i32::from(self.world.width()),
            i32::from(self.world.height()),
        );
        let explored = what == Sampled::Explored;
        let axis = |c: i16, size: i16, limit: i32| {
            let (c, size) = (i32::from(c), i32::from(size));
            let half = if size >= 0 { size >> 1 } else { size / 2 };
            let v = c - half;
            let mut n = (size + 31) >> 5;
            if v >= 0 {
                let start = v >> 5;
                let min_c = (v & !31) + half;
                n = n.min(limit - start);
                (start, n, min_c)
            } else {
                let raw_start = v / 32;
                let min_c = raw_start * 32 - 31 + half;
                let mut start = raw_start;
                if start < 0 {
                    n += start;
                    start = 0;
                    if !explored {
                        n = n.min(limit);
                    }
                } else {
                    n = n.min(limit - start);
                }
                (start, n, min_c)
            }
        };
        let ((x0, nx, min_x), (y0, ny, min_y)) = (axis(x, w, mw), axis(y, h, mh));
        if nx <= 0 || ny <= 0 {
            return Tiles::None;
        }
        let (x1, y1) = (x0 + nx - 1, y0 + ny - 1);
        if x1 < mw && y1 < mh && w >= 0 && h >= 0 {
            // A map is at most 256 tiles each way.
            Tiles::OnMap([x0, y0, x1, y1].map(|c| c as u8), (min_x, min_y))
        } else {
            Tiles::Overhang(x0, y0, nx, ny)
        }
    }

    /// The OR of the inverted `what` bits of the tiles of `rect`, on the map.
    fn and_of_rect(&self, rect: [u8; 4], what: Sampled) -> u8 {
        self.world.vision.sample_rect(rect, what)
    }

    /// The OR of the inverted `what` bits of an overhanging box (`ny` rows of `nx` tiles from
    /// `(x0, y0)`, wrapping linearly into the next row as SC:R's flat tile index does).
    fn mask_of(&self, x0: i32, y0: i32, nx: i32, ny: i32, what: Sampled) -> u8 {
        self.world.vision.sample_overhang(x0, y0, nx, ny, what)
    }
}

#[cfg(test)]
mod tests {
    use crate::flingy::Target;
    use crate::geom::Point;
    use crate::list::Slot;

    /// A ground viewer sees from the height of the map-load megatile under it, and of megatile
    /// 0 at any pixel off the map: the game's position lookup gives no tile there, including in
    /// the 31 pixels left of and above the map whose tile coordinate truncates to 0.
    #[test]
    fn a_ground_viewer_off_the_map_sees_from_megatile_0() {
        use crate::terrain::{MapTiles, Terrain};
        use crate::vision::Elevation;
        use broodling_tiles::minitile::{HIGH, MID};
        // Megatile 0 is low ground; megatile 1, every tile of the map, is higher in every
        // minitile column.
        const R: [u8; 4] = [MID, HIGH, MID, HIGH];
        static PATTERNS: [[u8; 16]; 2] = [
            [0; 16],
            [
                R[0], R[1], R[2], R[3], R[0], R[1], R[2], R[3], R[0], R[1], R[2], R[3], R[0], R[1],
                R[2], R[3],
            ],
        ];
        static TILESET: broodling_tiles::Tileset = broodling_tiles::Tileset {
            name: "heights",
            group_flags: &[0, 0],
            group_megatiles: &[[0; 16], [1; 16]],
            megatile_pattern: &[0, 1],
            patterns: &PATTERNS,
        };
        let tiles = vec![0x10u16; 128 * 128];
        let map = MapTiles {
            width: 128,
            height: 128,
            tileset: 0,
            tiles: &tiles,
        };
        let terrain = std::sync::Arc::new(Terrain::build_with(&map, &TILESET).expect("builds"));
        let mut g = crate::testkit::game();
        g.world = crate::world::World::new(terrain.clone());
        let near = |edge: i32| edge - 70..=edge + 70;
        let coords: Vec<i32> = near(0).chain(near(128 * 32)).collect();
        let mut off_map_differs = 0;
        for &y in &coords {
            for &x in &coords {
                let megatile = g.world.tile_at(x, y).map_or(0, |i| terrain.megatiles()[i]);
                let want = Elevation::at(&TILESET, megatile, x, y);
                assert_eq!(g.ground_viewer_elevation(x, y), Some(want), "at ({x}, {y})");
                if megatile == 0 && want != Elevation::at(&TILESET, 1, x, y) {
                    off_map_differs += 1;
                }
            }
        }
        assert!(off_map_differs > 0);
    }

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
