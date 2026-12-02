//! Towns (`computer-ai.md` 4): `start_town`, a town's members and its request list.

use super::{AiState, BuildingAi, NONE, Town, TownRequest, UnitAi, WorkerAi, flag};
use crate::game::Game;
use crate::list::Slot;
use crate::setup::player_kind;
use crate::unit::status;
use broodling_rules::OrderId;
use broodling_rules::generated::units;

/// units.dat special flags.
const BUILDING: u32 = 0x1;
const WORKER: u32 = 0x8;
const LARVA: u16 = 0x23;
const EGG: u16 = 0x24;
const OVERLORD: u16 = 0x2a;
const GEYSER: u16 = 0xbc;
const HATCHERY: u16 = 0x83;
const LAIR: u16 = 0x84;
const HIVE: u16 = 0x85;
/// Computer AI and Spread Creep.
const COMPUTER_AI: u8 = 0x9c;
const SPREAD_CREEP: u8 = 0x66;

/// The race's town hall and gas building (Zerg, Terran, Protoss).
pub(super) const TOWN_HALL: [u16; 3] = [0x83, 0x6a, 0x9a];
pub(super) const GAS_BUILDING: [u16; 3] = [0x95, 0x6e, 0x9d];

impl Game {
    /// The AI state, in a game that has it.
    pub(crate) fn ai(&self) -> &AiState {
        self.ai.as_deref().expect("a computer game's AI state")
    }

    pub(crate) fn ai_mut(&mut self) -> &mut AiState {
        self.ai.as_deref_mut().expect("a computer game's AI state")
    }

    /// `get_ai_town_count`: the player's towns.
    pub(super) fn ai_town_count(&self, p: usize) -> u32 {
        self.ai
            .as_deref()
            .map_or(0, |a| a.towns.iter(a.town_lists[p]).count() as u32)
    }

    /// `insert_ai_unit_request`: for a computer's town, the first empty entry of
    /// its request list gets `count << 3 | kind << 1 | flag`, the priority and the id. Nothing
    /// is merged with an earlier entry.
    pub(super) fn insert_town_request(
        &mut self,
        town: u16,
        kind: u8,
        count: u8,
        id: u16,
        priority: u8,
        flag: u8,
    ) {
        let ai = self.ai_mut();
        let t = &ai.towns.rec[usize::from(town)];
        if self.players.kinds[usize::from(t.player)] != player_kind::COMPUTER {
            return;
        }
        let t = &mut self.ai_mut().towns.rec[usize::from(town)];
        if let Some(e) = t.requests.iter_mut().find(|e| e.flags_and_count < 8) {
            *e = TownRequest {
                flags_and_count: (count << 3) | (kind << 1) | flag,
                priority,
                id,
            };
        }
    }

    /// The race index (0 Zerg, 1 Terran, 2 Protoss) of a player, if it is one of the three.
    pub(super) fn ai_race(&self, p: usize) -> Option<usize> {
        let r = usize::from(self.players.races[p]);
        (r < 3).then_some(r)
    }

    /// The `start_town` opcode: `aiscript_start_town` at the
    /// script's centre, with the resource area its flags carry. False when the player has no
    /// unit, which frees the script.
    pub(super) fn ai_start_town(&mut self, s: u16) -> bool {
        let rec = self.scripts.pool.rec[usize::from(s)];
        let p = rec.player as u8;
        if self.units.players[usize::from(p)].is_empty() {
            return false;
        }
        let first_town = self.ai().town_lists[usize::from(p)] == NONE;
        if first_town && self.ai().guard_lists[usize::from(p)] != NONE {
            self.ai_unbuilt("remove_unassigned_guard_ai");
        }
        let (x, y) = (rec.center.0 as i16, rec.center.1 as i16);
        let ai = self.ai_mut();
        let mut head = ai.town_lists[usize::from(p)];
        let Some(t) = ai.towns.alloc_front(&mut head) else {
            return false;
        };
        ai.town_lists[usize::from(p)] = head;
        // `allocate_ai_town`: the worker count, the battle countdown and the two
        // list heads keep what the slot last held.
        let town = &mut ai.towns.rec[usize::from(t)];
        town.player = p;
        town.position = crate::geom::Point { x, y };
        town.inited = 0;
        town.resource_area = 0;
        town.worker_limit = 0;
        town.main_building = Slot::NONE;
        town.building_scv = Slot::NONE;
        town.mineral = Slot::NONE;
        town.gas_buildings = [Slot::NONE; 3];
        town.requests = [TownRequest::default(); super::TOWN_REQUESTS];
        let area = (rec.flags >> 3) as u8;
        town.resource_area = area;
        town.resource_units_not_set = u8::from(area != 0);
        let mut members = self.query.take();
        members.extend(self.units.player_units(p));
        for &u in &members {
            let r = &self.units[u];
            if r.held.ai != UnitAi::None || self.removed_or_dying(u) {
                continue;
            }
            if self.ai_assignment_blocked(u) {
                continue;
            }
            self.add_town_unit_ai(t, u);
        }
        members.clear();
        self.query.give(members);
        let campaign = self.ai().players[usize::from(p)].flags & flag::CAMPAIGN != 0;
        if !campaign {
            self.activate_ai_regions_around_town(p, x, y, if first_town { 5 } else { 2 });
            self.initialize_ai_town_choke_regions(p, x, y);
        }
        self.scripts.pool.rec[usize::from(s)].town = t;
        // `mark_ai_player_started`; the difficulty is the global byte, always 1.
        let a = &mut self.ai_mut().players[usize::from(p)];
        a.flags |= flag::STARTED;
        a.difficulty = 1;
        if self.players.kinds[usize::from(p)] == player_kind::COMPUTER {
            for r in 0..self.ai().region_count {
                self.ai_step_region(p, r);
            }
        }
        true
    }

    /// `ai_unit_has_assignment_blocking_state`, not read: true would keep the
    /// unit out of the town. No starting unit is in such a state *(inferred)*.
    fn ai_assignment_blocked(&mut self, u: Slot) -> bool {
        let _ = u;
        false
    }

    /// `add_town_unit_ai`.
    pub(super) fn add_town_unit_ai(&mut self, t: u16, u: Slot) {
        let id = self.units[u].unit_id;
        let special = units::SPECIAL_ABILITY_FLAGS[id.index()];
        let now = self.triggers.elapsed_seconds;
        if special & WORKER != 0 {
            let ai = self.ai_mut();
            let mut head = ai.towns.rec[usize::from(t)].workers;
            let Some(w) = ai.workers.alloc_front(&mut head) else {
                return;
            };
            ai.towns.rec[usize::from(t)].workers = head;
            ai.workers.rec[usize::from(w)] = WorkerAi {
                ai_type: 2,
                target_resource: 1,
                reassign_count: 0,
                wait_timer: 0,
                last_update: now,
                parent: u,
                town: t,
            };
            // `unit_clear_current_harvest_target`.
            self.units[u].worker.current_harvest_target = Slot::NONE;
            self.units[u].held.ai = UnitAi::Worker(w);
            let town = &mut self.ai_mut().towns.rec[usize::from(t)];
            town.worker_count = town.worker_count.wrapping_add(1);
            return;
        }
        let building = special & BUILDING != 0 && id.0 != GEYSER;
        if !(building || matches!(id.0, LARVA | EGG | OVERLORD)) {
            return;
        }
        let ai = self.ai_mut();
        let mut head = ai.towns.rec[usize::from(t)].buildings;
        let Some(b) = ai.buildings.alloc_front(&mut head) else {
            return;
        };
        ai.towns.rec[usize::from(t)].buildings = head;
        ai.buildings.rec[usize::from(b)] = BuildingAi {
            ai_type: 3,
            parent: u,
            town: t,
            ..BuildingAi::default()
        };
        self.units[u].held.ai = UnitAi::Building(b);
        if matches!(id.0, HATCHERY | LAIR | HIVE)
            && self.units[u].status_flags & status::COMPLETED != 0
        {
            self.issue_immediate_order_without_target(u, OrderId(COMPUTER_AI));
            self.set_secondary_order(u, OrderId(SPREAD_CREEP));
        }
        let p = usize::from(self.units[u].player);
        if self.ai().players[p].flags & flag::CAMPAIGN == 0 {
            self.mark_ai_region_for_town_unit(p as u8, u);
        } else {
            self.ai_unbuilt("a campaign AI's town building");
        }
        let race = self.ai_race(p);
        let town = &mut self.ai_mut().towns.rec[usize::from(t)];
        if town.inited == 0 {
            town.inited = 1;
            town.mineral = Slot::NONE;
            town.gas_buildings = [Slot::NONE; 3];
        }
        let hall = race.is_some_and(|r| TOWN_HALL[r] == id.0);
        if hall || self.is_active_town_hall(u) {
            let town = &mut self.ai_mut().towns.rec[usize::from(t)];
            if town.main_building.is_none() {
                town.main_building = u;
            }
        } else if race.is_some_and(|r| GAS_BUILDING[r] == id.0) || id.0 == GEYSER {
            let town = &mut self.ai_mut().towns.rec[usize::from(t)];
            if let Some(g) = town.gas_buildings.iter_mut().find(|g| g.is_none()) {
                *g = u;
            }
            if town.resource_area != 0 {
                town.resource_units_not_set = 1;
            }
        }
    }

    /// `count_ai_town_units_by_completion_state` against `n`, which is first
    /// capped at the resource area's worker capacity for the race's worker: whether the town
    /// has `n` of the type (completed only, or also queued).
    pub(super) fn ai_town_has_built(&mut self, t: u16, n: u8, unit: u16, completed: bool) -> bool {
        let _ = (t, n, unit, completed);
        self.ai_unbuilt("wait_build");
        true
    }

    /// `clear_ai_attack_region_states` ((unnamed)'s tail).
    pub(super) fn ai_clear_attack_regions(&mut self, p: usize) {
        let _ = p;
        self.ai_unbuilt("clear_ai_attack_region_states");
    }
}

impl Town {
    /// Whether the entry list is empty from `i` on.
    pub fn request_end(&self) -> usize {
        self.requests
            .iter()
            .position(|e| e.flags_and_count < 8)
            .unwrap_or(super::TOWN_REQUESTS)
    }
}
