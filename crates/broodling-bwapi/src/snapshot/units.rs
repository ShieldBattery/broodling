//! Unit, bullet, and visibility snapshot translation from `broodling_core::Game` to BWAPI 4.4.

use std::f64::consts::TAU;

use broodling_core::Game;
use broodling_core::flingy::flags as fflags;
use broodling_core::list::Slot;
use broodling_core::sprite::sprite_flags;
use broodling_core::unit::{NOT_COMPUTED, Unit, status};
use broodling_rules::generated::units;
use broodling_rules::special_ability;

use crate::wire;

pub(super) const CLEARANCE_PARTIAL: i32 = 1;
pub(super) const CLEARANCE_DETECTED: i32 = 2;
pub(super) const CLEARANCE_OWN: i32 = 3;

pub(super) const NONE_POSITION_X: i32 = 32_000;
pub(super) const NONE_POSITION_Y: i32 = 32_032;
pub(super) const UNKNOWN_POSITION_X: i32 = 32_000;
pub(super) const UNKNOWN_POSITION_Y: i32 = 32_064;
pub(super) const UNKNOWN_ORDER: i32 = 190;
pub(super) const NO_UNIT_TYPE: i32 = 228;
pub(super) const NO_TECH: i32 = 44;
pub(super) const NO_UPGRADE: i32 = 61;

const UNIT_LARVA: u16 = 35;
const UNIT_CARRIER: u16 = 72;
const UNIT_WARBRINGER: u16 = 81;
const UNIT_GANTRITHOR: u16 = 82;
const UNIT_REAVER: u16 = 83;
const UNIT_NUCLEAR_SILO: u16 = 108;
const UNIT_SCANNER_SWEEP: u16 = 33;
const UNIT_DARK_SWARM: u16 = 202;

const ORDER_MOVE: u8 = 6;
const ORDER_CONSTRUCTING_BUILDING: i32 = 33;
const MOVEMENT_STATE_MOVE_TO_LEGAL: u8 = 23;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Visibility {
    pub visible: bool,
    pub detected: bool,
}

/// Returns whether tile `(tx, ty)` is currently visible to `local`, reading only server-owned
/// `broodling_core::Game` state (never client-writable shared memory).
pub(super) fn tile_visible(
    game: &Game,
    local: u8,
    complete_map_info: bool,
    tx: i32,
    ty: i32,
) -> bool {
    let w = i32::from(game.world().width().min(256));
    let h = i32::from(game.world().height().min(256));
    if tx < 0 || ty < 0 || tx >= w || ty >= h {
        return false;
    }
    if complete_map_info {
        return true;
    }
    let stride = usize::from(game.world().width());
    let f = game.world().tile_flag(ty as usize * stride + tx as usize);
    f & (1u32 << local) == 0
}

/// Computes BWAPI's `isVisible` and `isDetected` for one unit from `local`'s perspective.
pub(super) fn unit_visibility(
    game: &Game,
    slot: Slot,
    local: u8,
    complete_map_info: bool,
) -> Visibility {
    let u = &game.units[slot];
    if u.flingy.sprite.is_none() {
        return Visibility {
            visible: false,
            detected: false,
        };
    }
    if u.player == local {
        return Visibility {
            visible: true,
            detected: true,
        };
    }
    if u.unit_id.0 == UNIT_SCANNER_SWEEP {
        let vis = complete_map_info
            || scanner_sweep_visible(game, local, u.flingy.position.x, u.flingy.position.y);
        return Visibility {
            visible: vis,
            detected: vis,
        };
    }

    let sprite = game.sprite(u.flingy.sprite);
    let sprite_visible =
        sprite.flags & sprite_flags::HIDDEN == 0 && (sprite.visibility & (1u8 << local) != 0);
    let requires_detection = u.status_flags & status::REQUIRES_DETECTOR != 0;
    let detected_by_local = u.detection_status == u32::MAX
        || (u.detection_status != NOT_COMPUTED && u.detection_status & (1u32 << local) != 0);

    let can_detect = !requires_detection || detected_by_local;
    let burrowed = u.status_flags & status::BURROWED != 0;
    let moving = u.flingy.flags & (fflags::MOVING | fflags::PATH_END_A) != 0;
    let visible_without_detection = moving
        || u.order.0 == ORDER_MOVE
        || u.cooldowns[0] != 0
        || u.cooldowns[1] != 0
        || !burrowed;

    let visible =
        sprite_visible && (!requires_detection || detected_by_local || visible_without_detection);
    if complete_map_info {
        Visibility {
            visible,
            detected: can_detect || visible,
        }
    } else {
        Visibility {
            visible,
            detected: visible && can_detect,
        }
    }
}

/// BWAPI tests a 5x5 tile box centered on the scanner sweep position.
fn scanner_sweep_visible(game: &Game, local: u8, x: i16, y: i16) -> bool {
    let left = (i32::from(x) - 64) / 32;
    let top = (i32::from(y) - 64) / 32;
    let right = (i32::from(x) + 64) / 32;
    let bottom = (i32::from(y) + 64) / 32;
    for tx in left..=right {
        for ty in top..=bottom {
            if tile_visible(game, local, false, tx, ty) {
                return true;
            }
        }
    }
    false
}

/// Server-owned per-unit history kept in `PlayerView` so `fill_unit_data` never reads back
/// client-writable shared memory.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct UnitPrevState {
    pub hp: i32,
    pub shields: i32,
    pub ground_cd: i32,
    pub air_cd: i32,
    pub frameset: Option<u16>,
    pub under_attack_timer: u8,
}

/// Per-unit context passed into [`fill_unit_data`].
pub(super) struct UnitFillCtx<'a> {
    pub slot: Slot,
    pub bwapi_id: usize,
    pub local: u8,
    pub complete_map_info: bool,
    pub visible: bool,
    pub detected: bool,
    pub completed: bool,
    pub morphing: bool,
    pub was_accessible: bool,
    pub dark_swarms: &'a [(i32, i32, i32, i32)],
    pub prev: &'a mut UnitPrevState,
}

/// Server-owned summary of an owned accessible unit, used by [`augment_own_build_relationships`]
/// so it never reads back client-writable shared memory.
#[derive(Clone, Copy, Debug)]
pub(super) struct OwnBuildSummary {
    pub kind: i32,
    pub completed: bool,
    pub order: i32,
    pub order_target: i32,
    pub addon: i32,
    pub build_unit: i32,
    pub is_training: bool,
}

/// Populates one [`wire::UnitData`] entry from a `broodling_core::Unit`, returning its server-side
/// [`OwnBuildSummary`] when the unit belongs to `ctx.local`.
pub(super) fn fill_unit_data<F>(
    game: &Game,
    ctx: UnitFillCtx<'_>,
    out: &mut wire::UnitData,
    resolve_slot: F,
) -> Option<OwnBuildSummary>
where
    F: Fn(Slot) -> i32,
{
    let slot = ctx.slot;
    let u = &game.units[slot];
    let prev_hp = ctx.prev.hp;
    let prev_shields = ctx.prev.shields;
    let last_ground_cd = ctx.prev.ground_cd;
    let last_air_cd = ctx.prev.air_cd;
    *out = wire::UnitData::default();

    let kind = normalized_unit_kind(u.unit_id.0);
    let own = u.player == ctx.local;
    let spec_flags = units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()];
    let is_building = spec_flags & special_ability::BUILDING != 0;
    let is_resource = spec_flags & special_ability::RESOURCE_CONTAINER != 0;
    let is_worker = spec_flags & special_ability::WORKER != 0;

    out.id = ctx.bwapi_id as i32;
    out.player = i32::from(u.player);
    out.kind = i32::from(kind);
    out.clearance_level = if own {
        CLEARANCE_OWN
    } else if ctx.detected {
        CLEARANCE_DETECTED
    } else {
        CLEARANCE_PARTIAL
    };
    out.exists = 1;
    out.is_visible[usize::from(ctx.local)] = u8::from(ctx.visible);
    out.position_x = i32::from(u.flingy.position.x);
    out.position_y = i32::from(u.flingy.position.y);

    out.angle = f64::from(u.flingy.facing.wrapping_sub(64)) * TAU / 256.0;
    out.velocity_x = f64::from(u.flingy.velocity.0) / 256.0;
    out.velocity_y = f64::from(u.flingy.velocity.1) / 256.0;

    let hp = displayed_hp(u.flingy.hp);
    let shields = if units::SHIELD_ENABLED[u.unit_id.index()] != 0 {
        displayed_hp(u.shields)
    } else {
        0
    };
    out.hit_points = hp;
    out.last_hit_points = if ctx.was_accessible { prev_hp } else { hp };
    out.shields = shields;
    if ctx.was_accessible && (hp < prev_hp || shields < prev_shields) {
        ctx.prev.under_attack_timer = 150;
    } else {
        ctx.prev.under_attack_timer = ctx.prev.under_attack_timer.saturating_sub(1);
    }
    out.recently_attacked = u8::from(ctx.prev.under_attack_timer > 0);
    ctx.prev.hp = hp;
    ctx.prev.shields = shields;
    out.energy = i32::from(u.energy / 256);
    if is_resource {
        out.resources = i32::from(u.resource.amount);
        out.resource_group = i32::from(u.resource.resource_area);
        out.is_being_gathered = u8::from(
            u.resource.has_awaiting_workers != 0 || u.resource.first_awaiting_worker.is_some(),
        );
    }

    out.kill_count = i32::from(u.kills);
    out.acid_spore_count = i32::from(u.effects.acid_spore_count);
    out.spider_mine_count = i32::from(u.mine_count);
    match u.unit_id.0 {
        UNIT_REAVER | UNIT_WARBRINGER => {
            out.scarab_count = count_list(u.hangar_inside, &game.units.hangar_links);
        }
        UNIT_CARRIER | UNIT_GANTRITHOR => {
            out.interceptor_count = count_list(u.hangar_inside, &game.units.hangar_links)
                + count_list(u.hangar_outside, &game.units.hangar_links);
        }
        _ => {}
    }

    // Damage dealer is the turret subunit when present (Tanks, Goliaths), else the unit itself.
    let dealer_slot = if u.subunit.is_some()
        && units::SPECIAL_ABILITY_FLAGS[game.units[u.subunit].unit_id.index()]
            & special_ability::SUBUNIT
            != 0
    {
        u.subunit
    } else {
        slot
    };
    let dealer = &game.units[dealer_slot];
    let ground_cd = match u.unit_id.0 {
        UNIT_REAVER | UNIT_WARBRINGER => i32::from(game.unit_order_timer(slot)),
        _ => i32::from(dealer.cooldowns[0]),
    };
    let air_cd = i32::from(dealer.cooldowns[1]);
    out.ground_weapon_cooldown = ground_cd;
    out.air_weapon_cooldown = air_cd;
    out.spell_cooldown = i32::from(u.cooldowns[2]);
    ctx.prev.ground_cd = ground_cd;
    ctx.prev.air_cd = air_cd;

    out.defense_matrix_points = i32::from(u.effects.matrix_absorb / 256);
    out.defense_matrix_timer = i32::from(u.effects.matrix);
    out.ensnare_timer = i32::from(u.ensnare_timer);
    out.irradiate_timer = i32::from(u.effects.irradiate);
    out.lockdown_timer = i32::from(u.effects.lockdown);
    out.maelstrom_timer = i32::from(u.effects.maelstrom);
    out.order_timer = i32::from(game.unit_order_timer(slot));
    out.plague_timer = i32::from(u.effects.plague);
    out.remove_timer = i32::from(u.death_timer);
    out.stasis_timer = i32::from(u.effects.stasis);
    out.stim_timer = i32::from(u.stim_timer);

    out.is_completed = u8::from(ctx.completed);
    out.is_detected = u8::from(ctx.detected);
    let is_protoss = units::STAR_EDIT_GROUP_FLAGS[u.unit_id.index()] & 0x04 != 0;
    out.is_powered =
        u8::from(!(is_building && is_protoss && (u.status_flags & status::DISABLED != 0)));
    out.is_interruptible = u8::from(u.status_flags & status::ORDER_NOT_INTERRUPTIBLE == 0);
    out.is_invincible = u8::from(u.status_flags & status::INVINCIBLE != 0);
    out.is_burrowed = u8::from(u.status_flags & status::BURROWED != 0);
    out.is_cloaked =
        u8::from(u.status_flags & status::CLOAKED != 0 && u.status_flags & status::BURROWED == 0);
    out.is_hallucination = u8::from(u.status_flags & status::HALLUCINATION != 0);
    out.is_lifted = u8::from(is_building && u.status_flags & status::FLYING != 0);
    out.is_accelerating = u8::from(u.flingy.flags & fflags::MOVING != 0);
    out.is_braking = u8::from(u.flingy.flags & fflags::COASTING != 0);
    out.is_moving = u8::from(
        u.flingy.flags & (fflags::MOVING | fflags::PATH_END_A) != 0 || u.order.0 == ORDER_MOVE,
    );
    out.is_stuck = u8::from(u.movement_state == MOVEMENT_STATE_MOVE_TO_LEGAL);
    out.is_selected = u8::from(
        own && game.selections.units[usize::from(ctx.local)]
            .iter()
            .take_while(|s| s.is_some())
            .any(|&s| s == slot),
    );
    out.has_nuke = u8::from(u.unit_id.0 == UNIT_NUCLEAR_SILO && u.building.silo_ready != 0);

    let attack_img = main_image_state(game, dealer_slot);
    let attacking = attack_img.is_some_and(|(anim, _)| matches!(anim, 2 | 3 | 5 | 6))
        && u.order_target.unit.is_some();
    let starting_attack = attacking && (ground_cd > last_ground_cd || air_cd > last_air_cd);
    out.is_attacking = u8::from(attacking);
    out.is_starting_attack = u8::from(starting_attack);
    let rest_frame = attack_animation_rest_frame(u.unit_id.0);
    if let Some((_, fs)) = attack_img {
        let prev_fs = ctx.prev.frameset.unwrap_or(fs);
        out.is_attack_frame = u8::from(
            starting_attack
                || (attacking && rest_frame.is_some_and(|rest| fs != rest || prev_fs != rest)),
        );
        ctx.prev.frameset = Some(fs);
    } else {
        out.is_attack_frame = u8::from(starting_attack);
    }

    // Match BWAPI `UnitUpdate.cpp`: Zerg resource depots (Hatchery/Lair/Hive: 131..=133) never
    // report `isTraining` (though their build queue still exposes morphing types), and `isIdle` is
    // always cleared while training/constructing/morphing.
    let has_build_queue = can_produce(u.unit_id.0) || u.unit_id.0 == UNIT_NUCLEAR_SILO;
    let is_zerg_depot = matches!(u.unit_id.0, 131..=133);
    let is_trainer = !is_zerg_depot && has_build_queue;
    let first_queued = first_queued_unit(u);
    let current_build = u.secondary_order_target.unit;
    let norm_order = normalized_order(u.order.0);
    let is_morphing = ctx.morphing;
    let is_constructing = ctx.morphing
        || construction_order(u.order.0)
        || u.secondary_order.0 == 37
        || (!ctx.completed && current_build.is_some());
    let is_training = is_trainer && first_queued.is_some();
    let is_idle = matches!(
        norm_order,
        1 | 2 | 3 | 18 | 23 | 50 | 58 | 77 | 93 | 117 | 124 | 162 | 166 | 175
    ) && !(is_training || is_constructing || is_morphing);

    out.is_idle = u8::from(is_idle);
    out.is_gathering = u8::from(is_worker && (u.status_flags & status::GATHERING != 0));
    out.is_morphing = u8::from(is_morphing);
    out.is_constructing = u8::from(is_constructing);
    out.is_training = u8::from(is_training);
    out.carry_resource_kind = if u.worker.cargo_flags & 2 != 0 {
        2
    } else if u.worker.cargo_flags & 1 != 0 {
        1
    } else {
        0
    };

    out.order = norm_order;
    out.secondary_order = normalized_order(u.secondary_order.0);
    out.target_position_x = i32::from(u.flingy.move_target.pos.x);
    out.target_position_y = i32::from(u.flingy.move_target.pos.y);
    out.order_target_position_x = i32::from(u.order_target.pos.x);
    out.order_target_position_y = i32::from(u.order_target.pos.y);
    let order_target = resolve_slot(u.order_target.unit);
    let build_unit = resolve_slot(current_build);
    out.target = resolve_slot(u.flingy.move_target.unit);
    out.order_target = order_target;
    out.build_unit = build_unit;

    let addon_slot = if is_building {
        if current_build.is_some() && is_live_addon(game, current_build) {
            current_build
        } else if u.building.addon.is_some() && is_live_addon(game, u.building.addon) {
            u.building.addon
        } else {
            Slot::NONE
        }
    } else {
        Slot::NONE
    };
    let addon = resolve_slot(addon_slot);
    out.addon = addon;
    out.nydus_exit = resolve_slot(u.building.nydus_partner);
    out.power_up = resolve_slot(u.worker.powerup);

    out.rally_unit = -1;
    out.rally_position_x = NONE_POSITION_X;
    out.rally_position_y = NONE_POSITION_Y;
    if can_produce(u.unit_id.0) {
        out.rally_unit = resolve_slot(u.rally.unit);
        out.rally_position_x = i32::from(u.rally.pos.x);
        out.rally_position_y = i32::from(u.rally.pos.y);
    }

    out.transport = if u.status_flags & (status::LOADED | status::IN_BUNKER) != 0 {
        resolve_slot(u.connected)
    } else {
        -1
    };
    out.carrier = resolve_slot(u.hangar_parent);
    out.hatchery = if u.unit_id.0 == UNIT_LARVA {
        resolve_slot(u.connected)
    } else {
        -1
    };

    out.build_kind = first_queued.map_or(NO_UNIT_TYPE, i32::from);
    out.training_queue.fill(NO_UNIT_TYPE);
    let mut q_count = 0usize;
    if has_build_queue {
        let cur = usize::from(u.current_build_slot) % 5;
        for k in 0..5 {
            let entry = u.build_queue[(cur + k) % 5];
            if entry == NO_UNIT_TYPE as u16 {
                break;
            }
            out.training_queue[q_count] = i32::from(entry);
            q_count += 1;
        }
    }
    out.training_queue_count = q_count as i32;

    out.remaining_build_time = i32::from(u.remaining_build_time);
    out.remaining_train_time = current_build
        .get()
        .map_or(0, |child| i32::from(game.units[child].remaining_build_time));
    if is_building {
        out.tech = i32::from(u.building.tech);
        out.upgrade = i32::from(u.building.upgrade);
        if u.building.tech != NO_TECH as u8 {
            out.remaining_research_time = i32::from(u.building.research_time);
        }
        if u.building.upgrade != NO_UPGRADE as u8 {
            out.remaining_upgrade_time = i32::from(u.building.research_time);
        }
    } else {
        out.tech = NO_TECH;
        out.upgrade = NO_UPGRADE;
    }

    out.buttonset = i32::from(u.buttons);
    out.last_attacker_player = if u.last_attacking_player < 12 {
        i32::from(u.last_attacking_player)
    } else {
        -1
    };
    out.replay_id = ctx.bwapi_id as i32;
    out.is_under_storm = u8::from(u.effects.storm != 0);
    out.is_under_dweb = u8::from(u.status_flags & status::CANNOT_ATTACK != 0);
    out.is_under_dark_swarm = u8::from(is_under_dark_swarm(u, ctx.dark_swarms));
    out.is_blind = u8::from(u.blind != 0);
    out.is_parasited = u8::from(u.parasites != 0);

    if !own && !ctx.detected {
        redact_undetected(out);
    }
    if !own && !ctx.complete_map_info {
        redact_inside(out);
    }
    own.then_some(OwnBuildSummary {
        kind: i32::from(kind),
        completed: ctx.completed,
        order: norm_order,
        order_target,
        addon,
        build_unit,
        is_training,
    })
}

/// Collects pixel bounding boxes of all active Dark Swarm units (`unit_id == 202`).
pub(super) fn collect_dark_swarms(game: &Game) -> Vec<(i32, i32, i32, i32)> {
    let mut out = Vec::new();
    for slot in game.units.active.iter(&game.units.links) {
        let u = &game.units[slot];
        if u.unit_id.0 == UNIT_DARK_SWARM {
            let [l, t, r, b] = units::BOUNDS[u.unit_id.index()].map(i32::from);
            let (x, y) = (
                i32::from(u.flingy.position.x),
                i32::from(u.flingy.position.y),
            );
            out.push((x - l, y - t, x + r, y + b));
        }
    }
    out
}

fn is_under_dark_swarm(u: &Unit, swarms: &[(i32, i32, i32, i32)]) -> bool {
    if swarms.is_empty() || u.unit_id.0 == UNIT_DARK_SWARM {
        return false;
    }
    let [l, t, r, b] = units::BOUNDS[u.unit_id.index()].map(i32::from);
    let (x, y) = (
        i32::from(u.flingy.position.x),
        i32::from(u.flingy.position.y),
    );
    let (ul, ut, ur, ub) = (x - l, y - t, x + r, y + b);
    swarms
        .iter()
        .any(|&(sl, st, sr, sb)| ul <= sr && ur >= sl && ut <= sb && ub >= st)
}

fn main_image_state(game: &Game, slot: Slot) -> Option<(u8, u16)> {
    let sprite_slot = game.units[slot].flingy.sprite.get()?;
    let main_img = game.sprite(sprite_slot).main_image.get()?;
    let img = game.image(main_img);
    Some((img.iscript.animation, img.frameset))
}

fn is_live_addon(game: &Game, slot: Slot) -> bool {
    let u = &game.units[slot];
    u.flingy.sprite.is_some()
        && !(u.order.0 == 0 && u.order_state == 1)
        && units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()] & special_ability::ADDON != 0
}

fn first_queued_unit(u: &Unit) -> Option<u16> {
    let entry = u.build_queue[usize::from(u.current_build_slot) % 5];
    (entry != NO_UNIT_TYPE as u16).then_some(entry)
}

fn count_list(list: broodling_core::list::List, links: &[broodling_core::list::Link]) -> i32 {
    list.iter(links).count() as i32
}

/// Converts 24.8 fixed-point HP/shields into BWAPI's displayed integer (`ceil(raw / 256)`).
pub(super) const fn displayed_hp(raw: i32) -> i32 {
    if raw <= 0 { 0 } else { (raw + 255) >> 8 }
}

/// Restores BWAPI's reciprocal construction relationship for units owned by `local` using only
/// server-owned [`OwnBuildSummary`] metadata (write-only to shared memory `units`).
pub(super) fn augment_own_build_relationships(
    units: &mut [wire::UnitData],
    summaries: &[Option<OwnBuildSummary>],
) {
    for (parent_index, parent) in summaries.iter().enumerate() {
        let Some(p) = parent else {
            continue;
        };
        if p.order == ORDER_CONSTRUCTING_BUILDING {
            if let Some((child_index, child_kind)) =
                own_incomplete_child(summaries, parent_index, p.order_target)
            {
                link_constructing_parent_and_child(units, parent_index, child_index, child_kind);
            }
        } else if let Some((child_index, child_kind)) =
            own_incomplete_child(summaries, parent_index, p.addon)
        {
            link_constructing_parent_and_child(units, parent_index, child_index, child_kind);
        } else if p.is_training
            && let Some((child_index, child_kind)) =
                own_incomplete_child(summaries, parent_index, p.build_unit)
        {
            link_training_child(units, parent_index, child_index, child_kind);
        }
    }
}

fn own_incomplete_child(
    summaries: &[Option<OwnBuildSummary>],
    parent_index: usize,
    child_index: i32,
) -> Option<(usize, i32)> {
    let child_index = usize::try_from(child_index).ok()?;
    if child_index == parent_index {
        return None;
    }
    let child = (*summaries.get(child_index)?)?;
    (!child.completed).then_some((child_index, child.kind))
}

fn link_constructing_parent_and_child(
    units: &mut [wire::UnitData],
    parent_index: usize,
    child_index: usize,
    child_kind: i32,
) {
    let parent = &mut units[parent_index];
    parent.build_unit = child_index as i32;
    parent.build_kind = child_kind;
    parent.is_constructing = 1;
    parent.is_idle = 0;

    let child = &mut units[child_index];
    child.build_unit = parent_index as i32;
    child.build_kind = child_kind;
    child.is_constructing = 1;
    child.is_idle = 0;
}

fn link_training_child(
    units: &mut [wire::UnitData],
    parent_index: usize,
    child_index: usize,
    child_kind: i32,
) {
    let child = &mut units[child_index];
    child.build_unit = parent_index as i32;
    child.build_kind = child_kind;
    child.is_constructing = 1;
    child.is_idle = 0;
}

/// Detector-gated fields redacted for an undetected shimmer or active burrowed unit.
fn redact_undetected(unit: &mut wire::UnitData) {
    unit.hit_points = 0;
    unit.last_hit_points = 0;
    unit.shields = 0;
    unit.resources = 0;
    unit.resource_group = 0;
    unit.kill_count = 0;
    unit.acid_spore_count = 0;
    unit.scarab_count = 0;
    unit.interceptor_count = 0;
    unit.spider_mine_count = 0;
    unit.defense_matrix_points = 0;
    unit.defense_matrix_timer = 0;
    unit.ensnare_timer = 0;
    unit.irradiate_timer = 0;
    unit.lockdown_timer = 0;
    unit.maelstrom_timer = 0;
    unit.order_timer = 0;
    unit.plague_timer = 0;
    unit.remove_timer = 0;
    unit.stasis_timer = 0;
    unit.stim_timer = 0;
    unit.build_unit = -1;
    unit.target = -1;
    unit.target_position_x = UNKNOWN_POSITION_X;
    unit.target_position_y = UNKNOWN_POSITION_Y;
    unit.order = UNKNOWN_ORDER;
    unit.order_target = -1;
    unit.order_target_position_x = UNKNOWN_POSITION_X;
    unit.order_target_position_y = UNKNOWN_POSITION_Y;
    unit.secondary_order = UNKNOWN_ORDER;
    unit.addon = -1;
    unit.nydus_exit = -1;
    unit.power_up = -1;
    unit.carrier = -1;
    unit.hatchery = -1;
    unit.is_accelerating = 0;
    unit.is_being_gathered = 0;
    unit.is_detected = 0;
    unit.is_blind = 0;
    unit.is_braking = 0;
    unit.carry_resource_kind = 0;
    unit.is_constructing = 0;
    unit.is_gathering = 0;
    unit.is_idle = 0;
    unit.is_interruptible = 0;
    unit.is_invincible = 0;
    unit.is_lifted = 0;
    unit.is_morphing = 0;
    unit.is_parasited = 0;
    unit.is_selected = 0;
    unit.is_stuck = 0;
    unit.is_training = 0;
    unit.is_under_storm = 0;
    unit.is_under_dark_swarm = 0;
    unit.is_under_dweb = 0;
    unit.is_powered = 1;
    unit.buttonset = NO_UNIT_TYPE;
    unit.last_attacker_player = -1;
    unit.recently_attacked = 0;
}

/// Enemy interior fields hidden even when detected.
fn redact_inside(unit: &mut wire::UnitData) {
    unit.energy = 0;
    unit.training_queue_count = 0;
    unit.training_queue.fill(NO_UNIT_TYPE);
    unit.build_kind = NO_UNIT_TYPE;
    unit.tech = NO_TECH;
    unit.upgrade = NO_UPGRADE;
    unit.remaining_build_time = 0;
    unit.remaining_train_time = 0;
    unit.remaining_research_time = 0;
    unit.remaining_upgrade_time = 0;
    unit.rally_unit = -1;
    unit.rally_position_x = NONE_POSITION_X;
    unit.rally_position_y = NONE_POSITION_Y;
    unit.has_nuke = 0;
    unit.transport = -1;
    unit.is_hallucination = 0;
    unit.scarab_count = 0;
    unit.spider_mine_count = 0;
    unit.interceptor_count = 0;
}

/// BWAPI `AttackAnimationRestFrame` table (`BWtoBWAPI.cpp`).
const fn attack_animation_rest_frame(unit_type: u16) -> Option<u16> {
    Some(match unit_type {
        0 | 1 => 34,       // Marine, Ghost
        7 => 17,           // SCV
        32 => 0,           // Firebat
        37 => 85,          // Zergling
        38 => 51,          // Hydralisk
        39 => 153,         // Ultralisk
        40 => 17,          // Broodling
        60 | 65 | 71 => 0, // Corsair, Zealot, Arbiter
        61 => 153,         // Dark Templar
        66 => 357,         // Dragoon
        146 => 33,         // Sunken Colony
        _ => return None,
    })
}

/// BWAPI `ProducesUnits` types that expose rally points.
const fn can_produce(kind: u16) -> bool {
    matches!(
        kind,
        72 | 81..=83 | 106 | 111 | 113 | 114 | 130..=133 | 154 | 155 | 160 | 167
    )
}

/// Mineral graphics variants (`176..=178`) share BWAPI's `Resource_Mineral_Field` (`176`).
pub(super) const fn normalized_unit_kind(kind: u16) -> u16 {
    match kind {
        176..=178 => 176,
        _ => kind,
    }
}

/// BWAPI's `BWtoBWAPI_Order` normalization table (`BWtoBWAPI.cpp`).
pub(super) const fn normalized_order(order: u8) -> i32 {
    match order {
        7 | 52 => 1,
        8 | 9 | 11 | 19 | 21 | 22 | 53 | 54 | 56 | 59 | 60 | 61 | 100 | 134 => 10,
        57 | 62 | 108 | 136 | 178 => 107,
        25 | 31 | 70 => 30,
        26 | 45 | 48 => 44,
        135 => 14,
        35 => 34,
        114 => 113,
        130 => 3,
        164 => 23,
        28 => 27,
        151 => 150,
        126 => 128,
        _ => order as i32,
    }
}

pub(super) const fn construction_order(order: u8) -> bool {
    matches!(
        normalized_order(order),
        25 | 26 | 30..=33 | 37 | 44..=46 | 48 | 70
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct MorphCompletion {
    pub morphing: bool,
    pub completed: bool,
}

impl MorphCompletion {
    pub const fn just_completed(self, was_completed: bool) -> bool {
        self.completed && !was_completed
    }
}

/// Zerg units keep `completed = false` while their morph/birth order (`41..=43, 45`) runs.
pub(super) const fn effective_morph_completion(
    order: u8,
    native_completed: bool,
    detected: bool,
) -> MorphCompletion {
    let morphing = matches!(order, 41 | 42 | 43 | 45);
    MorphCompletion {
        morphing,
        completed: native_completed && !(morphing && detected),
    }
}
