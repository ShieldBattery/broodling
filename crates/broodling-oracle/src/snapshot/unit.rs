//! Decoding a unit record, live or stale, with every union view that applies to its type.

use super::layout as l;
use super::read::{Rd, building, flingy, point, resource, worker};
use super::unsynced::Local;
use super::{Point, Pools, UnitSnap};
use crate::error::DumpError;
use crate::pool::Record;
use crate::view::{UNIT_ID, UNIT_PLAYER, UNIT_SUBUNIT, UNIT_USE_COUNTER};
use broodling_rules::generated::units::SPECIAL_ABILITY_FLAGS;

/// `units.dat` special ability flags that pick a union view.
const FLAG_BUILDING: u32 = 0x1;
const FLAG_WORKER: u32 = 0x8;
const FLAG_POWERUP: u32 = 0x800;
const FLAG_RESOURCE_CONTAINER: u32 = 0x2000;

/// Unit types with their own views.
const VULTURES: [u16; 2] = [0x02, 0x13];
const HANGAR_OWNERS: [u16; 4] = [0x48, 0x51, 0x52, 0x53];
const HANGAR_CHILDREN: [u16; 2] = [0x49, 0x55];
const NUKE_SILO: u16 = 0x6c;
const GHOSTS: [u16; 4] = [0x01, 0x10, 0x64, 0x68];
const HATCHERIES: [u16; 3] = [0x83, 0x84, 0x85];
const NYDUS_CANAL: u16 = 0x86;
const PYLON: u16 = 0x9c;

/// The status effects (`unit-timers.md`). All unverified but the cycle: no spell was cast in any
/// capture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct StatusSnap {
    /// Defensive matrix hit points left, in 1/256 (core `matrix_absorb`).
    pub matrix_hp: u16,
    pub matrix_timer: u8,
    pub stim_timer: u8,
    pub ensnare_timer: u8,
    pub lockdown_timer: u8,
    pub irradiate_timer: u8,
    pub stasis_timer: u8,
    pub plague_timer: u8,
    /// `is_under_storm`.
    pub storm_timer: u8,
    pub irradiated_by: Option<usize>,
    pub irradiate_player: u8,
    /// Bit per player.
    pub parasited_by: u8,
    /// `master_spell_timer`, the 0..=7 status cycle (core `cycle`). Verified.
    pub cycle: u8,
    pub is_blind: u8,
    pub maelstrom_timer: u8,
    /// `_unk125`, zero everywhere.
    pub unk125: u8,
    pub acid_spore_count: u8,
    pub acid_spore_timers: [u8; 9],
}

/// Carrier and reaver view: the hangar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HangarSnap {
    pub first_inside: Option<usize>,
    pub first_outside: Option<usize>,
    pub inside_count: u8,
    pub outside_count: u8,
}

/// Interceptor and scarab view: the link into the parent's hangar lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HangarChildSnap {
    pub parent: Option<usize>,
    pub next: Option<usize>,
    pub prev: Option<usize>,
    pub is_outside: u8,
}

/// Powerup view. Unverified.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PowerupSnap {
    pub origin: Point,
    pub carrier: Option<usize>,
}

/// Nuclear silo view. Unverified.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SiloSnap {
    pub nuke: Option<usize>,
    pub has_nuke: u32,
}

/// Pylon views: the aura sprite (second union) and the pylon list links (rally union).
/// Verified.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PylonSnap {
    pub aura: Option<usize>,
    pub prev: Option<usize>,
    pub next: Option<usize>,
}

/// Rendering state of a unit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct UnitLocal {
    pub minimap_draw_counter: u8,
    pub minimap_draw_color: u8,
}

/// A unit tag `(slot + 1) | use_counter << 13` as the slot it names, if it names one.
pub const fn tag_slot(tag: u16) -> Option<usize> {
    match tag & 0x1fff {
        0 => None,
        n => Some(n as usize - 1),
    }
}

/// Decode the unit in `slot`; leniently for a stale record off the free list, whose order queue
/// is not walked.
pub(super) fn unit(p: &Pools<'_>, slot: usize, lenient: bool) -> Result<UnitSnap, DumpError> {
    let rd = Rd { p, lenient };
    let r = p.units.record(slot)?;
    let what = format!("unit {slot}");
    let unit = |offset, field: &str| rd.unit(r, offset, &format!("{what} {field}"));
    let unit_id = r.u16(UNIT_ID);
    let special = SPECIAL_ABILITY_FLAGS
        .get(usize::from(unit_id))
        .copied()
        .unwrap_or(0);
    let has = |flag| special & flag != 0;
    let is = |types: &[u16]| types.contains(&unit_id);
    let when = |cond: bool| cond.then_some(());
    // The unions overlap: a worker uses both halves, a mineral field is a building (first half)
    // and a resource container (second half), a pylon a building with an aura.
    let worker_fields = when(has(FLAG_WORKER))
        .map(|()| worker(rd, r, &what))
        .transpose()?;
    let resource_fields = when(has(FLAG_RESOURCE_CONTAINER) && !has(FLAG_WORKER))
        .map(|()| resource(rd, r, &what))
        .transpose()?;
    let building_fields = when(has(FLAG_BUILDING) && !has(FLAG_WORKER))
        .map(|()| building(rd, r, &what))
        .transpose()?;
    let queue_head = r.u32(l::ORDER_QUEUE_BEGIN);
    let order_queue = if lenient {
        Vec::new()
    } else {
        p.orders
            .walk(queue_head, l::ORDER_NEXT, &format!("{what} order queue"))?
    };
    let pylon = when(unit_id == PYLON)
        .map(|()| -> Result<_, DumpError> {
            Ok(PylonSnap {
                aura: rd.sprite(r, l::PYLON_AURA, &format!("{what} pylon aura"))?,
                prev: unit(l::RALLY_PYLON, "previous pylon")?,
                next: unit(l::RALLY_PYLON + 4, "next pylon")?,
            })
        })
        .transpose()?;
    // Only the types `unit_can_rally` accepts use the union as a rally; for the
    // others it holds whatever an earlier occupant or type left, which nothing reads.
    let rally = when(can_rally(unit_id))
        .map(|()| rd.target(r, l::RALLY_PYLON, &format!("{what} rally")))
        .transpose()?;
    Ok(UnitSnap {
        slot,
        unit_id,
        player: r.u8(UNIT_PLAYER),
        hp: r.i32(l::HP),
        shields: r.i32(l::SHIELDS),
        energy: r.u16(l::ENERGY),
        flags: r.u32(l::FLAGS),
        sprite: rd.sprite(r, l::FLINGY_SPRITE, &format!("{what} sprite"))?,
        use_counter: r.u8(UNIT_USE_COUNTER),
        subunit: unit(UNIT_SUBUNIT, "subunit")?,
        flingy: flingy(rd, r, &what)?,
        movement_state: r.u8(l::MOVEMENT_STATE),
        order: r.u8(l::ORDER),
        order_state: r.u8(l::ORDER_STATE),
        order_signal: r.u8(l::ORDER_SIGNAL),
        order_fow_unit: r.u16(l::ORDER_FOW_UNIT),
        order_timer: r.u8(l::ORDER_TIMER),
        order_wait: r.u8(l::ORDER_WAIT),
        order_target: rd.target(r, l::ORDER_TARGET, &format!("{what} order target"))?,
        order_queue,
        secondary_order: r.u8(l::SECONDARY_ORDER),
        secondary_order_state: r.u8(l::SECONDARY_ORDER_STATE),
        secondary_order_wait: r.u8(l::SECONDARY_ORDER_WAIT),
        secondary_order_target: rd.target(
            r,
            l::SECONDARY_ORDER_TARGET,
            &format!("{what} secondary order target"),
        )?,
        cooldowns: [0, 1, 2].map(|i| r.u8(l::COOLDOWNS + i)),
        build_queue: std::array::from_fn(|i| r.u16(l::BUILD_QUEUE + 2 * i as u32)),
        current_build_slot: r.u8(l::CURRENT_BUILD_SLOT),
        remaining_build_time: r.u16(l::REMAINING_BUILD_TIME),
        build_gain: (r.u16(l::BUILD_GAIN), r.u16(l::BUILD_GAIN + 2)),
        previous_unit_id: r.u16(l::PREVIOUS_UNIT_ID),
        wireframe_seed: r.u8(l::WIREFRAME_SEED),
        move_target_update_timer: r.u8(l::MOVE_TARGET_UPDATE_TIMER),
        death_timer: r.u16(l::DEATH_TIMER),
        position_search: Some(std::array::from_fn(|i| {
            r.u32(l::POSITION_SEARCH + 4 * i as u32)
        }))
        .filter(|ps: &[u32; 4]| ps.iter().any(|&i| i != u32::MAX)),
        repulse: (r.u8(l::REPULSE_MISC), r.u8(l::REPULSE_MISC + 1)),
        repulse_chunk: (r.u8(l::REPULSE_CHUNK), r.u8(l::REPULSE_CHUNK + 1)),
        worker: worker_fields,
        resource: resource_fields,
        building: building_fields,
        order_queue_end: rd.order(r, l::ORDER_QUEUE_END, &format!("{what} order queue end"))?,
        previous_attacker: unit(l::PREVIOUS_ATTACKER, "previous attacker")?,
        related: unit(l::RELATED, "related unit")?,
        highlight_order_count: r.u8(l::HIGHLIGHT_ORDER_COUNT),
        unk86: r.u8(l::UNIT_UNK86),
        attack_notify_timer: r.u8(l::ATTACK_NOTIFY_TIMER),
        rank: r.u8(l::RANK),
        kills: r.u8(l::KILLS),
        last_attacking_player: r.u8(l::LAST_ATTACKING_PLAYER),
        ai_spell_flags: r.u8(l::AI_SPELL_FLAGS),
        order_flags: r.u8(l::ORDER_FLAGS),
        buttons: r.u16(l::BUTTONS),
        invisibility_effects: r.u8(l::INVISIBILITY_EFFECTS),
        building_overlay_state: r.u8(l::BUILDING_OVERLAY_STATE),
        previous_hp: r.u16(l::PREVIOUS_HP),
        loaded_units: std::array::from_fn(|i| r.u16(l::LOADED_UNITS + 2 * i as u32)),
        carried_powerup_flags: r.u8(l::CARRIED_POWERUP_FLAGS),
        detection_status: r.u32(l::DETECTION_STATUS),
        invisible_links: (
            unit(l::INVISIBLE_LINKS, "previous invisible")?,
            unit(l::INVISIBLE_LINKS + 4, "next invisible")?,
        ),
        rally,
        path: p.paths_slot(r.u32(l::UNIT_PATH), &what, lenient)?,
        path_frame: r.u8(l::PATH_FRAME),
        pathing_flags: r.u8(l::PATHING_FLAGS),
        unk106: r.u8(l::UNIT_UNK106),
        is_being_healed: r.u8(l::IS_BEING_HEALED),
        clearance: [0, 2, 4, 6].map(|k| r.i16(l::UNIT_CLEARANCE + k)),
        status: status(rd, r, &what)?,
        bullet_spread_seed: r.u16(l::UNIT_BULLET_SPREAD_SEED),
        carried_unit_high_bits: r.u16(l::CARRIED_UNIT_HIGH_BITS),
        ai: match super::ai::unit_ai(p.dump, r.u32(l::UNIT_AI)) {
            Ok(a) => a,
            Err(_) if lenient => broodling_core::ai::UnitAi::None,
            Err(e) => return Err(e),
        },
        air_strength: r.u16(l::STRENGTH),
        ground_strength: r.u16(l::STRENGTH + 2),
        unused: [l::UNIT_UNUSED52, l::UNIT_UNUSED66, l::UNIT_UNUSED8C].map(|o| r.u16(o)),
        hangar: when(is(&HANGAR_OWNERS))
            .map(|()| hangar(rd, r, &what))
            .transpose()?,
        hangar_child: when(is(&HANGAR_CHILDREN))
            .map(|()| hangar_child(rd, r, &what))
            .transpose()?,
        vulture_mines: when(is(&VULTURES)).map(|()| r.u8(l::VULTURE_MINES)),
        nydus_exit: when(unit_id == NYDUS_CANAL)
            .map(|()| unit(l::NYDUS_LINKED, "nydus exit"))
            .transpose()?,
        powerup: when(has(FLAG_POWERUP))
            .map(|()| -> Result<_, DumpError> {
                Ok(PowerupSnap {
                    origin: point(r, l::POWERUP_ORIG_POS),
                    carrier: unit(l::POWERUP_WORKER, "powerup carrier")?,
                })
            })
            .transpose()?,
        nuke_silo: when(unit_id == NUKE_SILO)
            .map(|()| -> Result<_, DumpError> {
                Ok(SiloSnap {
                    nuke: unit(l::SILO_NUKE, "silo nuke")?,
                    has_nuke: r.u32(l::SILO_HAS_NUKE),
                })
            })
            .transpose()?,
        nuke_dot: when(is(&GHOSTS))
            .map(|()| rd.lone_sprite(r, l::GHOST_NUKE_DOT, &format!("{what} nuke dot")))
            .transpose()?
            .flatten(),
        pylon,
        larva_weights: when(is(&HATCHERIES))
            .map(|()| [0, 2, 4, 6].map(|k| r.i16(l::LARVA_WEIGHTS + k))),
        local: Local(UnitLocal {
            minimap_draw_counter: r.u8(l::MINIMAP_DRAW),
            minimap_draw_color: r.u8(l::MINIMAP_DRAW + 1),
        }),
    })
}

fn status(rd: Rd<'_, '_>, r: Record<'_>, what: &str) -> Result<StatusSnap, DumpError> {
    let t = |i: u32| r.u8(l::STATUS_TIMERS + i);
    Ok(StatusSnap {
        matrix_hp: r.u16(l::STATUS_MATRIX_HP),
        matrix_timer: t(0),
        stim_timer: t(1),
        ensnare_timer: t(2),
        lockdown_timer: t(3),
        irradiate_timer: t(4),
        stasis_timer: t(5),
        plague_timer: t(6),
        storm_timer: t(7),
        irradiated_by: rd.unit(r, l::IRRADIATED_BY, &format!("{what} irradiated by"))?,
        irradiate_player: r.u8(l::IRRADIATE_PLAYER),
        parasited_by: r.u8(l::PARASITED_BY),
        cycle: r.u8(l::MASTER_SPELL_TIMER),
        is_blind: r.u8(l::IS_BLIND),
        maelstrom_timer: r.u8(l::MAELSTROM_TIMER),
        unk125: r.u8(l::UNIT_UNK125),
        acid_spore_count: r.u8(l::ACID_SPORE_COUNT),
        acid_spore_timers: std::array::from_fn(|i| r.u8(l::ACID_SPORE_TIMERS + i as u32)),
    })
}

fn hangar(rd: Rd<'_, '_>, r: Record<'_>, what: &str) -> Result<HangarSnap, DumpError> {
    Ok(HangarSnap {
        first_inside: rd.unit(r, l::HANGAR_INSIDE, &format!("{what} hangar inside"))?,
        first_outside: rd.unit(r, l::HANGAR_OUTSIDE, &format!("{what} hangar outside"))?,
        inside_count: r.u8(l::HANGAR_COUNTS),
        outside_count: r.u8(l::HANGAR_COUNTS + 1),
    })
}

fn hangar_child(rd: Rd<'_, '_>, r: Record<'_>, what: &str) -> Result<HangarChildSnap, DumpError> {
    Ok(HangarChildSnap {
        parent: rd.unit(r, l::CHILD_PARENT, &format!("{what} hangar parent"))?,
        next: rd.unit(r, l::CHILD_NEXT, &format!("{what} hangar next"))?,
        prev: rd.unit(r, l::CHILD_PREV, &format!("{what} hangar prev"))?,
        is_outside: r.u8(l::CHILD_OUTSIDE),
    })
}

/// `unit_can_rally`.
const fn can_rally(id: u16) -> bool {
    matches!(
        id,
        0x6a | 0x6f | 0x71 | 0x72 | 0x82..=0x85 | 0x9a | 0x9b | 0xa0 | 0xa7
    )
}
