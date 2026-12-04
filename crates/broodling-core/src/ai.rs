//! The computer AI (`docs/spec/computer-ai.md`): its state and its step.
//!
//! A game holds the script pool always, since a trigger may run a script for any player
//! (`map-settings.md` 6), and the rest only when a slot is a computer: a game without one pays a
//! discriminant. Every record lives in a fixed pool ([`pool`]) whose slots are the game's own,
//! and every reference between records, or from a unit, is a slot.

mod abilities;
mod army;
mod assault;
mod attack;
mod bunkers;
mod campaign;
mod chokes;
mod defense;
mod detection;
mod expand;
mod frame;
mod guard;
mod heap;
mod hit;
mod meld;
mod membership;
mod military;
mod moves;
mod ops;
mod placement;
mod planner;
pub mod pool;
mod prepare;
mod producers;
mod region_targets;
mod regions;
mod reinforce;
mod rush;
pub mod scripts;
mod spell_filters;
mod spell_targets;
mod spells;
mod spending;
mod start;
mod targets;
#[cfg(test)]
mod tests;
mod towns;
mod transports;
mod units;
mod upgrades;
mod utility;

use crate::geom::Point;
use crate::list::Slot;
use crate::recopy::Recopy;
pub use chokes::ChokeEdits;
pub use pool::{NONE, Pool};
pub use scripts::{Script, Scripts};

/// The players with AI data: slots 0 to 7.
pub const PLAYERS: usize = 8;
/// Pool sizes (`initialize_ai_state`).
pub const TOWNS: usize = 100;
pub const WORKERS: usize = 1000;
pub const BUILDINGS: usize = 1000;
pub const MILITARY: usize = 1000;
pub const GUARDS: usize = 1000;
/// The region slots the region step counts through, whatever the map's region count.
pub const REGION_SLOTS: u32 = 2500;
/// Spending requests a player's heap holds.
pub const REQUESTS: usize = 63;
/// Entries of a town's request list.
pub const TOWN_REQUESTS: usize = 100;

/// What a unit's AI pointer (unit +0x1C8) names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum UnitAi {
    #[default]
    None,
    Guard(u16),
    Worker(u16),
    Building(u16),
    Military(u16),
}

/// What a spending request's or a train queue slot's context pointer names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Context {
    #[default]
    None,
    Town(u16),
    /// A region of a player's array: (player, region).
    Region(u8, u16),
    Guard(u16),
    Unit(Slot),
}

/// One spending request (`AiSpendingRequest`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Request {
    pub priority: u8,
    /// 1 military, 2 guard, 3 a town's non-worker, 4 worker, 5 upgrade, 6 tech, 7 add-on, 8
    /// special.
    pub kind: u8,
    pub id: u16,
    pub context: Context,
}

/// A player's AI data (`PlayerAiData`, 0x4E8 bytes in the 32-bit build). Fields keep the
/// game's widths; `unknown` holds the bytes no read has named, at their offsets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PlayerAi {
    pub mineral_need: u32,
    pub gas_need: u32,
    pub supply_need: u32,
    pub minerals_available: u32,
    pub gas_available: u32,
    pub supply_available: u32,
    pub requests: [Request; REQUESTS],
    pub request_count: u8,
    /// +0x211: set when a placement failed; counted down each spending turn.
    pub placement_failed: u8,
    pub nuke_rate_minutes: u8,
    pub unk_attack: u8,
    pub previous_nuke_timer: u32,
    pub flags: u16,
    pub panic_script_pos: u16,
    pub max_region_strength_need: u16,
    pub attack_grouping_region: u16,
    /// The unit `train` waits for, plus one.
    pub train_unit_id: u16,
    pub default_min_strength: u8,
    pub defense_priority_base: u8,
    pub request_stamp_second: u32,
    pub last_attack_second: u32,
    /// +0x22C..+0x22E: three countdowns each spending turn decrements.
    pub cooldowns: [u8; 3],
    pub difficulty: u8,
    pub attack_force: [u16; 64],
    pub defense_units: [[u16; 20]; 8],
    pub build_limits: [u8; 228],
    pub free_medic: Slot,
    pub gencmd_area: [i32; 4],
}

impl Default for PlayerAi {
    fn default() -> Self {
        Self {
            mineral_need: 0,
            gas_need: 0,
            supply_need: 0,
            minerals_available: 0,
            gas_available: 0,
            supply_available: 0,
            requests: [Request::default(); REQUESTS],
            request_count: 0,
            placement_failed: 0,
            nuke_rate_minutes: 0,
            unk_attack: 0,
            previous_nuke_timer: 0,
            flags: 0,
            panic_script_pos: 0,
            max_region_strength_need: 0,
            attack_grouping_region: 0,
            train_unit_id: 0,
            default_min_strength: 0,
            defense_priority_base: 0,
            request_stamp_second: 0,
            last_attack_second: 0,
            cooldowns: [0; 3],
            difficulty: 0,
            attack_force: [0; 64],
            defense_units: [[0; 20]; 8],
            build_limits: [0; 228],
            free_medic: Slot::NONE,
            gencmd_area: [0; 4],
        }
    }
}

/// `PlayerAi::flags` bits.
pub mod flag {
    /// A spending turn has run.
    pub const SPENT: u16 = 0x1;
    /// `start_town` has run: the player spends.
    pub const STARTED: u16 = 0x2;
    /// `defaultbuild_off`: an idle producer makes no default army.
    pub const DEFAULT_BUILD_OFF: u16 = 0x4;
    pub const TRANSPORTS_OFF: u16 = 0x8;
    pub const FARMS_NOTIMING: u16 = 0x10;
    /// Not a melee AI: set for every player of a game whose computers start no melee script.
    pub const CAMPAIGN: u16 = 0x20;
    /// A military request was made since the defense priority last decayed.
    pub const REQUESTED: u16 = 0x40;
    pub const CREEP: u16 = 0x80;
    /// An attack preparation got past its gates (`set_ai_player_flag_0x100`).
    pub const ATTACK_PREPARED: u16 = 0x100;
    /// The army strength comparison: military requests that do not bypass it are dropped.
    pub const ARMY_COMPARED: u16 = 0x200;
    /// Set at each spending turn's town step and cleared by a campaign AI's upgrade or tech
    /// request in it: `wait_upgrades` waits while it is clear.
    pub const UPGRADES_DONE: u16 = 0x400;
}

/// One entry of a town's request list (`TownReq`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TownRequest {
    /// `count << 3 | kind << 1 | flag`; below 8 the entry is empty.
    pub flags_and_count: u8,
    pub priority: u8,
    pub id: u16,
}

/// A town (`AiTown`, 0x1CC bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Town {
    pub workers: u16,
    pub buildings: u16,
    pub player: u8,
    pub inited: u8,
    pub worker_count: u8,
    pub worker_limit: u8,
    pub resource_area: u8,
    pub resource_units_not_set: u8,
    pub in_battle: u8,
    pub unk1f: u8,
    pub position: Point,
    pub main_building: Slot,
    pub building_scv: Slot,
    pub mineral: Slot,
    pub gas_buildings: [Slot; 3],
    pub requests: [TownRequest; TOWN_REQUESTS],
}

impl Default for Town {
    fn default() -> Self {
        Self {
            workers: NONE,
            buildings: NONE,
            player: 0,
            inited: 0,
            worker_count: 0,
            worker_limit: 0,
            resource_area: 0,
            resource_units_not_set: 0,
            in_battle: 0,
            unk1f: 0,
            position: Point::default(),
            main_building: Slot::NONE,
            building_scv: Slot::NONE,
            mineral: Slot::NONE,
            gas_buildings: [Slot::NONE; 3],
            requests: [TownRequest::default(); TOWN_REQUESTS],
        }
    }
}

/// A worker's AI (`WorkerAi`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WorkerAi {
    pub ai_type: u8,
    /// 1 minerals; 2, 3, 4 the first, second, third gas.
    pub target_resource: u8,
    pub reassign_count: u8,
    pub wait_timer: u8,
    /// In elapsed seconds.
    pub last_update: u32,
    pub parent: Slot,
    pub town: u16,
}

impl Default for WorkerAi {
    fn default() -> Self {
        Self {
            ai_type: 0,
            target_resource: 0,
            reassign_count: 0,
            wait_timer: 0,
            last_update: 0,
            parent: Slot::NONE,
            town: NONE,
        }
    }
}

/// A building's (or larva's, egg's, overlord's) AI (`BuildingAi`): what each of its unit's
/// five build queue slots was queued for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BuildingAi {
    pub ai_type: u8,
    pub queue_kind: [u8; 5],
    pub parent: Slot,
    pub town: u16,
    pub queue_context: [Context; 5],
}

impl Default for BuildingAi {
    fn default() -> Self {
        Self {
            ai_type: 0,
            queue_kind: [0; 5],
            parent: Slot::NONE,
            town: NONE,
            queue_context: [Context::None; 5],
        }
    }
}

/// A military unit's AI (`MilitaryAi`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MilitaryAi {
    pub ai_type: u8,
    pub unk9: u8,
    pub unka: u16,
    pub parent: Slot,
    /// Its region: (player, region).
    pub region: (u8, u16),
}

impl Default for MilitaryAi {
    fn default() -> Self {
        Self {
            ai_type: 0,
            unk9: 0,
            unka: 0,
            parent: Slot::NONE,
            region: (0, NONE),
        }
    }
}

/// A guard's AI (`GuardAi`): a unit the AI keeps, or replaces, at a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GuardAi {
    pub ai_type: u8,
    pub times_died: u8,
    pub parent: Slot,
    pub unit_id: u16,
    pub home: Point,
    pub other_home: Point,
    pub previous_update: u32,
}

impl Default for GuardAi {
    fn default() -> Self {
        Self {
            ai_type: 0,
            times_died: 0,
            parent: Slot::NONE,
            unit_id: 0,
            home: Point::default(),
            other_home: Point::default(),
            previous_update: 0,
        }
    }
}

/// A region as one player's AI sees it (`AiRegion`, 0x34 bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AiRegion {
    pub id: u16,
    pub target_region: u16,
    pub player: u8,
    pub state: u8,
    pub defense_priority_add: u8,
    pub state_timer: u8,
    pub flags: u8,
    pub reinforcement_wait: u8,
    pub ground_unit_count: u16,
    pub needed_ground_strength: u16,
    pub needed_air_strength: u16,
    pub local_ground_strength: u16,
    pub local_air_strength: u16,
    pub all_ground_strength: u16,
    pub all_air_strength: u16,
    pub enemy_air_strength: u16,
    pub enemy_ground_strength: u16,
    pub air_target: Slot,
    pub ground_target: Slot,
    pub slowest_military: Slot,
    pub detector: Slot,
    /// The head of its military list.
    pub military: u16,
}

impl AiRegion {
    /// Region `id` of `player` as `reset_ai_regions` leaves it.
    pub const fn new(player: u8, id: u16) -> Self {
        Self {
            id,
            target_region: 0,
            player,
            state: 0,
            defense_priority_add: 0,
            state_timer: 0,
            flags: 0,
            reinforcement_wait: 0,
            ground_unit_count: 0,
            needed_ground_strength: 0,
            needed_air_strength: 0,
            local_ground_strength: 0,
            local_air_strength: 0,
            all_ground_strength: 0,
            all_air_strength: 0,
            enemy_air_strength: 0,
            enemy_ground_strength: 0,
            air_target: Slot::NONE,
            ground_target: Slot::NONE,
            slowest_military: Slot::NONE,
            detector: Slot::NONE,
            military: NONE,
        }
    }
}

/// The AI's step counters (`initialize_ai_state`, `step_ai_frame`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Counters {
    /// The spending turn's countdown (init 60).
    pub spending: u32,
    /// The target-ignore reset's two countdowns (init 15 and 6) and its request.
    pub ignore_reset: u32,
    pub ignore_reset2: u32,
    pub ignore_request: u32,
    /// The region step's cursors.
    pub region_player: u32,
    pub region: u32,
    /// Whose turn the spending and the expansion planner serve last.
    pub spending_player: u32,
    pub expansion_player: u32,
}

impl Default for Counters {
    fn default() -> Self {
        Self {
            spending: 60,
            ignore_reset: 15,
            ignore_reset2: 6,
            ignore_request: 0,
            region_player: 0,
            region: 0,
            spending_player: 0,
            expansion_player: 0,
        }
    }
}

/// Everything the computer AI keeps beyond the scripts, for a game with a computer player.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AiState {
    pub players: [PlayerAi; PLAYERS],
    pub counters: Counters,
    pub towns: Pool<Town>,
    /// Each player's town list head.
    pub town_lists: [u16; PLAYERS],
    pub workers: Pool<WorkerAi>,
    pub buildings: Pool<BuildingAi>,
    pub military: Pool<MilitaryAi>,
    pub guards: Pool<GuardAi>,
    /// Each player's guard list head.
    pub guard_lists: [u16; PLAYERS],
    /// The map's pathing region count: each player's region array is that long.
    pub region_count: u16,
    /// Player `p`'s region `r` at `p * region_count + r`.
    pub regions: Box<[AiRegion]>,
    /// The transport reachability memo: a byte per region slot per player, then each row's
    /// second and source region (`ai_region_reachability`).
    pub reachability: Box<[u8]>,
    pub reachability_ticks: [u32; PLAYERS],
    pub reachability_sources: [u32; PLAYERS],
    /// The resource area table (`gathering.md` 2.5), which the AI reads and recounts.
    pub resource_areas: AreaTable,
    /// The choke regions the last town's activation found, which placement
    /// reads. Not in the dumps.
    pub chokes: Vec<u16>,
    /// The activation flood's visited marks, by region: scratch.
    pub visited: Box<[bool]>,
    /// `ai_spell_target_force`: the last force argument of the Storm, Spawn
    /// Broodlings, Irradiate and Maelstrom searches, which the Plague, Ensnare and Stasis
    /// filters read without setting (`computer-ai-spells.md` 3.1). Not in the dumps.
    pub spell_force: bool,
    /// `ai_town_migration_in_progress`: set while a town's units move to
    /// another, so that their removal does not migrate or recycle the town again. Scratch.
    pub migrating: bool,
    /// `ai_carrier_focus_updated_this_frame`: an Interceptor's gated step has
    /// drawn the units with AI to its Carrier this frame. Cleared as the unit step begins.
    pub carrier_focus_done: bool,
}

/// The resource area table (`resource_areas`): the areas `rebuild_resource_areas` numbered,
/// the AI's bytes of each record, and the recount's countdown.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct AreaTable {
    /// Area `i + 1` at index `i`.
    pub areas: Vec<crate::resource_areas::ResourceArea>,
    /// Each record's last 32 bytes, by record (250, record 0 unused).
    pub rest: Box<[[u8; 32]]>,
    pub frames_till_update: u32,
}

impl AreaTable {
    pub const RECORDS: usize = 250;

    pub fn new(areas: Vec<crate::resource_areas::ResourceArea>) -> Self {
        Self {
            areas,
            rest: vec![[0; 32]; Self::RECORDS].into_boxed_slice(),
            frames_till_update: 0,
        }
    }

    pub fn used_count(&self) -> u32 {
        self.areas.len() as u32
    }
}

impl Recopy for AreaTable {
    fn recopy(&mut self, src: &Self) {
        let Self {
            areas,
            rest,
            frames_till_update,
        } = self;
        areas.recopy(&src.areas);
        rest.recopy(&src.rest);
        *frames_till_update = src.frames_till_update;
    }
}

impl AiState {
    /// The state `initialize_ai_state` and `rebuild_ai_pathing_state` leave, for a map of
    /// `region_count` regions.
    pub fn new(region_count: u16) -> Self {
        let mut players = [PlayerAi::default(); PLAYERS];
        for p in &mut players {
            p.default_min_strength = 100;
            p.difficulty = 1;
        }
        let regions = (0..PLAYERS as u8)
            .flat_map(|p| (0..region_count).map(move |r| AiRegion::new(p, r)))
            .collect();
        Self {
            players,
            counters: Counters::default(),
            towns: Pool::new(TOWNS),
            town_lists: [NONE; PLAYERS],
            workers: Pool::new(WORKERS),
            buildings: Pool::new(BUILDINGS),
            military: Pool::new(MILITARY),
            guards: Pool::new(GUARDS),
            guard_lists: [NONE; PLAYERS],
            region_count,
            regions,
            reachability: vec![0; PLAYERS * REGION_SLOTS as usize].into_boxed_slice(),
            reachability_ticks: [0; PLAYERS],
            reachability_sources: [0; PLAYERS],
            resource_areas: AreaTable::new(Vec::new()),
            chokes: Vec::with_capacity(64),
            visited: vec![false; usize::from(region_count)].into_boxed_slice(),
            spell_force: false,
            migrating: false,
            carrier_focus_done: false,
        }
    }

    /// Player `p`'s region `r`.
    pub fn region(&self, p: u8, r: u16) -> &AiRegion {
        &self.regions[usize::from(p) * usize::from(self.region_count) + usize::from(r)]
    }

    pub fn region_mut(&mut self, p: u8, r: u16) -> &mut AiRegion {
        &mut self.regions[usize::from(p) * usize::from(self.region_count) + usize::from(r)]
    }
}

impl Recopy for AiState {
    fn recopy(&mut self, src: &Self) {
        let Self {
            players,
            counters,
            towns,
            town_lists,
            workers,
            buildings,
            military,
            guards,
            guard_lists,
            region_count,
            regions,
            reachability,
            reachability_ticks,
            reachability_sources,
            resource_areas,
            chokes,
            visited,
            spell_force,
            migrating,
            carrier_focus_done,
        } = self;
        players.clone_from(&src.players);
        *counters = src.counters;
        towns.recopy(&src.towns);
        *town_lists = src.town_lists;
        workers.recopy(&src.workers);
        buildings.recopy(&src.buildings);
        military.recopy(&src.military);
        guards.recopy(&src.guards);
        *guard_lists = src.guard_lists;
        *region_count = src.region_count;
        regions.recopy(&src.regions);
        reachability.recopy(&src.reachability);
        *reachability_ticks = src.reachability_ticks;
        *reachability_sources = src.reachability_sources;
        resource_areas.recopy(&src.resource_areas);
        chokes.recopy(&src.chokes);
        visited.recopy(&src.visited);
        *spell_force = src.spell_force;
        *migrating = src.migrating;
        *carrier_focus_done = src.carrier_focus_done;
    }

    fn reserve_like(&mut self, src: &Self) {
        self.chokes.reserve_like(&src.chokes);
        self.resource_areas
            .areas
            .reserve_like(&src.resource_areas.areas);
    }
}
