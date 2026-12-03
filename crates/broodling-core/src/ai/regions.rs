//! The AI's regions (`computer-ai.md` 5): each player's view of every pathing region, how a
//! new town activates the regions around it, and `ai_step_region`, the state
//! machine the region step runs. Nothing here draws.

use super::{AiRegion, NONE, PLAYERS, flag};
use crate::finder::Rect;
use crate::game::Game;
use crate::geom::{Point, approximate_distance};
use crate::list::Slot;
use crate::terrain::Terrain;
use crate::terrain::regions::{SPLIT_BASE, class};
use crate::unit::status;
use crate::unit::strength::{current_health, max_health};
use broodling_rules::generated::units;
use broodling_rules::special_ability;

/// AiRegion flags.
pub(super) mod rflag {
    pub const OWNED: u8 = 0x01;
    /// Set by `build_bunkers`, taken by the next Bunker a worker places.
    pub const BUNKER: u8 = 0x02;
    pub const PATROLLED: u8 = 0x04;
    /// Set by `build_turrets`, taken by the next Missile Turret a worker places.
    pub const TURRET: u8 = 0x10;
    pub const UNSAFE: u8 = 0x20;
    pub const IMPORTANT: u8 = 0x40;
}

/// Critters: Rhynadon, Bengalaas, Scantid, Kakaru, Ragnasaur, Ursadon *(inferred)*.
const CRITTERS: [u16; 6] = [0x59, 0x5a, 0x5d, 0x5e, 0x5f, 0x60];
const FIREBAT: u16 = 0x20;
const HALLUCINATION: u32 = 0x4000_0000;
const ZERGLING: u16 = 0x25;
const TOWN_HALLS: [u16; 3] = [0x83, 0x6a, 0x9a];
/// The most choke regions the global list keeps *(inferred bound)*.
const MAX_CHOKES: usize = 64;

/// `get_region` for any point (`computer-ai.md` 6.10): on the map, its region; off
/// the map within 0 to 8191 in both axes, region 0, which the game's 256 by 256 tile table holds
/// for every cell past the map's; None for any other point.
pub(super) fn table_region(t: &Terrain, x: i32, y: i32) -> Option<u16> {
    if !(0..8192).contains(&x) || !(0..8192).contains(&y) {
        return None;
    }
    let (tx, ty) = ((x / 32) as usize, (y / 32) as usize);
    if tx >= usize::from(t.width()) || ty >= usize::from(t.height()) {
        return Some(0);
    }
    let regions = t.regions();
    let entry = regions.tile_entry(tx, ty);
    Some(match entry.checked_sub(SPLIT_BASE) {
        None => entry,
        Some(s) => {
            let split = regions.splits()[usize::from(s)];
            let bit = (y / 8 % 4) * 4 + x / 8 % 4;
            if split.mask & 1 << bit != 0 {
                split.unwalkable
            } else {
                split.walkable
            }
        }
    })
}

/// Appends regions to the global choke list, skipping those already in it.
pub(super) fn add_chokes(g: &mut Game, found: &[u16]) {
    let list = &mut g.ai_mut().chokes;
    for &r in found {
        if !list.contains(&r) && list.len() < MAX_CHOKES {
            list.push(r);
        }
    }
}

impl Game {
    pub(super) fn campaign(&self, p: u8) -> bool {
        self.ai().players[usize::from(p)].flags & flag::CAMPAIGN != 0
    }

    pub(super) fn walkable_region(&self, r: u16) -> bool {
        self.world.terrain().is_some_and(|t| {
            t.regions()
                .regions()
                .get(usize::from(r))
                .is_some_and(|x| x.class != class::UNWALKABLE)
        })
    }

    /// A pixel position's region, for any point, a trigger's or a script's included
    /// ([`table_region`]); one out of its range is marked and given region 0.
    pub(super) fn region_at_point(&mut self, p: Point) -> u16 {
        self.ai_region_at(i32::from(p.x), i32::from(p.y))
    }

    /// [`Self::region_at_point`] for a point the game passes in 32 bits.
    pub(super) fn ai_region_at(&mut self, x: i32, y: i32) -> u16 {
        match self.world.terrain().map(|t| table_region(t, x, y)) {
            None => 0,
            Some(Some(r)) => r,
            Some(None) => {
                self.mark_past_region_table();
                0
            }
        }
    }

    /// A point out of [`table_region`]'s range reached a lookup.
    pub(super) fn mark_past_region_table(&mut self) {
        self.mark_inexact(crate::game::Inexact::NonStock(
            "an off-map point past the region table",
        ));
    }

    /// The ground group of [`Self::region_at_point`].
    pub(super) fn group_at_point(&mut self, p: Point) -> u16 {
        let r = self.region_at_point(p);
        self.world
            .terrain()
            .map_or(0, |t| t.regions().regions()[usize::from(r)].group)
    }

    /// A unit's region. A unit stands on the map, so its position is always in range.
    pub(super) fn unit_region(&self, u: Slot) -> u16 {
        let p = self.units[u].flingy.position;
        self.world.terrain().map_or(0, |t| {
            table_region(t, i32::from(p.x), i32::from(p.y)).unwrap_or(0)
        })
    }

    /// A region's centre in pixels.
    pub(super) fn region_centre(&self, r: u16) -> Point {
        self.world.terrain().map_or(Point::default(), |t| {
            let c = t.regions().regions()[usize::from(r)].center;
            Point {
                x: ((c[0] as i32) >> 8) as i16,
                y: ((c[1] as i32) >> 8) as i16,
            }
        })
    }

    /// `change_ai_region_state`: every state write. Leaving state 0 clears the
    /// strengths, targets and needed strengths; each state sets its defence priority.
    pub(super) fn change_ai_region_state(&mut self, p: u8, r: u16, s: u8) {
        if r == 0 {
            return;
        }
        let campaign = self.campaign(p);
        let walkable = self.walkable_region(r);
        let d = if campaign {
            u16::from(self.ai().players[usize::from(p)].default_min_strength)
        } else {
            0
        };
        let dpa6 = |g: &mut Self, region: u16| {
            if g.has_worker_or_building(p, region) {
                110
            } else {
                100
            }
        };
        let (old_state, target) = {
            let reg = self.ai().region(p, r);
            (reg.state, reg.target_region)
        };
        let dpa = match s {
            0 => None,
            1 | 2 | 8 | 9 => Some(if campaign {
                if s >= 8 { 50 } else { 70 }
            } else {
                160
            }),
            3 => Some(10),
            4 => Some(40),
            5 => Some(50),
            6 => Some(dpa6(self, r)),
            7 => Some(if self.has_worker_or_building(p, target) {
                110
            } else {
                dpa6(self, r)
            }),
            _ => Some(10),
        };
        let reg = self.ai_mut().region_mut(p, r);
        if old_state == 0 {
            reg.local_ground_strength = 0;
            reg.local_air_strength = 0;
            reg.all_ground_strength = 0;
            reg.all_air_strength = 0;
            reg.air_target = Slot::NONE;
            reg.ground_target = Slot::NONE;
            reg.slowest_military = Slot::NONE;
            reg.detector = Slot::NONE;
            (reg.needed_ground_strength, reg.needed_air_strength) =
                if walkable { (d, 0) } else { (0, d) };
            reg.enemy_air_strength = 0;
            reg.enemy_ground_strength = 0;
            if s != 7 {
                reg.target_region = 0;
            }
        }
        let old_flags = reg.flags;
        reg.flags = old_flags & !rflag::UNSAFE;
        reg.state = s;
        reg.defense_priority_add = match dpa {
            None if old_flags & rflag::IMPORTANT != 0 && !campaign => 40,
            None => 10,
            Some(v) => v,
        };
        if s == 3 {
            reg.flags = old_flags & !(rflag::UNSAFE | rflag::OWNED);
        }
        if s == 7 {
            reg.reinforcement_wait = 0;
        }
    }

    /// `ai_player_has_worker_or_building_in_region`.
    pub(super) fn has_worker_or_building(&mut self, p: u8, r: u16) -> bool {
        self.player_unit_in_region(p, r, |g, u| g.unit_is_worker(u) || g.unit_is_building(u))
    }

    /// Whether `find_units_in_pathing_region(r)` (the finder's units over the
    /// region's box, standing in it) holds a unit of player `p` that `test` accepts.
    pub(super) fn player_unit_in_region(
        &mut self,
        p: u8,
        r: u16,
        test: impl Fn(&Self, Slot) -> bool,
    ) -> bool {
        let Some(t) = self.world.terrain() else {
            return false;
        };
        let Some(region) = t.regions().regions().get(usize::from(r)) else {
            return false;
        };
        let a = region.area;
        let mut found = self.query.take();
        self.finder
            .border_query(Rect::new(a.left, a.top, a.right, a.bottom), &mut found);
        let hit = found
            .iter()
            .any(|&u| self.units[u].player == p && self.unit_region(u) == r && test(self, u));
        found.clear();
        self.query.give(found);
        hit
    }

    pub(super) fn unit_is_worker(&self, u: Slot) -> bool {
        units::SPECIAL_ABILITY_FLAGS[self.units[u].unit_id.index()] & special_ability::WORKER != 0
    }

    pub(crate) fn unit_is_building(&self, u: Slot) -> bool {
        units::SPECIAL_ABILITY_FLAGS[self.units[u].unit_id.index()] & special_ability::BUILDING != 0
    }

    /// `activate_ai_region_for_player(p, r, important)`: a region in state 0
    /// becomes state 4, owned.
    pub(super) fn activate_ai_region_for_player(&mut self, p: u8, r: u16, important: bool) {
        if self.ai().region(p, r).state != 0 {
            return;
        }
        self.change_ai_region_state(p, r, 4);
        let campaign = self.campaign(p);
        let walkable = self.walkable_region(r);
        let reg = self.ai_mut().region_mut(p, r);
        reg.flags |= rflag::OWNED;
        if important || campaign {
            reg.flags |= rflag::IMPORTANT;
            if important && walkable {
                reg.needed_ground_strength = 1000;
            }
        }
    }

    /// `find_nearest_enemy_unit_to_point(p, i, x, y)`: player `i`'s unit nearest
    /// the point that is an enemy of `p`, in a walkable region and not a subunit; ties to the
    /// first in `i`'s list.
    fn nearest_enemy_unit(&self, p: u8, i: u8, at: Point) -> Option<Slot> {
        let mut best = (99_999_999i32, None);
        for u in self.units.player_units(i) {
            let unit = &self.units[u];
            if self.removed_or_dying(u)
                || crate::collision::is_subunit_type(unit.unit_id)
                || !self.player_is_enemy_of_unit(usize::from(p), u)
                || !self.walkable_region(self.unit_region(u))
            {
                continue;
            }
            let q = unit.flingy.position;
            let d = approximate_distance(at.x as i32 - q.x as i32, at.y as i32 - q.y as i32);
            if d < best.0 {
                best = (d, Some(u));
            }
        }
        best.1
    }

    /// The choke regions between region `s` and each enemy's unit nearest `at`, for every
    /// enemy slot in order: `get_choke_point_regions` with the longest route index from 2 to
    /// 6 until one finds any, and no more than `max`. `each` sees each enemy's chokes.
    pub(super) fn enemy_chokes(
        &mut self,
        p: u8,
        (s, at): (u16, Point),
        max: usize,
        mut each: impl FnMut(&mut Self, &[u16]),
    ) {
        for i in 0..PLAYERS as u8 {
            if self.players.alliances[usize::from(p)][usize::from(i)] != 0 {
                continue;
            }
            let Some(u) = self.nearest_enemy_unit(p, i, at) else {
                continue;
            };
            let e = self.unit_region(u);
            let Some(terrain) = self.world.terrain_arc() else {
                return;
            };
            let regions = terrain.regions();
            for k in 2..=6 {
                let Some(searcher) = self.searcher.as_deref_mut() else {
                    return;
                };
                let c = super::chokes::choke_points(
                    &mut searcher.regions,
                    regions,
                    &mut searcher.chokes,
                    (s, e),
                    k,
                    2,
                );
                if c.count != 0 && c.count <= max {
                    let found = c.regions;
                    each(self, &found[..c.count]);
                    break;
                }
            }
        }
    }

    /// `activate_ai_regions_around_town`: the chokes toward each enemy join the
    /// global list, then a depth-first flood from the town's region activates every region it
    /// reaches within `depth` (2 when no choke was found), not expanding past a choke.
    pub(super) fn activate_ai_regions_around_town(&mut self, p: u8, x: i16, y: i16, depth: u8) {
        let s = self.region_at_point(Point { x, y });
        let centre = self.region_centre(s);
        self.ai_mut().chokes.clear();
        self.enemy_chokes(p, (s, centre), usize::MAX, add_chokes);
        let max = if self.ai().chokes.is_empty() {
            2
        } else {
            depth
        };
        let mut visited = std::mem::take(&mut self.ai_mut().visited);
        visited.iter_mut().for_each(|v| *v = false);
        self.activate_from(p, s, 1, &mut visited, max);
        self.ai_mut().visited = visited;
    }

    /// `activate_ai_regions_from_source`: recursive, pre-order, neighbours in
    /// list order.
    fn activate_from(&mut self, p: u8, r: u16, depth: u8, visited: &mut [bool], max: u8) {
        if r == 0 || depth > max || visited.get(usize::from(r)).is_none_or(|&v| v) {
            return;
        }
        self.activate_ai_region_for_player(p, r, false);
        visited[usize::from(r)] = true;
        if self.ai().chokes.contains(&r) {
            return;
        }
        let Some(terrain) = self.world.terrain_arc() else {
            return;
        };
        for &n in terrain.regions().ground_neighbours(r) {
            self.activate_from(p, n, depth + 1, visited, max);
        }
    }

    /// `initialize_ai_town_choke_regions`: the chokes toward each enemy's unit
    /// nearest the town itself; each still in state 0 becomes state 4, owned and important.
    pub(super) fn initialize_ai_town_choke_regions(&mut self, p: u8, x: i16, y: i16) {
        let s = self.region_at_point(Point { x, y });
        self.enemy_chokes(p, (s, Point { x, y }), usize::MAX, |g, found| {
            for &r in found {
                if g.ai().region(p, r).state != 0 {
                    continue;
                }
                g.change_ai_region_state(p, r, 4);
                let walkable = g.walkable_region(r);
                let reg = g.ai_mut().region_mut(p, r);
                reg.flags |= rflag::OWNED | rflag::IMPORTANT;
                if walkable {
                    reg.needed_ground_strength = 1000;
                }
            }
        });
    }

    /// `mark_ai_region_for_town_unit`: a town building's region in state 0 or 4
    /// becomes state 5 (and allies see it as state 4); a town hall's becomes state 6 with high
    /// needed strengths and a timer of 45.
    pub(super) fn mark_ai_region_for_town_unit(&mut self, p: u8, u: Slot) {
        let r = self.unit_region(u);
        let campaign = self.campaign(p);
        if self.ai().region(p, r).state & 0xfb == 0 {
            self.change_ai_region_state(p, r, 5);
            let reg = self.ai_mut().region_mut(p, r);
            reg.flags |= rflag::OWNED;
            if !campaign {
                reg.flags |= rflag::IMPORTANT;
            }
            for q in 0..PLAYERS as u8 {
                if !self.campaign(q)
                    && self.players.alliances[usize::from(q)][usize::from(p)] != 0
                    && self.ai().region(q, r).state == 0
                {
                    self.change_ai_region_state(q, r, 4);
                }
            }
        }
        let id = self.units[u].unit_id.0;
        if !(self.is_active_town_hall(u) || TOWN_HALLS.contains(&id)) {
            return;
        }
        if campaign {
            let d = u16::from(self.ai().players[usize::from(p)].default_min_strength) * 6;
            let reg = self.ai_mut().region_mut(p, r);
            reg.needed_ground_strength = d;
            reg.needed_air_strength = d;
            self.change_ai_region_state(p, r, 6);
        } else {
            self.change_ai_region_state(p, r, 6);
            let reg = self.ai_mut().region_mut(p, r);
            reg.flags |= rflag::IMPORTANT;
            reg.needed_ground_strength = 1500;
            reg.needed_air_strength = 1000;
        }
        self.ai_mut().region_mut(p, r).state_timer = 45;
    }

    /// `ai_step_region`.
    pub(super) fn ai_step_region(&mut self, p: u8, r: u16) {
        let reg = self.ai_mut().region_mut(p, r);
        reg.flags &= !rflag::PATROLLED;
        reg.state_timer = reg.state_timer.saturating_sub(1);
        match reg.state {
            0 => {
                self.ai_region_update_strength(p, r);
                self.ai_region_decay(p, r);
            }
            4 | 5 => {
                self.ai_region_update_strength(p, r);
                self.ai_region_update_target(p, r);
                if self.ai_region_has_real_target(p, r) {
                    self.change_ai_region_state(p, r, 6);
                }
                self.ai_region_decay(p, r);
            }
            6 => self.ai_region_step_alert(p, r),
            3 => self.ai_region_request_reinforcements(p, r),
            7 => self.ai_region_send_reinforcements(p, r),
            1 | 2 => self.ai_region_step_defending(p, r),
            8 | 9 => self.step_ai_attack_region(p, r),
            _ => {}
        }
    }

    /// State 6: once its timer has run out, a region with no target falls back to 5; one with a
    /// target and none of the player's workers or buildings may be abandoned.
    fn ai_region_step_alert(&mut self, p: u8, r: u16) {
        self.ai_region_update_strength(p, r);
        self.ai_region_update_target(p, r);
        if self.ai().region(p, r).state_timer != 0 {
            return;
        }
        let campaign = self.campaign(p);
        let walkable = self.walkable_region(r);
        if !campaign {
            let reg = self.ai_mut().region_mut(p, r);
            // As read: a walkable region's floor goes to the air need.
            if walkable {
                reg.needed_air_strength = reg.needed_air_strength.max(1000);
            } else {
                reg.needed_ground_strength = reg.needed_ground_strength.max(1000);
            }
        }
        let reg = self.ai().region(p, r);
        if reg.air_target.is_none() && reg.ground_target.is_none() {
            let to = if campaign && !self.has_worker_or_building(p, r) {
                0
            } else {
                5
            };
            self.change_ai_region_state(p, r, to);
        } else if !self.has_worker_or_building(p, r) {
            self.ai_region_abandon_if_overwhelmed(p, r);
        }
    }

    /// `ai_region_abandon_if_overwhelmed`.
    pub(super) fn ai_region_abandon_if_overwhelmed(&mut self, p: u8, r: u16) -> bool {
        let reg = *self.ai().region(p, r);
        if reg.local_air_strength >= reg.needed_air_strength
            && reg.local_ground_strength >= reg.needed_ground_strength
        {
            return false;
        }
        let campaign = self.campaign(p);
        if reg.military != NONE {
            let first = self.ai().military.rec[usize::from(reg.military)].parent;
            if !campaign && matches!(self.units[first].unit_id.0, FIREBAT | ZERGLING) {
                return false;
            }
        }
        let mut new = 3;
        if campaign {
            let mut n = [0u16; 256];
            let len = self.world.terrain().map_or(0, |t| {
                let g = t.regions().ground_neighbours(r);
                n[..g.len()].copy_from_slice(g);
                g.len()
            });
            if self.has_worker_or_building(p, r)
                || n[..len].iter().any(|&q| self.has_worker_or_building(p, q))
            {
                new = 0;
            }
        }
        if matches!(reg.state, 1 | 2 | 8 | 9) {
            new = 0;
        }
        self.change_ai_region_state(p, r, new);
        // Each unit joins the region it stands in; those standing here come back reversed.
        self.move_region_military((p, r), |g, u| Some((p, g.unit_region(u))));
        true
    }

    /// `ai_region_update_strength`: the region's military strength, all and
    /// standing in it, then the needed strengths raised to half again the enemy's.
    pub(super) fn ai_region_update_strength(&mut self, p: u8, r: u16) {
        let campaign = self.campaign(p);
        let (mut la, mut lg, mut aa, mut ag) = (0u16, 0u16, 0u16, 0u16);
        let head = self.ai().region(p, r).military;
        let mut m = head;
        while m != NONE {
            let u = self.ai().military.rec[usize::from(m)].parent;
            m = self.ai().military.next[usize::from(m)];
            let unit = &self.units[u];
            if unit.status_flags & status::IN_BUNKER != 0 {
                continue;
            }
            let (air, ground) = unit.strength;
            aa = aa.wrapping_add(air);
            ag = ag.wrapping_add(ground);
            if self.unit_region(u) == r {
                la = la.wrapping_add(air);
                lg = lg.wrapping_add(ground);
            }
        }
        if campaign {
            let (air, ground) = self.ai_region_friendly_strength(p, r);
            (aa, ag) = (aa.wrapping_add(air), ag.wrapping_add(ground));
            (la, lg) = (la.wrapping_add(air), lg.wrapping_add(ground));
        }
        let limit = self.ai().players[usize::from(p)].max_region_strength_need;
        let reg = self.ai_mut().region_mut(p, r);
        (reg.local_air_strength, reg.local_ground_strength) = (la, lg);
        (reg.all_air_strength, reg.all_ground_strength) = (aa, ag);
        let raise = |e: u16, need: &mut u16| {
            let mut e = u32::from(e);
            if !campaign {
                e += e >> 1;
            }
            if e > u32::from(*need) {
                *need = e as u16;
            }
        };
        raise(reg.enemy_air_strength, &mut reg.needed_air_strength);
        raise(reg.enemy_ground_strength, &mut reg.needed_ground_strength);
        if limit != 0 {
            reg.needed_air_strength = reg.needed_air_strength.min(limit);
            reg.needed_ground_strength = reg.needed_ground_strength.min(limit);
        }
    }

    /// Decay of the needed strengths of a region not marked important: 300 a step for a melee
    /// AI, slower for a campaign one.
    pub(super) fn ai_region_decay(&mut self, p: u8, r: u16) {
        let fast = !self.campaign(p);
        let reg = self.ai_mut().region_mut(p, r);
        if reg.flags & rflag::IMPORTANT != 0 {
            return;
        }
        let decay = |s: &mut u16| {
            *s = if fast {
                s.saturating_sub(300)
            } else if *s > 1000 {
                *s - 13
            } else if *s > 200 {
                *s - 6
            } else {
                s.saturating_sub(2)
            };
        };
        decay(&mut reg.needed_air_strength);
        decay(&mut reg.needed_ground_strength);
    }

    pub(super) fn ai_region_has_real_target(&self, p: u8, r: u16) -> bool {
        let reg = self.ai().region(p, r);
        [reg.air_target, reg.ground_target]
            .iter()
            .any(|&t| t.is_some() && !CRITTERS.contains(&self.units[t].unit_id.0))
    }

    /// `ai_region_update_target`: the best air and ground targets among the
    /// units standing in the region, then the region's military ordered at them.
    pub(super) fn ai_region_update_target(&mut self, p: u8, r: u16) {
        let (air, ground) = self.ai_pick_region_targets(p, r);
        let reg = self.ai_mut().region_mut(p, r);
        reg.air_target = air;
        reg.ground_target = ground;
        if (air.is_some() || ground.is_some()) && reg.military != NONE {
            self.ai_region_order_military(p, r);
        }
    }

    /// `ai_pick_best_target(p, none, r, units in r, row)` for the air row, then
    /// for the ground row; each runs its own border query over the region's area.
    ///
    /// Once the generation window is closed (`unit-finder.md` 4.6) the second query is left
    /// out: no mark can match the generation then, so both find every unit with an edge in the
    /// area, in the same order, and each leaves the area's marks 0. Nothing moves in between:
    /// scoring borrows the game immutably.
    fn ai_pick_region_targets(&mut self, p: u8, r: u16) -> (Slot, Slot) {
        let Some(t) = self.world.terrain() else {
            return (Slot::NONE, Slot::NONE);
        };
        let a = t.regions().regions()[usize::from(r)].area;
        let area = Rect::new(a.left, a.top, a.right, a.bottom);
        let mut found = self.query.take();
        self.finder.border_query(area, &mut found);
        let air = self.ai_best_region_target(p, r, &found, 0);
        if self.finder.generation_window_open() {
            self.finder.border_query(area, &mut found);
        }
        let ground = self.ai_best_region_target(p, r, &found, 1);
        found.clear();
        self.query.give(found);
        (air, ground)
    }

    /// The best scoring of `found` standing in `r`, the first of equals.
    fn ai_best_region_target(&self, p: u8, r: u16, found: &[Slot], row: usize) -> Slot {
        let mut best = (-1i64, Slot::NONE);
        for &u in found {
            if self.unit_region(u) != r {
                continue;
            }
            if let Some(score) = self.ai_target_score(p, u, row)
                && i64::from(score) > best.0
            {
                best = (i64::from(score), u);
            }
        }
        best.1
    }

    /// A candidate's score, or none for one that cannot be a target. The score divides by the
    /// unit's current health, shields included, and a hallucination below its maximum health
    /// is dropped.
    pub(super) fn ai_target_score(&self, p: u8, u: Slot, row: usize) -> Option<u32> {
        let unit = &self.units[u];
        let id = unit.unit_id.0;
        let critter = CRITTERS.contains(&id);
        if !(self.player_is_enemy_of_unit(usize::from(p), u) || critter) {
            return None;
        }
        if unit.status_flags & status::INVINCIBLE != 0 || self.invisible_to(u, p) {
            return None;
        }
        let hallucination = unit.status_flags & HALLUCINATION != 0;
        if hallucination && (current_health(unit) as i32) < (max_health(self, unit) as i32) {
            return None;
        }
        if critter && self.campaign(p) {
            return None;
        }
        if matches!(id, 0x23 | 0x24 | 0x3b | 0x61) {
            return Some(0);
        }
        if critter {
            return Some(1);
        }
        let strength = crate::unit::strength::type_strength;
        let mut s = if id == 0x7d {
            self.loaded_count(u) * strength(0, row)
        } else {
            strength(id, row)
        };
        if !hallucination
            && units::SPECIAL_ABILITY_FLAGS[usize::from(id)] & special_ability::SPELLCASTER != 0
        {
            s += u32::from(unit.energy >> 8) / 2;
        }
        match id {
            0x01 if (0x7b..=0x81).contains(&unit.order.0) => s = 1000,
            0x02 => s += u32::from(unit.mine_count) * 100,
            // `transport_used_space`: the passengers' space, 100 a slot.
            0x0b | 0x2a | 0x39 | 0x45 => {
                let used: u32 = (0..8)
                    .map(|i| self.passenger(u, i))
                    .filter(|x| x.is_some())
                    .map(|x| u32::from(units::SPACE_REQUIRED[self.units[x].unit_id.index()]))
                    .sum();
                s += used * 100;
            }
            0x1e => s += s / 4,
            0x22 => s += strength(0, row),
            0x54 => s += 50,
            _ => {}
        }
        let hp = current_health(&self.units[u]).max(1);
        let score = (s << 7) / hp;
        Some(if score == 0 {
            1 + u32::from(self.units[u].status_flags & status::CAN_MOVE != 0)
        } else {
            score
        })
    }

    /// `any_enemy_building_can_path_to_position`, the `groundmap_jump` test: an
    /// active landed building of an enemy that is a flyer's pather or in the point's ground
    /// group. No distance, no path search.
    /// The point is looked up only for a ground pather, as the game does.
    pub(super) fn any_enemy_building_reaches(&mut self, p: u8, at: Point) -> bool {
        let Some(t) = self.world.terrain_arc() else {
            return false;
        };
        let target = table_region(&t, i32::from(at.x), i32::from(at.y));
        let group = |r: u16| t.regions().regions()[usize::from(r)].group;
        let mut past_table = false;
        let found = self.units.walk(self.units.active).any(|u| {
            let unit = &self.units[u];
            !self.removed_or_dying(u)
                && self.player_is_enemy_of_unit(usize::from(p), u)
                && unit.status_flags & status::GROUNDED_BUILDING != 0
                && (unit.pathing_flags & 1 == 0 || {
                    past_table |= target.is_none();
                    group(self.unit_region(u)) == group(target.unwrap_or(0))
                })
        });
        if past_table {
            self.mark_past_region_table();
        }
        found
    }

    /// `find_nearest_enemy_building_to_region`, for `race_jump`: the race of the
    /// owner of the active enemy landed building nearest the centre of the point's region (ties
    /// to the first), or Terran when there is none.
    pub(super) fn nearest_enemy_building_race(&mut self, p: u8, at: Point) -> u8 {
        let r = self.region_at_point(at);
        let c = self.region_centre(r);
        let mut best = (99_999_999i32, None);
        for u in self.units.walk(self.units.active) {
            let unit = &self.units[u];
            if self.removed_or_dying(u)
                || unit.status_flags & status::GROUNDED_BUILDING == 0
                || !self.player_is_enemy_of_unit(usize::from(p), u)
            {
                continue;
            }
            let q = unit.flingy.position;
            let d = approximate_distance(c.x as i32 - q.x as i32, c.y as i32 - q.y as i32);
            if d < best.0 {
                best = (d, Some(u));
            }
        }
        best.1
            .map_or(1, |u| self.players.races[usize::from(self.units[u].player)])
    }

    /// Units in a bunker or transport.
    fn loaded_count(&self, u: Slot) -> u32 {
        (0..8).filter(|&i| self.passenger(u, i).is_some()).count() as u32
    }
}

impl AiRegion {
    /// Whether the region has an air or ground target.
    pub fn has_target(&self) -> bool {
        self.air_target.is_some() || self.ground_target.is_some()
    }
}
