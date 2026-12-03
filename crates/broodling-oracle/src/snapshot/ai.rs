//! The computer AI's state (`computer-ai.md` 2): the script pool and, in a game with a computer
//! player, every AI pool, list, table and counter. Offsets: [`AiLayout`].
//!
//! The pools are slot-for-slot the engine's (`broodling_core::ai::pool`), so the AI is decoded
//! straight into the engine's records: every pointer becomes a slot, every list is relinked in
//! its order, and each pool's free list is walked from its head. Records on no list keep only
//! what matters of them: a free script's flag bits 1 and 2, which its slot's next script
//! inherits. The other fields of free records are stale and never read.

use super::layout::AiLayout;
use super::read::point;
use super::{PlayerSnap, Pools, ResourceAreas};
use crate::dump::{Dump, Range};
use crate::error::DumpError;
use crate::pool::Record;
use broodling_core::ai::{
    AiRegion, AiState, AreaTable, BuildingAi, Context, GuardAi, MilitaryAi, NONE, PLAYERS,
    PlayerAi, Request, Script, Scripts, Town, TownRequest, UnitAi, WorkerAi,
};
use broodling_core::geom::Point;
use broodling_core::list::Slot;

/// Records in each pool.
const SCRIPTS: usize = 100;
const TOWNS: usize = 100;
const UNIT_AIS: usize = 1000;
const REACH: usize = PLAYERS * 2500;

/// The AI state of one dump.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AiSnap {
    pub scripts: Scripts,
    /// Present when a player of the dump is a computer.
    pub state: Option<AiState>,
}

fn err(msg: String) -> DumpError {
    DumpError::Pool { pool: "ai", msg }
}

/// A pool's storage range and how to name its records' pointers.
struct Storage<'a> {
    name: &'static str,
    range: &'a Range,
    stride: u32,
    count: usize,
}

impl<'a> Storage<'a> {
    fn new(
        dump: &'a Dump,
        name: &'static str,
        stride: u32,
        count: usize,
    ) -> Result<Self, DumpError> {
        let range = dump.only(name)?;
        if range.len() as usize != stride as usize * count {
            return Err(err(format!("{name} is {:#x} bytes", range.len())));
        }
        Ok(Self {
            name,
            range,
            stride,
            count,
        })
    }

    /// The slot `ptr` names, [`NONE`] for null.
    fn slot(&self, ptr: u64) -> Result<u16, DumpError> {
        if ptr == 0 {
            return Ok(NONE);
        }
        let stride = u64::from(self.stride);
        let d = ptr.wrapping_sub(self.range.start());
        let i = usize::try_from(d / stride).unwrap_or(usize::MAX);
        if !d.is_multiple_of(stride) || i >= self.count {
            return Err(err(format!("{ptr:#x} is no record of {}", self.name)));
        }
        Ok(i as u16)
    }

    fn contains(&self, ptr: u64) -> bool {
        ptr != 0 && self.slot(ptr).is_ok()
    }

    fn record<'d>(&self, dump: &'d Dump, i: u16) -> Result<Record<'d>, DumpError> {
        let bytes = dump.read(self.range, u32::from(i) * self.stride, self.stride)?;
        Ok(Record::new(bytes, dump.word()))
    }

    /// A list from the record `head` names, by the `next` pointer at offset 0.
    fn walk(&self, dump: &Dump, head: u64) -> Result<Vec<u16>, DumpError> {
        let mut out = Vec::new();
        let mut cur = self.slot(head)?;
        while cur != NONE {
            if out.len() > self.count {
                return Err(err(format!("a {} list cycles", self.name)));
            }
            out.push(cur);
            cur = self.slot(self.record(dump, cur)?.word(0))?;
        }
        Ok(out)
    }
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn pt(r: Record<'_>, offset: u32) -> Point {
    let p = point(r, offset);
    Point { x: p.x, y: p.y }
}

/// Four i32 from `offset`.
fn rect32(r: Record<'_>, offset: u32) -> [i32; 4] {
    [0, 4, 8, 12].map(|k| r.i32(offset + k))
}

fn word(dump: &Dump, name: &str) -> Result<u32, DumpError> {
    dump.u32_at(dump.only(name)?, 0)
}

/// The `first` of the `AiListHead` at index `i` of the global array `name`.
fn list_head(dump: &Dump, name: &str, i: usize) -> Result<u64, DumpError> {
    let w = dump.word();
    dump.word_at(dump.only(name)?, 2 * w * i as u32 + w)
}

/// Turns pointers into the engine's references.
struct Resolver<'a> {
    pools: &'a Pools<'a>,
    l: &'a AiLayout,
    towns: Storage<'a>,
    guards: Storage<'a>,
    /// Each player's region array: (start, region count).
    regions: [(u64, u32); PLAYERS],
}

impl Resolver<'_> {
    fn unit(&self, ptr: u64, what: &str) -> Result<Slot, DumpError> {
        Ok(self
            .pools
            .units
            .slot_of(ptr, what)?
            .map_or(Slot::NONE, Slot::new))
    }

    fn region(&self, ptr: u64) -> Option<(u8, u16)> {
        let size = u64::from(self.l.region_size);
        self.regions
            .iter()
            .enumerate()
            .find_map(|(p, &(start, n))| {
                let d = ptr.wrapping_sub(start);
                (start != 0 && d.is_multiple_of(size) && d / size < u64::from(n))
                    .then_some((p as u8, (d / size) as u16))
            })
    }

    fn context(&self, ptr: u64) -> Result<Context, DumpError> {
        if ptr == 0 {
            return Ok(Context::None);
        }
        if self.towns.contains(ptr) {
            return Ok(Context::Town(self.towns.slot(ptr)?));
        }
        if self.guards.contains(ptr) {
            return Ok(Context::Guard(self.guards.slot(ptr)?));
        }
        if let Some((p, r)) = self.region(ptr) {
            return Ok(Context::Region(p, r));
        }
        if let Ok(Some(u)) = self.pools.units.slot_of(ptr, "context") {
            return Ok(Context::Unit(Slot::new(u)));
        }
        Err(err(format!("context pointer {ptr:#x} names nothing known")))
    }

    fn town(&self, ptr: u64) -> Result<u16, DumpError> {
        self.towns.slot(ptr)
    }
}

/// The script pool: active scripts in their list order and the free list from its head.
fn scripts(dump: &Dump, l: &AiLayout, towns: &Storage<'_>) -> Result<Scripts, DumpError> {
    let st = Storage::new(dump, "ai_script_pool_storage", l.script_size, SCRIPTS)?;
    let mut s = Scripts::default();
    let active = st.walk(dump, dump.word_of("first_ai_script")?)?;
    let free = st.walk(dump, dump.word_of("ai_script_free_list")?)?;
    for &i in active.iter().chain(&free) {
        let b = st.record(dump, i)?;
        let on = active.contains(&i);
        s.pool.rec[usize::from(i)] = if on {
            Script {
                pos: b.u32(l.script_pos),
                wait: b.u32(l.script_wait),
                player: b.u32(l.script_player),
                area: rect32(b, l.script_area),
                center: (b.i32(l.script_center), b.i32(l.script_center + 4)),
                town: towns.slot(b.word(l.script_town))?,
                flags: b.u32(l.script_flags),
            }
        } else {
            Script {
                flags: b.u32(l.script_flags) & 6,
                town: NONE,
                ..Script::default()
            }
        };
    }
    s.pool.relink([active.as_slice()], &free);
    s.head = active.first().copied().unwrap_or(NONE);
    Ok(s)
}

/// A player's AI data.
fn player_ai(b: Record<'_>, r: &Resolver<'_>) -> Result<PlayerAi, DumpError> {
    let l = r.l;
    // The 32 bytes from `request_count` to `difficulty`.
    let c = l.player_request_count;
    let mut a = PlayerAi {
        mineral_need: b.u32(0),
        gas_need: b.u32(4),
        supply_need: b.u32(8),
        minerals_available: b.u32(0xc),
        gas_available: b.u32(0x10),
        supply_available: b.u32(0x14),
        request_count: b.u8(c),
        placement_failed: b.u8(c + 1),
        nuke_rate_minutes: b.u8(c + 2),
        unk_attack: b.u8(c + 3),
        previous_nuke_timer: b.u32(c + 4),
        flags: b.u16(c + 8),
        panic_script_pos: b.u16(c + 0xa),
        max_region_strength_need: b.u16(c + 0xc),
        attack_grouping_region: b.u16(c + 0xe),
        train_unit_id: b.u16(c + 0x10),
        default_min_strength: b.u8(c + 0x12),
        defense_priority_base: b.u8(c + 0x13),
        request_stamp_second: b.u32(c + 0x14),
        last_attack_second: b.u32(c + 0x18),
        cooldowns: [b.u8(c + 0x1c), b.u8(c + 0x1d), b.u8(c + 0x1e)],
        difficulty: b.u8(c + 0x1f),
        free_medic: r.unit(b.word(l.player_free_medic), "free medic")?,
        gencmd_area: rect32(b, l.player_gencmd_area),
        ..PlayerAi::default()
    };
    // Only the live part of the heap is state: popping leaves the rest behind.
    for (k, q) in a
        .requests
        .iter_mut()
        .enumerate()
        .take(usize::from(a.request_count))
    {
        let at = l.player_requests + l.request_size * k as u32;
        *q = Request {
            priority: b.u8(at),
            kind: b.u8(at + 1),
            id: b.u16(at + 2),
            context: r.context(b.word(at + l.request_context))?,
        };
    }
    for (k, v) in a.attack_force.iter_mut().enumerate() {
        *v = b.u16(l.player_attack_force + 2 * k as u32);
    }
    for (list, row) in a.defense_units.iter_mut().enumerate() {
        for (k, v) in row.iter_mut().enumerate() {
            *v = b.u16(l.player_defense_units + 40 * list as u32 + 2 * k as u32);
        }
    }
    let limits = l.player_build_limits as usize;
    a.build_limits
        .copy_from_slice(&b.raw()[limits..limits + 228]);
    Ok(a)
}

fn region(b: Record<'_>, r: &Resolver<'_>, military: &Storage<'_>) -> Result<AiRegion, DumpError> {
    let l = r.l;
    Ok(AiRegion {
        id: b.u16(0),
        target_region: b.u16(2),
        player: b.u8(4),
        state: b.u8(5),
        defense_priority_add: b.u8(6),
        state_timer: b.u8(7),
        flags: b.u8(8),
        reinforcement_wait: b.u8(9),
        ground_unit_count: b.u16(0xa),
        needed_ground_strength: b.u16(0xc),
        needed_air_strength: b.u16(0xe),
        local_ground_strength: b.u16(0x10),
        local_air_strength: b.u16(0x12),
        all_ground_strength: b.u16(0x14),
        all_air_strength: b.u16(0x16),
        enemy_air_strength: b.u16(0x18),
        enemy_ground_strength: b.u16(0x1a),
        air_target: r.unit(b.word(l.region_air_target), "region air target")?,
        ground_target: r.unit(b.word(l.region_ground_target), "region ground target")?,
        slowest_military: r.unit(b.word(l.region_slowest_military), "region slowest military")?,
        detector: r.unit(b.word(l.region_detector), "region detector")?,
        military: military.slot(b.word(l.region_military))?,
    })
}

/// Each player's region array, located through the eight pointers of the `ai_regions` block.
fn region_arrays(dump: &Dump, l: &AiLayout) -> Result<[(u64, u32); PLAYERS], DumpError> {
    let w = dump.word();
    let table = dump
        .named("ai_regions")
        .find(|r| r.len() == w * PLAYERS as u32)
        .ok_or_else(|| err("no ai_regions pointer table".into()))?;
    let mut out = [(0, 0); PLAYERS];
    for (p, o) in out.iter_mut().enumerate() {
        let ptr = dump.word_at(table, w * p as u32)?;
        let at = dump.resolve(ptr)?;
        if at.offset != 0 || at.range.len() % l.region_size != 0 {
            return Err(err(format!("player {p}'s region array at {ptr:#x}")));
        }
        *o = (ptr, at.range.len() / l.region_size);
    }
    Ok(out)
}

pub(super) fn read(
    p: &Pools<'_>,
    players: &[PlayerSnap],
    starting_types: &[u8],
    areas: &ResourceAreas,
) -> Result<AiSnap, DumpError> {
    let dump = p.dump;
    let l = &p.layout.ai;
    let towns = Storage::new(dump, "ai_town_pool_storage", l.town_size, TOWNS)?;
    let scripts = scripts(dump, l, &towns)?;
    // The engine keeps the AI of a game that had a computer, as the game keeps its memory: a
    // computer eliminated is a left computer (0x0B), and one a script made rescuable
    // (`switch_rescue`) is type 3 with only its starting type left a computer; its AI state
    // stays. So does a game that started with a neutral slot (type 7), which becomes a
    // computer when one of its units is attacked (`death.md` 1.2).
    let computer = |t: &u8| matches!(t, 0x01 | 0x0b);
    if !players
        .iter()
        .take(PLAYERS)
        .any(|q| computer(&q.player_type))
        && !starting_types
            .iter()
            .take(PLAYERS)
            .any(|t| computer(t) || *t == 0x07)
    {
        return Ok(AiSnap {
            scripts,
            state: None,
        });
    }
    let r = Resolver {
        pools: p,
        l,
        guards: Storage::new(dump, "guard_ai_pool_storage", l.guard_size, UNIT_AIS)?,
        regions: region_arrays(dump, l)?,
        towns,
    };
    let workers = Storage::new(dump, "worker_ai_pool_storage", l.worker_size, UNIT_AIS)?;
    let buildings = Storage::new(dump, "building_ai_pool_storage", l.building_size, UNIT_AIS)?;
    let military = Storage::new(dump, "military_ai_pool_storage", l.military_size, UNIT_AIS)?;
    let count = r.regions[0].1;
    if r.regions.iter().any(|&(_, n)| n != count) {
        return Err(err("region arrays of different lengths".into()));
    }
    let mut ai = AiState::new(count as u16);
    let pa = dump.only("player_ai")?;
    for (k, a) in ai.players.iter_mut().enumerate() {
        let bytes = dump.read(pa, k as u32 * l.player_size, l.player_size)?;
        *a = player_ai(Record::new(bytes, dump.word()), &r)?;
    }
    let c = &mut ai.counters;
    c.spending = word(dump, "ai_military_update")?;
    c.ignore_reset = word(dump, "ai_target_ignore_reset")?;
    c.ignore_reset2 = word(dump, "ai_target_ignore_reset2")?;
    c.ignore_request = word(dump, "ai_target_ignore_request_reset")?;
    c.region_player = word(dump, "step_ai_regions_player")?;
    c.region = word(dump, "step_ai_regions_region")?;
    c.spending_player = word(dump, "ai_spending_player_index")?;
    c.expansion_player = word(dump, "ai_expansion_player_cursor")?;

    // Towns and their members.
    let mut town_lists: Vec<Vec<u16>> = Vec::new();
    let (mut worker_lists, mut building_lists) = (Vec::new(), Vec::new());
    for pl in 0..PLAYERS {
        let list = r
            .towns
            .walk(dump, list_head(dump, "player_ai_towns", pl)?)?;
        ai.town_lists[pl] = list.first().copied().unwrap_or(NONE);
        for &t in &list {
            let b = r.towns.record(dump, t)?;
            let w = workers.walk(dump, b.word(l.town_workers))?;
            let bl = buildings.walk(dump, b.word(l.town_buildings))?;
            // The 8 bytes from `player`.
            let at = l.town_player;
            let mut town = Town {
                workers: w.first().copied().unwrap_or(NONE),
                buildings: bl.first().copied().unwrap_or(NONE),
                player: b.u8(at),
                inited: b.u8(at + 1),
                worker_count: b.u8(at + 2),
                worker_limit: b.u8(at + 3),
                resource_area: b.u8(at + 4),
                resource_units_not_set: b.u8(at + 5),
                in_battle: b.u8(at + 6),
                unk1f: b.u8(at + 7),
                position: pt(b, l.town_position),
                main_building: r.unit(b.word(l.town_main_building), "town main building")?,
                building_scv: r.unit(b.word(l.town_building_scv), "town scv")?,
                mineral: r.unit(b.word(l.town_mineral), "town mineral")?,
                gas_buildings: [Slot::NONE; 3],
                requests: [TownRequest::default(); 100],
            };
            for (k, g) in town.gas_buildings.iter_mut().enumerate() {
                *g = r.unit(b.word(l.town_gas + dump.word() * k as u32), "town gas")?;
            }
            for (k, q) in town.requests.iter_mut().enumerate() {
                let at = l.town_requests + 4 * k as u32;
                *q = TownRequest {
                    flags_and_count: b.u8(at),
                    priority: b.u8(at + 1),
                    id: b.u16(at + 2),
                };
            }
            ai.towns.rec[usize::from(t)] = town;
            for &i in &w {
                let b = workers.record(dump, i)?;
                let at = l.worker_ai_type;
                ai.workers.rec[usize::from(i)] = WorkerAi {
                    ai_type: b.u8(at),
                    target_resource: b.u8(at + 1),
                    reassign_count: b.u8(at + 2),
                    wait_timer: b.u8(at + 3),
                    last_update: b.u32(l.worker_last_update),
                    parent: r.unit(b.word(l.worker_parent), "worker ai parent")?,
                    town: r.town(b.word(l.worker_town))?,
                };
            }
            for &i in &bl {
                let b = buildings.record(dump, i)?;
                let at = l.building_ai_type;
                let mut rec = BuildingAi {
                    ai_type: b.u8(at),
                    queue_kind: [1, 2, 3, 4, 5].map(|k| b.u8(at + k)),
                    parent: r.unit(b.word(l.building_parent), "building ai parent")?,
                    town: r.town(b.word(l.building_town))?,
                    queue_context: [Context::None; 5],
                };
                for (k, q) in rec.queue_context.iter_mut().enumerate() {
                    *q = r.context(b.word(l.building_queue + dump.word() * k as u32))?;
                }
                ai.buildings.rec[usize::from(i)] = rec;
            }
            worker_lists.push(w);
            building_lists.push(bl);
        }
        town_lists.push(list);
    }
    let free = r.towns.walk(dump, dump.word_of("ai_town_free_list")?)?;
    ai.towns.relink(town_lists.iter().map(Vec::as_slice), &free);
    let free = workers.walk(dump, dump.word_of("worker_ai_free_list")?)?;
    ai.workers
        .relink(worker_lists.iter().map(Vec::as_slice), &free);
    let free = buildings.walk(dump, dump.word_of("building_ai_free_list")?)?;
    ai.buildings
        .relink(building_lists.iter().map(Vec::as_slice), &free);

    // Regions and their military.
    let mut military_lists = Vec::new();
    for pl in 0..PLAYERS {
        let (start, n) = r.regions[pl];
        let range = dump.resolve(start)?.range;
        for k in 0..n as u16 {
            let bytes = dump.read(range, u32::from(k) * l.region_size, l.region_size)?;
            let b = Record::new(bytes, dump.word());
            let reg = region(b, &r, &military)?;
            let list = military.walk(dump, b.word(l.region_military))?;
            for &i in &list {
                let m = military.record(dump, i)?;
                let region = r
                    .region(m.word(l.military_region))
                    .ok_or_else(|| err("a military AI's region".into()))?;
                ai.military.rec[usize::from(i)] = MilitaryAi {
                    ai_type: m.u8(l.military_ai_type),
                    unk9: m.u8(l.military_ai_type + 1),
                    unka: m.u16(l.military_unka),
                    parent: r.unit(m.word(l.military_parent), "military parent")?,
                    region,
                };
            }
            military_lists.push(list);
            *ai.region_mut(pl as u8, k) = reg;
        }
    }
    let free = military.walk(dump, dump.word_of("military_ai_free_list")?)?;
    ai.military
        .relink(military_lists.iter().map(Vec::as_slice), &free);

    // Guards.
    let mut guard_lists = Vec::new();
    for pl in 0..PLAYERS {
        let list = r
            .guards
            .walk(dump, list_head(dump, "first_guard_ai", pl)?)?;
        ai.guard_lists[pl] = list.first().copied().unwrap_or(NONE);
        for &i in &list {
            let b = r.guards.record(dump, i)?;
            ai.guards.rec[usize::from(i)] = GuardAi {
                ai_type: b.u8(l.guard_ai_type),
                times_died: b.u8(l.guard_ai_type + 1),
                parent: r.unit(b.word(l.guard_parent), "guard parent")?,
                unit_id: b.u16(l.guard_unit_id),
                home: pt(b, l.guard_home),
                other_home: pt(b, l.guard_other_home),
                previous_update: b.u32(l.guard_previous_update),
            };
        }
        guard_lists.push(list);
    }
    let free = r.guards.walk(dump, dump.word_of("guard_ai_free_list")?)?;
    ai.guards
        .relink(guard_lists.iter().map(Vec::as_slice), &free);

    // The reachability memo and the resource area table.
    let reach = dump.bytes(dump.only("ai_region_reachability")?)?;
    if reach.len() != REACH + 64 {
        return Err(err(format!(
            "ai_region_reachability is {:#x} bytes",
            reach.len()
        )));
    }
    ai.reachability.copy_from_slice(&reach[..REACH]);
    for pl in 0..PLAYERS {
        ai.reachability_ticks[pl] = le32(reach, REACH + 4 * pl);
        ai.reachability_sources[pl] = le32(reach, REACH + 32 + 4 * pl);
    }
    ai.resource_areas = area_table(areas);
    Ok(AiSnap {
        scripts,
        state: Some(ai),
    })
}

/// The decoded resource area table in the engine's terms.
pub fn area_table(a: &ResourceAreas) -> AreaTable {
    let used = (a.used_count as usize).min(a.areas.len().saturating_sub(1));
    let mut t = AreaTable::new(
        a.areas[1..=used]
            .iter()
            .map(|r| broodling_core::resource_areas::ResourceArea {
                center: Point {
                    x: r.position.x,
                    y: r.position.y,
                },
                mineral_fields: r.mineral_fields,
                geysers: r.geysers,
                start_location: r.is_start_location != 0,
                occupied: r.flags & 1 != 0,
                reserved: r.flags & 2 != 0,
                minerals: r.total_minerals,
                gas: r.total_gas,
            })
            .collect(),
    );
    for (dst, r) in t.rest.iter_mut().zip(&a.areas) {
        *dst = r.rest;
    }
    t.frames_till_update = a.frames_till_update;
    t
}

/// What a unit's AI pointer names.
pub fn unit_ai(dump: &Dump, l: &AiLayout, ptr: u64) -> Result<UnitAi, DumpError> {
    if ptr == 0 {
        return Ok(UnitAi::None);
    }
    for (name, size, make) in [
        (
            "guard_ai_pool_storage",
            l.guard_size,
            UnitAi::Guard as fn(u16) -> UnitAi,
        ),
        ("worker_ai_pool_storage", l.worker_size, UnitAi::Worker),
        (
            "building_ai_pool_storage",
            l.building_size,
            UnitAi::Building,
        ),
        (
            "military_ai_pool_storage",
            l.military_size,
            UnitAi::Military,
        ),
    ] {
        let st = Storage::new(dump, name, size, UNIT_AIS)?;
        if st.contains(ptr) {
            return Ok(make(st.slot(ptr)?));
        }
    }
    Err(err(format!("unit AI pointer {ptr:#x} is in no AI pool")))
}
