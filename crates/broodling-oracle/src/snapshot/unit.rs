//! Decoding a unit record, live or stale, with every union view that applies to its type.

use super::read::{Rd, building, flingy, point, resource, worker};
use super::unsynced::Local;
use super::{Point, Pools, UnitSnap};
use crate::error::DumpError;
use crate::pool::Record;
use crate::view::{UNIT_ID, UNIT_PLAYER, UNIT_SUBUNIT, UNIT_USE_COUNTER};
use broodling_rules::generated::units::SPECIAL_ABILITY_FLAGS;
use broodling_rules::special_ability;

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
    let l = p.layout;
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
    let worker_fields = when(has(special_ability::WORKER))
        .map(|()| worker(rd, r, &what))
        .transpose()?;
    let resource_fields =
        when(has(special_ability::RESOURCE_CONTAINER) && !has(special_ability::WORKER))
            .map(|()| resource(rd, r, &what))
            .transpose()?;
    let building_fields = when(has(special_ability::BUILDING) && !has(special_ability::WORKER))
        .map(|()| building(rd, r, &what))
        .transpose()?;
    let queue_head = r.u32(l.order_queue_begin);
    let order_queue = if lenient {
        Vec::new()
    } else {
        p.orders
            .walk(queue_head, l.order_next, &format!("{what} order queue"))?
    };
    let pylon = when(unit_id == PYLON)
        .map(|()| -> Result<_, DumpError> {
            Ok(PylonSnap {
                aura: rd.sprite(r, l.pylon_aura, &format!("{what} pylon aura"))?,
                prev: unit(l.rally_pylon, "previous pylon")?,
                next: unit(l.rally_pylon + 4, "next pylon")?,
            })
        })
        .transpose()?;
    // Only the types `unit_can_rally` accepts use the union as a rally; for the
    // others it holds whatever an earlier occupant or type left, which nothing reads.
    let rally = when(can_rally(unit_id))
        .map(|()| rd.target(r, l.rally_pylon, &format!("{what} rally")))
        .transpose()?;
    Ok(UnitSnap {
        slot,
        unit_id,
        player: r.u8(UNIT_PLAYER),
        hp: r.i32(l.hp),
        shields: r.i32(l.shields),
        energy: r.u16(l.energy),
        flags: r.u32(l.flags),
        sprite: rd.sprite(r, l.flingy_sprite, &format!("{what} sprite"))?,
        use_counter: r.u8(UNIT_USE_COUNTER),
        subunit: unit(UNIT_SUBUNIT, "subunit")?,
        flingy: flingy(rd, r, &what)?,
        movement_state: r.u8(l.movement_state),
        order: r.u8(l.order),
        order_state: r.u8(l.order_state),
        order_signal: r.u8(l.order_signal),
        order_fow_unit: r.u16(l.order_fow_unit),
        order_timer: r.u8(l.order_timer),
        order_wait: r.u8(l.order_wait),
        order_target: rd.target(r, l.order_target, &format!("{what} order target"))?,
        order_queue,
        secondary_order: r.u8(l.secondary_order),
        secondary_order_state: r.u8(l.secondary_order_state),
        secondary_order_wait: r.u8(l.secondary_order_wait),
        secondary_order_target: rd.target(
            r,
            l.secondary_order_target,
            &format!("{what} secondary order target"),
        )?,
        cooldowns: [0, 1, 2].map(|i| r.u8(l.cooldowns + i)),
        build_queue: std::array::from_fn(|i| r.u16(l.build_queue + 2 * i as u32)),
        current_build_slot: r.u8(l.current_build_slot),
        remaining_build_time: r.u16(l.remaining_build_time),
        build_gain: (r.u16(l.build_gain), r.u16(l.build_gain + 2)),
        previous_unit_id: r.u16(l.previous_unit_id),
        wireframe_seed: r.u8(l.wireframe_seed),
        move_target_update_timer: r.u8(l.move_target_update_timer),
        death_timer: r.u16(l.death_timer),
        position_search: Some(std::array::from_fn(|i| {
            r.u32(l.position_search + 4 * i as u32)
        }))
        .filter(|ps: &[u32; 4]| ps.iter().any(|&i| i != u32::MAX)),
        repulse: (r.u8(l.repulse_misc), r.u8(l.repulse_misc + 1)),
        repulse_chunk: (r.u8(l.repulse_chunk), r.u8(l.repulse_chunk + 1)),
        worker: worker_fields,
        resource: resource_fields,
        building: building_fields,
        order_queue_end: rd.order(r, l.order_queue_end, &format!("{what} order queue end"))?,
        previous_attacker: unit(l.previous_attacker, "previous attacker")?,
        related: unit(l.related, "related unit")?,
        highlight_order_count: r.u8(l.highlight_order_count),
        unk86: r.u8(l.unit_unk86),
        attack_notify_timer: r.u8(l.attack_notify_timer),
        rank: r.u8(l.rank),
        kills: r.u8(l.kills),
        last_attacking_player: r.u8(l.last_attacking_player),
        ai_spell_flags: r.u8(l.ai_spell_flags),
        order_flags: r.u8(l.order_flags),
        buttons: r.u16(l.buttons),
        invisibility_effects: r.u8(l.invisibility_effects),
        building_overlay_state: r.u8(l.building_overlay_state),
        previous_hp: r.u16(l.previous_hp),
        loaded_units: std::array::from_fn(|i| r.u16(l.loaded_units + 2 * i as u32)),
        carried_powerup_flags: r.u8(l.carried_powerup_flags),
        detection_status: r.u32(l.detection_status),
        invisible_links: (
            unit(l.invisible_links, "previous invisible")?,
            unit(l.invisible_links + 4, "next invisible")?,
        ),
        rally,
        path: p.paths_slot(r.u32(l.unit_path), &what, lenient)?,
        path_frame: r.u8(l.path_frame),
        pathing_flags: r.u8(l.pathing_flags),
        unk106: r.u8(l.unit_unk106),
        is_being_healed: r.u8(l.is_being_healed),
        clearance: [0, 2, 4, 6].map(|k| r.i16(l.unit_clearance + k)),
        status: status(rd, r, &what)?,
        bullet_spread_seed: r.u16(l.unit_bullet_spread_seed),
        carried_unit_high_bits: r.u16(l.carried_unit_high_bits),
        ai: match super::ai::unit_ai(p.dump, r.u32(l.unit_ai)) {
            Ok(a) => a,
            Err(_) if lenient => broodling_core::ai::UnitAi::None,
            Err(e) => return Err(e),
        },
        air_strength: r.u16(l.strength),
        ground_strength: r.u16(l.strength + 2),
        unused: [l.unit_unused52, l.unit_unused66, l.unit_unused8c].map(|o| r.u16(o)),
        hangar: when(is(&HANGAR_OWNERS))
            .map(|()| hangar(rd, r, &what))
            .transpose()?,
        hangar_child: when(is(&HANGAR_CHILDREN))
            .map(|()| hangar_child(rd, r, &what))
            .transpose()?,
        vulture_mines: when(is(&VULTURES)).map(|()| r.u8(l.vulture_mines)),
        nydus_exit: when(unit_id == NYDUS_CANAL)
            .map(|()| unit(l.nydus_linked, "nydus exit"))
            .transpose()?,
        powerup: when(has(special_ability::SINGLE_ENTITY))
            .map(|()| -> Result<_, DumpError> {
                Ok(PowerupSnap {
                    origin: point(r, l.powerup_orig_pos),
                    carrier: unit(l.powerup_worker, "powerup carrier")?,
                })
            })
            .transpose()?,
        nuke_silo: when(unit_id == NUKE_SILO)
            .map(|()| -> Result<_, DumpError> {
                Ok(SiloSnap {
                    nuke: unit(l.silo_nuke, "silo nuke")?,
                    has_nuke: r.u32(l.silo_has_nuke),
                })
            })
            .transpose()?,
        nuke_dot: when(is(&GHOSTS))
            .map(|()| rd.lone_sprite(r, l.ghost_nuke_dot, &format!("{what} nuke dot")))
            .transpose()?
            .flatten(),
        pylon,
        larva_weights: when(is(&HATCHERIES))
            .map(|()| [0, 2, 4, 6].map(|k| r.i16(l.larva_weights + k))),
        local: Local(UnitLocal {
            minimap_draw_counter: r.u8(l.minimap_draw),
            minimap_draw_color: r.u8(l.minimap_draw + 1),
        }),
    })
}

fn status(rd: Rd<'_, '_>, r: Record<'_>, what: &str) -> Result<StatusSnap, DumpError> {
    let l = rd.p.layout;
    let t = |i: u32| r.u8(l.status_timers + i);
    Ok(StatusSnap {
        matrix_hp: r.u16(l.status_matrix_hp),
        matrix_timer: t(0),
        stim_timer: t(1),
        ensnare_timer: t(2),
        lockdown_timer: t(3),
        irradiate_timer: t(4),
        stasis_timer: t(5),
        plague_timer: t(6),
        storm_timer: t(7),
        irradiated_by: rd.unit(r, l.irradiated_by, &format!("{what} irradiated by"))?,
        irradiate_player: r.u8(l.irradiate_player),
        parasited_by: r.u8(l.parasited_by),
        cycle: r.u8(l.master_spell_timer),
        is_blind: r.u8(l.is_blind),
        maelstrom_timer: r.u8(l.maelstrom_timer),
        unk125: r.u8(l.unit_unk125),
        acid_spore_count: r.u8(l.acid_spore_count),
        acid_spore_timers: std::array::from_fn(|i| r.u8(l.acid_spore_timers + i as u32)),
    })
}

fn hangar(rd: Rd<'_, '_>, r: Record<'_>, what: &str) -> Result<HangarSnap, DumpError> {
    let l = rd.p.layout;
    Ok(HangarSnap {
        first_inside: rd.unit(r, l.hangar_inside, &format!("{what} hangar inside"))?,
        first_outside: rd.unit(r, l.hangar_outside, &format!("{what} hangar outside"))?,
        inside_count: r.u8(l.hangar_counts),
        outside_count: r.u8(l.hangar_counts + 1),
    })
}

fn hangar_child(rd: Rd<'_, '_>, r: Record<'_>, what: &str) -> Result<HangarChildSnap, DumpError> {
    let l = rd.p.layout;
    Ok(HangarChildSnap {
        parent: rd.unit(r, l.child_parent, &format!("{what} hangar parent"))?,
        next: rd.unit(r, l.child_next, &format!("{what} hangar next"))?,
        prev: rd.unit(r, l.child_prev, &format!("{what} hangar prev"))?,
        is_outside: r.u8(l.child_outside),
    })
}

/// `unit_can_rally`.
const fn can_rally(id: u16) -> bool {
    matches!(
        id,
        0x6a | 0x6f | 0x71 | 0x72 | 0x82..=0x85 | 0x9a | 0x9b | 0xa0 | 0xa7
    )
}
