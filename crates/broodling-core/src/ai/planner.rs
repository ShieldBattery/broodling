//! The expansion planner (`step_ai_expansion_planner`; `computer-ai-towns.md` 2.12): in
//! each spending turn it serves one player's towns, keeping each town's resource area, mineral,
//! gas and worker limit up to date and sharing its workers between minerals and gas.

use super::{NONE, flag};
use crate::game::Game;
use crate::geom::approximate_distance;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::OrderId;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

const COMPUTER_AI: OrderId = OrderId(0x9c);

impl Game {
    /// The planner's turn for player `p`, which has a town.
    pub(super) fn ai_expansion_turn(&mut self, p: usize) {
        let mut towns = [NONE; super::TOWNS];
        let mut n = 0;
        {
            let ai = self.ai();
            for t in ai.towns.iter(ai.town_lists[p]) {
                towns[n] = t;
                n += 1;
            }
        }
        let (mut capacity, mut gas_towns, mut ready) = (0u32, 0u32, true);
        for &t in &towns[..n] {
            let town = self.ai().towns.rec[usize::from(t)];
            if town
                .gas_buildings
                .iter()
                .any(|&g| matches!(self.gas_state_of(g, town.player), 1 | 3))
            {
                gas_towns += 1;
            }
            if town.inited == 0
                || town.main_building.is_none()
                || self.units[town.main_building].status_flags & status::COMPLETED == 0
            {
                ready = false;
            }
            self.update_ai_town_worker_saturation(t);
            let town = &mut self.ai_mut().towns.rec[usize::from(t)];
            let area = town.resource_area;
            town.in_battle = town.in_battle.saturating_sub(1);
            if area != 0 {
                capacity += self.resource_area_mineral_capacity(area, p);
            }
        }
        if !ready {
            return;
        }
        let multi = n > 1;
        let expand = if capacity != 0 {
            capacity < 16 || (multi && (capacity < 20 || gas_towns < 2))
        } else {
            multi && gas_towns < 2
        };
        // A rich player short of fields expands too: fewer than 24 over its towns' areas.
        let rich = !expand
            && (2000..=4999).contains(&self.players.minerals[p])
            && (1000..=2999).contains(&self.players.gas[p])
            && self.ai().players[p].flags & flag::ARMY_COMPARED != 0
            && self.ai_player_mineral_fields(p) < 24;
        if (expand || rich) && n > 0 {
            self.start_ai_expansion_script_for_town(p, towns[0]);
        }
    }

    /// `start_ai_expansion_script_for_town(p, x, y, town)`: the player's `panic`
    /// script, if one was set, is started for the area `ai_choose_expansion_resource_area`
    /// picks in mode 2 from the town's area. The context it passes has flags 0, so the new
    /// script reads `aiscript.bin` whatever file set the position.
    fn start_ai_expansion_script_for_town(&mut self, p: usize, t: u16) {
        let pos = self.ai().players[p].panic_script_pos;
        if pos == 0 {
            return;
        }
        self.ai_try_expand_from(p, t, pos, 2, false);
    }

    /// `get_resource_area_mineral_worker_capacity(area, p)`: the worker
    /// capacity without the gas.
    fn resource_area_mineral_capacity(&self, area: u8, p: usize) -> u32 {
        let full = self.resource_area_worker_capacity(area, p);
        let geysers = usize::from(area)
            .checked_sub(1)
            .and_then(|i| self.ai().resource_areas.areas.get(i))
            .map_or(0, |a| u32::from(a.geysers));
        full.saturating_sub(3 * geysers)
    }

    /// `update_ai_town_worker_saturation(town)`.
    fn update_ai_town_worker_saturation(&mut self, t: u16) {
        let town = self.ai().towns.rec[usize::from(t)];
        if town.inited == 0 {
            return;
        }
        let p = usize::from(town.player);
        if town.resource_area == 0 || town.resource_units_not_set != 0 {
            let area = if town.resource_area == 0 {
                self.find_nearest_resource_area(p, town.position)
            } else {
                town.resource_area
            };
            let gas = self.find_resource_area_gas_units(area);
            let rec = &mut self.ai_mut().towns.rec[usize::from(t)];
            rec.resource_area = area;
            rec.resource_units_not_set = 0;
            rec.gas_buildings = gas;
            for g in gas.into_iter().filter(|g| g.is_some()) {
                self.mark_ai_resource_region(p as u8, g);
            }
        }
        let area = self.ai().towns.rec[usize::from(t)].resource_area;
        if self.ai().towns.rec[usize::from(t)].mineral.is_none() {
            let m = self.find_resource_area_mineral_field(area);
            self.ai_mut().towns.rec[usize::from(t)].mineral = m;
            if m.is_some() {
                self.mark_ai_resource_region(p as u8, m);
            }
        }
        if area != 0 {
            let cap = self.resource_area_worker_capacity(area, p);
            self.ai_mut().towns.rec[usize::from(t)].worker_limit = cap as u8;
        }
        self.share_town_workers(t);
    }

    /// The region of a town's resource is marked as a town unit's is
    /// (`mark_ai_region_for_town_unit`: state 5, flags 0x41; witnessed by `ai-2906` frame 70).
    fn mark_ai_resource_region(&mut self, p: u8, u: Slot) {
        self.mark_ai_region_for_town_unit(p, u);
    }

    /// `find_nearest_resource_area(player, pos)`: a melee AI measures from its
    /// start location over areas 1 to 8; ties to the later area.
    fn find_nearest_resource_area(&self, p: usize, pos: crate::geom::Point) -> u8 {
        let campaign = self.ai().players[p].flags & flag::CAMPAIGN != 0;
        let from = if campaign {
            pos
        } else {
            self.start_locations[p]
        };
        let areas = &self.ai().resource_areas.areas;
        let last = if campaign {
            areas.len()
        } else {
            areas.len().min(8)
        };
        let mut best = (i32::MAX, 0u8);
        for (i, a) in areas[..last].iter().enumerate() {
            let d = approximate_distance(
                i32::from(a.center.x) - i32::from(from.x),
                i32::from(a.center.y) - i32::from(from.y),
            );
            if d <= best.0 {
                best = (d, (i + 1) as u8);
            }
        }
        best.1
    }

    /// `find_resource_area_gas_units(area)`: the area's non-mineral resources in
    /// active-list order, a fourth and later replacing the third, then ordered by distance from
    /// the area's center (ties keep the order).
    fn find_resource_area_gas_units(&self, area: u8) -> [Slot; 3] {
        let mut g = [Slot::NONE; 3];
        for u in self.units.walk(self.units.active) {
            let r = &self.units[u];
            if self.removed_or_dying(u)
                || units::SPECIAL_ABILITY_FLAGS[r.unit_id.index()]
                    & special_ability::RESOURCE_CONTAINER
                    == 0
                || crate::command::is_mineral_field(r.unit_id.0)
                || r.resource.resource_area != area
            {
                continue;
            }
            if g[0].is_none() {
                g[0] = u;
            } else if g[1].is_some() {
                g[2] = u;
            } else {
                g[1] = u;
            }
        }
        let c = usize::from(area)
            .checked_sub(1)
            .and_then(|i| self.ai().resource_areas.areas.get(i))
            .map_or(crate::geom::Point::default(), |a| a.center);
        let dist = |u: Slot| {
            if u.is_none() {
                return 99_999_999;
            }
            let q = self.units[u].flingy.position;
            approximate_distance(
                i32::from(c.x) - i32::from(q.x),
                i32::from(c.y) - i32::from(q.y),
            )
        };
        let mut d = g.map(dist);
        if d[0] > d[1] {
            g.swap(0, 1);
            d.swap(0, 1);
        }
        if d[1] > d[2] {
            d[1] = d[2];
            g.swap(1, 2);
        }
        if d[0] > d[1] {
            g.swap(0, 1);
        }
        g
    }

    /// `find_resource_area_mineral_field(area)`: the first live mineral field of
    /// the area in the active list.
    fn find_resource_area_mineral_field(&self, area: u8) -> Slot {
        self.units
            .walk(self.units.active)
            .find(|&u| {
                let r = &self.units[u];
                !self.removed_or_dying(u)
                    && crate::command::is_mineral_field(r.unit_id.0)
                    && r.resource.resource_area == area
            })
            .unwrap_or(Slot::NONE)
    }

    /// The saturation's worker sharing: each worker's resource kind for its next visit, and
    /// the reset of a worker not seen for a minute.
    fn share_town_workers(&mut self, t: u16) {
        let town = self.ai().towns.rec[usize::from(t)];
        let p = usize::from(town.player);
        let (mut pref, mut fallback) = (2u8, 1u8);
        let usable = |g: &Self, s: u8| {
            town.gas_buildings
                .iter()
                .any(|&x| g.gas_state_of(x, town.player) == s)
        };
        if usable(self, 3) || usable(self, 2) {
            if town.mineral.is_none() {
                fallback = 2;
            }
        } else {
            pref = 1;
        }
        let (gas_percent, _) = self.ai_spending_percentages(p);
        let mut budget = u32::from(town.worker_count) * gas_percent / 100;
        let geysers = usize::from(town.resource_area)
            .checked_sub(1)
            .and_then(|i| self.ai().resource_areas.areas.get(i))
            .map_or(0, |a| u32::from(a.geysers));
        if budget > 4 * geysers {
            budget = 4 * geysers;
        } else if self.players.gas[p] < 800 {
            let completed = self.ai_race(p).map_or(0, |r| {
                self.players.completed.by_type[usize::from(super::towns::WORKER_TYPE[r])][p]
            });
            let floor = match completed {
                20.. => 4,
                15.. => 3,
                10.. => 2,
                5.. => 1,
                _ => 0,
            };
            budget = budget.max(floor);
        }
        let now = self.triggers.elapsed_seconds;
        let mut run = 0;
        let mut w = town.workers;
        while w != NONE {
            let next = self.ai().workers.next[usize::from(w)];
            let u = self.ai().workers.rec[usize::from(w)].parent;
            let r = &self.units[u];
            let busy =
                matches!(r.order.0, 0x21 | 0x60 | 0x1a) || r.status_flags & status::LOADED != 0;
            if busy {
                self.ai_mut().workers.rec[usize::from(w)].last_update = now;
            } else if now.wrapping_sub(self.ai().workers.rec[usize::from(w)].last_update) >= 60 {
                self.issue_immediate_order_without_target(u, COMPUTER_AI);
                let rec = &mut self.ai_mut().workers.rec[usize::from(w)];
                rec.wait_timer = 10;
                rec.reassign_count = rec.reassign_count.wrapping_add(1);
                rec.last_update = now;
                let wt = self.ai().workers.rec[usize::from(w)].town;
                self.ai_town_transfer_workers(wt, 1);
            }
            let target = if budget != 0 { pref } else { fallback };
            budget = budget.saturating_sub(1);
            self.ai_mut().workers.rec[usize::from(w)].target_resource = target;
            if target != 1 {
                run += 1;
                if run == 4 {
                    run = 0;
                    let bump = |v: u8| if v + 1 > 4 { 2 } else { v + 1 };
                    if pref == target {
                        pref = bump(pref);
                    }
                    if fallback == target {
                        fallback = bump(fallback);
                    }
                }
            }
            w = next;
        }
    }
}
