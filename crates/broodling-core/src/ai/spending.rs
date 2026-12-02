//! Spending (`computer-ai.md` 4.3): a player's spending turn, which empties its heap of
//! requests and refills it from its towns, and how its units act on the top request between
//! turns. Nothing here draws.

use super::towns::{GAS_BUILDING, TOWN_HALL, WORKER_TYPE};
use super::{Context, NONE, UnitAi, flag};
use crate::game::Game;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::{OrderId, UnitId};

/// units.dat special flags.
const TWO_PER_EGG: u32 = 0x400;
/// Requirement errors that discard a request (`handle_failed_ai_spending_request`).
const DISCARDING_ERRORS: u32 = 0xa0_2184;
/// The supply unit of each race.
const SUPPLY: [u16; 3] = [0x2a, 0x6d, 0x9c];
const LARVA: u16 = 0x23;
const PYLON: u16 = 0x9c;
/// The gas an AI worker's build order with nothing queued counts as committed.
const EMPTY_SLOT_GAS: u32 = 360;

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
                } else if self.players.gas[p] >= EMPTY_SLOT_GAS {
                    // Nothing queued (a Probe still in 0x1F after its warp): 360 gas, once the
                    // player holds that much (`aud-22-f18440`). Its supply test is assumed to
                    // pass.
                    owed.1 = owed.1.wrapping_add(EMPTY_SLOT_GAS);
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
            self.ai_town_defences(p, last);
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
                _ => self.ai_town_unit_count(t, e.id, false),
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

    /// The spending percentages: (gas, minerals).
    pub(super) fn ai_spending_percentages(&self, p: usize) -> (u32, u32) {
        let a = &self.ai().players[p];
        if a.gas_need == 0 {
            return (0, 100);
        }
        if a.mineral_need == 0 {
            return (100, 0);
        }
        let dm = a.mineral_need as i32 - self.players.minerals[p] as i32;
        let dg = a.gas_need as i32 - self.players.gas[p] as i32;
        if dm > 0 && dg <= 0 {
            return (0, 100);
        }
        if dm <= 0 && dg > 0 {
            return (100, 0);
        }
        let g = a.gas_need.wrapping_mul(100) / a.mineral_need.wrapping_add(a.gas_need);
        (g, 100 - g)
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
    /// then this turn's budget.
    pub(super) fn ai_can_afford(&self, p: usize, id: UnitId) -> bool {
        if !self.check_unit_resources_and_supply(p as u8, id, true) {
            return false;
        }
        let i = id.index();
        let mut s = units::SUPPLY_REQUIRED[i];
        if units::SPECIAL_ABILITY_FLAGS[i] & TWO_PER_EGG != 0 {
            s = s.wrapping_mul(2);
        }
        let a = &self.ai().players[p];
        a.minerals_available >= u32::from(self.unit_minerals(i))
            && a.gas_available >= u32::from(self.unit_gas(i))
            && a.supply_available >= u32::from(s)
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

    /// What a building's AI does with the top request (`ai_try_progress_spending_request`
    /// after its unit-type branches): true to wait 45 frames, false 3. A started
    /// building morph (kind 3) or Observer (8), anything of kinds 4 to 7 and an empty heap that
    /// asks for nothing return true; a discard's retry is not this call's result.
    pub(super) fn ai_progress_request(&mut self, u: Slot) -> bool {
        let p = usize::from(self.units[u].player);
        let town = match self.unit_ai(u) {
            UnitAi::Building(b) => self.ai().buildings.rec[usize::from(b)].town,
            _ => return true,
        };
        // A rich player's idle producer asks for its pending or default unit first, at
        // priority 160; a request so made is tried without the discard's retry.
        let suppress = self.players.minerals[p] as i32 > 1500
            && self.players.gas[p] as i32 > 1500
            && !self.has_active_or_queued_construction(u)
            && self.ai_request_for_idle_producer(p, u, 0xa0);
        let Some(top) = self.top_request(p) else {
            if self.ai_request_for_idle_producer(p, u, 0x32) {
                return self.ai_try_start_unit_request(p, u, true);
            }
            return true;
        };
        let id = UnitId(top.id);
        match top.kind {
            1 | 2 => self.ai_try_start_unit_request(p, u, suppress),
            3 => {
                if !self.ai_can_afford(p, id) {
                    return false;
                }
                if top.id == 0x2a {
                    if self.units[u].unit_id.0 == LARVA
                        && self.prepare_ai_build_unit(u, id, 3, Context::Town(town))
                    {
                        self.issue_immediate_order_without_target(u, OrderId(0x2a));
                        self.finish_request(p, true);
                    }
                    return false;
                }
                if !matches!(top.id, 0x84 | 0x85 | 0x89 | 0x90 | 0x92)
                    || top.context != Context::Town(town)
                {
                    return false;
                }
                if !self.unit_matches_race(u, top.id)
                    || !self.check_unit_requirements(id, p as u8, u)
                {
                    self.handle_failed_request(p, u);
                    return false;
                }
                if !self.prepare_build_unit(u, id) {
                    return false;
                }
                self.issue_immediate_order_without_target(u, OrderId(0x2b));
                self.finish_request(p, true);
                true
            }
            4 => {
                if top.context != Context::Town(town)
                    || !self.unit_matches_race(u, top.id)
                    || !self.check_unit_requirements(id, p as u8, u)
                    || !self.ai_can_afford(p, id)
                {
                    return true;
                }
                if self.ai_unit_limit_reached(p, top.id) {
                    self.finish_request(p, false);
                    return true;
                }
                if self.prepare_build_unit(u, id) {
                    if self.units[u].unit_id.0 == LARVA {
                        self.issue_immediate_order_without_target(u, OrderId(0x2a));
                    } else {
                        self.set_secondary_order(u, OrderId(0x26));
                    }
                    self.finish_request(p, true);
                }
                true
            }
            5 | 6 => {
                self.ai_progress_research(p, u, top);
                true
            }
            7 => {
                self.ai_progress_addon(p, u, town, top);
                true
            }
            8 => self.ai_progress_observer(p, u, top),
            _ => true,
        }
    }

    /// The discard test of a failed request (`handle_failed_ai_spending_request(p, unit, false,
    /// false)` (unnamed) and its inlined copy): the requirement error code the
    /// game last left, even when the failure was a race mismatch, discards the request on a
    /// discarding code; the producer then tries the next one, whose result is dropped.
    pub(super) fn handle_failed_request(&mut self, p: usize, u: Slot) {
        if self.requirement_discards() {
            self.finish_request(p, false);
            self.ai_progress_request(u);
        }
    }

    /// Whether the last requirement error code is one that discards a request.
    fn requirement_discards(&self) -> bool {
        let e = u32::from(self.requirement_error);
        e <= 23 && DISCARDING_ERRORS >> e & 1 != 0
    }

    /// `prepare_ai_build_unit(unit, id, kind, context)`: `prepare_build_unit` and
    /// what the slot was queued for.
    pub(super) fn prepare_ai_build_unit(
        &mut self,
        u: Slot,
        id: UnitId,
        kind: u8,
        context: Context,
    ) -> bool {
        let cur = usize::from(self.units[u].current_build_slot);
        let slot = (0..5)
            .map(|k| (cur + k) % 5)
            .find(|&s| self.units[u].build_queue[s] == 0xe4);
        if !self.prepare_build_unit(u, id) {
            return false;
        }
        if let (Some(s), UnitAi::Building(b)) = (slot, self.unit_ai(u)) {
            let rec = &mut self.ai_mut().buildings.rec[usize::from(b)];
            rec.queue_kind[s] = kind;
            rec.queue_context[s] = context;
        }
        true
    }

    /// `ai_request_unit_for_idle_producer(p, producer, priority)`: a pending
    /// `train` unit is asked for. Whether the heap then holds a request; trying it is the
    /// caller's.
    fn ai_request_for_idle_producer(&mut self, p: usize, u: Slot, priority: u8) -> bool {
        if self.ai_assignment_blocked(u) || self.units[u].secondary_order.0 != 0x17 {
            return false;
        }
        let pending = self.ai().players[p].train_unit_id;
        if pending == 0 {
            let a = &self.ai().players[p];
            if self.players.minerals[p] as i32 >= 600
                && self.players.gas[p] as i32 >= 300
                && a.flags & flag::DEFAULT_BUILD_OFF == 0
            {
                return self.ai_request_default_army(p, u, priority);
            }
            return false;
        }
        self.ai_mut().players[p].train_unit_id = 0;
        let id = pending - 1;
        // A guard waiting for this type is brought forward and the producer makes its army.
        if self.expedite_unassigned_guards(p, id) {
            return self.ai_request_default_army(p, u, priority);
        }
        if id == 0xe4 {
            return false;
        }
        let ctx = Context::Region(p as u8, self.unit_region(u));
        self.ai_request_unit(p, ctx, id, priority, true, true);
        self.top_request(p).is_some()
    }

    /// The default army of `ai_request_unit_for_idle_producer`: by producer, the first unit
    /// it may make (requirements met and under the defined maximum, or only under the
    /// maximum where noted), asked for without bypassing the army comparison.
    fn ai_request_default_army(&mut self, p: usize, u: Slot, priority: u8) -> bool {
        // Each choice: (unit, whether only its maximum is tested).
        let (first, second) = match self.units[u].unit_id.0 {
            LARVA => ((0x26, false), Some((0x2b, false))),
            0x6f => ((0x00, true), Some((0x01, false))),
            0x71 => ((0x03, false), Some((0x05, false))),
            0x72 => ((0x08, true), Some((0x0c, false))),
            0x9b => ((0x53, false), None),
            0xa0 => ((0x42, false), Some((0x41, true))),
            0xa7 => ((0x46, true), Some((0x48, false))),
            _ => return false,
        };
        // `ai_unit_request_is_blocked`, or the maximum alone.
        let blocked = |g: &mut Self, (id, limit_only): (u16, bool)| {
            (!limit_only && !g.check_unit_requirements(UnitId(id), p as u8, u))
                || g.ai_unit_limit_reached(p, id)
        };
        let id = if !blocked(self, first) {
            first.0
        } else if let Some(s) = second
            && !blocked(self, s)
        {
            s.0
        } else {
            return false;
        };
        let ctx = Context::Region(self.units[u].player, self.unit_region(u));
        self.ai_request_unit(p, ctx, id, priority, true, false);
        self.top_request(p).is_some()
    }

    /// `ai_try_start_unit_spending_request(p, producer, suppress)` for a military
    /// or guard request: true only when it starts the unit. A race mismatch takes the failed
    /// requirement path; an unaffordable request is discarded unless the AI is a campaign one.
    fn ai_try_start_unit_request(&mut self, p: usize, u: Slot, suppress: bool) -> bool {
        let Some(top) = self.top_request(p) else {
            return false;
        };
        let id = UnitId(top.id);
        if matches!(top.id, 0x3f | 0x44) {
            self.ai_start_meld(p, top.id);
            return false;
        }
        // A Guardian, Devourer or Lurker morphs from a Mutalisk or Hydralisk of the player's.
        let m = match top.id {
            0x2c | 0x3e => self.find_ai_unit_for_morph(p as u8, 0x2b),
            0x67 => self.find_ai_unit_for_morph(p as u8, 0x26),
            _ => Some(u),
        };
        let Some(m) = m else {
            self.finish_request(p, false);
            return false;
        };
        if !self.unit_matches_race(m, top.id) || !self.check_unit_requirements(id, p as u8, m) {
            if self.requirement_discards() {
                self.discard_and_retry(p, u, suppress);
            }
            return false;
        }
        if !self.ai_can_afford(p, id) {
            if self.ai().players[p].flags & flag::CAMPAIGN == 0 {
                self.discard_and_retry(p, u, suppress);
            }
            return false;
        }
        if self.ai_unit_limit_reached(p, top.id) {
            self.finish_request(p, false);
            return false;
        }
        if m == u {
            if !self.prepare_ai_build_unit(u, id, top.kind, top.context) {
                return false;
            }
        } else {
            // The morpher leaves its AI and takes the request's own at once.
            if !self.prepare_build_unit(m, id) {
                return false;
            }
            self.ai_remove_unit(m, false);
            match (top.kind, top.context) {
                (2, Context::Guard(g)) => self.attach_guard_ai_to_unit(g, m),
                (_, Context::Region(rp, r)) => self.add_military_ai((rp, r), m, true),
                _ => self.ai_unbuilt("a morph request without a region"),
            }
        }
        self.finish_request(p, true);
        if matches!(self.units[m].unit_id.0, LARVA | 0x2b | 0x26) {
            self.issue_immediate_order_without_target(m, OrderId(0x2a));
        } else {
            self.set_secondary_order(m, OrderId(0x26));
        }
        true
    }

    /// `find_ai_mutalisk_for_morph` and `find_ai_hydralisk_for_morph`:
    ///the first of the player's units of the type, alive, unprovoked and
    /// without an order target, that is a guard or a military unit of a region in state 0, 4
    /// or 5; else the last military one seen.
    fn find_ai_unit_for_morph(&self, p: u8, ty: u16) -> Option<Slot> {
        let mut fallback = None;
        for x in self.units.player_units(p) {
            let r = &self.units[x];
            if self.removed_or_dying(x)
                || r.unit_id.0 != ty
                || r.previous_attacker.is_some()
                || r.order_target.unit.is_some()
            {
                continue;
            }
            match self.unit_ai(x) {
                UnitAi::Guard(_) => return Some(x),
                UnitAi::Military(mi) => {
                    fallback = Some(x);
                    let (rp, rr) = self.ai().military.rec[usize::from(mi)].region;
                    if matches!(self.ai().region(rp, rr).state, 0 | 4 | 5) {
                        return Some(x);
                    }
                }
                _ => {}
            }
        }
        fallback
    }

    /// A discard, then the producer's next request unless suppressed; its result is dropped.
    fn discard_and_retry(&mut self, p: usize, u: Slot, suppress: bool) {
        self.finish_request(p, false);
        if !suppress {
            self.ai_progress_request(u);
        }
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
            self.ai_place_town_defence(w, id, town.position)
        } else {
            let centre = if top.id == 0x83 && town.main_building.is_some() {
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
                let r = self.region_at_point(centre);
                self.ai_calculate_chokes_for_placement(p as u8, r, 4);
            }
            self.ai_place_building_near(w, id, centre, true, 0x40)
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

    /// `get_ai_gas_resource_state` for a town of `player`.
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

    /// `copy_extended_build_queue_slot(unit, dest, src)`, as a cancelled queue
    /// closes up.
    pub(crate) fn copy_extended_build_queue_slot(&mut self, u: Slot, dest: usize, src: usize) {
        if let UnitAi::Building(b) = self.unit_ai(u) {
            let rec = &mut self.ai_mut().buildings.rec[usize::from(b)];
            rec.queue_kind[dest % 5] = rec.queue_kind[src % 5];
            rec.queue_context[dest % 5] = rec.queue_context[src % 5];
        }
    }
}
