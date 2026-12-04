//! The computer AI's resource areas (`map-init.md` 3.11): `rebuild_resource_areas`,
//! the last step of map initialization.
//!
//! The areas are read only by the computer AI and saved games, neither of which exists here, so
//! the table is returned rather than kept. What leaks into the game state is each resource's
//! `resource_area` byte: the 1-based index of the area that claimed it. Nothing rewrites the
//! byte afterwards; a geyser keeps it through becoming a gas building (`transform_unit`).
//!
//! The active list's order is part of the contract: it fixes candidate order, every tie and
//! which area claims a resource first. Runs once per game, so it allocates freely.

use crate::finder::Rect;
use crate::game::Game;
use crate::geom::{Point, approximate_distance};
use crate::list::Slot;
use crate::setup::player_kind;
use crate::terrain::Terrain;
use broodling_rules::generated::units;
use broodling_rules::special_ability;
use std::sync::Arc;

/// The most areas the game's table holds: 250 records, record 0 unused.
pub const MAX_AREAS: usize = 249;
/// Half the side of the square an area gathers from.
const REACH: i16 = 0x3c0;
/// `get_path_distance_tiles` when there is no route.
const NO_PATH: u32 = 9999;
/// A candidate representative is at most this many path tiles from the centroid.
const REPRESENTATIVE_TILES: u32 = 20;

/// One area of the game's table (`resource_areas`), without the AI's fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ResourceArea {
    pub center: Point,
    pub mineral_fields: u8,
    /// Resource containers other than mineral fields.
    pub geysers: u8,
    pub start_location: bool,
    /// Flag bit 0: a human or computer slot's start location, or, after a recount, a building
    /// near the area.
    pub occupied: bool,
    /// Flag bit 1: a computer reserved the area for an expansion.
    pub reserved: bool,
    pub minerals: u32,
    pub gas: u32,
}

/// A unit's class byte in the game's scratch array, by active-list position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    /// Not a live resource container: never touched.
    Other,
    /// An unassigned mineral field (class 1).
    Mineral,
    /// An unassigned resource container of any other type (class 2).
    Gas,
    /// Assigned to an area (classes 3 and 4, which nothing tells apart).
    Assigned,
}

struct Candidate {
    seed: Slot,
    bounds: Rect,
    score: u32,
}

/// The working state of one rebuild.
struct Build {
    terrain: Arc<Terrain>,
    /// The active list, in order.
    active: Vec<Slot>,
    classes: Vec<Class>,
    areas: Vec<ResourceArea>,
}

fn is_mineral(g: &Game, u: Slot) -> bool {
    matches!(g.units[u].unit_id.0, 0xb0..=0xb2)
}

/// The direct-distance limit of `matches`: 0x280 for a mineral field, else 0x380.
fn reach_pixels(mineral: bool) -> i32 {
    if mineral { 0x280 } else { 0x380 }
}

/// The path-distance limit of `matches`: 20 tiles for a mineral field, else 28.
fn reach_tiles(mineral: bool) -> u32 {
    if mineral { 20 } else { 28 }
}

/// `pos ± 0x3C0` on both axes, wrapping in 16 bits as the game's `Rect` does.
fn around(p: Point) -> Rect {
    Rect::new(
        p.x.wrapping_sub(REACH),
        p.y.wrapping_sub(REACH),
        p.x.wrapping_add(REACH),
        p.y.wrapping_add(REACH),
    )
}

fn distance(a: Point, b: Point) -> i32 {
    approximate_distance(
        i32::from(b.x) - i32::from(a.x),
        i32::from(b.y) - i32::from(a.y),
    )
}

/// `min(amount / 500 + 1, 4)`: one resource's weight in a seed's score.
fn weight(amount: u16) -> u32 {
    (u32::from(amount) / 500 + 1).min(4)
}

impl Game {
    /// `rebuild_resource_areas`: number the areas and write every resource's
    /// `resource_area` byte, returning the table (area `i + 1` at index `i`).
    ///
    /// The byte of every live resource container is cleared before it is read, so running this
    /// again on an unchanged game rebuilds the same table and bytes.
    pub fn rebuild_resource_areas(&mut self) -> Vec<ResourceArea> {
        let Some(terrain) = self.world.terrain_arc() else {
            return Vec::new();
        };
        let active: Vec<Slot> = self.units.walk(self.units.active).collect();
        let mut b = Build {
            terrain,
            classes: vec![Class::Other; active.len()],
            active,
            areas: Vec::new(),
        };
        b.start_areas(self);
        b.classify(self);
        // Geysers seed areas first, then the minerals left over.
        b.cluster(self, Class::Gas);
        b.cluster(self, Class::Mineral);
        b.areas
    }
}

impl Build {
    /// One area per start location that is not (0, 0), in slot order, occupied for a human or
    /// computer slot, whether or not anyone plays it.
    fn start_areas(&mut self, g: &Game) {
        for (p, &s) in g.start_locations.iter().enumerate() {
            if s.x == 0 && s.y == 0 {
                continue;
            }
            let kind = g.players.kinds[p];
            self.areas.push(ResourceArea {
                center: s,
                start_location: true,
                occupied: kind == player_kind::HUMAN || kind == player_kind::COMPUTER,
                reserved: false,
                ..ResourceArea::default()
            });
        }
    }

    /// Clear each live resource's byte and class it; one within reach of a start area joins
    /// the first such area.
    fn classify(&mut self, g: &mut Game) {
        for i in 0..self.active.len() {
            let u = self.active[i];
            let unit = &g.units[u];
            let container = units::SPECIAL_ABILITY_FLAGS[unit.unit_id.index()]
                & special_ability::RESOURCE_CONTAINER;
            // `unit_is_removed_or_dying`: no sprite, or order 0 (Die).
            if unit.flingy.sprite.is_none() || unit.order.0 == 0 || container == 0 {
                continue;
            }
            g.units[u].resource.resource_area = 0;
            let mineral = is_mineral(g, u);
            self.classes[i] = if mineral { Class::Mineral } else { Class::Gas };
            // `find_unit_resource_area`: the start areas are all that exist yet.
            let pos = g.unit_pos(u);
            for a in 0..self.areas.len() {
                let c = self.areas[a].center;
                if distance(c, pos) <= reach_pixels(mineral)
                    && self.group(c) == self.group(pos)
                    && g.elevation_at(c) == g.elevation_at(pos)
                    && self.path_tiles(g, c, pos) <= reach_tiles(mineral)
                {
                    self.assign(g, i, a);
                    break;
                }
            }
        }
    }

    /// Count unit `active[i]` into area index `a` and write its byte.
    fn assign(&mut self, g: &mut Game, i: usize, a: usize) {
        let u = self.active[i];
        let amount = u32::from(g.units[u].resource.amount);
        let area = &mut self.areas[a];
        if self.classes[i] == Class::Mineral {
            area.mineral_fields = area.mineral_fields.wrapping_add(1);
            area.minerals = area.minerals.wrapping_add(amount);
        } else {
            area.geysers = area.geysers.wrapping_add(1);
            area.gas = area.gas.wrapping_add(amount);
        }
        g.units[u].resource.resource_area = (a + 1) as u8;
        self.classes[i] = Class::Assigned;
    }

    /// `build_resource_areas_from_unit_classes` for one class.
    fn cluster(&mut self, g: &mut Game, class: Class) {
        let mut cands = Vec::new();
        for i in 0..self.active.len() {
            if self.classes[i] != class {
                continue;
            }
            let seed = self.active[i];
            let bounds = around(g.unit_pos(seed));
            let score = self.score(g, seed, bounds);
            cands.push(Candidate {
                seed,
                bounds,
                score,
            });
        }
        for _ in 0..cands.len() {
            // The highest score; ties go to the earlier candidate.
            let mut j = 0;
            for k in 1..cands.len() {
                if cands[k].score > cands[j].score {
                    j = k;
                }
            }
            cands[j].score = 0;
            let (seed, bounds) = (cands[j].seed, cands[j].bounds);
            let sp = g.unit_pos(seed);
            let (mut sx, mut sy, mut n) = (0u32, 0u32, 0u32);
            for i in 0..self.active.len() {
                let u = self.active[i];
                if self.matches(g, u, sp, bounds) {
                    let p = g.unit_pos(u);
                    sx = sx.wrapping_add(i32::from(p.x) as u32);
                    sy = sy.wrapping_add(i32::from(p.y) as u32);
                    n += 1;
                }
            }
            if n == 0 {
                continue;
            }
            if self.areas.len() >= MAX_AREAS {
                return;
            }
            let centroid = Point::new((sx / n) as i16, (sy / n) as i16);
            let rep = self.representative(g, centroid).unwrap_or(seed);
            // The game also stores the representative back into the spent candidate; nothing
            // reads it again.
            let rp = g.unit_pos(rep);
            self.gather(g, rp, around(rp));
        }
    }

    /// A new area centered on the representative at `rp`: every unassigned resource that
    /// matches joins it, and its center moves to the middle of their bounding box.
    fn gather(&mut self, g: &mut Game, rp: Point, bounds: Rect) {
        let a = self.areas.len();
        self.areas.push(ResourceArea {
            center: rp,
            ..ResourceArea::default()
        });
        let (x, y) = (i32::from(rp.x), i32::from(rp.y));
        let (mut min_x, mut max_x, mut min_y, mut max_y) = (x, x, y, y);
        for i in 0..self.active.len() {
            let u = self.active[i];
            if !matches!(self.classes[i], Class::Mineral | Class::Gas)
                || !self.matches(g, u, rp, bounds)
            {
                continue;
            }
            self.assign(g, i, a);
            let p = g.unit_pos(u);
            let (px, py) = (i32::from(p.x), i32::from(p.y));
            min_x = min_x.min(px);
            max_x = max_x.max(px);
            min_y = min_y.min(py);
            max_y = max_y.max(py);
        }
        self.areas[a].center =
            Point::new(((min_x + max_x) / 2) as i16, ((min_y + max_y) / 2) as i16);
    }

    /// `score_resource_area_seed`: 1 plus the weights of the units the border
    /// query returns for `bounds` that match around the seed (the seed among them).
    fn score(&mut self, g: &mut Game, seed: Slot, bounds: Rect) -> u32 {
        let sp = g.unit_pos(seed);
        let mut found = g.query.take();
        g.finder.border_query(bounds, &mut found);
        let mut score = 1u32;
        for &u in &found {
            if self.matches(g, u, sp, bounds) {
                score += weight(g.units[u].resource.amount);
            }
        }
        found.clear();
        g.query.give(found);
        score
    }

    /// `find_resource_area_representative_unit`: the unassigned mineral field
    /// nearest the centroid by path, at most 20 tiles, the later one on a tie. The geyser pass
    /// looks at minerals too.
    fn representative(&mut self, g: &mut Game, centroid: Point) -> Option<Slot> {
        let mut best = (u32::MAX, None);
        for i in 0..self.active.len() {
            if self.classes[i] != Class::Mineral {
                continue;
            }
            let u = self.active[i];
            let p = g.unit_pos(u);
            let d = self.path_tiles(g, centroid, p);
            if d <= best.0 && d <= REPRESENTATIVE_TILES {
                best = (d, Some(u));
            }
        }
        best.1
    }

    /// `resource_unit_matches_area`.
    fn matches(&mut self, g: &mut Game, u: Slot, c: Point, b: Rect) -> bool {
        let unit = &g.units[u];
        if units::SPECIAL_ABILITY_FLAGS[unit.unit_id.index()] & special_ability::RESOURCE_CONTAINER
            == 0
            || unit.resource.resource_area != 0
        {
            return false;
        }
        let p = g.unit_pos(u);
        if p.x < b.left || p.x > b.right || p.y < b.top || p.y > b.bottom {
            return false;
        }
        let mineral = is_mineral(g, u);
        self.group(p) == self.group(c)
            && g.elevation_at(p) == g.elevation_at(c)
            && distance(c, p) <= reach_pixels(mineral)
            && self.path_tiles(g, c, p) <= reach_tiles(mineral)
    }

    fn group(&self, p: Point) -> u16 {
        self.terrain.regions().group_at(p.x as u16, p.y as u16)
    }

    fn path_tiles(&mut self, g: &mut Game, a: Point, b: Point) -> u32 {
        g.path_distance_tiles(a, b)
    }
}

impl Game {
    /// `get_path_distance_tiles` from `a` to `b`. The representative search has
    /// its own inline copy with the same result.
    pub(crate) fn path_distance_tiles(&mut self, a: Point, b: Point) -> u32 {
        let Some(terrain) = self.world.terrain_arc() else {
            return NO_PATH;
        };
        let regions = terrain.regions();
        let ra = regions.region_at(a.x as u16, a.y as u16);
        let rb = regions.region_at(b.x as u16, b.y as u16);
        let direct = (distance(a, b) / 32) as u32;
        if ra == rb {
            return direct;
        }
        let all = regions.regions();
        if all[usize::from(ra)].group != all[usize::from(rb)].group {
            return NO_PATH;
        }
        let Some(searcher) = self.searcher.as_mut() else {
            return NO_PATH;
        };
        let Some(route) = searcher.regions.search(regions, a, b) else {
            return NO_PATH;
        };
        let ids = route.as_slice();
        if ids.len() <= 2 {
            return direct;
        }
        // Region centers are 24.8; the game shifts and keeps the low 16 bits.
        let center = |r: u16| {
            let c = all[usize::from(r)].center;
            Point::new((c[0] as i32 >> 8) as i16, (c[1] as i32 >> 8) as i16)
        };
        let mut at = center(ids[1]);
        let mut sum = distance(a, at) as u32;
        for &r in &ids[2..ids.len() - 1] {
            let next = center(r);
            sum = sum.wrapping_add(distance(at, next) as u32);
            at = next;
        }
        sum.wrapping_add(distance(at, b) as u32) >> 5
    }

    /// The recount of `step_resource_area_statistics` (`gathering.md` 2.5): every
    /// area loses its occupied bit, counts and amounts; then, over the active list, a live
    /// resource with an area adds itself to that area, and a building marks the first area not
    /// yet occupied in its group within 384 pixels and 12 path tiles.
    pub(crate) fn recount_resource_areas(&mut self, areas: &mut [ResourceArea]) {
        for a in areas.iter_mut() {
            a.occupied = false;
            a.mineral_fields = 0;
            a.geysers = 0;
            a.minerals = 0;
            a.gas = 0;
        }
        let Some(terrain) = self.world.terrain_arc() else {
            return;
        };
        let regions = terrain.regions();
        let mut walk = crate::list::ChooseAfter::new(&self.units.active);
        while let Some(u) = walk.advance(&self.units.links) {
            let unit = &self.units[u];
            if unit.flingy.sprite.is_none() || unit.order.0 == 0 {
                continue;
            }
            let id = unit.unit_id;
            let flags = units::SPECIAL_ABILITY_FLAGS[id.index()];
            if flags & special_ability::RESOURCE_CONTAINER != 0 && unit.resource.resource_area != 0
            {
                let Some(a) = areas.get_mut(usize::from(unit.resource.resource_area) - 1) else {
                    continue;
                };
                let amount = u32::from(unit.resource.amount);
                if matches!(id.0, 0xb0..=0xb2) {
                    a.minerals = a.minerals.wrapping_add(amount);
                    a.mineral_fields = a.mineral_fields.wrapping_add(1);
                } else {
                    a.gas = a.gas.wrapping_add(amount);
                    a.geysers = a.geysers.wrapping_add(1);
                }
            } else if flags & 0x1 != 0 {
                let p = unit.flingy.position;
                let group = regions.group_at(p.x as u16, p.y as u16);
                for a in areas.iter_mut() {
                    let c = a.center;
                    if a.occupied
                        || regions.group_at(c.x as u16, c.y as u16) != group
                        || distance(c, p) > 384
                        || self.path_distance_tiles(p, c) > 12
                    {
                        continue;
                    }
                    a.occupied = true;
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
