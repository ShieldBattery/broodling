//! What computer-owned units do (`computer-ai.md` 6): the Computer AI order (0x9C), AI Patrol
//! (0x9F), the worker AI, and the hooks the order machinery calls for a unit with AI.

use super::UnitAi;
use super::regions::rflag;
use crate::game::Game;
use crate::geom::{Point, approximate_distance};
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::{OrderId, UnitId};

const COMPUTER_AI: OrderId = OrderId(0x9c);
/// Unit status flag 0x800000: gathering (`gathering.md` 1.2).
const GATHERING: u32 = 0x80_0000;
const AI_GUARD: OrderId = OrderId(0xa0);
const HARVEST: OrderId = OrderId(0x4f);
const RETURN_GAS: OrderId = OrderId(0x54);
const RETURN_MINERALS: OrderId = OrderId(0x5a);
const NUKE_TRAIN: OrderId = OrderId(0x7c);
const TRAIN: OrderId = OrderId(0x26);
const LARVA: u16 = 0x23;
const MEDIC: u16 = 0x22;
const OVERLORD: u16 = 0x2a;
const GEYSER: u16 = 0xbc;
const COMSAT: u16 = 0x6b;
const NUCLEAR_SILO: u16 = 0x6c;
const NUCLEAR_MISSILE: u16 = 0x0e;
const SCV: u16 = 0x07;
const REAVER: u16 = 0x53;
/// The order an SCV repairs with.
const REPAIR: u8 = 0x22;
/// units.dat special flags.
const WORKER: u32 = 0x8;
const HERO: u32 = 0x40;

impl Game {
    /// Whether a player's slot is a computer.
    pub(crate) fn is_computer(&self, p: u8) -> bool {
        self.players.kinds.get(usize::from(p)) == Some(&crate::setup::player_kind::COMPUTER)
    }

    /// The head of a worker's build orders (0x1E, 0x1F, 0x46): a worker with AI sets its
    /// gathering flag (0x800000) each time the body runs (`unit_set_gathering_flag`, read in
    /// `order_scv_build`, `order_probe_build` and `order_drone_land`;
    ///`aiaudit-2840`, `aiaudit-4457`).
    pub(crate) fn ai_builder_gathering(&mut self, u: Slot) {
        if self.unit_ai(u) != UnitAi::None {
            self.units[u].status_flags |= GATHERING;
        }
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
            self.ai_medic_turn(u);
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
            UnitAi::Military(m) => {
                self.unit_ai_military(u, m);
                self.units[u].order_timer = 3;
            }
            _ => self.issue_immediate_order_without_target(u, idle),
        }
        self.ai_race_tail(u);
    }

    pub(super) fn loaded_units(&self, u: Slot) -> bool {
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
        if crate::command::race_of(self.units[u].unit_id) == 1 && self.ai_scv_repairs(u, t) {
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
    /// unit within 0x800 (`find_nearest_unit_in_radius_0x800`) of its player, not a worker or
    /// building, following it in its group and repairable.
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
        let at = self.unit_pos(u);
        let area = crate::finder::Rect::new(
            at.x.wrapping_sub(0x800),
            at.y.wrapping_sub(0x800),
            at.x.wrapping_add(0x800),
            at.y.wrapping_add(0x800),
        );
        let origin = crate::finder::Origin {
            x: at.x,
            y: at.y,
            unit: Some(u),
        };
        let pos = |x: Slot| {
            let q = self.unit_pos(x);
            (q.x, q.y)
        };
        let near = self.finder.nearest(origin, area, pos, |f| {
            let r = &self.units[f];
            r.player == p
                && units::SPECIAL_ABILITY_FLAGS[r.unit_id.index()] & (WORKER | 0x1) == 0
                && r.order_target.unit == u
                && self.same_group_units(f, u)
                && self.repair_target_ok(f)
        });
        if let Some(t) = near {
            self.ai_repair(u, t);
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
    pub(super) fn town_gas(&self, t: u16, state: u8, n: u8) -> Option<Slot> {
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
    /// order: a detector follows its region (state 1); one without a region patrols (state 2),
    /// taking a region that wants a detector once the AI has prepared an attack.
    pub(crate) fn order_ai_patrol(&mut self, u: Slot) {
        if self.units[u].order_timer != 0 {
            return;
        }
        self.units[u].order_timer = 15;
        match self.units[u].order_state {
            0 => {
                let t = self.units[u].order_target.unit;
                if t.is_some() {
                    let pos = self.unit_pos(t);
                    self.units[u].order_target.pos = pos;
                    self.set_unit_move_target_position(u, pos);
                    return;
                }
                let has = self.update_ai_region_detector(u) || self.assign_ai_region_detector(u);
                self.units[u].order_state = if has { 1 } else { 2 };
            }
            1 => {
                if !self.update_ai_region_detector(u) {
                    self.units[u].order_state = 0;
                }
            }
            2 => {
                if self.assign_ai_region_detector(u) {
                    self.units[u].order_state = 1;
                } else if self.at_move_target(u) {
                    let to = self.choose_ai_patrol_target(u);
                    self.set_unit_move_target_position(u, to);
                }
            }
            _ => {}
        }
    }

    /// Whether a region in state 1, 2, 7, 8 or 9 is the unit's to detect for.
    fn detector_state(state: u8) -> bool {
        matches!(state, 1 | 2 | 7..=9)
    }

    /// `update_ai_region_detector_assignment(unit)`: the first region the unit is
    /// detector of; in a detecting state the unit stops within 0x160 of its centre or moves
    /// there, else it leaves the region and stops where it is. False with no such region.
    fn update_ai_region_detector(&mut self, u: Slot) -> bool {
        let p = self.units[u].player;
        let Some(ai) = self.ai.as_deref() else {
            return false;
        };
        if usize::from(p) >= super::PLAYERS {
            return false;
        }
        let Some(r) = (1..ai.region_count).find(|&r| ai.region(p, r).detector == u) else {
            return false;
        };
        if !Self::detector_state(ai.region(p, r).state) {
            self.ai_mut().region_mut(p, r).detector = Slot::NONE;
            let at = self.unit_pos(u);
            self.set_unit_move_target_position(u, at);
            return false;
        }
        let c = self.region_centre(r);
        if self.position_in_range(u, 0x160, c) {
            self.stop_moving_and_reset_target_waypoint(u);
        } else {
            self.set_unit_move_target_position(u, c);
        }
        true
    }

    /// `assign_detector_to_ai_region(unit)`: once the player has prepared an
    /// attack, the first region with military in a detecting state and no detector takes the
    /// unit, which moves to its centre.
    fn assign_ai_region_detector(&mut self, u: Slot) -> bool {
        let p = self.units[u].player;
        let Some(ai) = self.ai.as_deref() else {
            return false;
        };
        if usize::from(p) >= super::PLAYERS
            || ai.players[usize::from(p)].flags & super::flag::ATTACK_PREPARED == 0
        {
            return false;
        }
        let Some(r) = (1..ai.region_count).find(|&r| {
            let reg = ai.region(p, r);
            reg.military != super::NONE && Self::detector_state(reg.state) && reg.detector.is_none()
        }) else {
            return false;
        };
        self.ai_mut().region_mut(p, r).detector = u;
        let c = self.region_centre(r);
        self.set_unit_move_target_position(u, c);
        true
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
    /// unit with AI: a ground unit moving within its ground group, unless its military region
    /// defends or attacks (state 1 or 2), asks the AI's reachability flood, whose cache is
    /// synced state; a target out of reach, or a Reaver's 0x3C0 away or more, would fetch a
    /// transport (not built). Without one the move goes through.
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
        // An SCV repairing a flyer.
        let t = r.order_target.unit;
        if r.unit_id.0 == SCV && r.order.0 == REPAIR && t.is_some() && self.unit_is_air(t) {
            return false;
        }
        let Some(terrain) = self.world.terrain() else {
            return false;
        };
        let regions = terrain.regions();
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
            // `unit_is_in_ai_attack_region(unit, 1)`.
            if let UnitAi::Military(m) = self.unit_ai(u) {
                let (rp, rr) = self.ai().military.rec[usize::from(m)].region;
                if matches!(self.ai().region(rp, rr).state, 1 | 2) {
                    return false;
                }
            }
            if self.ai_regions_are_reachable(p, src, dst) {
                let x = &self.units[u];
                let d = approximate_distance(
                    i32::from(to.x) - i32::from(x.flingy.position.x),
                    i32::from(to.y) - i32::from(x.flingy.position.y),
                );
                if x.unit_id.0 != REAVER || d < 0x3c0 {
                    return false;
                }
            }
        }
        if self.ai_transport_available(u) {
            self.ai_unbuilt("an AI unit fetching a transport");
        }
        false
    }

    /// The result of `find_available_transport_for_unit(unit)`, which then
    /// queues Pick Up (0x60): some completed, movable transport of the player's
    /// (`unit_can_transport_units`) targets the unit, has three quarters of its hit points or
    /// more, or has full shields. Which one it picks is not needed while the order is unbuilt.
    fn ai_transport_available(&self, u: Slot) -> bool {
        let p = self.units[u].player;
        self.units.player_units(p).any(|t| {
            let r = &self.units[t];
            if !self.can_transport_units(t)
                || r.status_flags & status::COMPLETED == 0
                || r.status_flags & status::CAN_MOVE == 0
            {
                return false;
            }
            let i = r.unit_id.index();
            let max = crate::unit::strength::max_hp_displayed(self, r) as i32 * 3;
            r.order_target.unit == u
                || crate::unit::strength::hp_displayed(r) as i32 >= max / 4
                || (units::SHIELD_ENABLED[i] != 0
                    && r.shields >> 8 == i32::from(self.unit_shields(i)))
        })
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
        } else if id == COMSAT {
            // No case of the spell cast is a Comsat's: it never scans.
            self.ai_spell_cast(u, false);
        } else if id == NUCLEAR_SILO {
            self.ai_silo_turn(u);
        }
        self.ai_progress_request(u)
    }

    /// The Nuclear Silo below its limit: a missile of its race, requirements met and
    /// affordable, is queued (slot kind 8, no context) and the silo takes Nuke Train.
    fn ai_silo_turn(&mut self, u: Slot) {
        let p = self.units[u].player;
        let missile = UnitId(NUCLEAR_MISSILE);
        if self.ai_unit_limit_reached(usize::from(p), NUCLEAR_MISSILE)
            || !self.unit_matches_race(u, NUCLEAR_MISSILE)
        {
            return;
        }
        if self.check_unit_requirements(missile, p, u)
            && self.ai_can_afford(usize::from(p), missile)
            && self.prepare_ai_build_unit(u, missile, 8, super::Context::None)
        {
            // Built without a witness.
            self.ai_unbuilt("a computer Nuclear Silo");
            self.issue_immediate_order_without_target(u, NUKE_TRAIN);
            self.set_secondary_order(u, TRAIN);
        }
    }
}
