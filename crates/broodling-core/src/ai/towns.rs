//! Towns (`computer-ai-towns.md` 1): `start_town`, `start_areatown`, a town's members and its
//! request list.

use super::{AiState, BuildingAi, NONE, TownRequest, UnitAi, WorkerAi, flag};
use crate::game::Game;
use crate::geom::Point;
use crate::list::Slot;
use crate::setup::player_kind;
use crate::unit::status;
use broodling_rules::OrderId;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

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
pub(super) const WORKER_TYPE: [u16; 3] = [0x29, 0x07, 0x40];

/// The Zerg buildings a type morphs into, which a town's count of the type includes.
fn morph_results(id: u16) -> &'static [u16] {
    match id {
        0x83 => &[0x84, 0x85],
        0x84 => &[0x85],
        0x8d => &[0x89],
        0x8f => &[0x92, 0x90],
        _ => &[],
    }
}

/// Precomputed per-type counts for one town's `ai_town_unit_count(t, id, false)` queries.
pub(super) struct TownUnitCounts {
    /// Total count from workers and buildings for each exact unit id `0..228`.
    exact: [u16; 228],
    /// Building-only counts for the five Zerg morph results (`0x84, 0x85, 0x89, 0x90, 0x92`).
    morph: [u16; 5],
}

impl TownUnitCounts {
    fn morph_slot(id: u16) -> Option<usize> {
        match id {
            0x84 => Some(0),
            0x85 => Some(1),
            0x89 => Some(2),
            0x90 => Some(3),
            0x92 => Some(4),
            _ => None,
        }
    }

    /// Count of `unit` in the town (matching `ai_town_unit_count(t, unit, false)`), or `None`
    /// for ids past the 228-entry table.
    pub(super) fn get(&self, unit: u16) -> Option<u32> {
        let i = usize::from(unit);
        if i >= 228 {
            return None;
        }
        let mut n = u32::from(self.exact[i]);
        for &m in morph_results(unit) {
            if let Some(s) = Self::morph_slot(m) {
                n += u32::from(self.morph[s]);
            }
        }
        Some(n)
    }
}

impl Game {
    /// One-pass tabulation of `ai_town_unit_count(t, _, false)` for all unit types in town `t`.
    pub(super) fn town_unit_counts(&self, t: u16) -> TownUnitCounts {
        let mut counts = TownUnitCounts {
            exact: [0; 228],
            morph: [0; 5],
        };
        let ai = self.ai();
        let town = &ai.towns.rec[usize::from(t)];
        let mut add = |id: u16, is_building: bool| {
            if id < 228 {
                counts.exact[usize::from(id)] += 1;
                if is_building && let Some(s) = TownUnitCounts::morph_slot(id) {
                    counts.morph[s] += 1;
                }
            }
        };
        let mut tally = |u: Slot, is_building: bool| {
            let r = &self.units[u];
            let own = r.unit_id.0;
            add(own, is_building);
            let current = r.build_queue[usize::from(r.current_build_slot) % 5];
            if units::SPECIAL_ABILITY_FLAGS[r.unit_id.index()] & special_ability::WORKER != 0 {
                let constructing = (matches!(r.order.0, 0x1e | 0x21 | 0x22)
                    && r.order_target.unit.is_some())
                    || (matches!(r.secondary_order.0, 0x26 | 0x3f)
                        && r.secondary_order_target.unit.is_some());
                if !constructing
                    && current != own
                    && matches!(r.order.0, 0x19 | 0x1a | 0x1e | 0x1f | 0x46)
                {
                    add(current, is_building);
                }
            } else if matches!(own, EGG | 0x3b | 0x61) || matches!(r.order.0, 0x2b | 0x2d) {
                if current != own {
                    add(current, is_building);
                }
            } else {
                for &q in &r.build_queue {
                    if q != own {
                        add(q, is_building);
                    }
                }
            }
        };
        for w in ai.workers.iter(town.workers) {
            tally(ai.workers.rec[usize::from(w)].parent, false);
        }
        for b in ai.buildings.iter(town.buildings) {
            tally(ai.buildings.rec[usize::from(b)].parent, true);
        }
        counts
    }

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
    /// its request list but the last gets `count << 3 | kind << 1 | flag`, the priority and the
    /// id. Nothing is merged with an earlier entry.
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
        // The last entry is never written: the scan stops before it.
        let last = super::TOWN_REQUESTS - 1;
        if let Some(e) = t.requests[..last]
            .iter_mut()
            .find(|e| e.flags_and_count < 8)
        {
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
    /// script's center, with the resource area its flags carry. False when the player has no
    /// unit, which frees the script.
    pub(super) fn ai_start_town(&mut self, s: u16) -> bool {
        let rec = self.scripts.pool.rec[usize::from(s)];
        let p = rec.player as u8;
        if self.units.players[usize::from(p)].is_empty() {
            return false;
        }
        let first_town = self.ai().town_lists[usize::from(p)] == NONE;
        if first_town {
            self.remove_unassigned_guard_ai(usize::from(p));
        }
        let (x, y) = (rec.center.0 as i16, rec.center.1 as i16);
        let Some(t) = self.allocate_ai_town(p, Point { x, y }, (rec.flags >> 3) as u8) else {
            return false;
        };
        let mut members = self.query.take();
        members.extend(self.units.player_units(p));
        for &u in &members {
            let r = &self.units[u];
            if r.ai != UnitAi::None || self.removed_or_dying(u) {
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
        self.ai_town_started(s, t, p);
        true
    }

    /// The `start_areatown` opcode (`aiscript_start_areatown`): a town
    /// of the player's units in the script's area (its corners cut to 16 bits, in border-query
    /// order), each without AI joining it. It stands on the last town hall among them, else the
    /// first worker, else the area's middle. No guard is cleared, no region activated. False
    /// when the area holds none of the player's units, which frees the script.
    pub(super) fn ai_start_areatown(&mut self, s: u16) -> bool {
        let rec = self.scripts.pool.rec[usize::from(s)];
        let p = rec.player as u8;
        let [l, top, r, b] = rec.area.map(|v| v as i16);
        let mut found = self.query.take();
        self.finder
            .border_query(crate::finder::Rect::new(l, top, r, b), &mut found);
        found.retain(|&u| self.units[u].player == p);
        let town = if found.is_empty() {
            None
        } else {
            self.allocate_ai_town(p, Point::default(), (rec.flags >> 3) as u8)
        };
        if let Some(t) = town {
            let mut center = Slot::NONE;
            for &u in &found {
                if self.units[u].ai != UnitAi::None {
                    continue;
                }
                self.add_town_unit_ai(t, u);
                match self.units[u].unit_id.0 {
                    0x07 | 0x29 | 0x40 if center.is_none() => center = u,
                    0x6a | HATCHERY | LAIR | HIVE | 0x9a => center = u,
                    _ => {}
                }
            }
            let at = if center.is_some() {
                self.units[center].flingy.position
            } else {
                let mid = |a: i32, b: i32| a.wrapping_add(b.wrapping_sub(a) / 2) as i16;
                Point {
                    x: mid(rec.area[0], rec.area[2]),
                    y: mid(rec.area[1], rec.area[3]),
                }
            };
            self.ai_mut().towns.rec[usize::from(t)].position = at;
        }
        found.clear();
        self.query.give(found);
        let Some(t) = town else {
            return false;
        };
        self.ai_town_started(s, t, p);
        true
    }

    /// `allocate_ai_town`: the free head onto the front of the player's list.
    /// The worker count, the battle countdown and the two list heads keep what the slot last
    /// held. Then the town's resource area, as `start_town` and `start_areatown` set it.
    fn allocate_ai_town(&mut self, p: u8, at: Point, area: u8) -> Option<u16> {
        let ai = self.ai_mut();
        let mut head = ai.town_lists[usize::from(p)];
        let t = ai.towns.alloc_front(&mut head)?;
        ai.town_lists[usize::from(p)] = head;
        let town = &mut ai.towns.rec[usize::from(t)];
        town.player = p;
        town.position = at;
        town.inited = 0;
        town.worker_limit = 0;
        town.main_building = Slot::NONE;
        town.building_scv = Slot::NONE;
        town.mineral = Slot::NONE;
        town.gas_buildings = [Slot::NONE; 3];
        town.requests = [TownRequest::default(); super::TOWN_REQUESTS];
        town.resource_area = area;
        town.resource_units_not_set = u8::from(area != 0);
        Some(t)
    }

    /// The tail both town opcodes share: the script keeps the town, the player is marked
    /// started, and a computer's regions are each stepped once.
    fn ai_town_started(&mut self, s: u16, t: u16, p: u8) {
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
    }

    /// `ai_unit_has_assignment_blocking_state`: incomplete (a unit still in
    /// training, too), or in order 0x6A or 0x96. Such a unit joins no town.
    pub(super) fn ai_assignment_blocked(&self, u: Slot) -> bool {
        let r = &self.units[u];
        r.status_flags & status::COMPLETED == 0 || matches!(r.order.0, 0x6a | 0x96)
    }

    /// `add_town_unit_ai`.
    pub(super) fn add_town_unit_ai(&mut self, t: u16, u: Slot) {
        let id = self.units[u].unit_id;
        let special = units::SPECIAL_ABILITY_FLAGS[id.index()];
        let now = self.triggers.elapsed_seconds;
        if special & special_ability::WORKER != 0 {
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
            self.units[u].ai = UnitAi::Worker(w);
            let town = &mut self.ai_mut().towns.rec[usize::from(t)];
            town.worker_count = town.worker_count.wrapping_add(1);
            return;
        }
        let building = special & special_ability::BUILDING != 0 && id.0 != GEYSER;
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
        self.units[u].ai = UnitAi::Building(b);
        if matches!(id.0, HATCHERY | LAIR | HIVE)
            && self.units[u].status_flags & status::COMPLETED != 0
        {
            self.issue_immediate_order_without_target(u, OrderId(COMPUTER_AI));
            self.set_secondary_order(u, OrderId(SPREAD_CREEP));
        }
        // A campaign AI marks only a landed building that is not a static defense or a
        // Pylon, Creep Colony included. The town's player, then the unit's below.
        let tp = self.ai().towns.rec[usize::from(t)].player;
        let campaign = self.ai().players[usize::from(tp)].flags & flag::CAMPAIGN != 0;
        if !campaign
            || (self.units[u].status_flags & status::GROUNDED_BUILDING != 0
                && !matches!(id.0, 0x7c | 0x7d | 0x8f | 0x90 | 0x92 | 0x9c | 0xa2))
        {
            self.mark_ai_region_for_town_unit(tp, u);
        }
        let p = usize::from(self.units[u].player);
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
        let town = self.ai().towns.rec[usize::from(t)];
        let p = usize::from(town.player);
        let mut n = n;
        if self.ai_race(p).is_some_and(|r| WORKER_TYPE[r] == unit) && town.resource_area != 0 {
            n = n.min(self.resource_area_worker_capacity(town.resource_area, p) as u8);
        }
        self.ai_town_unit_count(t, unit, completed) >= u32::from(n)
    }

    /// `count_ai_town_units_by_completion_state` and the town step's count of what
    /// a request already has: over the town's workers, then its buildings, a unit of the type
    /// counts one, or else what its build queue holds of it; buildings also count the type's
    /// Zerg morph results. Completed only: units of the type that are completed *(inferred)*.
    pub(super) fn ai_town_unit_count(&self, t: u16, unit: u16, completed: bool) -> u32 {
        let ai = self.ai();
        let town = &ai.towns.rec[usize::from(t)];
        let mut n = 0u32;
        let workers = ai
            .workers
            .iter(town.workers)
            .map(|w| ai.workers.rec[usize::from(w)].parent);
        for u in workers {
            n += self.ai_unit_counts_as(u, unit, completed);
        }
        let buildings = ai
            .buildings
            .iter(town.buildings)
            .map(|b| ai.buildings.rec[usize::from(b)].parent);
        for u in buildings {
            for &ty in std::iter::once(&unit).chain(morph_results(unit)) {
                n += self.ai_unit_counts_as(u, ty, completed);
            }
        }
        n
    }

    fn ai_unit_counts_as(&self, u: Slot, ty: u16, completed: bool) -> u32 {
        let r = &self.units[u];
        if completed {
            return u32::from(r.unit_id.0 == ty && r.status_flags & status::COMPLETED != 0);
        }
        if r.unit_id.0 == ty {
            1
        } else {
            self.build_queue_count(u, ty)
        }
    }

    /// `unit_build_queue_search_for_type(u, ty)`: a worker counts its building
    /// on its way to place it, unless it is already constructing; an egg, cocoon, lurker egg or
    /// a unit morphing counts its current entry; anything else every queue slot holding it.
    fn build_queue_count(&self, u: Slot, ty: u16) -> u32 {
        let r = &self.units[u];
        let current = r.build_queue[usize::from(r.current_build_slot) % 5];
        if units::SPECIAL_ABILITY_FLAGS[r.unit_id.index()] & special_ability::WORKER != 0 {
            let constructing = (matches!(r.order.0, 0x1e | 0x21 | 0x22)
                && r.order_target.unit.is_some())
                || (matches!(r.secondary_order.0, 0x26 | 0x3f)
                    && r.secondary_order_target.unit.is_some());
            if constructing {
                return 0;
            }
            return u32::from(
                current == ty && matches!(r.order.0, 0x19 | 0x1a | 0x1e | 0x1f | 0x46),
            );
        }
        if matches!(r.unit_id.0, EGG | 0x3b | 0x61) || matches!(r.order.0, 0x2b | 0x2d) {
            return u32::from(current == ty);
        }
        r.build_queue.iter().filter(|&&q| q == ty).count() as u32
    }

    /// `get_resource_area_worker_capacity(area, player)`: the area's fields, or
    /// up to twice that when its minerals (at 500 a worker) cover all the player's towns'
    /// fields, plus three a geyser.
    pub(super) fn resource_area_worker_capacity(&self, area: u8, p: usize) -> u32 {
        let ai = self.ai();
        let Some(a) = usize::from(area)
            .checked_sub(1)
            .and_then(|i| ai.resource_areas.areas.get(i))
        else {
            return 0;
        };
        let f = u32::from(a.mineral_fields);
        let b = a.minerals / 500;
        let cap = if b >= self.ai_player_mineral_fields(p) {
            b.min(2 * f)
        } else {
            f
        };
        cap + 3 * u32::from(a.geysers)
    }

    /// `get_ai_player_mineral_field_count`: the fields of the areas of the player's towns
    /// *(inferred)*.
    pub(super) fn ai_player_mineral_fields(&self, p: usize) -> u32 {
        let ai = self.ai();
        ai.towns
            .iter(ai.town_lists[p])
            .filter_map(|t| {
                let area = ai.towns.rec[usize::from(t)].resource_area;
                usize::from(area)
                    .checked_sub(1)
                    .and_then(|i| ai.resource_areas.areas.get(i))
            })
            .map(|a| u32::from(a.mineral_fields))
            .sum()
    }

    /// `propagate_ai_town_region_coverage(p, 0)` (`capt_expand`): two rings. Each
    /// pass first clears the owned flag (and 0x40 under flag 0x20) of every region it visits and
    /// marks the available neighbors of those in state 4 to 9, then activates each marked
    /// region in state 0 (state 4, owned). The first pass visits every region, the second only
    /// those of at most 10 tiles.
    pub(super) fn propagate_ai_town_region_coverage(&mut self, p: u8) {
        use super::regions::rflag;
        if usize::from(p) >= super::PLAYERS {
            return;
        }
        let Some(terrain) = self.world.terrain_arc() else {
            return;
        };
        let regions = terrain.regions();
        let n = self.ai().region_count;
        let clear = if self.campaign(p) {
            rflag::OWNED | rflag::IMPORTANT
        } else {
            rflag::OWNED
        };
        let mut mark = std::mem::take(&mut self.ai_mut().visited);
        for small_only in [false, true] {
            mark.fill(false);
            for r in 1..n {
                if small_only && regions.regions()[usize::from(r)].tile_count > 10 {
                    continue;
                }
                let reg = self.ai_mut().region_mut(p, r);
                reg.flags &= !clear;
                if reg.state > 3 {
                    let all = regions.neighbors(r);
                    let avail = &all[..all.len() - usize::from(regions.ignored_neighbors(r))];
                    for &nb in avail {
                        if let Some(m) = mark.get_mut(usize::from(nb)) {
                            *m = true;
                        }
                    }
                }
            }
            for r in 1..n {
                if mark[usize::from(r)] && self.ai().region(p, r).state == 0 {
                    self.change_ai_region_state(p, r, 4);
                    self.ai_mut().region_mut(p, r).flags |= clear;
                }
            }
        }
        mark.fill(false);
        self.ai_mut().visited = mark;
    }
}
