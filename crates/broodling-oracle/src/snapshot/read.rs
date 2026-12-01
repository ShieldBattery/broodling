//! Decoding one record of each pool into its snapshot struct.

use super::layout as l;
use super::{
    BuildingSnap, BulletSnap, Flingy, ImageSnap, IscriptState, LoneSpriteSnap, OrderSnap, Point,
    Pools, ResourceSnap, SpriteSnap, Target, UnitSnap, WorkerSnap,
};
use crate::error::DumpError;
use crate::pool::{Pool, Record};
use crate::view::{UNIT_ID, UNIT_PLAYER, UNIT_SUBUNIT, UNIT_USE_COUNTER};
use broodling_rules::generated::units::SPECIAL_ABILITY_FLAGS;

/// `units.dat` special ability flags that pick a union interpretation.
const FLAG_BUILDING: u32 = 0x1;
const FLAG_WORKER: u32 = 0x8;
const FLAG_RESOURCE_CONTAINER: u32 = 0x2000;

fn point(r: Record<'_>, offset: u32) -> Point {
    Point {
        x: r.i16(offset),
        y: r.i16(offset + 2),
    }
}

/// A unit pointer of the record at `offset`, as a slot.
fn unit_at(
    p: &Pools<'_>,
    r: Record<'_>,
    offset: u32,
    what: &str,
) -> Result<Option<usize>, DumpError> {
    p.units.slot_of(r.u32(offset), what)
}

/// A point followed by a unit pointer.
fn target(p: &Pools<'_>, r: Record<'_>, offset: u32, what: &str) -> Result<Target, DumpError> {
    Ok(Target {
        pos: point(r, offset),
        unit: unit_at(p, r, offset + 4, what)?,
    })
}

fn flingy(p: &Pools<'_>, r: Record<'_>, what: &str) -> Result<Flingy, DumpError> {
    Ok(Flingy {
        flingy_id: r.u16(l::FLINGY_ID),
        flags: r.u8(l::FLINGY_FLAGS),
        facing: r.u8(l::FACING),
        turn_rate: r.u8(l::TURN_RATE),
        movement_direction: r.u8(l::MOVEMENT_DIRECTION),
        movement_type: r.u8(l::MOVEMENT_TYPE),
        new_direction: r.u8(l::NEW_DIRECTION),
        target_direction: r.u8(l::TARGET_DIRECTION),
        position: point(r, l::POSITION),
        exact_position: (r.i32(l::EXACT_POSITION), r.i32(l::EXACT_POSITION + 4)),
        top_speed: r.u32(l::TOP_SPEED),
        current_speed: r.i32(l::CURRENT_SPEED),
        next_speed: r.i32(l::NEXT_SPEED),
        velocity: (r.i32(l::VELOCITY), r.i32(l::VELOCITY + 4)),
        acceleration: r.u16(l::ACCELERATION),
        move_target: target(p, r, l::MOVE_TARGET, &format!("{what} move target"))?,
        next_waypoint: point(r, l::NEXT_WAYPOINT),
        final_waypoint: point(r, l::FINAL_WAYPOINT),
    })
}

fn worker(p: &Pools<'_>, r: Record<'_>, what: &str) -> Result<WorkerSnap, DumpError> {
    let unit = |offset, field: &str| unit_at(p, r, offset, &format!("{what} {field}"));
    Ok(WorkerSnap {
        powerup: unit(l::WORKER_POWERUP, "powerup")?,
        harvest_target_pos: point(r, l::WORKER_TARGET_POS),
        current_harvest_target: unit(l::WORKER_CURRENT_TARGET, "current harvest target")?,
        repair_timer: r.u16(l::WORKER_REPAIR_TIMER),
        is_harvesting: r.u8(l::WORKER_IS_HARVESTING),
        carried_resources: r.u8(l::WORKER_CARRIED),
        harvest_target: unit(l::WORKER_HARVEST_TARGET, "harvest target")?,
        prev_awaiting: unit(l::WORKER_AWAITING, "previous awaiting")?,
        next_awaiting: unit(l::WORKER_AWAITING + 4, "next awaiting")?,
    })
}

fn resource(p: &Pools<'_>, r: Record<'_>, what: &str) -> Result<ResourceSnap, DumpError> {
    Ok(ResourceSnap {
        amount: r.u16(l::RESOURCE_AMOUNT),
        iscript_anim: r.u8(l::RESOURCE_ANIM),
        has_awaiting_workers: r.u8(l::RESOURCE_AWAITING),
        first_awaiting_worker: unit_at(
            p,
            r,
            l::RESOURCE_FIRST_AWAITING,
            &format!("{what} first awaiting worker"),
        )?,
        resource_area: r.u8(l::RESOURCE_AREA),
    })
}

fn building(p: &Pools<'_>, r: Record<'_>, what: &str) -> Result<BuildingSnap, DumpError> {
    Ok(BuildingSnap {
        tech: r.u8(l::BUILDING_TECH),
        upgrade: r.u8(l::BUILDING_UPGRADE),
        addon: unit_at(p, r, l::BUILDING_ADDON, &format!("{what} addon"))?,
        addon_type: r.u16(l::BUILDING_ADDON_TYPE),
        research_time: r.u16(l::BUILDING_RESEARCH_TIME),
        larva_timer: r.u8(l::BUILDING_LARVA_TIMER),
        creep_timer: r.u8(l::BUILDING_CREEP_TIMER),
        upgrade_level: r.u8(l::BUILDING_UPGRADE_LEVEL),
    })
}

pub(super) fn unit(p: &Pools<'_>, slot: usize) -> Result<UnitSnap, DumpError> {
    let r = p.units.record(slot)?;
    let what = format!("unit {slot}");
    let unit = |offset, field: &str| unit_at(p, r, offset, &format!("{what} {field}"));
    let unit_id = r.u16(UNIT_ID);
    let special = SPECIAL_ABILITY_FLAGS
        .get(usize::from(unit_id))
        .copied()
        .unwrap_or(0);
    let has = |flag| special & flag != 0;
    // The unions overlap: a worker uses both halves, a mineral field is a building (first half)
    // and a resource container (second half).
    let worker_fields = if has(FLAG_WORKER) {
        Some(worker(p, r, &what)?)
    } else {
        None
    };
    let resource_fields = if has(FLAG_RESOURCE_CONTAINER) && !has(FLAG_WORKER) {
        Some(resource(p, r, &what)?)
    } else {
        None
    };
    let building_fields = if has(FLAG_BUILDING) && !has(FLAG_WORKER) {
        Some(building(p, r, &what)?)
    } else {
        None
    };
    let queue_head = r.u32(l::ORDER_QUEUE_BEGIN);
    Ok(UnitSnap {
        slot,
        unit_id,
        player: r.u8(UNIT_PLAYER),
        hp: r.i32(l::HP),
        shields: r.i32(l::SHIELDS),
        energy: r.u16(l::ENERGY),
        flags: r.u32(l::FLAGS),
        sprite: p
            .sprites
            .slot_of(r.u32(l::FLINGY_SPRITE), &format!("{what} sprite"))?,
        use_counter: r.u8(UNIT_USE_COUNTER),
        subunit: unit(UNIT_SUBUNIT, "subunit")?,
        flingy: flingy(p, r, &what)?,
        movement_state: r.u8(l::MOVEMENT_STATE),
        order: r.u8(l::ORDER),
        order_state: r.u8(l::ORDER_STATE),
        order_signal: r.u8(l::ORDER_SIGNAL),
        order_fow_unit: r.u16(l::ORDER_FOW_UNIT),
        order_timer: r.u8(l::ORDER_TIMER),
        order_wait: r.u8(l::ORDER_WAIT),
        order_target: target(p, r, l::ORDER_TARGET, &format!("{what} order target"))?,
        order_queue: p
            .orders
            .walk(queue_head, l::ORDER_NEXT, &format!("{what} order queue"))?,
        secondary_order: r.u8(l::SECONDARY_ORDER),
        secondary_order_state: r.u8(l::SECONDARY_ORDER_STATE),
        secondary_order_wait: r.u8(l::SECONDARY_ORDER_WAIT),
        invisibility_effects: r.u8(l::INVISIBILITY_EFFECTS),
        detection_status: r.u32(l::DETECTION_STATUS),
        secondary_order_target: target(
            p,
            r,
            l::SECONDARY_ORDER_TARGET,
            &format!("{what} secondary order target"),
        )?,
        cooldowns: [
            r.u8(l::COOLDOWNS),
            r.u8(l::COOLDOWNS + 1),
            r.u8(l::COOLDOWNS + 2),
        ],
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
        rally: if can_rally(unit_id) {
            Some(target(p, r, l::RALLY, &format!("{what} rally"))?)
        } else {
            None
        },
    })
}

/// `unit_can_rally`.
const fn can_rally(id: u16) -> bool {
    matches!(
        id,
        0x6a | 0x6f | 0x71 | 0x72 | 0x82..=0x85 | 0x9a | 0x9b | 0xa0 | 0xa7
    )
}

pub(super) fn sprite(p: &Pools<'_>, slot: usize) -> Result<SpriteSnap, DumpError> {
    let r = p.sprites.record(slot)?;
    let what = format!("sprite {slot}");
    let image = |offset, field: &str| p.images.slot_of(r.u32(offset), &format!("{what} {field}"));
    let (x, y) = p.positions.decode(p.dump, r.raw())?;
    Ok(SpriteSnap {
        slot,
        sprite_id: r.u16(l::SPRITE_ID),
        player: r.u8(l::SPRITE_PLAYER),
        selection_index: r.u8(l::SPRITE_SELECTION),
        visibility_mask: r.u8(l::SPRITE_VISIBILITY),
        elevation: r.u8(l::SPRITE_ELEVATION),
        flags: r.u8(l::SPRITE_FLAGS),
        index: r.u16(l::SPRITE_INDEX),
        size: (r.u8(l::SPRITE_SIZE_WH), r.u8(l::SPRITE_SIZE_WH + 1)),
        position: Point { x, y },
        main_image: image(l::SPRITE_MAIN_IMAGE, "main image")?,
        images: p.images.walk(
            r.u32(l::SPRITE_FIRST_IMAGE),
            l::IMAGE_NEXT,
            &format!("{what} images"),
        )?,
    })
}

pub(super) fn image(p: &Pools<'_>, slot: usize) -> Result<ImageSnap, DumpError> {
    let r = p.images.record(slot)?;
    Ok(ImageSnap {
        slot,
        image_id: r.u16(l::IMAGE_ID),
        parent: p
            .sprites
            .slot_of(r.u32(l::IMAGE_PARENT), &format!("image {slot} parent"))?,
        flags: r.u16(l::IMAGE_FLAGS) & !l::IMAGE_FLAGS_RENDER,
        drawfunc: r.u8(l::IMAGE_DRAWFUNC),
        direction: r.u8(l::IMAGE_DIRECTION),
        offset: (r.i8(l::IMAGE_OFFSET), r.i8(l::IMAGE_OFFSET + 1)),
        frameset: r.u16(l::IMAGE_FRAMESET),
        frame: r.u16(l::IMAGE_FRAME),
        iscript: IscriptState {
            header: r.u16(l::IMAGE_ISCRIPT_HEADER),
            pos: r.u16(l::IMAGE_ISCRIPT_POS),
            return_pos: r.u16(l::IMAGE_ISCRIPT_RETURN),
            animation: r.u8(l::IMAGE_ISCRIPT_ANIM),
            wait: r.u8(l::IMAGE_ISCRIPT_WAIT),
        },
    })
}

pub(super) fn order(p: &Pools<'_>, slot: usize) -> Result<OrderSnap, DumpError> {
    let r = p.orders.record(slot)?;
    Ok(OrderSnap {
        slot,
        order_id: r.u8(l::ORDER_ID),
        fow_unit: r.u16(l::ORDER_UNIT_TYPE),
        target: target(p, r, l::ORDER_TARGET_POS, &format!("order {slot} target"))?,
    })
}

pub(super) fn bullet(p: &Pools<'_>, slot: usize) -> Result<BulletSnap, DumpError> {
    let r = p.bullets.record(slot)?;
    let what = format!("bullet {slot}");
    let unit = |offset, field: &str| unit_at(p, r, offset, &format!("{what} {field}"));
    Ok(BulletSnap {
        slot,
        hp: r.i32(l::HP),
        sprite: p
            .sprites
            .slot_of(r.u32(l::FLINGY_SPRITE), &format!("{what} sprite"))?,
        flingy: flingy(p, r, &what)?,
        player: r.u8(l::BULLET_PLAYER),
        state: r.u8(l::BULLET_STATE),
        target: target(p, r, l::BULLET_TARGET, &format!("{what} target"))?,
        weapon_id: r.u8(l::BULLET_WEAPON),
        parent: unit(l::BULLET_PARENT, "parent")?,
        death_timer: r.u8(l::BULLET_DEATH_TIMER),
        flags: r.u8(l::BULLET_FLAGS),
        bounces_remaining: r.u8(l::BULLET_BOUNCES),
        previous_bounce_target: unit(l::BULLET_PREV_BOUNCE, "previous bounce target")?,
        spread_seed: r.u8(l::BULLET_SPREAD_SEED),
    })
}

/// A lone or fog sprite; `pool` says which. Their sprites are resolved against the sprite pool
/// by the caller through `sprite`.
pub(super) fn lone(
    p: &Pools<'_>,
    pool: &Pool<'_>,
    slot: usize,
) -> Result<LoneSpriteSnap, DumpError> {
    let r = pool.record(slot)?;
    Ok(LoneSpriteSnap {
        slot,
        value: r.i32(l::LONE_VALUE),
        sprite: p
            .sprites
            .slot_of(r.u32(l::LONE_SPRITE), &format!("lone sprite {slot} sprite"))?,
    })
}
