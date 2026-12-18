//! Spending (`computer-ai-towns.md` 2): a player's spending turn, which empties its heap of
//! requests and refills it from its towns, what it can afford, and how a worker acts on the top
//! request between turns (a producer's turn is in `producers.rs`). Nothing here draws.

use super::towns::{GAS_BUILDING, TOWN_HALL, WORKER_TYPE};
use super::{Context, NONE, UnitAi, flag};
use crate::game::Game;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::{OrderId, UnitId};

/// The supply unit of each race.
const SUPPLY: [u16; 3] = [0x2a, 0x6d, 0x9c];
const PYLON: u16 = 0x9c;

impl Game {
    /// The rest of `ai_spend_money` for a started computer `p`.
    pub(super) fn ai_spend_turn(&mut self, p: usize) {
        let (minerals, gas) = (self.players.minerals[p], self.players.gas[p]);
        let a = &mut self.ai_mut().players[p];
        a.placement_failed = a.placement_failed.saturating_sub(1);
        for c in &mut a.cooldowns {
            *c = c.saturating_sub(1);
        }
        a.flags |= flag::SPENT;
        a.mineral_need = 0;
        a.gas_need = 0;
        a.supply_need = 0;
        a.request_count = 0;
        a.minerals_available = minerals;
        a.gas_available = gas;
        self.subtract_committed_resources(p);
        let supply = self.ai_supply_available(p);
        let a = &mut self.ai_mut().players[p];
        a.supply_available = supply;
        a.defense_priority_base = 9;
        self.step_guard_ai(p);
        if self.triggers.elapsed_seconds >= 10 {
            self.ai_train_military(p);
        }
        self.step_ai_towns(p);
    }

    /// `subtract_ai_committed_resources`: what workers on their way to place a
    /// building will spend is not available.
    fn subtract_committed_resources(&mut self, p: usize) {
        let ai = self.ai();
        let mut owed = (0u32, 0u32);
        for t in ai.towns.iter(ai.town_lists[p]) {
            for w in ai.workers.iter(ai.towns.rec[usize::from(t)].workers) {
                let u = &self.units[ai.workers.rec[usize::from(w)].parent];
                if !matches!(u.order.0, 0x19 | 0x1a | 0x1e | 0x1f | 0x46) {
                    continue;
                }
                let id = UnitId(u.build_queue[usize::from(u.current_build_slot) % 5]);
                if id.0 < 228 {
                    if self.check_unit_resources_and_supply(p as u8, id, true) {
                        owed.0 = owed
                            .0
                            .wrapping_add(u32::from(self.unit_minerals(id.index())));
                        owed.1 = owed.1.wrapping_add(u32::from(self.unit_gas(id.index())));
                    }
                } else if let Some(gas) = self.none_unit_cost(p as u8) {
                    // Nothing queued (a Probe still in 0x1F after its warp).
                    owed.1 = owed.1.wrapping_add(gas);
                }
            }
        }
        let a = &mut self.ai_mut().players[p];
        a.minerals_available = a.minerals_available.wrapping_sub(owed.0);
        a.gas_available = a.gas_available.wrapping_sub(owed.1);
    }

    /// `get_player_unit_type_supply_available` for the race's worker, in half supply; under Food
    /// for Thought the maximum stands for what is provided (`cheats.md` 2).
    fn ai_supply_available(&self, p: usize) -> u32 {
        let Some(r) = self.ai_race(p) else {
            return 0;
        };
        let pl = &self.players;
        let provided = if self.cheat(crate::cheats::bit::FOOD_FOR_THOUGHT) {
            pl.supply_max[r][p]
        } else {
            pl.completed.supply[r][p].min(pl.supply_max[r][p])
        };
        (provided as u32).wrapping_sub(pl.all.supply[r][p] as u32)
    }

    /// `step_ai_towns`: each town, newest first, cancels what its producers
    /// queued behind their current item, then turns its request list into heap requests and
    /// asks for gas; the oldest town keeps up the supply.
    fn step_ai_towns(&mut self, p: usize) {
        self.ai_mut().players[p].flags |= flag::UPGRADES_DONE;
        let mut towns = [NONE; super::TOWNS];
        let n = {
            let ai = self.ai();
            let mut n = 0;
            for t in ai.towns.iter(ai.town_lists[p]) {
                towns[n] = t;
                n += 1;
            }
            n
        };
        let mut over = false;
        // How far a campaign AI's upgrade and tech requests have stepped down, over all towns.
        let mut step = 0;
        for &t in &towns[..n] {
            self.cancel_town_queues(t);
            let town = self.ai().towns.rec[usize::from(t)];
            if town.workers != NONE {
                over |= town.worker_count > town.worker_limit;
            } else {
                let m = town.main_building;
                let hatching = m.is_some()
                    && self.units[m].unit_id.0 == 0x83
                    && self.units[m].status_flags & status::COMPLETED == 0;
                if !hatching {
                    self.ai_town_transfer_workers(t, 1);
                }
            }
            self.ai_town_requests(p, t, &mut step);
            self.ai_town_gas(p, t);
        }
        if over {
            for &t in &towns[..n] {
                let town = self.ai().towns.rec[usize::from(t)];
                let m = town.main_building;
                if m.is_some()
                    && self.units[m].status_flags & status::COMPLETED != 0
                    && town.worker_count < town.worker_limit
                {
                    self.ai_town_transfer_workers(t, 1);
                }
            }
        }
        if let Some(&last) = towns[..n].last() {
            self.ai_maintain_supply(p, last);
            self.ai_town_defenses(p, last);
        }
    }

    /// Step (a): every producer of the town owned by its player drops queue slots 1 to 4.
    fn cancel_town_queues(&mut self, t: u16) {
        let player = self.ai().towns.rec[usize::from(t)].player;
        let mut b = self.ai().towns.rec[usize::from(t)].buildings;
        while b != NONE {
            let u = self.ai().buildings.rec[usize::from(b)].parent;
            b = self.ai().buildings.next[usize::from(b)];
            if self.units[u].player == player {
                for k in 1..=4 {
                    self.cancel_queued_unit(u, k);
                }
            }
        }
    }

    /// Step (c): each entry up to the first empty one asks for what the town lacks of it.
    /// `step` is how far a campaign AI's upgrade and tech priorities have come down this turn.
    fn ai_town_requests(&mut self, p: usize, t: u16, step: &mut u32) {
        if self.ai().towns.rec[usize::from(t)].requests[0].flags_and_count < 8 {
            return;
        }
        let counts = self.town_unit_counts(t);
        for i in 0..super::TOWN_REQUESTS {
            let town = self.ai().towns.rec[usize::from(t)];
            let e = town.requests[i];
            if e.flags_and_count < 8 {
                break;
            }
            let count = u32::from(e.flags_and_count >> 3);
            // The byte's bits 1 and 2: 0 a unit, 1 an upgrade, 2 (or 3) a tech.
            let kind = (e.flags_and_count >> 1) & 3;
            let have = match kind {
                1 => self.ai_upgrade_have(town.player, e.id as u8),
                2 | 3 => self.ai_tech_have(town.player, e.id as u8),
                _ if e.flags_and_count & 1 != 0 => {
                    self.players.all.by_type[usize::from(e.id)][p].max(0) as u32
                }
                _ => {
                    let n = counts
                        .get(e.id)
                        .unwrap_or_else(|| self.ai_town_unit_count(t, e.id, false));
                    debug_assert_eq!(n, self.ai_town_unit_count(t, e.id, false));
                    n
                }
            };
            if kind == 0 && town.in_battle != 0 {
                continue;
            }
            // The worker cap compares the id whatever the kind: a Terran's upgrade or tech 7 and
            // a Zerg's 0x29 are capped too.
            let worker = self.ai_race(p).map_or(WORKER_TYPE[2], |r| WORKER_TYPE[r]);
            let mut need = count;
            if e.id == worker {
                need = need.min(u32::from(town.worker_limit));
            }
            let campaign = self.ai().players[p].flags & flag::CAMPAIGN != 0;
            let hall = self.ai_race(p).is_some_and(|r| TOWN_HALL[r] == e.id);
            for _ in have..need {
                let mut prio = e.priority;
                if matches!(kind, 1 | 2) && campaign {
                    // Each such request a step lower, floored at 0; `wait_upgrades` then waits.
                    let lower = u32::from(prio).checked_sub(*step);
                    self.ai_mut().players[p].flags &= !flag::UPGRADES_DONE;
                    if lower.is_some() {
                        *step += 1;
                    }
                    prio = lower.unwrap_or(0) as u8;
                }
                if !campaign && kind == 0 && hall && self.players.minerals[p] < 600 {
                    prio = 0x96;
                }
                self.enqueue_town_request(p, t, kind, e.id, prio);
            }
        }
    }

    /// Step (d): a town with workers asks for its gas building once gas is wanted.
    fn ai_town_gas(&mut self, p: usize, t: u16) {
        let town = self.ai().towns.rec[usize::from(t)];
        let Some(r) = self.ai_race(p) else {
            return;
        };
        let gas_building = GAS_BUILDING[r];
        if !(town.worker_count > 1
            || (town.worker_count == 1 && town.main_building.is_some() && gas_building == 0x95))
        {
            return;
        }
        let (gas_percent, _) = self.ai_spending_percentages(p);
        if gas_percent == 0 && town.mineral.is_some() {
            return;
        }
        let usable = town
            .gas_buildings
            .iter()
            .any(|&g| self.gas_state_of(g, town.player) == 3);
        let geyser = town
            .gas_buildings
            .iter()
            .any(|&g| self.gas_state_of(g, town.player) == 1);
        if !usable {
            if geyser {
                self.enqueue_town_unit_request(p, t, gas_building, 0x5a);
            }
        } else if geyser
            && (town.worker_count >= town.worker_limit || town.worker_count >= 15)
            && self.players.minerals[p] >= 500
        {
            self.enqueue_town_unit_request(p, t, gas_building, 0x50);
        }
    }

    /// The spending percentages: (gas, minerals), each a byte. Needs whose sum
    /// wraps to 0 are `NonStock` and take (0, 100).
    pub(super) fn ai_spending_percentages(&mut self, p: usize) -> (u32, u32) {
        let a = &self.ai().players[p];
        if a.gas_need == 0 {
            return (0, 100);
        }
        if a.mineral_need == 0 {
            return (100, 0);
        }
        let dm = a.mineral_need.wrapping_sub(self.players.minerals[p]) as i32;
        let dg = a.gas_need.wrapping_sub(self.players.gas[p]) as i32;
        if dm > 0 && dg <= 0 {
            return (0, 100);
        }
        if dm <= 0 && dg > 0 {
            return (100, 0);
        }
        let Some(g) = a
            .gas_need
            .wrapping_mul(100)
            .checked_div(a.mineral_need.wrapping_add(a.gas_need))
        else {
            let why = "AI resource needs whose sum wraps to 0";
            self.mark_inexact(crate::game::Inexact::NonStock(why));
            return (0, 100);
        };
        let g = g as u8;
        (u32::from(g), u32::from(100u8.wrapping_sub(g)))
    }

    /// `ai_maintain_supply(town)`: a supply unit is asked for when free supply
    /// runs low (or, under `farms_notiming`, out), sized to cover what is used and 13 more.
    fn ai_maintain_supply(&mut self, p: usize, t: u16) {
        let Some(r) = self.ai_race(p) else {
            return;
        };
        let ty = SUPPLY[r];
        // Signed: an AI over its supply (a map's units) is short of it.
        let avail = self.ai_supply_available(p) as i32;
        let held = |g: &Self| -> u32 {
            let ai = g.ai();
            ai.towns
                .iter(ai.town_lists[p])
                .map(|x| g.ai_town_unit_count(x, ty, false))
                .sum()
        };
        // A disabled unit standing safe (unpowered, most likely) asks for one more than the
        // towns hold, whatever the supply.
        let disabled = self.ai_has_disabled_unit_in_safe_region(p);
        let want = if disabled {
            held(self)
        } else if avail < 13 {
            let used = self.players.all.supply[r][p] as u32;
            let hall = u32::from(units::SUPPLY_PROVIDED[usize::from(TOWN_HALL[r])]);
            if used.wrapping_add(13) <= hall {
                return;
            }
            let per = u32::from(units::SUPPLY_PROVIDED[usize::from(ty)]).max(1);
            used.wrapping_add(13).wrapping_sub(hall) / per
        } else {
            return;
        };
        if avail != 0 && self.ai().players[p].flags & flag::FARMS_NOTIMING != 0 && !disabled {
            return;
        }
        if want.wrapping_add(1) > held(self) {
            let prio = if avail <= 8 { 0x8c } else { 0x78 };
            self.enqueue_town_unit_request(p, t, ty, prio);
        }
    }

    /// `ai_has_disabled_unit_in_safe_region`.
    fn ai_has_disabled_unit_in_safe_region(&self, p: usize) -> bool {
        let pl = &self.players;
        if pl.all.by_type[usize::from(PYLON)][p] > pl.completed.by_type[usize::from(PYLON)][p] {
            return false;
        }
        self.units.player_units(p as u8).any(|u| {
            !self.removed_or_dying(u) && self.units[u].status_flags & status::DISABLED != 0 && {
                let reg = self.ai().region(p as u8, self.unit_region(u));
                reg.state != 3 && !reg.has_target() && reg.flags & 0x20 == 0
            }
        })
    }

    /// `ai_can_afford_unit_request(p, id)`: the player's resources and supply,
    /// then this turn's budget against the same cost, a Lurker's supply less its Hydralisk's.
    pub(super) fn ai_can_afford(&self, p: usize, id: UnitId) -> bool {
        if !self.check_unit_resources_and_supply(p as u8, id, true) {
            return false;
        }
        let i = id.index();
        let s = crate::production::supply_cost(id) as u32;
        let a = &self.ai().players[p];
        a.minerals_available >= u32::from(self.unit_minerals(i))
            && a.gas_available >= u32::from(self.unit_gas(i))
            && a.supply_available >= s
    }

    /// `unit_matches_requested_race(unit, id)`: a mismatch leaves requirement
    /// error 0x19.
    pub(super) fn unit_matches_race(&mut self, u: Slot, id: u16) -> bool {
        let g = units::STAR_EDIT_GROUP_FLAGS;
        let want = g[usize::from(id)];
        let have = g[self.units[u].unit_id.index()];
        let race = if want & 2 != 0 {
            2
        } else if want & 1 != 0 {
            1
        } else {
            4
        };
        if have & race == 0 {
            self.requirement_error = 0x19;
            return false;
        }
        true
    }

    /// `ai_worker_try_start_town_building(town, worker)`: a worker takes the top
    /// request when it is a building for its town (any town's for a Supply Depot), places it
    /// and goes to build it.
    pub(super) fn ai_worker_try_start_town_building(&mut self, t: u16, w: Slot) -> bool {
        let p = usize::from(self.units[w].player);
        let Some(top) = self.top_request(p) else {
            return false;
        };
        if top.kind != 3 || (top.context != Context::Town(t) && top.id != 0x6d) {
            return false;
        }
        let UnitAi::Worker(wa) = self.unit_ai(w) else {
            return false;
        };
        if self.ai().workers.rec[usize::from(wa)].reassign_count >= 3 {
            return false;
        }
        let id = UnitId(top.id);
        if !self.unit_matches_race(w, top.id)
            || !self.check_unit_requirements(id, p as u8, w)
            || !self.ai_can_afford(p, id)
        {
            return false;
        }
        let town = self.ai().towns.rec[usize::from(t)];
        let race_gas = self.ai_race(p).map(|r| GAS_BUILDING[r]);
        let out = if Some(top.id) == race_gas {
            let geyser = town
                .gas_buildings
                .iter()
                .copied()
                .find(|&g| self.gas_state_of(g, town.player) == 1);
            match geyser {
                Some(g) => Some(self.units[g].flingy.position),
                None => return false,
            }
        } else if matches!(top.id, 0x7c | 0x7d) {
            self.ai_place_town_defense(w, id, town.position)
        } else {
            let center = if top.id == 0x83 && town.main_building.is_some() {
                match self.resource_area_town_hall_position(town.resource_area) {
                    Some(c) => c,
                    None => {
                        self.ai_unbuilt("a town hall position without a resource area");
                        return false;
                    }
                }
            } else {
                town.position
            };
            if matches!(top.id, 0x8f | 0xa2) {
                let r = self.region_at_point(center);
                self.ai_calculate_chokes_for_placement(p as u8, r, 4);
            }
            self.ai_place_building_near(w, id, center, true, 0x40)
        };
        let Some(out) = out else {
            // `discard_ai_worker_building_request`: its retry,
            // `ai_try_progress_spending_request`, does nothing for a worker.
            self.finish_request(p, false);
            return false;
        };
        self.finish_request(p, true);
        let order = match self.units[w].unit_id.0 {
            0x07 => 0x1e,
            0x29 => 0x19,
            0x40 => 0x1f,
            _ => return false,
        };
        let target = crate::flingy::Target {
            pos: out,
            unit: Slot::NONE,
        };
        self.issue_immediate_order(w, OrderId(order), target, crate::orders::NO_FOW);
        self.clear_build_queue(w);
        self.prepare_build_unit(w, id);
        true
    }

    /// `get_ai_gas_resource_state` for a town of `player`: 0 none, 1 a geyser, 3
    /// the race's gas building with gas left, 2 one run dry.
    pub(super) fn gas_state_of(&self, g: Slot, player: u8) -> u8 {
        if g.is_none() || self.removed_or_dying(g) {
            return 0;
        }
        let r = &self.units[g];
        if r.unit_id.0 == 0xbc {
            return 1;
        }
        let race = usize::from(self.players.races[usize::from(player)]);
        if GAS_BUILDING.get(race) == Some(&r.unit_id.0) {
            return if r.resource.amount != 0 { 3 } else { 2 };
        }
        0
    }

    /// `copy_extended_build_queue_slot(unit, dest, src)`, as a canceled queue
    /// closes up.
    pub(crate) fn copy_extended_build_queue_slot(&mut self, u: Slot, dest: usize, src: usize) {
        if let UnitAi::Building(b) = self.unit_ai(u) {
            let rec = &mut self.ai_mut().buildings.rec[usize::from(b)];
            rec.queue_kind[dest % 5] = rec.queue_kind[src % 5];
            rec.queue_context[dest % 5] = rec.queue_context[src % 5];
        }
    }
}
