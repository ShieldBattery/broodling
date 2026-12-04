//! Decoding one record of each pool into its snapshot struct. Units are in `unit.rs`.

use super::layout::IMAGE_FLAGS_RENDER;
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
    fn resolve(&self, pool: &Pool<'_>, ptr: u64, what: &str) -> Result<Option<usize>, DumpError> {
        match pool.slot_of(ptr, what) {
            Err(_) if self.lenient => Ok(None),
            r => r,
        }
    }

    /// A unit pointer of the record at `offset`, as a slot.
    pub fn unit(&self, r: Record<'_>, offset: u32, what: &str) -> Result<Option<usize>, DumpError> {
        self.resolve(&self.p.units, r.word(offset), what)
    }

    pub fn sprite(
        &self,
        r: Record<'_>,
        offset: u32,
        what: &str,
    ) -> Result<Option<usize>, DumpError> {
        self.resolve(&self.p.sprites, r.word(offset), what)
    }

    /// A lone sprite pointer of the record at `offset`, as the slot of that lone sprite's sprite.
    pub fn lone_sprite(
        &self,
        r: Record<'_>,
        offset: u32,
        what: &str,
    ) -> Result<Option<usize>, DumpError> {
        let Some(lone) = self.resolve(&self.p.lone, r.word(offset), what)? else {
            return Ok(None);
        };
        let record = self.p.lone.record(lone)?;
        self.resolve(
            &self.p.sprites,
            record.word(self.p.layout.lone_sprite),
            what,
        )
    }

    pub fn order(
        &self,
        r: Record<'_>,
        offset: u32,
        what: &str,
    ) -> Result<Option<usize>, DumpError> {
        self.resolve(&self.p.orders, r.word(offset), what)
    }

    /// A point followed by a unit pointer.
    pub fn target(&self, r: Record<'_>, offset: u32, what: &str) -> Result<Target, DumpError> {
        Ok(Target {
            pos: point(r, offset),
            unit: self.unit(r, offset + self.p.layout.target_unit, what)?,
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
    let l = rd.p.layout;
    Ok(Flingy {
        flingy_id: r.u16(l.flingy_id),
        flags: r.u8(l.flingy_flags),
        facing: r.u8(l.facing),
        turn_rate: r.u8(l.turn_rate),
        movement_direction: r.u8(l.movement_direction),
        movement_type: r.u8(l.movement_type),
        new_direction: r.u8(l.new_direction),
        target_direction: r.u8(l.target_direction),
        position: point(r, l.position),
        exact_position: (r.i32(l.exact_position), r.i32(l.exact_position + 4)),
        top_speed: r.u32(l.top_speed),
        current_speed: r.i32(l.current_speed),
        next_speed: r.i32(l.next_speed),
        velocity: (r.i32(l.velocity), r.i32(l.velocity + 4)),
        acceleration: r.u16(l.acceleration),
        move_target: rd.target(r, l.move_target, &format!("{what} move target"))?,
        next_waypoint: point(r, l.next_waypoint),
        final_waypoint: point(r, l.final_waypoint),
        unk26: r.u8(l.flingy_unk26),
    })
}

pub(super) fn worker(rd: Rd<'_, '_>, r: Record<'_>, what: &str) -> Result<WorkerSnap, DumpError> {
    let l = rd.p.layout;
    let unit = |offset, field: &str| rd.unit(r, offset, &format!("{what} {field}"));
    Ok(WorkerSnap {
        powerup: unit(l.worker_powerup, "powerup")?,
        harvest_target_pos: point(r, l.worker_target_pos),
        current_harvest_target: unit(l.worker_current_target, "current harvest target")?,
        repair_timer: r.u16(l.worker_repair_timer),
        is_harvesting: r.u8(l.worker_is_harvesting),
        carried_resources: r.u8(l.worker_carried),
        harvest_target: unit(l.worker_harvest_target, "harvest target")?,
        prev_awaiting: unit(l.worker_awaiting, "previous awaiting")?,
        next_awaiting: unit(l.worker_awaiting + l.word, "next awaiting")?,
    })
}

pub(super) fn resource(
    rd: Rd<'_, '_>,
    r: Record<'_>,
    what: &str,
) -> Result<ResourceSnap, DumpError> {
    let l = rd.p.layout;
    Ok(ResourceSnap {
        amount: r.u16(l.resource_amount),
        iscript_anim: r.u8(l.resource_anim),
        has_awaiting_workers: r.u8(l.resource_awaiting),
        first_awaiting_worker: rd.unit(
            r,
            l.resource_first_awaiting,
            &format!("{what} first awaiting worker"),
        )?,
        resource_area: r.u8(l.resource_area),
        ai_used_resource: r.u8(l.resource_ai_used),
    })
}

pub(super) fn building(
    rd: Rd<'_, '_>,
    r: Record<'_>,
    what: &str,
) -> Result<BuildingSnap, DumpError> {
    let l = rd.p.layout;
    Ok(BuildingSnap {
        tech: r.u8(l.building_tech),
        upgrade: r.u8(l.building_upgrade),
        addon: rd.unit(r, l.building_addon, &format!("{what} addon"))?,
        addon_type: r.u16(l.building_addon_type),
        research_time: r.u16(l.building_research_time),
        larva_timer: r.u8(l.building_larva_timer),
        creep_timer: r.u8(l.building_creep_timer),
        upgrade_level: r.u8(l.building_upgrade_level),
        is_landing: r.u8(l.building_is_landing),
    })
}

/// A sprite. `fog` says a fog sprite record owns it.
pub(super) fn sprite(p: &Pools<'_>, slot: usize, fog: bool) -> Result<SpriteSnap, DumpError> {
    let l = p.layout;
    let r = p.sprites.record(slot)?;
    let what = format!("sprite {slot}");
    let image = |offset, field: &str| p.images.slot_of(r.word(offset), &format!("{what} {field}"));
    let (x, y) = p.positions.decode(p.dump, r.raw())?;
    let images = p.images.walk_both(
        r.word(l.sprite_first_image),
        r.word(l.sprite_last_image),
        l.image_next,
        l.image_prev,
        &format!("{what} images"),
    )?;
    Ok(SpriteSnap {
        slot,
        sprite_id: r.u16(l.sprite_id),
        player: r.u8(l.sprite_player),
        selection_index: r.u8(l.sprite_selection),
        visibility_mask: r.u8(l.sprite_visibility),
        elevation: r.u8(l.sprite_elevation),
        flags: r.u8(l.sprite_flags),
        index: r.u16(l.sprite_index),
        size: (r.u8(l.sprite_size_wh), r.u8(l.sprite_size_wh + 1)),
        position: Point { x, y },
        main_image: image(l.sprite_main_image, "main image")?,
        images: images.clone(),
        // The last image in the pool: a selection circle at the tail is another pool's.
        last_image: if p.images.holds(r.word(l.sprite_last_image)) {
            image(l.sprite_last_image, "last image")?
        } else {
            images.last().copied()
        },
        fog,
        local: Local(SpriteLocal {
            flash_timer: r.u8(l.sprite_flash_timer),
            position_words: (
                r.word(l.sprite_position_words),
                r.word(l.sprite_position_words + l.word),
            ),
        }),
    })
}

/// An image. `fog` says its sprite belongs to a fog sprite.
pub(super) fn image(p: &Pools<'_>, slot: usize, fog: bool) -> Result<ImageSnap, DumpError> {
    let l = p.layout;
    let r = p.images.record(slot)?;
    let drawfunc = r.u8(l.image_drawfunc);
    let param = r.word(l.image_drawfunc_param);
    let remap = drawfunc == DRAWFUNC_REMAP;
    let rect = |o: u32| [0, 2, 4, 6].map(|k| r.i16(o + k));
    Ok(ImageSnap {
        slot,
        image_id: r.u16(l.image_id),
        parent: p
            .sprites
            .slot_of(r.word(l.image_parent), &format!("image {slot} parent"))?,
        flags: r.u16(l.image_flags) & !IMAGE_FLAGS_RENDER,
        drawfunc,
        direction: r.u8(l.image_direction),
        offset: (r.i8(l.image_offset), r.i8(l.image_offset + 1)),
        frameset: r.u16(l.image_frameset),
        frame: r.u16(l.image_frame),
        iscript: IscriptState {
            header: r.u16(l.image_iscript_header),
            pos: r.u16(l.image_iscript_pos),
            return_pos: r.u16(l.image_iscript_return),
            animation: r.u8(l.image_iscript_anim),
            wait: r.u8(l.image_iscript_wait),
        },
        drawfunc_param: if remap { 0 } else { param },
        has_grp: r.word(l.image_grp) != 0,
        draw: r.u32(l.image_draw),
        step_frame: r.u32(l.image_step_frame),
        fog,
        local: Local(ImageLocal {
            redraw: r.u16(l.image_flags) & IMAGE_FLAGS_LOCAL != 0,
            map_position: point(r, l.image_map_position),
            screen_position: point(r, l.image_screen_position),
            grp_bounds: rect(l.image_grp_bounds),
            remap_table: if remap { param } else { 0 },
        }),
    })
}

pub(super) fn order(p: &Pools<'_>, slot: usize) -> Result<OrderSnap, DumpError> {
    let l = p.layout;
    let r = p.orders.record(slot)?;
    let rd = Rd { p, lenient: false };
    Ok(OrderSnap {
        slot,
        order_id: r.u8(l.order_id),
        fow_unit: r.u16(l.order_unit_type),
        target: rd.target(r, l.order_target_pos, &format!("order {slot} target"))?,
    })
}

/// A bullet; leniently for a stale record off the free list.
pub(super) fn bullet(p: &Pools<'_>, slot: usize, lenient: bool) -> Result<BulletSnap, DumpError> {
    let l = p.layout;
    let rd = Rd { p, lenient };
    let r = p.bullets.record(slot)?;
    let what = format!("bullet {slot}");
    let unit = |offset, field: &str| rd.unit(r, offset, &format!("{what} {field}"));
    Ok(BulletSnap {
        slot,
        hp: r.i32(l.hp),
        sprite: rd.sprite(r, l.flingy_sprite, &format!("{what} sprite"))?,
        flingy: flingy(rd, r, &what)?,
        player: r.u8(l.bullet_player),
        state: r.u8(l.bullet_state),
        target: rd.target(r, l.bullet_target, &format!("{what} target"))?,
        weapon_id: r.u8(l.bullet_weapon),
        parent: unit(l.bullet_parent, "parent")?,
        death_timer: r.u8(l.bullet_death_timer),
        flags: r.u8(l.bullet_flags),
        bounces_remaining: r.u8(l.bullet_bounces),
        previous_bounce_target: unit(l.bullet_prev_bounce, "previous bounce target")?,
        spread_seed: r.u8(l.bullet_spread_seed),
        order_state: r.u8(l.bullet_order_state),
        order_signal: r.u8(l.bullet_order_signal),
        order_fow_unit: r.u16(l.bullet_order_fow_unit),
        order_timer: r.u8(l.bullet_order_timer),
        cooldowns: [0, 1, 2].map(|i| r.u8(l.bullet_cooldowns + i)),
        unused: (
            r.u16(l.bullet_unused52),
            [0, 1, 2].map(|i| r.u8(l.bullet_padding + i)),
        ),
    })
}

/// A lone or fog sprite; `pool` says which. Its sprite pointer becomes a sprite slot here; the
/// sprite record itself is decoded with the others.
pub(super) fn lone(
    p: &Pools<'_>,
    pool: &Pool<'_>,
    slot: usize,
) -> Result<LoneSpriteSnap, DumpError> {
    let l = p.layout;
    let r = pool.record(slot)?;
    Ok(LoneSpriteSnap {
        slot,
        value: r.i32(l.lone_value),
        sprite: p
            .sprites
            .slot_of(r.word(l.lone_sprite), &format!("lone sprite {slot} sprite"))?,
    })
}
