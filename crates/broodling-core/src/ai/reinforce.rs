//! Region states 3 and 7 (`computer-ai.md` 5.5): a region that lost its defence asks a quiet
//! neighbour for help, and the helper, once strong enough or tired of waiting, hands it over
//! with its military. Moving guard units is not built and reports itself.

use super::NONE;
use super::regions::rflag;
use crate::finder::Rect;
use crate::game::Game;
use crate::geom::Point;
use crate::unit::status;

impl Game {
    /// A region's neighbours the reinforcement search walks: the walkable ones of a walkable
    /// region, else all but the ignored ones (`get_pathing_region_available_neighbours`).
    fn reinforcement_neighbours(&self, r: u16, out: &mut [u16; 256]) -> usize {
        let Some(t) = self.world.terrain() else {
            return 0;
        };
        let regions = t.regions();
        let list = if self.walkable_region(r) {
            regions.ground_neighbours(r)
        } else {
            let all = regions.neighbours(r);
            &all[..all.len() - usize::from(regions.ignored_neighbours(r))]
        };
        out[..list.len()].copy_from_slice(list);
        list.len()
    }

    /// `ai_region_is_safe`.
    pub(super) fn ai_region_is_safe(&self, p: u8, r: u16) -> bool {
        let reg = self.ai().region(p, r);
        reg.state != 3 && !reg.has_target() && reg.flags & rflag::UNSAFE == 0
    }

    /// `ai_path_between_regions_is_safe(p, a, b)`: the route between the two
    /// regions' centres crosses no unsafe region between its ends.
    fn ai_path_is_safe(&mut self, p: u8, a: u16, b: u16) -> bool {
        let Some(terrain) = self.world.terrain_arc() else {
            return true;
        };
        let regions = terrain.regions();
        let all = regions.regions();
        if a == b || all[usize::from(a)].group != all[usize::from(b)].group {
            return true;
        }
        let (ca, cb) = (self.region_centre(a), self.region_centre(b));
        let Some(searcher) = self.searcher.as_deref_mut() else {
            return true;
        };
        let Some(route) = searcher.regions.search_between(regions, a, b, ca, cb) else {
            return true;
        };
        let ids = route.as_slice();
        if ids.len() <= 2 {
            return true;
        }
        ids[1..ids.len() - 1]
            .iter()
            .all(|&r| self.ai_region_is_safe(p, r))
    }

    /// State 3 (`step_ai_region_request_reinforcements`): unless a neighbour is
    /// already on its way, the quiet neighbour reachable safely from the newest town with the
    /// second largest tile count (else the largest) is sent to state 7 for it.
    pub(super) fn ai_region_request_reinforcements(&mut self, p: u8, r: u16) {
        self.ai_region_update_strength(p, r);
        self.ai_region_update_target(p, r);
        if !self.ai().region(p, r).has_target() {
            self.ai_region_decay(p, r);
        }
        let mut n = [0u16; 256];
        let len = self.reinforcement_neighbours(r, &mut n);
        let coming = n[..len].iter().any(|&q| {
            let c = self.ai().region(p, q);
            c.state == 7 && c.target_region == r
        });
        if coming {
            return;
        }
        let campaign = self.campaign(p);
        let town = self.ai().town_lists[usize::from(p)];
        let home = (town != NONE).then(|| {
            let pos = self.ai().towns.rec[usize::from(town)].position;
            self.region_at_point(pos)
        });
        let (mut best, mut second) = (None, None);
        let (mut hi, mut lo) = (0u16, 0u16);
        for &q in &n[..len] {
            let c = *self.ai().region(p, q);
            if c.has_target() || !matches!(c.state, 0 | 4 | 5) || (c.state == 0 && campaign) {
                continue;
            }
            if let Some(h) = home
                && !self.ai_path_is_safe(p, h, q)
            {
                continue;
            }
            let t = self
                .world
                .terrain()
                .map_or(0, |x| x.regions().regions()[usize::from(q)].tile_count);
            if t > hi {
                hi = t;
                best = Some(q);
            } else if t > lo {
                lo = t;
                second = Some(q);
            }
        }
        if let Some(q) = second.or(best) {
            self.ai_mut().region_mut(p, q).target_region = r;
            self.change_ai_region_state(p, q, 7);
        }
    }

    /// State 7 (`step_ai_region_send_reinforcements`).
    pub(super) fn ai_region_send_reinforcements(&mut self, p: u8, r: u16) {
        self.ai_region_update_strength(p, r);
        self.ai_region_update_target(p, r);
        if self.ai().region(p, r).flags & rflag::UNSAFE != 0
            && self.ai_region_abandon_if_overwhelmed(p, r)
        {
            return;
        }
        let target = self.ai().region(p, r).target_region;
        let quiet =
            !self.ai().region(p, r).has_target() && !self.ai().region(p, target).has_target();
        if self.ai().region(p, r).defense_priority_add != 50 && quiet {
            self.ai_mut().region_mut(p, r).defense_priority_add = 50;
        }
        if self.ai_region_has_real_target(p, r) {
            self.change_ai_region_state(p, r, 6);
            return;
        }
        let reg = *self.ai().region(p, r);
        if reg.reinforcement_wait < 10 {
            self.ai_mut().region_mut(p, r).reinforcement_wait += 1;
            let t = self.ai().region(p, target);
            if !(reg.local_air_strength >= t.needed_air_strength
                && reg.local_ground_strength >= t.needed_ground_strength)
            {
                return;
            }
        }
        self.change_ai_region_state(p, target, 6);
        if self.ai().region(p, target).detector.is_none() {
            let d = self.ai().region(p, r).detector;
            self.ai_mut().region_mut(p, target).detector = d;
            self.ai_mut().region_mut(p, r).detector = crate::list::Slot::NONE;
        }
        // Its military goes to the target, but for units in a bunker without flag 0x20.
        let campaign = self.campaign(p);
        self.move_region_military((p, r), |g, u| {
            let bunkered = g.units[u].status_flags & status::IN_BUNKER != 0;
            (campaign || !bunkered).then_some((p, target))
        });
        if self.ai().guard_lists[usize::from(p)] != NONE && self.guards_in_region(p, target) {
            self.ai_unbuilt("reassign_guard_ai_unit_to_region");
        }
        self.change_ai_region_state(p, r, 5);
        self.ai_mut().region_mut(p, target).state_timer = 5;
    }

    /// Whether a guard of the player stands, outside a bunker, in the region, among the units
    /// the square of 0x100 around its centre finds.
    fn guards_in_region(&mut self, p: u8, r: u16) -> bool {
        let c = self.region_centre(r);
        let mut found = self.query.take();
        self.finder.border_query(square(c, 0x100), &mut found);
        let hit = found.iter().any(|&u| {
            let x = &self.units[u];
            matches!(x.held.ai, super::UnitAi::Guard(_))
                && x.player == p
                && x.status_flags & status::IN_BUNKER == 0
                && self.unit_region(u) == r
        });
        found.clear();
        self.query.give(found);
        hit
    }

    /// A campaign AI's friendly strength (`accumulate_ai_region_friendly_strength`):
    ///every unit of the player standing in the region, out of a bunker, among
    /// those the square of 0x100 around its centre finds, adds its strengths to both sums.
    pub(super) fn ai_region_friendly_strength(&mut self, p: u8, r: u16) -> (u16, u16) {
        let c = self.region_centre(r);
        let mut found = self.query.take();
        self.finder.border_query(square(c, 0x100), &mut found);
        let (mut air, mut ground) = (0u16, 0u16);
        for &u in found.iter() {
            let x = &self.units[u];
            if x.player == p && x.status_flags & status::IN_BUNKER == 0 && self.unit_region(u) == r
            {
                air = air.wrapping_add(x.strength.0);
                ground = ground.wrapping_add(x.strength.1);
            }
        }
        found.clear();
        self.query.give(found);
        (air, ground)
    }
}

/// The square of half-side `h` around a point, wrapping as the game's i16 arithmetic does.
fn square(c: Point, h: i16) -> Rect {
    Rect::new(
        c.x.wrapping_sub(h),
        c.y.wrapping_sub(h),
        c.x.wrapping_add(h),
        c.y.wrapping_add(h),
    )
}
