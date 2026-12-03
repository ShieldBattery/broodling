//! A unit's AI membership (`computer-ai-towns.md` 3.9, 3.10): how trained, hatched and built
//! units join their producer's town, how a drone that became a building changes records, and
//! what a death or a change of owner removes, down to recycling an emptied town.

use super::UnitAi;
use crate::game::{Game, Inexact};
use crate::geom::approximate_distance;
use crate::list::Slot;
use crate::setup::player_kind;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

const OVERLORD: u16 = 0x2a;
const BROODLING: u16 = 0x28;

impl Game {
    /// `add_ai_to_trained_unit(trainer, unit)`, for a computer trainer.
    pub(crate) fn add_ai_to_trained_unit(&mut self, trainer: Slot, unit: Slot) {
        let tp = usize::from(self.units[trainer].player);
        if self.players.kinds[tp] != player_kind::COMPUTER || self.ai.is_none() {
            return;
        }
        let id = self.units[unit].unit_id;
        self.cache_ai_medic(unit);
        if units::SPECIAL_ABILITY_FLAGS[id.index()] & special_ability::WORKER != 0 {
            self.add_trained_worker_ai(trainer, unit);
        } else if id.0 == OVERLORD {
            self.add_building_ai(trainer, unit);
        } else if id.0 == BROODLING {
            self.add_broodling_ai(trainer, unit);
        } else {
            self.add_trained_nonworker_ai(trainer, unit);
        }
    }

    /// `add_broodling_ai(trainer, unit)`, that is
    /// `add_unit_to_region_military_ai`: the Broodling joins the trainer's player's record of
    /// the region it stands in, forced, after an idle region (state 0) is woken to state 1.
    fn add_broodling_ai(&mut self, trainer: Slot, unit: Slot) {
        let p = self.units[trainer].player;
        let r = self.unit_region(unit);
        if usize::from(p) >= super::PLAYERS {
            return;
        }
        if self.ai().region(p, r).state == 0 {
            self.change_ai_region_state(p, r, 1);
        }
        self.add_military_ai((p, r), unit, true);
    }

    /// `give_ai(unit)`, for a unit given to a new owner: a computer's unit of a
    /// type with units.dat AI flag 0x2 joins its newest town (a geyser, which can have no town
    /// AI, joins nothing); any other of its units would take guard AI (not built).
    pub(crate) fn give_ai(&mut self, u: Slot) {
        let (p, id) = (self.units[u].player, self.units[u].unit_id);
        if self.ai.is_none() || usize::from(p) >= super::PLAYERS || !self.is_computer(p) {
            return;
        }
        self.cache_ai_medic(u);
        if units::AI_INTERNAL[id.index()] & 0x2 == 0 {
            self.add_guard_ai_to_unit(u);
            return;
        }
        let t = self.ai().town_lists[usize::from(p)];
        if t != super::NONE {
            self.add_town_unit_ai(t, u);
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
        // The ids are the game's: a Siege Tank then a Ghost for a Bunker, a Ghost for the
        // town's fourth Missile Turret.
        let (id, p) = (
            self.units[unit].unit_id.0,
            usize::from(self.units[unit].player),
        );
        let at = self.units[unit].flingy.position;
        if id == 0x7d && self.triggers.elapsed_seconds > 60 {
            self.add_guard_ai_request(p, 5, at);
            self.add_guard_ai_request(p, 1, at);
        } else if id == 0x7c && self.ai_town_unit_count(t, 0x7c, false) >= 4 {
            self.add_guard_ai_request(p, 1, at);
        }
    }

    /// `unit_can_have_building_ai`: a building but a geyser, a Larva, an Egg or
    /// an Overlord.
    fn can_have_building_ai(&self, u: Slot) -> bool {
        let id = self.units[u].unit_id.0;
        (self.unit_is_building(u) && id != 0xbc) || matches!(id, 0x23 | 0x24 | 0x2a)
    }

    /// The self case of the two above: the towns forget the unit as a resource whatever AI it
    /// has, then its own building AI is freed.
    pub(super) fn drop_own_building_ai(&mut self, u: Slot) {
        self.clear_ai_town_resource_references(u);
        if let UnitAi::Building(b) = self.unit_ai(u) {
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

    /// `reassign_transformed_building_ai(unit)`, for a cancelled Zerg building
    /// turned back into its Drone: a computer's unit gives its building record back to its town
    /// and joins the same town anew. The town keeps the unit as main building or repair SCV
    /// and is never merged or recycled here (`c4342`, by f58040).
    pub(crate) fn reassign_transformed_building_ai(&mut self, u: Slot) {
        let p = usize::from(self.units[u].player);
        if self.ai.is_none() || self.players.kinds[p] != player_kind::COMPUTER {
            return;
        }
        let b = match self.unit_ai(u) {
            UnitAi::None => return,
            UnitAi::Building(b) => b,
            // The game has no defined result for a record of another kind.
            _ => {
                return self.mark_inexact(Inexact::NonStock(
                    "a cancelled building with other AI reassigned",
                ));
            }
        };
        let ai = self.ai_mut();
        let t = ai.buildings.rec[usize::from(b)].town;
        let mut head = ai.towns.rec[usize::from(t)].buildings;
        ai.buildings.release(&mut head, b);
        ai.towns.rec[usize::from(t)].buildings = head;
        self.units[u].held.ai = UnitAi::None;
        self.add_town_unit_ai(t, u);
    }

    /// `clear_ai_town_resource_references(unit)`: for a resource, every town forgets it as its
    /// mineral or gas, and every town with a resource area rereads its gas.
    fn clear_ai_town_resource_references(&mut self, u: Slot) {
        if units::SPECIAL_ABILITY_FLAGS[self.units[u].unit_id.index()]
            & special_ability::RESOURCE_CONTAINER
            == 0
        {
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

    /// `ai_remove_unit(unit, update_region)`, at a death (`killed`) or a change
    /// of owner: every computer's regions forget the unit and, where it was an enemy, its
    /// strength; then its military, town or guard record goes, and the Medic cache is renewed.
    pub(crate) fn ai_remove_unit(&mut self, u: Slot, killed: bool) {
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
        if let UnitAi::Military(m) = self.unit_ai(u) {
            self.ai_remove_unit_military(u, m, killed);
        }
        let ai = self.unit_ai(u);
        self.ai_remove_unit_town(u);
        if let UnitAi::Guard(g) = ai {
            let rec = &mut self.ai_mut().guards.rec[usize::from(g)];
            rec.parent = Slot::NONE;
            rec.times_died = rec.times_died.saturating_add(1).min(100);
        }
        self.refresh_ai_medic_cache(u);
        self.units[u].held.ai = UnitAi::None;
    }

    /// `ai_remove_unit_town(unit, 0)`: the towns forget the unit as a resource,
    /// then its building or worker record leaves its town. It goes by the unit's type, not its
    /// record's kind: a unit that cannot hold building AI and is no worker leaves its record in
    /// the town's list (a Hydralisk hatched with its egg's building AI, `c4692` f24189). A
    /// worker moved between towns comes through here alone, so the regions keep its strength
    /// (`c4342` f51059).
    pub(super) fn ai_remove_unit_town(&mut self, u: Slot) {
        self.clear_ai_town_resource_references(u);
        let ai = self.unit_ai(u);
        if ai == UnitAi::None {
            return;
        }
        if self.can_have_building_ai(u) {
            match ai {
                UnitAi::Building(b) => {
                    let t = self.ai().buildings.rec[usize::from(b)].town;
                    let ai = self.ai_mut();
                    let mut head = ai.towns.rec[usize::from(t)].buildings;
                    ai.buildings.release(&mut head, b);
                    ai.towns.rec[usize::from(t)].buildings = head;
                    self.forget_town_unit(t, u);
                    self.units[u].held.ai = UnitAi::None;
                }
                _ => self.mark_inexact(Inexact::NonStock(
                    "a building-type unit with other AI removed",
                )),
            }
        } else if self.unit_is_worker(u) {
            match ai {
                UnitAi::Worker(w) => {
                    let ai = self.ai_mut();
                    let t = ai.workers.rec[usize::from(w)].town;
                    let mut head = ai.towns.rec[usize::from(t)].workers;
                    ai.workers.release(&mut head, w);
                    let town = &mut ai.towns.rec[usize::from(t)];
                    town.workers = head;
                    town.worker_count = town.worker_count.wrapping_sub(1);
                    self.forget_town_unit(t, u);
                    self.units[u].held.ai = UnitAi::None;
                }
                _ => self.mark_inexact(Inexact::NonStock("a worker with other AI removed")),
            }
        }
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
    /// player's nearest other town (by town position, ties to the first in its list),
    /// Overlords first, then the town is recycled; with no other town they stay. Left with
    /// nothing, the town is recycled: its scripts are freed, every resource's AI mark is
    /// cleared, its area's reservation is released and the town returns to the pool. A call
    /// made while units migrate (from their removal) does nothing.
    fn ai_town_try_migrate_and_recycle(&mut self, t: u16) {
        let ai = self.ai();
        if ai.migrating {
            return;
        }
        let town = ai.towns.rec[usize::from(t)];
        let keeps = ai.buildings.iter(town.buildings).any(|b| {
            let p = ai.buildings.rec[usize::from(b)].parent;
            self.units[p].unit_id.0 != OVERLORD
        });
        if keeps {
            return;
        }
        if town.buildings != super::NONE || town.workers != super::NONE {
            let mut best = (99_999_999u32, super::NONE);
            for x in ai.towns.iter(ai.town_lists[usize::from(town.player)]) {
                if x == t {
                    continue;
                }
                let at = ai.towns.rec[usize::from(x)].position;
                let d = approximate_distance(
                    i32::from(town.position.x) - i32::from(at.x),
                    i32::from(town.position.y) - i32::from(at.y),
                ) as u32;
                if d < best.0 {
                    best = (d, x);
                }
            }
            let dest = best.1;
            if dest == super::NONE {
                return;
            }
            self.ai_mut().migrating = true;
            let mut b = town.buildings;
            while b != super::NONE {
                let next = self.ai().buildings.next[usize::from(b)];
                let u = self.ai().buildings.rec[usize::from(b)].parent;
                self.ai_remove_unit(u, false);
                self.add_town_unit_ai(dest, u);
                b = next;
                if self.ai().towns.rec[usize::from(t)].buildings == super::NONE {
                    break;
                }
            }
            let mut w = self.ai().towns.rec[usize::from(t)].workers;
            while w != super::NONE {
                let next = self.ai().workers.next[usize::from(w)];
                let u = self.ai().workers.rec[usize::from(w)].parent;
                self.ai_remove_unit(u, false);
                self.add_town_unit_ai(dest, u);
                w = next;
                if self.ai().towns.rec[usize::from(t)].workers == super::NONE {
                    break;
                }
            }
            self.ai_mut().migrating = false;
        }
        let town = self.ai().towns.rec[usize::from(t)];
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
                && units::SPECIAL_ABILITY_FLAGS[self.units[u].unit_id.index()]
                    & special_ability::RESOURCE_CONTAINER
                    != 0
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
