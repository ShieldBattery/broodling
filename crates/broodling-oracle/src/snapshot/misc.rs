//! Game-wide state outside the pools: the lurker hit ring and last bullet spawner (`weapons.md`
//! 2.4, 5.4), the repulse field, the pylon and invisible lists (`vision.md`), resource areas and
//! the small flags and cursors.

use super::Pools;
use super::layout as l;
use super::unsynced::Local;
use super::{Point, UnitSnap};
use crate::error::DumpError;

/// One `(lurker, target)` pair of the hit ring; both `None` in an unused entry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct LurkerHit {
    pub lurker: Option<usize>,
    pub target: Option<usize>,
}

/// One resource area (`bw_dat` `ResourceArea`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ResourceArea {
    pub position: Point,
    pub mineral_fields: u8,
    pub geysers: u8,
    pub is_start_location: u8,
    pub flags: u8,
    pub total_minerals: u32,
    pub total_gas: u32,
    /// The remaining 32 bytes, zero in every capture.
    pub rest: [u8; 32],
}

/// What the iscript context's flingy reference points at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FlingyContext {
    #[default]
    None,
    Unit(usize),
    Bullet(usize),
}

/// The iscript context (`iscript.md` 4): the unit, flingy and bullet a script acts on, as the
/// last steps left them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct IscriptContext {
    pub unit: Option<usize>,
    pub flingy: FlingyContext,
    pub bullet: Option<usize>,
}

/// The resource area array: entry 0 and 249 are never used.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ResourceAreas {
    pub areas: Vec<ResourceArea>,
    pub used_count: u32,
    pub frames_till_update: u32,
}

/// The rest of the game-wide state.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MiscState {
    /// The 32 rows of 16 pairs.
    pub lurker_hits: Vec<[LurkerHit; l::LURKER_ROW_PAIRS]>,
    /// `lurker_hits_frame`: the current row.
    pub lurker_row: u32,
    /// `lurker_hits_pos`: entries used in the current row.
    pub lurker_fill: u32,
    pub last_bullet_spawner: Option<usize>,
    /// The side the last spun bullet went to (0 or 1).
    pub last_bullet_spin_direction: u32,
    /// The iscript context; `None` for a dump taken before brooddump recorded it.
    pub iscript_context: Option<IscriptContext>,
    /// `repulse_state`, 171 by 171 bytes, row-major (core `RepulseField`).
    pub repulse: Vec<u8>,
    /// The pylon list from `first_pylon`, following each pylon's `next` ([`super::PylonSnap`]).
    pub pylons: Vec<usize>,
    pub pylon_refresh: u32,
    /// Whether the UI shows pylon auras.
    pub pylon_auras_visible: Local<u32>,
    /// The invisible list from `first_invisible_unit`, following `invisible_links.1`.
    pub invisible: Vec<usize>,
    pub is_paused: u32,
    pub vision_updated: u8,
    /// The unit a path search ignores as an obstacle (`pathing_ignored_unit`).
    pub pathing_ignored_unit: Option<usize>,
    /// Whether the order confirmation marker (lone sprite 0) is drawn.
    pub draw_cursor_marker: u8,
    pub resource_areas: ResourceAreas,
    /// Network turn pacing, not game state ([`super::unsynced::UNSYNCED`]).
    pub turn_timer_accumulator: Local<u32>,
}

fn word(p: &Pools<'_>, name: &str) -> Result<u32, DumpError> {
    p.dump.u32_at(p.dump.only(name)?, 0)
}

/// Walk a unit list through the snapshot's decoded links.
fn walk(
    p: &Pools<'_>,
    units: &[UnitSnap],
    head: &str,
    next: impl Fn(&UnitSnap) -> Option<usize>,
) -> Result<Vec<usize>, DumpError> {
    let mut out = Vec::new();
    let mut cur = p.units.slot_of(word(p, head)?, head)?;
    while let Some(slot) = cur {
        let unit = units
            .binary_search_by_key(&slot, |u| u.slot)
            .ok()
            .map(|i| &units[i]);
        let Some(unit) = unit.filter(|_| out.len() < units.len()) else {
            return Err(DumpError::Pool {
                pool: "units",
                msg: format!("{head} reaches slot {slot}, which is not a live unit, or cycles"),
            });
        };
        out.push(slot);
        cur = next(unit);
    }
    Ok(out)
}

fn resource_areas(p: &Pools<'_>) -> Result<ResourceAreas, DumpError> {
    let b = p.dump.bytes(p.dump.only("resource_areas")?)?;
    let size = l::RESOURCE_AREA_SIZE as usize;
    let le32 = |c: &[u8], at: usize| u32::from_le_bytes([c[at], c[at + 1], c[at + 2], c[at + 3]]);
    let end = size * l::RESOURCE_AREA_COUNT;
    Ok(ResourceAreas {
        areas: b[..end]
            .chunks_exact(size)
            .map(|c| ResourceArea {
                position: Point {
                    x: i16::from_le_bytes([c[0], c[1]]),
                    y: i16::from_le_bytes([c[2], c[3]]),
                },
                mineral_fields: c[4],
                geysers: c[5],
                is_start_location: c[6],
                flags: c[7],
                total_minerals: le32(c, 8),
                total_gas: le32(c, 12),
                rest: std::array::from_fn(|i| c[16 + i]),
            })
            .collect(),
        used_count: le32(b, end),
        frames_till_update: le32(b, end + 4),
    })
}

pub(super) fn read(p: &Pools<'_>, units: &[UnitSnap]) -> Result<MiscState, DumpError> {
    let d = p.dump;
    let hits = d.read(
        d.only("lurker_hits")?,
        0,
        (l::LURKER_ROWS * l::LURKER_ROW_PAIRS * 8) as u32,
    )?;
    let unit_ptr = |at: usize| {
        let ptr = u32::from_le_bytes([hits[at], hits[at + 1], hits[at + 2], hits[at + 3]]);
        p.units.slot_of(ptr, "lurker hit")
    };
    let mut lurker_hits = Vec::with_capacity(l::LURKER_ROWS);
    for row in 0..l::LURKER_ROWS {
        let mut pairs = [LurkerHit::default(); l::LURKER_ROW_PAIRS];
        for (i, pair) in pairs.iter_mut().enumerate() {
            let at = (row * l::LURKER_ROW_PAIRS + i) * 8;
            *pair = LurkerHit {
                lurker: unit_ptr(at)?,
                target: unit_ptr(at + 4)?,
            };
        }
        lurker_hits.push(pairs);
    }
    let unit_global = |name: &str| p.units.slot_of(word(p, name)?, name);
    let iscript_context = if d.named("active_iscript_unit").next().is_some() {
        let flingy_ptr = word(p, "active_iscript_flingy")?;
        let flingy = match p.units.slot_of(flingy_ptr, "active_iscript_flingy") {
            Ok(Some(u)) => FlingyContext::Unit(u),
            Ok(None) => FlingyContext::None,
            Err(_) => match p.bullets.slot_of(flingy_ptr, "active_iscript_flingy")? {
                Some(b) => FlingyContext::Bullet(b),
                None => FlingyContext::None,
            },
        };
        Some(IscriptContext {
            unit: unit_global("active_iscript_unit")?,
            flingy,
            bullet: p
                .bullets
                .slot_of(word(p, "active_iscript_bullet")?, "active_iscript_bullet")?,
        })
    } else {
        None
    };
    let side = l::REPULSE_SIDE as u32;
    Ok(MiscState {
        lurker_hits,
        lurker_row: word(p, "lurker_hits_frame")?,
        lurker_fill: word(p, "lurker_hits_pos")?,
        last_bullet_spawner: unit_global("last_bullet_spawner")?,
        last_bullet_spin_direction: word(p, "last_bullet_spin_direction")?,
        iscript_context,
        repulse: d.read(d.only("repulse_state")?, 0, side * side)?.to_vec(),
        pylons: walk(p, units, "first_pylon", |u| u.pylon.and_then(|py| py.next))?,
        pylon_refresh: word(p, "pylon_refresh")?,
        pylon_auras_visible: Local(word(p, "pylon_auras_visible")?),
        invisible: walk(p, units, "first_invisible_unit", |u| u.invisible_links.1)?,
        is_paused: word(p, "is_paused")?,
        vision_updated: d.u8_at(d.only("vision_updated")?, 0)?,
        pathing_ignored_unit: unit_global("pathing_ignored_unit")?,
        draw_cursor_marker: d.u8_at(d.only("draw_cursor_marker")?, 0)?,
        resource_areas: resource_areas(p)?,
        turn_timer_accumulator: Local(word(p, "turn_timer_accumulator")?),
    })
}
