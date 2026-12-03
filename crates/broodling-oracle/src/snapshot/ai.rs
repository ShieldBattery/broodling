//! The computer AI's state (`computer-ai.md` 2): the script pool and, in a game with a computer
//! player, every AI pool, list, table and counter, with the 32-bit layouts.
//!
//! The pools are slot-for-slot the engine's (`broodling_core::ai::pool`), so the AI is decoded
//! straight into the engine's records: every pointer becomes a slot, every list is relinked in
//! its order, and each pool's free list is walked from its head. Records on no list keep only
//! what matters of them: a free script's flag bits 1 and 2, which its slot's next script
//! inherits. The other fields of free records are stale and never read.

use super::layout as l;
use super::{PlayerSnap, Pools, ResourceAreas};
use crate::dump::{Dump, Range};
use crate::error::DumpError;
use broodling_core::ai::{
    AiRegion, AiState, AreaTable, BuildingAi, Context, GuardAi, MilitaryAi, NONE, PLAYERS,
    PlayerAi, Request, Script, Scripts, Town, TownRequest, UnitAi, WorkerAi,
};
use broodling_core::geom::Point;
use broodling_core::list::Slot;

/// 32-bit record sizes and counts.
const SCRIPT: (u32, usize) = (0x34, 100);
const TOWN: (u32, usize) = (0x1cc, 100);
const WORKER: (u32, usize) = (0x18, 1000);
const BUILDING: (u32, usize) = (0x2c, 1000);
const MILITARY: (u32, usize) = (0x14, 1000);
const GUARD: (u32, usize) = (0x20, 1000);
const PLAYER_AI: u32 = 0x4e8;
const REGION: u32 = 0x34;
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
        (stride, count): (u32, usize),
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

    fn record<'d>(&self, dump: &'d Dump, i: u16) -> Result<&'d [u8], DumpError> {
        dump.read(self.range, u32::from(i) * self.stride, self.stride)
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
            cur = self.slot(ptr32(self.record(dump, cur)?, 0))?;
        }
        Ok(out)
    }
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// A pointer in a record of the 32-bit layout.
fn ptr32(b: &[u8], at: usize) -> u64 {
    u64::from(le32(b, at))
}

fn le16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn point(b: &[u8], at: usize) -> Point {
    Point {
        x: le16(b, at) as i16,
        y: le16(b, at + 2) as i16,
    }
}

fn word(dump: &Dump, name: &str) -> Result<u32, DumpError> {
    dump.u32_at(dump.only(name)?, 0)
}

/// Turns pointers into the engine's references.
struct Resolver<'a> {
    pools: &'a Pools<'a>,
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
        let size = u64::from(REGION);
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
fn scripts(dump: &Dump, towns: &Storage<'_>) -> Result<Scripts, DumpError> {
    let st = Storage::new(dump, "ai_script_pool_storage", SCRIPT)?;
    let mut s = Scripts::default();
    let active = st.walk(dump, dump.word_of("first_ai_script")?)?;
    let free = st.walk(dump, dump.word_of("ai_script_free_list")?)?;
    for &i in active.iter().chain(&free) {
        let b = st.record(dump, i)?;
        let on = active.contains(&i);
        s.pool.rec[usize::from(i)] = if on {
            Script {
                pos: le32(b, 8),
                wait: le32(b, 0xc),
                player: le32(b, 0x10),
                area: [le32(b, 0x14), le32(b, 0x18), le32(b, 0x1c), le32(b, 0x20)]
                    .map(|v| v as i32),
                center: (le32(b, 0x24) as i32, le32(b, 0x28) as i32),
                town: towns.slot(ptr32(b, 0x2c))?,
                flags: le32(b, 0x30),
            }
        } else {
            Script {
                flags: le32(b, 0x30) & 6,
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
fn player_ai(b: &[u8], r: &Resolver<'_>) -> Result<PlayerAi, DumpError> {
    let mut a = PlayerAi {
        mineral_need: le32(b, 0),
        gas_need: le32(b, 4),
        supply_need: le32(b, 8),
        minerals_available: le32(b, 0xc),
        gas_available: le32(b, 0x10),
        supply_available: le32(b, 0x14),
        request_count: b[0x210],
        placement_failed: b[0x211],
        nuke_rate_minutes: b[0x212],
        unk_attack: b[0x213],
        previous_nuke_timer: le32(b, 0x214),
        flags: le16(b, 0x218),
        panic_script_pos: le16(b, 0x21a),
        max_region_strength_need: le16(b, 0x21c),
        attack_grouping_region: le16(b, 0x21e),
        train_unit_id: le16(b, 0x220),
        default_min_strength: b[0x222],
        defense_priority_base: b[0x223],
        request_stamp_second: le32(b, 0x224),
        last_attack_second: le32(b, 0x228),
        cooldowns: [b[0x22c], b[0x22d], b[0x22e]],
        difficulty: b[0x22f],
        free_medic: r.unit(ptr32(b, 0x4d4), "free medic")?,
        gencmd_area: [
            le32(b, 0x4d8),
            le32(b, 0x4dc),
            le32(b, 0x4e0),
            le32(b, 0x4e4),
        ]
        .map(|v| v as i32),
        ..PlayerAi::default()
    };
    // Only the live part of the heap is state: popping leaves the rest behind.
    for (k, q) in a
        .requests
        .iter_mut()
        .enumerate()
        .take(usize::from(a.request_count))
    {
        let at = 0x18 + 8 * k;
        *q = Request {
            priority: b[at],
            kind: b[at + 1],
            id: le16(b, at + 2),
            context: r.context(ptr32(b, at + 4))?,
        };
    }
    for (k, v) in a.attack_force.iter_mut().enumerate() {
        *v = le16(b, 0x230 + 2 * k);
    }
    for (list, row) in a.defense_units.iter_mut().enumerate() {
        for (k, v) in row.iter_mut().enumerate() {
            *v = le16(b, 0x2b0 + 40 * list + 2 * k);
        }
    }
    a.build_limits.copy_from_slice(&b[0x3f0..0x3f0 + 228]);
    Ok(a)
}

fn region(b: &[u8], r: &Resolver<'_>, military: &Storage<'_>) -> Result<AiRegion, DumpError> {
    Ok(AiRegion {
        id: le16(b, 0),
        target_region: le16(b, 2),
        player: b[4],
        state: b[5],
        defense_priority_add: b[6],
        state_timer: b[7],
        flags: b[8],
        reinforcement_wait: b[9],
        ground_unit_count: le16(b, 0xa),
        needed_ground_strength: le16(b, 0xc),
        needed_air_strength: le16(b, 0xe),
        local_ground_strength: le16(b, 0x10),
        local_air_strength: le16(b, 0x12),
        all_ground_strength: le16(b, 0x14),
        all_air_strength: le16(b, 0x16),
        enemy_air_strength: le16(b, 0x18),
        enemy_ground_strength: le16(b, 0x1a),
        air_target: r.unit(ptr32(b, 0x1c), "region air target")?,
        ground_target: r.unit(ptr32(b, 0x20), "region ground target")?,
        slowest_military: r.unit(ptr32(b, 0x24), "region slowest military")?,
        detector: r.unit(ptr32(b, 0x28), "region detector")?,
        military: military.slot(ptr32(b, 0x30))?,
    })
}

/// Each player's region array, located through the eight pointers of the `ai_regions` block.
fn region_arrays(dump: &Dump) -> Result<[(u64, u32); PLAYERS], DumpError> {
    let table = dump
        .named("ai_regions")
        .find(|r| r.len() == 4 * PLAYERS as u32)
        .ok_or_else(|| err("no ai_regions pointer table".into()))?;
    let mut out = [(0, 0); PLAYERS];
    for (p, o) in out.iter_mut().enumerate() {
        let ptr = dump.u32_at(table, 4 * p as u32)?;
        let ptr = u64::from(ptr);
        let at = dump.resolve(ptr)?;
        if at.offset != 0 || at.range.len() % REGION != 0 {
            return Err(err(format!("player {p}'s region array at {ptr:#x}")));
        }
        *o = (ptr, at.range.len() / REGION);
    }
    Ok(out)
}

pub(super) fn read(
    p: &Pools<'_>,
    players: &[PlayerSnap],
    areas: &ResourceAreas,
) -> Result<AiSnap, DumpError> {
    let dump = p.dump;
    let towns = Storage::new(dump, "ai_town_pool_storage", TOWN)?;
    let scripts = scripts(dump, &towns)?;
    // The engine keeps the AI of a game that had a computer, as the game keeps its memory: a
    // computer eliminated is a left computer (0x0B), and its AI state stays.
    if !players
        .iter()
        .take(PLAYERS)
        .any(|q| matches!(q.player_type, 0x01 | 0x0b))
    {
        return Ok(AiSnap {
            scripts,
            state: None,
        });
    }
    let r = Resolver {
        pools: p,
        guards: Storage::new(dump, "guard_ai_pool_storage", GUARD)?,
        regions: region_arrays(dump)?,
        towns,
    };
    let workers = Storage::new(dump, "worker_ai_pool_storage", WORKER)?;
    let buildings = Storage::new(dump, "building_ai_pool_storage", BUILDING)?;
    let military = Storage::new(dump, "military_ai_pool_storage", MILITARY)?;
    let count = r.regions[0].1;
    if r.regions.iter().any(|&(_, n)| n != count) {
        return Err(err("region arrays of different lengths".into()));
    }
    let mut ai = AiState::new(count as u16);
    let pa = dump.only("player_ai")?;
    for (k, a) in ai.players.iter_mut().enumerate() {
        *a = player_ai(dump.read(pa, k as u32 * PLAYER_AI, PLAYER_AI)?, &r)?;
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
    let lists = dump.only("player_ai_towns")?;
    let mut town_lists: Vec<Vec<u16>> = Vec::new();
    let (mut worker_lists, mut building_lists) = (Vec::new(), Vec::new());
    for pl in 0..PLAYERS {
        let list = r
            .towns
            .walk(dump, u64::from(dump.u32_at(lists, 8 * pl as u32 + 4)?))?;
        ai.town_lists[pl] = list.first().copied().unwrap_or(NONE);
        for &t in &list {
            let b = r.towns.record(dump, t)?;
            let w = workers.walk(dump, ptr32(b, 0xc))?;
            let bl = buildings.walk(dump, ptr32(b, 0x14))?;
            let mut town = Town {
                workers: w.first().copied().unwrap_or(NONE),
                buildings: bl.first().copied().unwrap_or(NONE),
                player: b[0x18],
                inited: b[0x19],
                worker_count: b[0x1a],
                worker_limit: b[0x1b],
                resource_area: b[0x1c],
                resource_units_not_set: b[0x1d],
                in_battle: b[0x1e],
                unk1f: b[0x1f],
                position: point(b, 0x20),
                main_building: r.unit(ptr32(b, 0x24), "town main building")?,
                building_scv: r.unit(ptr32(b, 0x28), "town scv")?,
                mineral: r.unit(ptr32(b, 0x2c), "town mineral")?,
                gas_buildings: [Slot::NONE; 3],
                requests: [TownRequest::default(); 100],
            };
            for (k, g) in town.gas_buildings.iter_mut().enumerate() {
                *g = r.unit(ptr32(b, 0x30 + 4 * k), "town gas")?;
            }
            for (k, q) in town.requests.iter_mut().enumerate() {
                let at = 0x3c + 4 * k;
                *q = TownRequest {
                    flags_and_count: b[at],
                    priority: b[at + 1],
                    id: le16(b, at + 2),
                };
            }
            ai.towns.rec[usize::from(t)] = town;
            for &i in &w {
                let b = workers.record(dump, i)?;
                ai.workers.rec[usize::from(i)] = WorkerAi {
                    ai_type: b[8],
                    target_resource: b[9],
                    reassign_count: b[0xa],
                    wait_timer: b[0xb],
                    last_update: le32(b, 0xc),
                    parent: r.unit(ptr32(b, 0x10), "worker ai parent")?,
                    town: r.town(ptr32(b, 0x14))?,
                };
            }
            for &i in &bl {
                let b = buildings.record(dump, i)?;
                let mut rec = BuildingAi {
                    ai_type: b[8],
                    queue_kind: [b[9], b[0xa], b[0xb], b[0xc], b[0xd]],
                    parent: r.unit(ptr32(b, 0x10), "building ai parent")?,
                    town: r.town(ptr32(b, 0x14))?,
                    queue_context: [Context::None; 5],
                };
                for (k, q) in rec.queue_context.iter_mut().enumerate() {
                    *q = r.context(ptr32(b, 0x18 + 4 * k))?;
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
            let b = dump.read(range, u32::from(k) * REGION, REGION)?;
            let reg = region(b, &r, &military)?;
            let list = military.walk(dump, ptr32(b, 0x30))?;
            for &i in &list {
                let m = military.record(dump, i)?;
                let region = r
                    .region(ptr32(m, 0x10))
                    .ok_or_else(|| err("a military AI's region".into()))?;
                ai.military.rec[usize::from(i)] = MilitaryAi {
                    ai_type: m[8],
                    unk9: m[9],
                    unka: le16(m, 0xa),
                    parent: r.unit(ptr32(m, 0xc), "military parent")?,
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
    let heads = dump.only("first_guard_ai")?;
    let mut guard_lists = Vec::new();
    for pl in 0..PLAYERS {
        let list = r
            .guards
            .walk(dump, u64::from(dump.u32_at(heads, 8 * pl as u32 + 4)?))?;
        ai.guard_lists[pl] = list.first().copied().unwrap_or(NONE);
        for &i in &list {
            let b = r.guards.record(dump, i)?;
            ai.guards.rec[usize::from(i)] = GuardAi {
                ai_type: b[8],
                times_died: b[9],
                parent: r.unit(ptr32(b, 0xc), "guard parent")?,
                unit_id: le16(b, 0x10),
                home: point(b, 0x12),
                other_home: point(b, 0x16),
                previous_update: le32(b, 0x1c),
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
    let _ = l::RESOURCE_AREA_COUNT;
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
pub fn unit_ai(dump: &Dump, ptr: u64) -> Result<UnitAi, DumpError> {
    if ptr == 0 {
        return Ok(UnitAi::None);
    }
    for (name, size, make) in [
        (
            "guard_ai_pool_storage",
            GUARD,
            UnitAi::Guard as fn(u16) -> UnitAi,
        ),
        ("worker_ai_pool_storage", WORKER, UnitAi::Worker),
        ("building_ai_pool_storage", BUILDING, UnitAi::Building),
        ("military_ai_pool_storage", MILITARY, UnitAi::Military),
    ] {
        let st = Storage::new(dump, name, size)?;
        if st.contains(ptr) {
            return Ok(make(st.slot(ptr)?));
        }
    }
    Err(err(format!("unit AI pointer {ptr:#x} is in no AI pool")))
}
