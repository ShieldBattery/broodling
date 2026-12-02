//! What computer-owned units do (`computer-ai.md` 6): the Computer AI order (0x9C), AI Patrol
//! (0x9F), the worker AI, and the hooks the order machinery calls for a unit with AI.

use super::UnitAi;
use super::regions::rflag;
use crate::game::Game;
use crate::geom::{Point, approximate_distance};
use crate::list::Slot;
use crate::setup::player_kind;
use crate::unit::status;
use broodling_rules::OrderId;
use broodling_rules::generated::units;

const COMPUTER_AI: OrderId = OrderId(0x9c);
const AI_GUARD: OrderId = OrderId(0xa0);
const HARVEST: OrderId = OrderId(0x4f);
const RETURN_GAS: OrderId = OrderId(0x54);
const RETURN_MINERALS: OrderId = OrderId(0x5a);
const TOWER_GUARD: OrderId = OrderId(0x12);
const LARVA: u16 = 0x23;
const MEDIC: u16 = 0x22;
const OVERLORD: u16 = 0x2a;
const DRONE: u16 = 0x29;
const GEYSER: u16 = 0xbc;
const SIEGE_TANK: u16 = 0x05;
/// units.dat special flags.
const WORKER: u32 = 0x8;
const BURROWABLE: u32 = 0x10_0000;
const MECHANICAL: u32 = 0x4000_0000;
const HERO: u32 = 0x2000_0000;

impl Game {
    /// Whether a player's slot is a computer.
    pub(crate) fn is_computer(&self, p: u8) -> bool {
        self.players.kinds.get(usize::from(p)) == Some(&crate::setup::player_kind::COMPUTER)
    }

    /// The unit's AI record, if it has one.
    pub(crate) fn unit_ai(&self, u: Slot) -> UnitAi {
        self.units[u].held.ai
    }

    /// The order an idle unit with AI takes in place of its return-to-idle order
    /// (`unit_begin_next_queued_or_idle_order` and its kin test the AI pointer).
    pub(crate) fn ai_idle_order(&self, u: Slot) -> Option<OrderId> {
        (self.unit_ai(u) != UnitAi::None).then_some(COMPUTER_AI)
    }

    /// Guard (0x02) for a computer's unit (`order_guard`): the order id alone
    /// becomes Computer AI, or AI Guard for a guard, or Player Guard for a hero without AI.
    pub(crate) fn computer_guard(&mut self, u: Slot) {
        let id = self.units[u].unit_id;
        let next = match self.unit_ai(u) {
            UnitAi::Guard(_) => AI_GUARD,
            UnitAi::None if units::SPECIAL_ABILITY_FLAGS[id.index()] & HERO != 0 => OrderId(0x03),
            _ => COMPUTER_AI,
        };
        self.units[u].order = next;
    }

    /// Computer AI (0x9C; `order_computer_ai`), gated: it acts when the order
    /// timer has run out, which it then reloads.
    pub(crate) fn order_computer_ai(&mut self, u: Slot) {
        if self.units[u].order_timer != 0 {
            return;
        }
        self.units[u].order_timer = 15;
        let id = self.units[u].unit_id;
        if id.0 == LARVA {
            self.order_larva(u);
            if self.removed_or_dying(u) {
                return;
            }
        } else if id.0 == MEDIC {
            self.ai_unbuilt("a computer Medic's AI");
            return;
        }
        let idle = OrderId(units::COMPUTER_AI_IDLE[id.index()]);
        let ai = self.unit_ai(u);
        if ai == UnitAi::None {
            self.issue_immediate_order_without_target(u, idle);
            return;
        }
        if self.ai_try_special_ability(u) {
            return;
        }
        match ai {
            UnitAi::Worker(w) => self.unit_ai_worker(u, w),
            UnitAi::Building(_) => {
                let r = self.ai_try_progress_spending_request(u);
                self.units[u].order_timer = if r { 45 } else { 3 };
            }
            UnitAi::Military(_) => {
                self.ai_unbuilt("unit_ai_military");
                self.units[u].order_timer = 3;
            }
            _ => self.issue_immediate_order_without_target(u, idle),
        }
        self.ai_race_tail(u);
    }

    /// The race tails of 0x9C: a damaged Terran machine looks for an SCV, a Siege Tank for its
    /// mode, a burrower other than a Drone for a place to burrow.
    fn ai_race_tail(&mut self, u: Slot) {
        if self.removed_or_dying(u) {
            return;
        }
        let r = &self.units[u];
        let id = r.unit_id;
        let flags = units::SPECIAL_ABILITY_FLAGS[id.index()];
        if self.players.races[usize::from(r.player)] == 1
            && flags & MECHANICAL != 0
            && flags & WORKER == 0
            && r.status_flags & status::CAN_MOVE != 0
            && r.effects.plague == 0
            && r.effects.irradiate == 0
            && ((r.flingy.hp + 255) >> 8) as u32 != crate::unit::strength::max_hp_displayed(self, r)
        {
            self.ai_unbuilt("a damaged computer machine seeking an SCV");
        }
        if id.0 == SIEGE_TANK {
            self.ai_unbuilt("a computer Siege Tank's mode");
        }
        if flags & BURROWABLE != 0
            && id.0 != DRONE
            && self.units[u].status_flags & status::BURROWED == 0
            && matches!(self.units[u].order.0, 0x9c | 0x02)
            && self.at_move_target(u)
            && self.players.tech_researched[usize::from(self.units[u].player)][0x0b] != 0
        {
            self.ai_unbuilt("a computer unit burrowing");
        }
    }

    /// `ai_try_special_ability_by_unit_type`: towers guard; the units with an
    /// ability of their own are not built; anything else has none.
    fn ai_try_special_ability(&mut self, u: Slot) -> bool {
        let r = &self.units[u];
        if r.secondary_order.0 == 0x6d {
            self.ai_unbuilt("a computer unit's cloak");
            return true;
        }
        match r.unit_id.0 {
            OVERLORD => {
                if self.loaded_units(u) {
                    self.ai_unbuilt("a computer Overlord unloading");
                    return true;
                }
                false
            }
            0x7c | 0x90 | 0x92 | 0xa2 => {
                self.issue_immediate_order_without_target(u, TOWER_GUARD);
                true
            }
            0x02 | 0x05 | 0x1e | 0x0b | 0x45 | 0x47 | 0x48 | 0x53 | 0xac => {
                self.ai_unbuilt("a computer unit's special ability");
                true
            }
            _ => false,
        }
    }

    fn loaded_units(&self, u: Slot) -> bool {
        (0..8).any(|i| self.passenger(u, i).is_some())
    }

    /// `unit_ai_worker`.
    fn unit_ai_worker(&mut self, u: Slot, w: u16) {
        let now = self.triggers.elapsed_seconds;
        let rec = &mut self.ai_mut().workers.rec[usize::from(w)];
        if rec.wait_timer != 0 {
            rec.wait_timer -= 1;
            return;
        }
        rec.last_update = now;
        let (t, target) = (rec.town, rec.target_resource);
        if self.players.races[usize::from(self.units[u].player)] == 1 && self.ai_scv_repairs(u, t) {
            return;
        }
        if self.ai_worker_try_start_town_building(t, u) {
            return;
        }
        let town = self.ai().towns.rec[usize::from(t)];
        if town.main_building.is_none() || !self.is_active_town_hall(town.main_building) {
            return;
        }
        let current = self.units[u].worker.current_harvest_target;
        let (pref, fallback) = if target == 1 {
            if current.is_some() && crate::command::is_mineral_field(self.units[current].unit_id.0)
            {
                (current, Slot::NONE)
            } else {
                let mut cand = town.mineral;
                if cand.is_none() || self.units[cand].held.ai_used_resource != 0 {
                    let origin = self.units[u].flingy.position;
                    cand = self
                        .find_ai_mineral_field(u, origin, town.worker_count <= 12)
                        .unwrap_or(town.mineral);
                }
                let fb = self.town_gas(t, 3, 1).or_else(|| self.town_gas(t, 2, 1));
                (cand, fb.unwrap_or(Slot::NONE))
            }
        } else {
            let ord = match target {
                2 => 1,
                3 => 2,
                _ => 3,
            };
            let pref = [(3, ord), (3, 1), (3, 2), (3, 3), (2, 1), (2, 2), (2, 3)]
                .iter()
                .find_map(|&(s, n)| self.town_gas(t, s, n));
            (pref.unwrap_or(Slot::NONE), town.mineral)
        };
        self.ai_worker_gather(u, pref, fallback);
    }

    /// The Terran repair at the head of `unit_ai_worker`: among the town's buildings with no
    /// related unit in a safe region, the first incomplete one, else the completed one most
    /// damaged (first on ties), gets this SCV; then the town's repair SCV repairs the nearest
    /// unit of its player following it *(the search's order inferred)*.
    fn ai_scv_repairs(&mut self, u: Slot, t: u16) -> bool {
        use crate::unit::strength::{hp_displayed, max_hp_displayed};
        let ai = self.ai();
        let town = &ai.towns.rec[usize::from(t)];
        let (mut best, mut deficit) = (Slot::NONE, 0u32);
        for b in ai.buildings.iter(town.buildings) {
            let p = ai.buildings.rec[usize::from(b)].parent;
            let r = &self.units[p];
            if r.connected.is_some() || !self.ai_unit_is_in_safe_region(p) {
                continue;
            }
            if r.status_flags & status::COMPLETED == 0 {
                best = p;
                break;
            }
            let d = max_hp_displayed(self, r).wrapping_sub(hp_displayed(r));
            if d > deficit {
                (best, deficit) = (p, d);
            }
        }
        if best.is_some() {
            self.ai_repair(u, best);
            return true;
        }
        let town = &mut self.ai_mut().towns.rec[usize::from(t)];
        if town.building_scv.is_none() {
            town.building_scv = u;
        }
        if town.building_scv != u {
            return false;
        }
        let p = self.units[u].player;
        let at = self.units[u].flingy.position;
        let rect = crate::finder::Rect::new(
            at.x.wrapping_sub(0x800),
            at.y.wrapping_sub(0x800),
            at.x.wrapping_add(0x800),
            at.y.wrapping_add(0x800),
        );
        let group = |g: &Self, x: Slot| {
            let q = g.units[x].flingy.position;
            g.world
                .terrain()
                .map_or(0, |t| t.regions().group_at(q.x as u16, q.y as u16))
        };
        let home = group(self, u);
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        let mut near = (i32::MAX, Slot::NONE);
        for &f in found.iter() {
            let r = &self.units[f];
            let flags = units::SPECIAL_ABILITY_FLAGS[r.unit_id.index()];
            if f == u
                || r.player != p
                || flags & (WORKER | 0x1) != 0
                || r.order_target.unit != u
                || group(self, f) != home
                || !(self.players.races[usize::from(p)] == 1
                    && flags & MECHANICAL != 0
                    && r.status_flags & status::COMPLETED != 0
                    && hp_displayed(r) < max_hp_displayed(self, r))
            {
                continue;
            }
            let q = r.flingy.position;
            let d = approximate_distance(q.x as i32 - at.x as i32, q.y as i32 - at.y as i32);
            if d < near.0 {
                near = (d, f);
            }
        }
        found.clear();
        self.query.give(found);
        if near.1.is_some() {
            self.ai_repair(u, near.1);
            return true;
        }
        false
    }

    /// The repair the AI orders: immediate Repair (0x22) at the target, whose related unit
    /// becomes the SCV.
    fn ai_repair(&mut self, scv: Slot, target: Slot) {
        self.issue_immediate_order_targeting(scv, OrderId(0x22), target);
        self.units[target].connected = scv;
    }

    /// `ai_unit_is_in_safe_region`.
    fn ai_unit_is_in_safe_region(&self, u: Slot) -> bool {
        if u.is_none() || self.removed_or_dying(u) {
            return false;
        }
        let p = self.units[u].player;
        p < 8 && self.ai_region_is_safe(p, self.unit_region(u))
    }

    /// `get_ai_town_gas_resource_by_state(town, state, n)`: the `n`th of the
    /// town's three gas slots in that state.
    fn town_gas(&self, t: u16, state: u8, n: u8) -> Option<Slot> {
        let town = &self.ai().towns.rec[usize::from(t)];
        town.gas_buildings
            .iter()
            .filter(|&&g| self.gas_state(g, town.player) == state)
            .nth(usize::from(n) - 1)
            .copied()
    }

    /// `get_ai_gas_resource_state`: 0 none, 1 a geyser, 3 the race's gas
    /// building with gas left, 2 one run dry.
    fn gas_state(&self, g: Slot, player: u8) -> u8 {
        if g.is_none() || self.removed_or_dying(g) {
            return 0;
        }
        let r = &self.units[g];
        if r.unit_id.0 == GEYSER {
            return 1;
        }
        let race = usize::from(self.players.races[usize::from(player)]);
        if super::towns::GAS_BUILDING.get(race) == Some(&r.unit_id.0) {
            return if r.resource.amount != 0 { 3 } else { 2 };
        }
        0
    }

    /// `ai_worker_gather_from_resource`: cargo goes home first; otherwise Harvest
    /// at the preferred resource (or the fallback when it is missing, a geyser or unfinished),
    /// marking it used by the AI.
    fn ai_worker_gather(&mut self, u: Slot, pref: Slot, fallback: Slot) {
        let cargo = self.units[u].worker.cargo_flags;
        if cargo & 0x2 != 0 {
            self.issue_immediate_order_without_target(u, RETURN_MINERALS);
            return;
        }
        if cargo & 0x1 != 0 {
            self.issue_immediate_order_without_target(u, RETURN_GAS);
            return;
        }
        let usable = |g: &Self, r: Slot| {
            r.is_some()
                && g.units[r].unit_id.0 != GEYSER
                && g.units[r].status_flags & status::COMPLETED != 0
        };
        let r = if usable(self, pref) { pref } else { fallback };
        if usable(self, r) {
            self.issue_immediate_order_targeting(u, HARVEST, r);
            self.units[r].held.ai_used_resource = 1;
        }
    }

    /// AI Patrol (0x9F; `order_ai_patrol`), gated, the Overlord's computer idle
    /// order. A detector is assigned only once the AI has asked for detection.
    pub(crate) fn order_ai_patrol(&mut self, u: Slot) {
        if self.units[u].order_timer != 0 {
            return;
        }
        self.units[u].order_timer = 15;
        let p = usize::from(self.units[u].player);
        let wants_detector = self
            .ai
            .as_deref()
            .is_some_and(|a| p < 8 && a.players[p].flags & 0x100 != 0);
        match self.units[u].order_state {
            0 => {
                let t = self.units[u].order_target.unit;
                if t.is_some() {
                    let pos = self.unit_pos(t);
                    self.units[u].order_target.pos = pos;
                    self.set_unit_move_target_position(u, pos);
                    return;
                }
                if self.ai_detector_region(u).is_some() || wants_detector {
                    self.ai_unbuilt("an AI detector's region");
                    self.units[u].order_state = 1;
                } else {
                    self.units[u].order_state = 2;
                }
            }
            1 => self.ai_unbuilt("an AI detector's region"),
            2 => {
                if wants_detector {
                    self.ai_unbuilt("assigning an AI detector");
                } else if self.at_move_target(u) {
                    let to = self.choose_ai_patrol_target(u);
                    self.set_unit_move_target_position(u, to);
                }
            }
            _ => {}
        }
    }

    /// The region whose detector the unit is, if any.
    fn ai_detector_region(&self, u: Slot) -> Option<u16> {
        let p = self.units[u].player;
        let ai = self.ai.as_deref()?;
        if p >= 8 {
            return None;
        }
        (1..ai.region_count).find(|&r| ai.region(p, r).detector == u)
    }

    /// `choose_ai_patrol_target_position`: a neighbour of the unit's region in
    /// AI state 4 or 5, drawn from the first non-empty of four buckets by the region's flags;
    /// failing that, the nearest region in state 4 or 5. The chosen region is marked patrolled
    /// and its centre returned.
    pub(super) fn choose_ai_patrol_target(&mut self, u: Slot) -> Point {
        let p = self.units[u].player;
        let pos = self.units[u].flingy.position;
        let r0 = self.region_at_point(pos);
        let Some(terrain) = self.world.terrain_arc() else {
            return pos;
        };
        let regions = terrain.regions();
        let all = regions.neighbours(r0);
        let list = &all[..all.len() - usize::from(regions.ignored_neighbours(r0))];
        let mut buckets = [[0u16; 16]; 4];
        let mut sizes = [0usize; 4];
        for &n in list {
            let reg = self.ai().region(p, n);
            if !matches!(reg.state, 4 | 5) {
                continue;
            }
            let (owned, patrolled) = (
                reg.flags & rflag::OWNED != 0,
                reg.flags & rflag::PATROLLED != 0,
            );
            let b = match (owned, patrolled) {
                (true, false) => 0,
                (true, true) => 1,
                (false, false) => 2,
                (false, true) => 3,
            };
            if sizes[b] < 16 {
                buckets[b][sizes[b]] = n;
                sizes[b] += 1;
            }
        }
        let mut r = r0;
        if let Some(b) = (0..4).find(|&b| sizes[b] != 0) {
            let k = usize::from(self.rng.draw()) % sizes[b];
            r = buckets[b][k];
        }
        if !matches!(self.ai().region(p, r).state, 4 | 5) {
            let mut best = (99_999_999i32, None);
            for q in 1..self.ai().region_count {
                if !matches!(self.ai().region(p, q).state, 4 | 5) {
                    continue;
                }
                let c = self.region_centre(q);
                let d = approximate_distance(c.x as i32 - pos.x as i32, c.y as i32 - pos.y as i32);
                if d < best.0 {
                    best = (d, Some(q));
                }
            }
            if let Some(q) = best.1 {
                r = q;
            }
        }
        self.ai_mut().region_mut(p, r).flags |= rflag::PATROLLED;
        self.region_centre(r)
    }

    /// `ai_prepare_moving_to(unit, target)`, from both move-target setters for a
    /// unit with AI: a ground unit moving within its ground group asks the AI's reachability
    /// flood, whose cache is synced state; a target out of reach would fetch a transport (not
    /// built). Without one the move goes through.
    pub(crate) fn ai_refuses_move(&mut self, u: Slot, to: Point) -> bool {
        let r = &self.units[u];
        if r.order.0 == 0x60 {
            return true;
        }
        if r.status_flags & status::FLYING != 0
            || crate::collision::is_subunit_type(r.unit_id)
            || r.flingy.position == to
            || r.status_flags & status::CAN_MOVE == 0
        {
            return false;
        }
        let Some(t) = self.world.terrain() else {
            return false;
        };
        let regions = t.regions();
        let from = r.flingy.position;
        let (src, dst) = (
            regions.region_at(from.x as u16, from.y as u16),
            regions.region_at(to.x as u16, to.y as u16),
        );
        if regions.regions()[usize::from(dst)].class == crate::terrain::regions::class::UNWALKABLE {
            return false;
        }
        let p = r.player;
        let same_group =
            regions.regions()[usize::from(src)].group == regions.regions()[usize::from(dst)].group;
        if same_group {
            let attack =
                usize::from(p) < super::PLAYERS && matches!(self.ai().region(p, src).state, 8 | 9);
            if attack || self.ai_regions_are_reachable(p, src, dst) {
                return false;
            }
        }
        let transports = self
            .units
            .player_units(p)
            .any(|q| matches!(self.units[q].unit_id.0, 0x0b | 0x45));
        if transports {
            self.ai_unbuilt("an AI unit fetching a transport");
        }
        false
    }

    /// `ai_try_progress_spending_request(unit)` for a building's AI: true keeps
    /// it waiting 45 frames, false 3.
    fn ai_try_progress_spending_request(&mut self, u: Slot) -> bool {
        let id = self.units[u].unit_id.0;
        if id == OVERLORD {
            if self.at_move_target(u) {
                let to = self.choose_ai_patrol_target(u);
                self.set_unit_move_target_position(u, to);
            }
        } else if matches!(id, 0x6b | 0x6c) {
            self.ai_unbuilt("a computer Comsat or Nuclear Silo");
        }
        self.ai_progress_request(u)
    }

    /// `add_ai_to_trained_unit(trainer, unit)`, for a computer trainer.
    pub(crate) fn add_ai_to_trained_unit(&mut self, trainer: Slot, unit: Slot) {
        let tp = usize::from(self.units[trainer].player);
        if self.players.kinds[tp] != player_kind::COMPUTER || self.ai.is_none() {
            return;
        }
        let id = self.units[unit].unit_id;
        if id.0 == 0x22 {
            self.ai_unbuilt("cache_ai_medic");
        }
        if units::SPECIAL_ABILITY_FLAGS[id.index()] & WORKER != 0 {
            self.add_trained_worker_ai(trainer, unit);
        } else if id.0 == OVERLORD {
            self.add_building_ai(trainer, unit);
        } else {
            self.ai_unbuilt("add_trained_nonworker_ai");
        }
    }

    /// The town of a unit's worker or building AI.
    fn ai_town_of(&self, u: Slot) -> Option<u16> {
        let ai = self.ai.as_deref()?;
        match self.unit_ai(u) {
            UnitAi::Worker(w) => Some(ai.workers.rec[usize::from(w)].town),
            UnitAi::Building(b) => Some(ai.buildings.rec[usize::from(b)].town),
            _ => None,
        }
    }

    /// `add_trained_worker_ai(trainer, worker)`: the worker joins the trainer's
    /// town; a drone hatched from its own egg first drops the egg's building AI.
    fn add_trained_worker_ai(&mut self, trainer: Slot, worker: Slot) {
        let Some(t) = self.ai_town_of(trainer) else {
            return;
        };
        if trainer == worker {
            self.drop_own_building_ai(worker);
        }
        self.add_town_unit_ai(t, worker);
    }

    /// `add_building_ai(trainer, unit)`: the unit joins the trainer's town, for a
    /// computer trainer with AI.
    pub(crate) fn add_building_ai(&mut self, trainer: Slot, unit: Slot) {
        let tp = usize::from(self.units[trainer].player);
        if self.players.kinds[tp] != player_kind::COMPUTER {
            return;
        }
        let Some(t) = self.ai_town_of(trainer) else {
            return;
        };
        if trainer == unit {
            self.drop_own_building_ai(unit);
        }
        self.add_town_unit_ai(t, unit);
        let id = self.units[unit].unit_id.0;
        if id == 0x7d && self.triggers.elapsed_seconds >= 60 || id == 0x7c {
            self.ai_unbuilt("an AI town's bunker or turret guard request");
        }
    }

    /// The self case of the two above: the unit's own building AI is freed first.
    fn drop_own_building_ai(&mut self, u: Slot) {
        if let UnitAi::Building(b) = self.unit_ai(u) {
            self.clear_ai_town_resource_references(u);
            let ai = self.ai_mut();
            let t = ai.buildings.rec[usize::from(b)].town;
            let mut head = ai.towns.rec[usize::from(t)].buildings;
            ai.buildings.release(&mut head, b);
            let town = &mut ai.towns.rec[usize::from(t)];
            town.buildings = head;
            if town.building_scv == u {
                town.building_scv = Slot::NONE;
            }
            if town.main_building == u {
                town.main_building = Slot::NONE;
            }
            self.units[u].held.ai = UnitAi::None;
        }
    }

    /// `clear_ai_town_resource_references(unit)`: for a resource, every town forgets it as its
    /// mineral or gas, and every town with a resource area rereads its gas.
    fn clear_ai_town_resource_references(&mut self, u: Slot) {
        if units::SPECIAL_ABILITY_FLAGS[self.units[u].unit_id.index()] & 0x2000 == 0 {
            return;
        }
        let ai = self.ai_mut();
        for p in 0..super::PLAYERS {
            let mut t = ai.town_lists[p];
            while t != super::NONE {
                let town = &mut ai.towns.rec[usize::from(t)];
                if town.mineral == u {
                    town.mineral = Slot::NONE;
                }
                for g in &mut town.gas_buildings {
                    if *g == u {
                        *g = Slot::NONE;
                    }
                }
                if town.resource_area != 0 {
                    town.resource_units_not_set = 1;
                }
                t = ai.towns.next[usize::from(t)];
            }
        }
    }

    /// `unit_reset_worker_ai_town_membership`: a computer's drone that became a
    /// building leaves the town's workers and joins it as a building.
    pub(crate) fn reset_worker_ai_town_membership(&mut self, u: Slot) {
        let p = usize::from(self.units[u].player);
        if self.players.kinds[p] != player_kind::COMPUTER {
            return;
        }
        let UnitAi::Worker(w) = self.unit_ai(u) else {
            return;
        };
        let ai = self.ai_mut();
        let t = ai.workers.rec[usize::from(w)].town;
        let mut head = ai.towns.rec[usize::from(t)].workers;
        ai.workers.release(&mut head, w);
        let town = &mut ai.towns.rec[usize::from(t)];
        town.workers = head;
        town.worker_count = town.worker_count.wrapping_sub(1);
        self.units[u].held.ai = UnitAi::None;
        self.add_town_unit_ai(t, u);
    }

    /// `clear_extended_build_queue_slot(producer, slot)`.
    pub(crate) fn clear_extended_build_queue_slot(&mut self, u: Slot, slot: usize) {
        if let UnitAi::Building(b) = self.unit_ai(u) {
            let rec = &mut self.ai_mut().buildings.rec[usize::from(b)];
            rec.queue_kind[slot % 5] = 0;
            rec.queue_context[slot % 5] = super::Context::None;
        }
    }

    /// `ai_remove_unit(unit, update_region)`, at a death or a change of owner:
    /// every computer's regions forget the unit and, where it was an enemy, its strength; then
    /// its town, guard or military record goes.
    pub(crate) fn ai_remove_unit(&mut self, u: Slot) {
        if self.ai.is_none() {
            return;
        }
        let id = self.units[u].unit_id;
        let region = self.unit_region(u);
        for i in 0..super::PLAYERS as u8 {
            if self.players.kinds[usize::from(i)] != player_kind::COMPUTER {
                continue;
            }
            let enemy = self.player_is_enemy_of_unit(usize::from(i), u);
            let ai = self.ai_mut();
            for r in 1..ai.region_count {
                let reg = ai.region_mut(i, r);
                for s in [
                    &mut reg.air_target,
                    &mut reg.ground_target,
                    &mut reg.slowest_military,
                    &mut reg.detector,
                ] {
                    if *s == u {
                        *s = Slot::NONE;
                    }
                }
            }
            if enemy && region < ai.region_count {
                let air = crate::unit::strength::type_strength(id.0, 0) as u16;
                let ground = crate::unit::strength::type_strength(id.0, 1) as u16;
                let reg = ai.region_mut(i, region);
                reg.needed_air_strength = reg.needed_air_strength.saturating_sub(air);
                reg.needed_ground_strength = reg.needed_ground_strength.saturating_sub(ground);
            }
        }
        self.clear_ai_town_resource_references(u);
        match self.unit_ai(u) {
            UnitAi::None => {}
            UnitAi::Worker(w) => {
                let ai = self.ai_mut();
                let t = ai.workers.rec[usize::from(w)].town;
                let mut head = ai.towns.rec[usize::from(t)].workers;
                ai.workers.release(&mut head, w);
                let town = &mut ai.towns.rec[usize::from(t)];
                town.workers = head;
                town.worker_count = town.worker_count.wrapping_sub(1);
                self.forget_town_unit(t, u);
            }
            UnitAi::Building(b) => {
                let t = self.ai().buildings.rec[usize::from(b)].town;
                let ai = self.ai_mut();
                let mut head = ai.towns.rec[usize::from(t)].buildings;
                ai.buildings.release(&mut head, b);
                ai.towns.rec[usize::from(t)].buildings = head;
                self.forget_town_unit(t, u);
            }
            UnitAi::Guard(g) => {
                let rec = &mut self.ai_mut().guards.rec[usize::from(g)];
                rec.parent = Slot::NONE;
                rec.times_died = rec.times_died.saturating_add(1).min(100);
            }
            UnitAi::Military(_) => self.ai_unbuilt("remove_military_ai_from_region"),
        }
        self.units[u].held.ai = UnitAi::None;
    }

    /// The tail of `ai_remove_unit_town`: the town's repair SCV and main building are cleared
    /// if they were the unit; a town left with no building other than Overlords is merged or
    /// recycled (not built).
    fn forget_town_unit(&mut self, t: u16, u: Slot) {
        let town = &mut self.ai_mut().towns.rec[usize::from(t)];
        if town.building_scv == u {
            town.building_scv = Slot::NONE;
        }
        if town.main_building == u {
            town.main_building = Slot::NONE;
        }
        self.ai_town_try_migrate_and_recycle(t);
    }

    /// `ai_town_try_migrate_and_recycle`: a town keeps going while it has a
    /// building other than an Overlord. Left with Overlords or workers, they move to the
    /// player's nearest other town (not built), or stay when there is none. Left with nothing,
    /// the town is recycled: its scripts are freed, every resource's AI mark is cleared, its
    /// area's reservation is released and the town returns to the pool.
    fn ai_town_try_migrate_and_recycle(&mut self, t: u16) {
        let ai = self.ai();
        let town = ai.towns.rec[usize::from(t)];
        let keeps = ai.buildings.iter(town.buildings).any(|b| {
            let p = ai.buildings.rec[usize::from(b)].parent;
            self.units[p].unit_id.0 != OVERLORD
        });
        if keeps {
            return;
        }
        if town.buildings != super::NONE || town.workers != super::NONE {
            let others = ai
                .towns
                .iter(ai.town_lists[usize::from(town.player)])
                .any(|x| x != t);
            if others {
                self.ai_unbuilt("an AI town's units migrating");
            }
            return;
        }
        let mut s = self.scripts.head;
        while s != super::NONE {
            let next = self.scripts.pool.next[usize::from(s)];
            if self.scripts.pool.rec[usize::from(s)].town == t {
                self.scripts.free(s);
            }
            s = next;
        }
        let mut walk = crate::list::ChooseAfter::new(&self.units.active);
        while let Some(u) = walk.advance(&self.units.links) {
            if !self.removed_or_dying(u)
                && units::SPECIAL_ABILITY_FLAGS[self.units[u].unit_id.index()] & 0x2000 != 0
            {
                self.units[u].held.ai_used_resource = 0;
            }
        }
        // `release_resource_area_reservation`.
        if let Some(a) = usize::from(town.resource_area)
            .checked_sub(1)
            .and_then(|i| self.ai_mut().resource_areas.areas.get_mut(i))
        {
            a.reserved = false;
        }
        let ai = self.ai_mut();
        let p = usize::from(town.player);
        let mut head = ai.town_lists[p];
        ai.towns.release(&mut head, t);
        ai.town_lists[p] = head;
    }
}
