//! Computer AI building placement: `ai_place_building_near`, its grid search
//! (`ai_place_building` over `ai_update_building_placement_state`), and
//! the centers and chokes its callers pick. Nothing here draws.
//!
//! The search fills a 64 × 64 grid of candidate top-left tiles around a center, runs a fixed
//! series of filters over it (several undone when they would leave nothing), then takes the
//! candidate nearest a target tile by region path distance.

mod check;
mod grid;

use self::grid::{FAR, Grid, Picker, SIDE, SPACING_MASKS, center_of, sample, tile};
use super::flag;
use super::regions::{add_chokes, rflag};
use crate::finder::{Origin, Rect};
use crate::game::Game;
use crate::geom::{Point, approximate_distance, velocity, xy_direction};
use crate::list::Slot;
use crate::terrain::Regions;
use crate::terrain::flags::bit::WALKABLE;
use crate::unit::status;
use broodling_rules::UnitId;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

const COMMAND_CENTER: u16 = 0x6a;
const BARRACKS: u16 = 0x6f;
const FACTORY: u16 = 0x71;
const STARPORT: u16 = 0x72;
const SCIENCE_FACILITY: u16 = 0x74;
const TURRET: u16 = 0x7c;
const BUNKER: u16 = 0x7d;
const HATCHERY: u16 = 0x83;
const CREEP_COLONY: u16 = 0x8f;
const SPORE_COLONY: u16 = 0x90;
const SUNKEN_COLONY: u16 = 0x92;
const NEXUS: u16 = 0x9a;
const ROBOTICS_FACILITY: u16 = 0x9b;
const PYLON: u16 = 0x9c;
const GATEWAY: u16 = 0xa0;
const PHOTON_CANNON: u16 = 0xa2;
/// The neutral player.
const NEUTRAL: u8 = 11;

const fn is_town_hall(id: u16) -> bool {
    matches!(id, COMMAND_CENTER | HATCHERY | NEXUS)
}

/// A type's placement size in whole tiles.
fn size_tiles(id: u16) -> (i32, i32) {
    let [w, h] = units::PLACEBOX_SIZE[usize::from(id)];
    (i32::from(w) / 32, i32::from(h) / 32)
}

/// Exact Chebyshev lower bound in tiles for `path_distance_tiles(a, b)`: since
/// `approximate_distance(dx, dy) >= max(|dx|, |dy|)` and the L-infinity norm obeys the triangle
/// inequality, every region-path sum is at least `max(|a.x - b.x|, |a.y - b.y|) >> 5`.
fn chebyshev_tiles(a: Point, b: Point) -> u32 {
    let dx = (i32::from(a.x) - i32::from(b.x)).abs();
    let dy = (i32::from(a.y) - i32::from(b.y)).abs();
    (dx.max(dy) >> 5) as u32
}

/// Puts `copy` back if a filter left the grid empty.
fn restore_if_empty(g: &mut Grid, copy: Grid) {
    if g.is_empty() {
        *g = copy;
    }
}

impl Game {
    /// `ai_place_building_near(worker, id, center, &out, remember, radius)`: the
    /// order position for a building of type `id` that `worker` would build near `center`.
    /// A remembered search fails at once while the player's `placement_failed` is set, and sets
    /// it when it fails (`set_ai_building_placement_failed`). A Missile Turret
    /// searches a radius of 0x28 whatever is asked.
    pub(crate) fn ai_place_building_near(
        &mut self,
        worker: Slot,
        id: UnitId,
        center: Point,
        remember: bool,
        radius: u32,
    ) -> Option<Point> {
        let p = usize::from(self.units[worker].player);
        if remember && self.ai().players[p].placement_failed != 0 {
            return None;
        }
        let radius = if id.0 == TURRET { 0x28 } else { radius };
        let out = self.ai_place_building(worker, id, center, radius);
        if out.is_none() && remember {
            self.ai_mut().players[p].placement_failed = 1;
        }
        out
    }

    /// `ai_place_building(worker, id, center, &out, radius)`.
    ///
    /// Town halls skip the corridor filter. A Bunker, and a Creep Colony of a player without
    /// the `creep` flag, aim at the choke region [`Self::select_ai_choke_region_needing_defense`]
    /// picks, without corridors, when there is one. A Pylon is re-centered on its owner's
    /// unpowered building nearest the center, if any, without corridors.
    fn ai_place_building(
        &mut self,
        worker: Slot,
        id: UnitId,
        center: Point,
        radius: u32,
    ) -> Option<Point> {
        let p = self.units[worker].player;
        let addon = units::SPECIAL_ABILITY_FLAGS[id.index()] & special_ability::ADDON != 0;
        if addon && let Some(at) = self.ai_addon_in_place(worker, id, center) {
            return Some(at);
        }
        // An add-on whose spot is taken searches for a spot for its parent (the worker, which
        // will lift off and land there), corridors on.
        let id = if addon {
            UnitId(crate::orders::addon::addon_parent(id.0))
        } else {
            id
        };
        let mut c = center;
        let mut corridors = addon || !is_town_hall(id.0);
        // The creep flag is read for a Creep Colony only.
        let choke = match id.0 {
            BUNKER => self.select_ai_choke_region_needing_defense(p),
            CREEP_COLONY if self.ai().players[usize::from(p)].flags & flag::CREEP == 0 => {
                self.select_ai_choke_region_needing_defense(p)
            }
            _ => None,
        };
        if choke.is_some() {
            corridors = false;
        }
        if id.0 == PYLON
            && let Some(u) = self.nearest_owned_disabled_unit(p, c)
        {
            // `ai_building_placement_reference_unit` is written here and never
            // read.
            c = self.units[u].flingy.position;
            corridors = false;
        }
        let mut grid = self.ai_update_building_placement_state(id, worker, p, c, radius);
        if corridors {
            grid.clear_corridors();
        }
        let (ctx, cty) = (tile(c.x), tile(c.y));
        let mut target = match choke {
            Some(r) => {
                let q = self.region_center(r);
                (tile(q.x), tile(q.y))
            }
            None => (ctx, cty),
        };
        let mut picker = Picker::new(radius);
        for _ in 0..2 {
            picker.start_pass();
            let from = Point::new((target.0 * 32) as i16, (target.1 * 32) as i16);
            for (row, col) in grid.cells() {
                let t = (ctx - 32 + col as i32, cty - 32 + row as i32);
                let to = Point::new((t.0 * 32) as i16, (t.1 * 32) as i16);
                let lb = chebyshev_tiles(from, to);
                if lb >= picker.best_in() {
                    debug_assert!(self.path_distance_tiles(from, to) >= picker.best_in());
                    continue;
                }
                let d = self.path_distance_tiles(from, to);
                picker.offer(d, t);
            }
            if let Some(t) = picker.pick() {
                return Some(center_of(t, units::PLACEBOX_SIZE[id.index()]));
            }
            // Only an empty grid gets here (every distance is at most 9999), so the second pass,
            // aimed at the original center, finds nothing either; it is kept as read. Without
            // a choke there is no second pass.
            choke?;
            target = (tile(center.x), tile(center.y));
        }
        None
    }

    /// `ai_place_building`'s add-on branch: the add-on's spot beside a parent
    /// standing at `center` (`order_place_addon`'s own arithmetic run backwards). Free, the
    /// result is the parent's tile-aligned center: the add-on is built where the parent is.
    fn ai_addon_in_place(&mut self, parent: Slot, id: UnitId, center: Point) -> Option<Point> {
        let p = self.units[parent].player;
        let [pw, ph] = units::PLACEBOX_SIZE[self.units[parent].unit_id.index()].map(i32::from);
        let i = id.index().wrapping_sub(units::ADDON_SIZE_FIRST);
        let [ax, ay] = units::ADDON_SIZE
            .get(i)
            .map_or([0, 0], |a| a.map(i32::from));
        let (bx, by) = (tile(center.x) - pw / 64, tile(center.y) - ph / 64);
        let (tx, ty) = ((ax / 32 + bx) as i16, (ay / 32 + by) as i16);
        if self.placement_state(parent, p, tx, ty, id, true) != 0 {
            return None;
        }
        Some(Point::new(
            (bx * 32 + pw / 2) as i16,
            (by * 32 + ph / 2) as i16,
        ))
    }

    /// `ai_update_building_placement_state(id, grid, player, center, radius)`:
    /// the candidate grid, every filter in the game's order.
    fn ai_update_building_placement_state(
        &mut self,
        id: UnitId,
        worker: Slot,
        p: u8,
        c: Point,
        radius: u32,
    ) -> Grid {
        let (ctx, cty) = (tile(c.x), tile(c.y));
        let mut g = self.ai_placement_build_check(id, worker, p, (ctx, cty), radius);
        // A game always has terrain; a bare test world keeps the build check alone.
        let Some(terrain) = self.world.terrain_arc() else {
            return g;
        };
        // The region group of the center, which a trigger's or a script's point may put off
        // the map. A candidate passed the build check, so its sample is on the map unless the
        // center was out of the lookup's range, which is marked here.
        let g0 = self.group_at_point(c);
        let regions = terrain.regions();
        let region_at = |q: Point| {
            super::regions::table_region(&terrain, i32::from(q.x), i32::from(q.y)).unwrap_or(0)
        };
        let group = |q: Point| regions.regions()[usize::from(region_at(q))].group;
        g.retain(|row, col| group(sample(c, row, col)) == g0);
        if !matches!(id.0, COMMAND_CENTER | HATCHERY | NEXUS | PYLON) {
            let mut safe_cache = [0u8; super::REGION_SLOTS as usize];
            g.retain(|row, col| {
                let r = region_at(sample(c, row, col));
                let idx = usize::from(r);
                if let Some(entry) = safe_cache.get_mut(idx) {
                    if *entry == 0 {
                        *entry = 1 + u8::from(self.ai_region_neighbors_are_safe(regions, p, r));
                    }
                    *entry == 2
                } else {
                    self.ai_region_neighbors_are_safe(regions, p, r)
                }
            });
        }
        // `filter_ai_placement_grid_by_path_distance`: nothing is restored.
        g.retain(|row, col| {
            let s = sample(c, row, col);
            if chebyshev_tiles(c, s) > radius {
                debug_assert!(self.path_distance_tiles(c, s) > radius);
                return false;
            }
            self.path_distance_tiles(c, s) <= radius
        });
        if g.is_empty() {
            return g;
        }
        let copy = g;
        let e0 = self.elevation_at(c);
        g.retain(|row, col| self.elevation_at(sample(c, row, col)) == e0);
        restore_if_empty(&mut g, copy);
        self.ai_placement_walkable_margin(&mut g, id.0, (ctx, cty));
        if !is_town_hall(id.0)
            && units::SPECIAL_ABILITY_FLAGS[id.index()] & special_ability::ADDON == 0
        {
            self.ai_placement_resource_margin(&mut g, id.0, p, (ctx, cty));
        }
        self.ai_placement_addon_space(&mut g, id.0, p, (ctx, cty));
        match id.0 {
            TURRET | PHOTON_CANNON => self.ai_placement_static_defense(&mut g, id.0, p, c),
            BUNKER => {
                if self.select_ai_choke_region_needing_defense(p).is_none() {
                    self.ai_placement_static_defense(&mut g, id.0, p, c);
                }
            }
            CREEP_COLONY => {
                let creep = self.ai().players[usize::from(p)].flags & flag::CREEP != 0;
                if creep || self.select_ai_choke_region_needing_defense(p).is_none() {
                    self.ai_placement_static_defense(&mut g, id.0, p, c);
                }
            }
            PYLON => {
                // The Pylon spread: no spot already powered for a Photon Cannon.
                let copy = g;
                g.retain(|row, col| {
                    let s = sample(c, row, col);
                    let cannon = UnitId(PHOTON_CANNON);
                    !self.has_pylon_power_at(cannon, i32::from(s.x), i32::from(s.y), p)
                });
                restore_if_empty(&mut g, copy);
            }
            id if !is_town_hall(id) => {
                self.ai_placement_building_spacing(&mut g, id, p, (ctx, cty))
            }
            _ => {}
        }
        g
    }

    /// The build-check pass: a cell is a candidate when the building may be placed at its tile
    /// (`placement_state_for_ai`), and, for a type that takes an add-on, when a Missile Turret
    /// could stand where the add-on goes (4 tiles right, 1 down). Only the cells of the band
    /// `32 - radius/2 ..` (unsigned) of up to `radius` rows and columns are tried.
    fn ai_placement_build_check(
        &mut self,
        id: UnitId,
        worker: Slot,
        p: u8,
        (ctx, cty): (i32, i32),
        radius: u32,
    ) -> Grid {
        let lo = 32u32.wrapping_sub(radius / 2);
        let hi = radius.wrapping_add(lo).min(SIDE as u32);
        let addon_parent = matches!(id.0, COMMAND_CENTER | FACTORY | STARPORT | SCIENCE_FACILITY);
        let (lo_u, hi_u) = (lo as usize, hi as usize);
        let mut g = self.ai_placement_grid_for(id, worker, p, (ctx, cty), lo_u, hi_u);
        if addon_parent && !g.is_empty() {
            let addon = self.ai_placement_grid_for(
                UnitId(TURRET),
                worker,
                p,
                (ctx + 4, cty + 1),
                lo_u,
                hi_u,
            );
            for r in lo_u..hi_u {
                g.0[r] &= addon.0[r];
            }
        }
        #[cfg(debug_assertions)]
        {
            let mut expected = Grid::EMPTY;
            for row in lo..hi {
                for col in lo..hi {
                    let tx = (ctx - 32 + col as i32) as i16;
                    let ty = (cty - 32 + row as i32) as i16;
                    if addon_parent {
                        let spot = (tx.wrapping_add(4), ty.wrapping_add(1), UnitId(TURRET));
                        if self.placement_state_for_ai(worker, p, spot) != 0 {
                            continue;
                        }
                    }
                    if self.placement_state_for_ai(worker, p, (tx, ty, id)) == 0 {
                        expected.set(row as usize, col as usize);
                    }
                }
            }
            debug_assert_eq!(g, expected);
        }
        g
    }

    /// `ai_region_neighbors_are_safe(p, r)`: none of the region's neighbors
    /// (less the trailing ones path searches skip) is in state 3, has a target or is flagged
    /// unsafe. The region itself is not looked at. A game with no computer keeps no AI state;
    /// the game's regions are there, zeroed at map init for every player (`reset_ai_regions`),
    /// so every neighbor is safe (a capture-the-flag beacon's placement).
    fn ai_region_neighbors_are_safe(&self, regions: &Regions, p: u8, r: u16) -> bool {
        if self.ai.is_none() {
            return true;
        }
        let all = regions.neighbors(r);
        let list = &all[..all.len() - usize::from(regions.ignored_neighbors(r))];
        list.iter().all(|&n| {
            let reg = self.ai().region(p, n);
            reg.state != 3 && !reg.has_target() && reg.flags & rflag::UNSAFE == 0
        })
    }

    /// Every building keeps a one-tile ring of walkable tiles: each tile of the 64-tile window
    /// on the map without the walkable flag clears like a 1 × 1 obstacle with a margin of 1.
    /// Undone if it empties the grid.
    fn ai_placement_walkable_margin(&self, g: &mut Grid, id: u16, (ctx, cty): (i32, i32)) {
        let copy = *g;
        let (w, h) = (
            i32::from(self.world.width()),
            i32::from(self.world.height()),
        );
        let size = size_tiles(id);
        for y in (cty - 32..cty + 32).filter(|y| (0..h).contains(y)) {
            for x in (ctx - 32..ctx + 32).filter(|x| (0..w).contains(x)) {
                if self.world.flags[(y * w + x) as usize] & WALKABLE == 0 {
                    g.clear_obstacle((1, 1), (x, y), size, (ctx, cty), 1);
                }
            }
        }
        restore_if_empty(g, copy);
    }

    /// `clear_ai_placement_grid_for_unit(u, id, grid, center, m)`: the unit's
    /// placement footprint as an obstacle.
    fn ai_placement_clear_unit(&self, g: &mut Grid, u: Slot, id: u16, center: (i32, i32), m: i32) {
        let unit = &self.units[u];
        let (ow, oh) = size_tiles(unit.unit_id.0);
        let q = unit.flingy.position;
        let at = (tile(q.x), tile(q.y));
        g.clear_obstacle((ow as u32, oh as u32), at, size_tiles(id), center, m);
    }

    /// Two tiles kept clear around the player's active town halls and its own resource
    /// containers (refineries and the like), then, except for a Bunker, around every neutral
    /// resource. Undone if it empties the grid.
    fn ai_placement_resource_margin(&self, g: &mut Grid, id: u16, p: u8, center: (i32, i32)) {
        let copy = *g;
        let container = |u: Slot| {
            units::SPECIAL_ABILITY_FLAGS[self.units[u].unit_id.index()]
                & special_ability::RESOURCE_CONTAINER
                != 0
        };
        for u in self.units.player_units(p) {
            if !self.removed_or_dying(u) && (self.is_active_town_hall(u) || container(u)) {
                self.ai_placement_clear_unit(g, u, id, center, 2);
            }
        }
        if id != BUNKER {
            for u in self.units.player_units(NEUTRAL) {
                if !self.removed_or_dying(u) && container(u) {
                    self.ai_placement_clear_unit(g, u, id, center, 2);
                }
            }
        }
        restore_if_empty(g, copy);
    }

    /// `filter_ai_placement_grid_for_addon_space`: for each of the player's
    /// buildings that take an add-on, the two grid columns of tiles 2 and 3 right of its tile,
    /// from the row of the tile below it up through `bh(id)` rows above that. Undone if it
    /// empties the grid.
    fn ai_placement_addon_space(&self, g: &mut Grid, id: u16, p: u8, (ctx, cty): (i32, i32)) {
        let copy = *g;
        let (_, bh) = size_tiles(id);
        for u in self.units.player_units(p) {
            let unit = &self.units[u];
            if self.removed_or_dying(u)
                || !matches!(
                    unit.unit_id.0,
                    COMMAND_CENTER | FACTORY | STARPORT | SCIENCE_FACILITY
                )
            {
                continue;
            }
            let (ux, uy) = (tile(unit.flingy.position.x), tile(unit.flingy.position.y));
            let bottom = uy + 1 - cty + 32;
            for col in [ux + 2 - ctx + 32, ux + 3 - ctx + 32] {
                for row in (bottom - bh..=bottom).rev() {
                    if (0..SIDE as i32).contains(&row) && (0..SIDE as i32).contains(&col) {
                        g.clear(row as usize, col as usize);
                    }
                }
            }
        }
        restore_if_empty(g, copy);
    }

    /// `filter_ai_placement_grid_for_static_defense_spacing`: each of the
    /// player's colonies, and each of its own static defense of the type being placed, stamps
    /// a disk around itself, the largest of the four that leaves a candidate. Its stamp's
    /// top-left is the pixel offset from the center over 32, less half the mask, plus 31.
    fn ai_placement_static_defense(&self, g: &mut Grid, id: u16, p: u8, c: Point) {
        for mask in SPACING_MASKS {
            let copy = *g;
            let half = mask.len() as i32 / 2;
            for u in self.units.player_units(p) {
                if self.removed_or_dying(u) {
                    continue;
                }
                let unit = &self.units[u];
                let ty = unit.unit_id.0;
                let colony = matches!(ty, CREEP_COLONY | SPORE_COLONY | SUNKEN_COLONY);
                if !(colony || (matches!(ty, TURRET | BUNKER | PHOTON_CANNON) && ty == id)) {
                    continue;
                }
                let q = unit.flingy.position;
                let row0 = (i32::from(q.y) - i32::from(c.y)) / 32 - half + 31;
                let col0 = (i32::from(q.x) - i32::from(c.x)) / 32 - half + 31;
                g.stamp(mask, row0, col0);
            }
            if !g.is_empty() {
                return;
            }
            *g = copy;
        }
    }

    /// `filter_ai_placement_grid_for_building_spacing`: a one-tile margin around
    /// the player's Barracks, Bunkers and Creep Colonies and two tiles around its Factories,
    /// Turrets, Robotics Facilities, Gateways and Photon Cannons; then, for the production
    /// buildings and static defense, only cells whose eight neighbors were all candidates
    /// before those margins. Undone if it empties the grid.
    fn ai_placement_building_spacing(&self, g: &mut Grid, id: u16, p: u8, center: (i32, i32)) {
        let copy = *g;
        for u in self.units.player_units(p) {
            if self.removed_or_dying(u) {
                continue;
            }
            let m = match self.units[u].unit_id.0 {
                BARRACKS | BUNKER | CREEP_COLONY => 1,
                FACTORY | TURRET | ROBOTICS_FACILITY | GATEWAY | PHOTON_CANNON => 2,
                _ => continue,
            };
            self.ai_placement_clear_unit(g, u, id, center, m);
        }
        let erodes = matches!(
            id,
            BARRACKS | FACTORY | TURRET | BUNKER | ROBOTICS_FACILITY | GATEWAY | PHOTON_CANNON
        );
        if erodes {
            g.erode(&copy);
        }
        restore_if_empty(g, copy);
    }

    /// `find_nearest_owned_disabled_unit(p, center)`: the player's disabled
    /// (unpowered) unit nearest the point, by the finder's nearest search over the whole map
    /// *(inferred: `map_search_bounds_pixels` holds the map rectangle)*.
    fn nearest_owned_disabled_unit(&self, p: u8, c: Point) -> Option<Slot> {
        let (w, h) = self.map_size_i32();
        let area = Rect::new(0, 0, w as i16, h as i16);
        let origin = Origin {
            x: c.x,
            y: c.y,
            unit: None,
        };
        let pos = |u: Slot| {
            let q = self.unit_pos(u);
            (q.x, q.y)
        };
        self.finder.nearest(origin, area, pos, |u| {
            let unit = &self.units[u];
            unit.status_flags & status::DISABLED != 0 && unit.player == p
        })
    }

    /// `select_ai_choke_region_needing_defense(p, &out)`: of the global choke
    /// list, the region farthest in path tiles from the player's Bunkers, Creep Colonies and
    /// Sunken Colonies (the first of equals; the first of all when there are none). None for
    /// an empty list.
    pub(super) fn select_ai_choke_region_needing_defense(&mut self, p: u8) -> Option<u16> {
        let mut ids = [0u16; 64];
        let n = {
            let list = &self.ai().chokes;
            let n = list.len().min(ids.len());
            ids[..n].copy_from_slice(&list[..n]);
            n
        };
        match n {
            0 => return None,
            1 => return Some(ids[0]),
            // The game's distance and center arrays hold 24; more is marked.
            25.. => self.ai_unbuilt("an AI choke search past 24 chokes"),
            _ => {}
        }
        let mut centers = [Point::default(); 64];
        for i in 0..n {
            centers[i] = self.region_center(ids[i]);
        }
        let mut dist = [FAR; 64];
        let mut defenders = self.query.take();
        defenders.extend(self.units.player_units(p).filter(|&u| {
            !self.removed_or_dying(u)
                && matches!(
                    self.units[u].unit_id.0,
                    BUNKER | CREEP_COLONY | SUNKEN_COLONY
                )
        }));
        for &u in &defenders {
            let q = self.units[u].flingy.position;
            for i in 0..n {
                let d = self.path_distance_tiles(q, centers[i]);
                if d < dist[i] {
                    dist[i] = d;
                }
            }
        }
        self.query.give(defenders);
        let mut best = 0;
        for i in 1..n {
            if dist[i] > dist[best] {
                best = i;
            }
        }
        Some(ids[best])
    }

    /// `ai_calculate_chokes_for_placement(p, region, max)`: the global choke list
    /// rebuilt from the chokes between `region` and each enemy's unit nearest its center,
    /// taking for each enemy the first route bound with any chokes and no more than `max`.
    pub(super) fn ai_calculate_chokes_for_placement(&mut self, p: u8, region: u16, max: usize) {
        let c = self.region_center(region);
        self.ai_mut().chokes.clear();
        self.enemy_chokes(p, (region, c), max, add_chokes);
    }

    /// `get_resource_area_town_hall_position(area, &x, &y)`: 192 pixels from the
    /// area's farthest resource (the last of equals, over the active list) toward the area's
    /// center, or the center when there is no resource or that would overshoot it. None for an
    /// area outside 1 to 249, where the game leaves its outputs untouched. An area the table
    /// does not hold reads a center of (0, 0) *(inferred: the game's unused records are zero)*.
    pub(super) fn resource_area_town_hall_position(&self, area: u8) -> Option<Point> {
        if area == 0 || area > 249 {
            return None;
        }
        let a = self
            .ai()
            .resource_areas
            .areas
            .get(usize::from(area) - 1)
            .map_or(Point::default(), |r| r.center);
        let dist = |q: Point, r: Point| {
            approximate_distance(
                i32::from(q.x) - i32::from(r.x),
                i32::from(q.y) - i32::from(r.y),
            )
        };
        let mut far = None;
        let mut best = 0;
        for u in self.units.walk(self.units.active) {
            let unit = &self.units[u];
            if self.removed_or_dying(u)
                || units::SPECIAL_ABILITY_FLAGS[unit.unit_id.index()]
                    & special_ability::RESOURCE_CONTAINER
                    == 0
                || unit.resource.resource_area != area
            {
                continue;
            }
            let d = dist(unit.flingy.position, a);
            if d >= best {
                best = d;
                far = Some(unit.flingy.position);
            }
        }
        let Some(f) = far else {
            return Some(a);
        };
        let dir = xy_direction(
            i32::from(a.x) - i32::from(f.x),
            i32::from(a.y) - i32::from(f.y),
        );
        let (ox, oy) = velocity(dir, 0xc0);
        let q = Point::new((i32::from(f.x) + ox) as i16, (i32::from(f.y) + oy) as i16);
        Some(if dist(f, q) >= dist(f, a) { a } else { q })
    }
}

#[cfg(test)]
mod tests;
