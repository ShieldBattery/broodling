//! Units, sprites and images, bullets, paths and the finder.

use super::{ConvertError, point, slot, target};
use crate::snapshot::unsynced::{DRAWFUNC_REMAP, SPRITE_FLAGS_LOCAL, is_local_image};
use crate::snapshot::{BulletSnap, Flingy, ImageSnap, Snapshot, SpriteSnap, UnitSnap};
use broodling_core::bullet::Bullet;
use broodling_core::finder::Rect;
use broodling_core::flingy::Flingy as CoreFlingy;
use broodling_core::held::{BulletHeld, UnitHeld};
use broodling_core::import::{BulletsImage, EndedMain, FinderImage, SpriteImage, UnitImage};
use broodling_core::list::{List, Slot};
use broodling_core::orders::QueuedOrder;
use broodling_core::path::{PathId, PathPool, PathRecord};
use broodling_core::sprite::{DrawParam, Image, IscriptState, NO_RETURN, Sprite};
use broodling_core::unit::{
    BuildingFields, DeferredU8, PowerupFields, ResourceFields, StatusEffects, Unit, WorkerFields,
};
use broodling_rules::iscript::{instr_index_at_offset, script_by_header_offset};
use broodling_rules::{FlingyId, ImageId, OrderId, SpriteId, UnitId, WeaponId};

fn err(msg: String) -> ConvertError {
    ConvertError(msg)
}

/// The synced sprites in description order (snapshot slot order) and the map from snapshot
/// sprite slot to description index.
pub(super) struct Sprites {
    pub images: Vec<SpriteImage>,
    index: std::collections::BTreeMap<usize, usize>,
}

impl Sprites {
    pub fn new(snap: &Snapshot) -> Result<Self, ConvertError> {
        let mut out = Self {
            images: Vec::new(),
            index: Default::default(),
        };
        for s in snap.sprites.iter().filter(|s| !s.fog) {
            out.index.insert(s.slot, out.images.len());
            out.images.push(sprite(snap, s)?);
        }
        out.resolve_ended_mains(snap);
        Ok(out)
    }

    /// Where each ended main image's record is (`sprites.md` 3.4): on the free list, taken by
    /// a synced image, or unknown (taken by a fog sprite's image).
    fn resolve_ended_mains(&mut self, snap: &Snapshot) {
        let mut taken = std::collections::BTreeMap::new();
        for s in snap.sprites.iter().filter(|s| !s.fog) {
            let synced = s
                .images
                .iter()
                .filter(|&&i| snap.image(i).is_some_and(|r| !is_local_image(r.image_id)));
            for (k, &i) in synced.enumerate() {
                taken.insert(i, (self.index[&s.slot], k));
            }
        }
        for s in snap.sprites.iter().filter(|s| !s.fog) {
            let d = &mut self.images[self.index[&s.slot]];
            let Some(main) = s.main_image.filter(|_| d.main.is_none()) else {
                continue;
            };
            d.ended = if let Some(f) = snap.free_main_images.iter().find(|f| f.slot == main) {
                EndedMain::Free {
                    position: f.position,
                    draw_function: f.drawfunc,
                    draw_param: if f.drawfunc == DRAWFUNC_REMAP {
                        DrawParam::default()
                    } else {
                        DrawParam::from_raw(f.drawfunc_param as u16)
                    },
                }
            } else if let Some(&(sprite, image)) = taken.get(&main) {
                EndedMain::Taken { sprite, image }
            } else {
                EndedMain::Unknown
            };
        }
    }

    /// A snapshot sprite slot as a description index (in a slot), [`Slot::NONE`] for none.
    pub fn index(&self, sprite: Option<usize>) -> Result<Slot, ConvertError> {
        match sprite {
            None => Ok(Slot::NONE),
            Some(s) => self
                .index
                .get(&s)
                .map(|&i| Slot::new(i))
                .ok_or_else(|| err(format!("sprite {s} is not a synced sprite"))),
        }
    }
}

fn sprite(snap: &Snapshot, s: &SpriteSnap) -> Result<SpriteImage, ConvertError> {
    let mut images = Vec::new();
    let mut main = None;
    for &i in &s.images {
        let r = snap
            .image(i)
            .ok_or_else(|| err(format!("sprite {} image {i} not decoded", s.slot)))?;
        if is_local_image(r.image_id) {
            continue;
        }
        if Some(i) == s.main_image {
            main = Some(images.len());
        }
        images.push(image(r)?);
    }
    Ok(SpriteImage {
        sprite: Sprite {
            id: SpriteId(s.sprite_id),
            player: s.player,
            visibility: s.visibility_mask,
            elevation: s.elevation,
            flags: s.flags & !SPRITE_FLAGS_LOCAL,
            pos: point(s.position),
            ..Sprite::default()
        },
        images,
        main,
        ended: EndedMain::Unknown,
    })
}

/// A script position as an instruction index.
fn instr(offset: u16, what: &str) -> Result<u16, ConvertError> {
    instr_index_at_offset(offset)
        .map(|i| i as u16)
        .ok_or_else(|| {
            err(format!(
                "{what}: no instruction at iscript offset {offset:#x}"
            ))
        })
}

fn image(r: &ImageSnap) -> Result<Image, ConvertError> {
    let what = format!("image {}", r.slot);
    let s = &r.iscript;
    Ok(Image {
        id: ImageId(r.image_id),
        flags: r.flags,
        draw_function: r.drawfunc,
        draw_param: DrawParam::from_raw(r.drawfunc_param as u16),
        direction: r.direction,
        offset: r.offset,
        frameset: r.frameset,
        frame: r.frame,
        iscript: IscriptState {
            script: script_by_header_offset(s.header)
                .ok_or_else(|| err(format!("{what}: no script header at {:#x}", s.header)))?,
            pos: instr(s.pos, &what)?,
            return_pos: if s.return_pos == 0 {
                NO_RETURN
            } else {
                instr(s.return_pos, &what)?
            },
            animation: s.animation,
            wait: s.wait,
        },
        parent: Slot::NONE,
    })
}

fn flingy(f: &Flingy, hp: i32, sprite: Slot, order_signal: u8) -> CoreFlingy {
    CoreFlingy {
        flingy_id: FlingyId(f.flingy_id as u8),
        sprite,
        hp,
        flags: f.flags,
        facing: f.facing,
        turn_rate: f.turn_rate,
        movement_direction: f.movement_direction,
        movement_type: f.movement_type,
        new_direction: f.new_direction,
        target_direction: f.target_direction,
        position: point(f.position),
        exact_position: f.exact_position,
        top_speed: f.top_speed,
        current_speed: f.current_speed,
        next_speed: f.next_speed,
        velocity: f.velocity,
        acceleration: f.acceleration,
        move_target: target(f.move_target),
        next_waypoint: point(f.next_waypoint),
        facing_target: point(f.final_waypoint),
        order_signal,
    }
}

fn unit(r: &UnitSnap, sprites: &Sprites, stale: bool) -> Result<Unit, ConvertError> {
    // A freed slot's sprite pointer is stale: the sprite belongs to someone else or nobody.
    let sprite = if stale {
        Slot::NONE
    } else {
        sprites.index(r.sprite)?
    };
    let st = &r.status;
    let worker = r
        .worker
        .map_or_else(WorkerFields::default, |w| WorkerFields {
            powerup: slot(w.powerup),
            harvest_target_pos: point(w.harvest_target_pos),
            current_harvest_target: slot(w.current_harvest_target),
            repair_timer: w.repair_timer,
            is_harvesting: w.is_harvesting,
            carried_resources: w.carried_resources,
            harvest_target: slot(w.harvest_target),
            prev_awaiting: slot(w.prev_awaiting),
            next_awaiting: slot(w.next_awaiting),
            cargo_flags: 0,
        });
    Ok(Unit {
        flingy: flingy(&r.flingy, r.hp, sprite, r.order_signal),
        unit_id: UnitId(r.unit_id),
        player: r.player,
        shields: r.shields,
        energy: r.energy,
        status_flags: r.flags,
        subunit: slot(r.subunit),
        movement_state: r.movement_state,
        order: OrderId(r.order),
        order_state: r.order_state,
        order_fow_unit: r.order_fow_unit,
        order_timer: DeferredU8::new(r.order_timer),
        order_wait: DeferredU8::new(r.order_wait),
        order_target: target(r.order_target),
        order_queue: Default::default(),
        order_queue_count: r.highlight_order_count,
        previous_attacker: slot(r.previous_attacker),
        connected: slot(r.related),
        last_attacking_player: r.last_attacking_player,
        detection_status: r.detection_status,
        parasites: st.parasited_by,
        blind: st.is_blind,
        larva_weights: r.larva_weights.unwrap_or_default(),
        order_flags: r.order_flags,
        secondary_order: OrderId(r.secondary_order),
        secondary_order_state: r.secondary_order_state,
        secondary_order_wait: r.secondary_order_wait,
        secondary_order_target: target(r.secondary_order_target),
        cooldowns: r.cooldowns,
        build_queue: r.build_queue,
        current_build_slot: r.current_build_slot,
        remaining_build_time: r.remaining_build_time,
        build_gain: r.build_gain,
        previous_unit_id: r.previous_unit_id,
        wireframe_seed: r.wireframe_seed,
        move_target_update_timer: DeferredU8::new(r.move_target_update_timer),
        death_timer: r.death_timer,
        repulse: r.repulse,
        repulse_chunk: r.repulse_chunk,
        pathing_flags: r.pathing_flags,
        pathing_collision_counter: r.path_frame,
        stim_timer: st.stim_timer,
        ensnare_timer: st.ensnare_timer,
        effects: StatusEffects {
            matrix_absorb: st.matrix_hp,
            matrix: st.matrix_timer,
            lockdown: st.lockdown_timer,
            irradiate: st.irradiate_timer,
            irradiated_by: slot(st.irradiated_by),
            irradiate_player: st.irradiate_player,
            stasis: st.stasis_timer,
            plague: st.plague_timer,
            storm: st.storm_timer,
            maelstrom: st.maelstrom_timer,
            acid_spore_count: st.acid_spore_count,
            acid_spores: st.acid_spore_timers,
            cycle: DeferredU8::new(st.cycle),
            being_healed: r.is_being_healed,
        },
        path: if stale { None } else { r.path.map(PathId::new) },
        clearance: Rect::new(
            r.clearance[0],
            r.clearance[1],
            r.clearance[2],
            r.clearance[3],
        ),
        invisibility_effects: r.invisibility_effects,
        worker: WorkerFields {
            cargo_flags: r.carried_powerup_flags,
            ..worker
        },
        resource: r
            .resource
            .map_or_else(ResourceFields::default, |x| ResourceFields {
                amount: x.amount,
                iscript_anim: x.iscript_anim,
                has_awaiting_workers: x.has_awaiting_workers,
                first_awaiting_worker: slot(x.first_awaiting_worker),
                resource_area: x.resource_area,
            }),
        building: r
            .building
            .map_or_else(BuildingFields::default, |b| BuildingFields {
                addon: slot(b.addon),
                addon_type: b.addon_type,
                research_time: b.research_time,
                tech: b.tech,
                upgrade: b.upgrade,
                larva_timer: b.larva_timer,
                creep_timer: b.creep_timer,
                upgrade_level: b.upgrade_level,
                is_landing: b.is_landing,
                silo_nuke: r.nuke_silo.map_or(Slot::NONE, |s| slot(s.nuke)),
                silo_ready: r.nuke_silo.map_or(0, |s| s.has_nuke),
                nydus_partner: r.nydus_exit.map_or(Slot::NONE, slot),
            }),
        powerup: r
            .powerup
            .map_or_else(PowerupFields::default, |p| PowerupFields {
                origin: point(p.origin),
                carrier: slot(p.carrier),
            }),
        buttons: r.buttons,
        kills: r.kills,
        rank: r.rank,
        overlay_state: r.building_overlay_state,
        previous_hp: r.previous_hp,
        strength: (r.air_strength, r.ground_strength),
        ai: r.ai,
        ai_spell_flags: r.ai_spell_flags,
        ai_used_resource: r.resource.map_or(0, |x| x.ai_used_resource),
        held: held(r),
        spread_index: r.bullet_spread_seed as u8,
        rally: r.rally.map(target).unwrap_or_default(),
        mine_count: r.vulture_mines.unwrap_or(0),
        nuke_dot: match r.nuke_dot {
            Some(d) if !stale => sprites.index(Some(d))?,
            _ => Slot::NONE,
        },
        passengers: passengers(r),
        hangar_inside: List::EMPTY,
        hangar_outside: List::EMPTY,
        hangar_parent: match r.hangar_child {
            Some(h) if !stale => slot(h.parent),
            _ => Slot::NONE,
        },
        hangar_in_flight: !stale && r.hangar_child.is_some_and(|h| h.is_outside != 0),
    })
}

/// A transport's passenger tags: the low 16 bits in `loaded_units`, two high bits each in
/// `carried_unit_high_bits` (`unit-modes.md` 1.2).
pub(crate) fn passengers(r: &UnitSnap) -> [u32; 8] {
    core::array::from_fn(|i| {
        u32::from(r.loaded_units[i]) | (u32::from(r.carried_unit_high_bits >> (2 * i)) & 3) << 16
    })
}

fn held(r: &UnitSnap) -> UnitHeld {
    UnitHeld {
        unk86: r.unk86,
        attack_notify_timer: r.attack_notify_timer,
        unk106: r.unk106,
        unk125: r.status.unk125,
        spread_high: (r.bullet_spread_seed >> 8) as u8,
    }
}

/// Every live unit, then every freed slot's leftovers.
pub(super) fn units(snap: &Snapshot, sprites: &Sprites) -> Result<Vec<UnitImage>, ConvertError> {
    let live = snap.units.iter().map(|r| (r, false));
    let free = snap.free_units.iter().map(|r| (r, true));
    live.chain(free)
        .map(|(r, stale)| {
            let queue = if stale {
                Vec::new()
            } else {
                r.order_queue
                    .iter()
                    .map(|&o| {
                        let o = snap
                            .orders
                            .iter()
                            .find(|x| x.slot == o)
                            .ok_or_else(|| err(format!("order {o} not decoded")))?;
                        Ok(QueuedOrder {
                            order: OrderId(o.order_id),
                            fow: o.fow_unit,
                            target: target(o.target),
                        })
                    })
                    .collect::<Result<Vec<_>, ConvertError>>()?
            };
            let hangar = match &r.hangar {
                Some(h) if !stale => (
                    hangar_list(snap, h.first_inside)?,
                    hangar_list(snap, h.first_outside)?,
                ),
                _ => Default::default(),
            };
            let pylon_aura = match &r.pylon {
                Some(p) if !stale => sprites.index(p.aura)?,
                _ => Slot::NONE,
            };
            Ok(UnitImage {
                slot: Slot::new(r.slot),
                use_counter: r.use_counter,
                pylon_aura,
                unit: unit(r, sprites, stale)?,
                queue,
                hangar,
            })
        })
        .collect()
}

/// A hangar list from its head, along each child's next link.
pub(crate) fn hangar_list(snap: &Snapshot, head: Option<usize>) -> Result<Vec<Slot>, ConvertError> {
    let mut out = Vec::new();
    let mut cur = head;
    while let Some(s) = cur {
        if out.len() > snap.units.len() {
            return Err(err(format!("hangar list from {head:?} does not end")));
        }
        out.push(Slot::new(s));
        cur = snap
            .units
            .iter()
            .find(|u| u.slot == s)
            .and_then(|u| u.hangar_child)
            .ok_or_else(|| err(format!("hangar child {s} is not a live child")))?
            .next;
    }
    Ok(out)
}

fn bullet(r: &BulletSnap, sprite: Slot) -> Bullet {
    Bullet {
        flingy: flingy(&r.flingy, r.hp, sprite, r.order_signal),
        player: r.player,
        state: r.state,
        target: target(r.target),
        weapon: WeaponId(r.weapon_id),
        parent: slot(r.parent),
        death_timer: r.death_timer,
        flags: r.flags,
        bounces_remaining: r.bounces_remaining,
        previous_bounce_target: slot(r.previous_bounce_target),
        spread_seed: r.spread_seed,
        held: BulletHeld {
            order_state: r.order_state,
            order_signal: r.order_signal,
            order_fow_unit: r.order_fow_unit,
            order_timer: r.order_timer,
            cooldowns: r.cooldowns,
        },
    }
}

pub(super) fn bullets(snap: &Snapshot, sprites: &Sprites) -> Result<BulletsImage, ConvertError> {
    let mut records = Vec::new();
    for r in &snap.bullets {
        records.push((Slot::new(r.slot), bullet(r, sprites.index(r.sprite)?)));
    }
    for r in &snap.free_bullets {
        records.push((Slot::new(r.slot), bullet(r, Slot::NONE)));
    }
    Ok(BulletsImage {
        records,
        active: snap.bullets.iter().map(|b| Slot::new(b.slot)).collect(),
        free: super::slots(&snap.bullet_free_list),
        last_spawner: slot(snap.misc.last_bullet_spawner),
        last_side: snap.misc.last_bullet_spin_direction as u8,
    })
}

pub(super) fn paths(snap: &Snapshot) -> Result<PathPool, ConvertError> {
    let p = &snap.paths;
    let records: Vec<PathRecord> = p.records.iter().map(PathRecord::from_bytes).collect();
    let records: Box<[PathRecord; broodling_core::path::record::POOL_SIZE]> = records
        .into_boxed_slice()
        .try_into()
        .map_err(|_| err("the path pool is not 1024 records".into()))?;
    Ok(PathPool::from_parts(records, p.first_free.map(PathId::new)))
}

pub(super) fn finder(snap: &Snapshot) -> FinderImage {
    let one = |v: &[(usize, i32)]| v.iter().map(|&(u, c)| (Slot::new(u), c)).collect();
    FinderImage {
        x: one(&snap.finder.x),
        y: one(&snap.finder.y),
        indices: snap
            .units
            .iter()
            .filter_map(|u| u.position_search.map(|p| (Slot::new(u.slot), p)))
            .collect(),
    }
}
