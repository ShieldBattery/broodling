//! Decoding one record of each pool into its snapshot struct. Units are in `unit.rs`.

use super::layout as l;
use super::unsynced::{DRAWFUNC_REMAP, IMAGE_FLAGS_LOCAL, Local};
use super::{
    BuildingSnap, BulletSnap, Flingy, ImageLocal, ImageSnap, IscriptState, LoneSpriteSnap,
    OrderSnap, Point, Pools, ResourceSnap, SpriteLocal, SpriteSnap, Target, WorkerSnap,
};
use crate::error::DumpError;
use crate::pool::{Pool, Record};

/// A decoding context: the pools, and whether the record is a stale one off a free list. A stale
/// record's pointers may name anything; leniently, one that does not resolve becomes `None`.
#[derive(Clone, Copy)]
pub(super) struct Rd<'p, 'a> {
    pub p: &'p Pools<'a>,
    pub lenient: bool,
}

impl Rd<'_, '_> {
    fn resolve(&self, pool: &Pool<'_>, ptr: u32, what: &str) -> Result<Option<usize>, DumpError> {
        match pool.slot_of(ptr, what) {
            Err(_) if self.lenient => Ok(None),
            r => r,
        }
    }

    /// A unit pointer of the record at `offset`, as a slot.
    pub fn unit(&self, r: Record<'_>, offset: u32, what: &str) -> Result<Option<usize>, DumpError> {
        self.resolve(&self.p.units, r.u32(offset), what)
    }

    pub fn sprite(
        &self,
        r: Record<'_>,
        offset: u32,
        what: &str,
    ) -> Result<Option<usize>, DumpError> {
        self.resolve(&self.p.sprites, r.u32(offset), what)
    }

    /// A lone sprite pointer of the record at `offset`, as the slot of that lone sprite's sprite.
    pub fn lone_sprite(
        &self,
        r: Record<'_>,
        offset: u32,
        what: &str,
    ) -> Result<Option<usize>, DumpError> {
        let Some(lone) = self.resolve(&self.p.lone, r.u32(offset), what)? else {
            return Ok(None);
        };
        let record = self.p.lone.record(lone)?;
        self.resolve(&self.p.sprites, record.u32(l::LONE_SPRITE), what)
    }

    pub fn order(
        &self,
        r: Record<'_>,
        offset: u32,
        what: &str,
    ) -> Result<Option<usize>, DumpError> {
        self.resolve(&self.p.orders, r.u32(offset), what)
    }

    /// A point followed by a unit pointer.
    pub fn target(&self, r: Record<'_>, offset: u32, what: &str) -> Result<Target, DumpError> {
        Ok(Target {
            pos: point(r, offset),
            unit: self.unit(r, offset + 4, what)?,
        })
    }
}

pub(super) fn point(r: Record<'_>, offset: u32) -> Point {
    Point {
        x: r.i16(offset),
        y: r.i16(offset + 2),
    }
}

pub(super) fn flingy(rd: Rd<'_, '_>, r: Record<'_>, what: &str) -> Result<Flingy, DumpError> {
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
        move_target: rd.target(r, l::MOVE_TARGET, &format!("{what} move target"))?,
        next_waypoint: point(r, l::NEXT_WAYPOINT),
        final_waypoint: point(r, l::FINAL_WAYPOINT),
        unk26: r.u8(l::FLINGY_UNK26),
    })
}

pub(super) fn worker(rd: Rd<'_, '_>, r: Record<'_>, what: &str) -> Result<WorkerSnap, DumpError> {
    let unit = |offset, field: &str| rd.unit(r, offset, &format!("{what} {field}"));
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

pub(super) fn resource(
    rd: Rd<'_, '_>,
    r: Record<'_>,
    what: &str,
) -> Result<ResourceSnap, DumpError> {
    Ok(ResourceSnap {
        amount: r.u16(l::RESOURCE_AMOUNT),
        iscript_anim: r.u8(l::RESOURCE_ANIM),
        has_awaiting_workers: r.u8(l::RESOURCE_AWAITING),
        first_awaiting_worker: rd.unit(
            r,
            l::RESOURCE_FIRST_AWAITING,
            &format!("{what} first awaiting worker"),
        )?,
        resource_area: r.u8(l::RESOURCE_AREA),
        ai_used_resource: r.u8(l::RESOURCE_AI_USED),
    })
}

pub(super) fn building(
    rd: Rd<'_, '_>,
    r: Record<'_>,
    what: &str,
) -> Result<BuildingSnap, DumpError> {
    Ok(BuildingSnap {
        tech: r.u8(l::BUILDING_TECH),
        upgrade: r.u8(l::BUILDING_UPGRADE),
        addon: rd.unit(r, l::BUILDING_ADDON, &format!("{what} addon"))?,
        addon_type: r.u16(l::BUILDING_ADDON_TYPE),
        research_time: r.u16(l::BUILDING_RESEARCH_TIME),
        larva_timer: r.u8(l::BUILDING_LARVA_TIMER),
        creep_timer: r.u8(l::BUILDING_CREEP_TIMER),
        upgrade_level: r.u8(l::BUILDING_UPGRADE_LEVEL),
        is_landing: r.u8(l::BUILDING_IS_LANDING),
    })
}

/// A sprite. `fog` says a fog sprite record owns it.
pub(super) fn sprite(p: &Pools<'_>, slot: usize, fog: bool) -> Result<SpriteSnap, DumpError> {
    let r = p.sprites.record(slot)?;
    let what = format!("sprite {slot}");
    let image = |offset, field: &str| p.images.slot_of(r.u32(offset), &format!("{what} {field}"));
    let (x, y) = p.positions.decode(p.dump, r.raw())?;
    let images = p.images.walk_both(
        r.u32(l::SPRITE_FIRST_IMAGE),
        r.u32(l::SPRITE_LAST_IMAGE),
        l::IMAGE_NEXT,
        l::IMAGE_PREV,
        &format!("{what} images"),
    )?;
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
        images: images.clone(),
        // The last image in the pool: a selection circle at the tail is another pool's.
        last_image: if p.images.holds(r.u32(l::SPRITE_LAST_IMAGE)) {
            image(l::SPRITE_LAST_IMAGE, "last image")?
        } else {
            images.last().copied()
        },
        fog,
        local: Local(SpriteLocal {
            flash_timer: r.u8(l::SPRITE_FLASH_TIMER),
            position_words: (
                r.u32(l::SPRITE_POSITION_WORDS),
                r.u32(l::SPRITE_POSITION_WORDS + 4),
            ),
        }),
    })
}

/// An image. `fog` says its sprite belongs to a fog sprite.
pub(super) fn image(p: &Pools<'_>, slot: usize, fog: bool) -> Result<ImageSnap, DumpError> {
    let r = p.images.record(slot)?;
    let drawfunc = r.u8(l::IMAGE_DRAWFUNC);
    let param = r.u32(l::IMAGE_DRAWFUNC_PARAM);
    let remap = drawfunc == DRAWFUNC_REMAP;
    let rect = |o: u32| [0, 2, 4, 6].map(|k| r.i16(o + k));
    Ok(ImageSnap {
        slot,
        image_id: r.u16(l::IMAGE_ID),
        parent: p
            .sprites
            .slot_of(r.u32(l::IMAGE_PARENT), &format!("image {slot} parent"))?,
        flags: r.u16(l::IMAGE_FLAGS) & !l::IMAGE_FLAGS_RENDER,
        drawfunc,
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
        drawfunc_param: if remap { 0 } else { param },
        has_grp: r.u32(l::IMAGE_GRP) != 0,
        draw: r.u32(l::IMAGE_DRAW),
        step_frame: r.u32(l::IMAGE_STEP_FRAME),
        fog,
        local: Local(ImageLocal {
            redraw: r.u16(l::IMAGE_FLAGS) & IMAGE_FLAGS_LOCAL != 0,
            map_position: point(r, l::IMAGE_MAP_POSITION),
            screen_position: point(r, l::IMAGE_SCREEN_POSITION),
            grp_bounds: rect(l::IMAGE_GRP_BOUNDS),
            remap_table: if remap { param } else { 0 },
        }),
    })
}

pub(super) fn order(p: &Pools<'_>, slot: usize) -> Result<OrderSnap, DumpError> {
    let r = p.orders.record(slot)?;
    let rd = Rd { p, lenient: false };
    Ok(OrderSnap {
        slot,
        order_id: r.u8(l::ORDER_ID),
        fow_unit: r.u16(l::ORDER_UNIT_TYPE),
        target: rd.target(r, l::ORDER_TARGET_POS, &format!("order {slot} target"))?,
    })
}

/// A bullet; leniently for a stale record off the free list.
pub(super) fn bullet(p: &Pools<'_>, slot: usize, lenient: bool) -> Result<BulletSnap, DumpError> {
    let rd = Rd { p, lenient };
    let r = p.bullets.record(slot)?;
    let what = format!("bullet {slot}");
    let unit = |offset, field: &str| rd.unit(r, offset, &format!("{what} {field}"));
    Ok(BulletSnap {
        slot,
        hp: r.i32(l::HP),
        sprite: rd.sprite(r, l::FLINGY_SPRITE, &format!("{what} sprite"))?,
        flingy: flingy(rd, r, &what)?,
        player: r.u8(l::BULLET_PLAYER),
        state: r.u8(l::BULLET_STATE),
        target: rd.target(r, l::BULLET_TARGET, &format!("{what} target"))?,
        weapon_id: r.u8(l::BULLET_WEAPON),
        parent: unit(l::BULLET_PARENT, "parent")?,
        death_timer: r.u8(l::BULLET_DEATH_TIMER),
        flags: r.u8(l::BULLET_FLAGS),
        bounces_remaining: r.u8(l::BULLET_BOUNCES),
        previous_bounce_target: unit(l::BULLET_PREV_BOUNCE, "previous bounce target")?,
        spread_seed: r.u8(l::BULLET_SPREAD_SEED),
        order_state: r.u8(l::BULLET_ORDER_STATE),
        order_signal: r.u8(l::BULLET_ORDER_SIGNAL),
        order_fow_unit: r.u16(l::BULLET_ORDER_FOW_UNIT),
        order_timer: r.u8(l::BULLET_ORDER_TIMER),
        cooldowns: [0, 1, 2].map(|i| r.u8(l::BULLET_COOLDOWNS + i)),
        unused: (
            r.u16(l::BULLET_UNUSED52),
            [0, 1, 2].map(|i| r.u8(l::BULLET_PADDING + i)),
        ),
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
