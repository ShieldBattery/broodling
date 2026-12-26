//! Creating a unit (`unit-creation.md` 2, 3): the source-0x0E draw, allocation, initialization
//! with its inline iscript, the wireframe draw, the construction image and the subunit.
//!
//! Field writes follow the binary's `initialize_unit` and `initialize_unit_type`
//! in order. Fields the game does not write survive from the slot's previous
//! occupant (`unit-creation.md` 7), which keeping the whole record reproduces.

use super::{BuildingFields, ResourceFields, Unit, WorkerFields, status};
use crate::collision::{extents, is_subunit_type};
use crate::flingy::Target;
use crate::game::Game;
use crate::geom::Point;
use crate::list::Slot;
use crate::orders::{NO_FOW, id as order};
use crate::sprite::{SpriteStep, sprite_flags};
use broodling_rules::generated::{flingy, sprites, units};
use broodling_rules::iscript::Animation;
use broodling_rules::special_ability;
use broodling_rules::{FlingyId, ImageId, OrderId, SpriteId, UnitId};

/// No unit type in a build queue slot.
pub(crate) const NO_UNIT: u16 = 228;
const SHIELD_BATTERY: u16 = 0xac;

pub(crate) fn rules_flags(unit: UnitId) -> u32 {
    units::SPECIAL_ABILITY_FLAGS[unit.index()]
}

/// `unit_max_energy`: 250 for heroes and for a spellcaster whose owner has its
/// energy upgrade, else 200, in 1/256.
pub(crate) fn max_energy(unit: UnitId, upgrade_level: impl Fn(u8) -> u8) -> u16 {
    if rules_flags(unit) & special_ability::HERO != 0 {
        return 0xfa00;
    }
    let upgrade = match unit.0 {
        0x01 => 0x15,
        0x08 => 0x16,
        0x09 => 0x13,
        0x0c => 0x17,
        0x22 => 0x33,
        0x2d => 0x1f,
        0x2e => 0x20,
        0x3c => 0x2f,
        0x3f => 0x31,
        0x43 => 0x28,
        0x47 => 0x2c,
        _ => return 0xc800,
    };
    if upgrade_level(upgrade) != 0 {
        0xfa00
    } else {
        0xc800
    }
}

/// `unit_update_heal_increment_from_build_time`: `ceil((M - M/10) / bt)`, at
/// least 1, with `M` the rules hit points in 1/256 and `bt` the raw build time.
pub(crate) fn build_hp_gain(hit_points: i32, build_time: u16) -> u16 {
    let m = hit_points as u32;
    let bt = u32::from(build_time);
    if bt == 0 {
        return 1;
    }
    let gain = (m - m / 10).wrapping_add(bt - 1) / bt;
    if gain as u16 == 0 { 1 } else { gain as u16 }
}

/// `unit_update_shield_increment_from_build_time`: a shielded building's starting
/// shields and gain, `(shields, gain)`.
pub(crate) fn build_shield_gain(max_shields: u16, build_time: u16) -> (i32, u16) {
    let max = i32::from(max_shields) << 8;
    let shields = max / 10;
    if build_time == 0 {
        return (shields, 1);
    }
    let gain = ((max - shields) / i32::from(build_time)) as u16;
    (shields, if gain == 0 { 1 } else { gain })
}

impl Game {
    /// `create_unit`: draw (source 0x0E), allocate and initialize the unit and,
    /// for a type with a subunit, the subunit. A building goes to the active list, anything else
    /// to the hidden list, at the second position. `None` if creation failed.
    pub fn create_unit(&mut self, id: UnitId, x: i16, y: i16, player: u8) -> Option<Slot> {
        let unit = self.create_unit_body(id, x, y, player);
        if let Some(u) = unit {
            self.event_unit_created(u);
        }
        unit
    }

    fn create_unit_body(&mut self, id: UnitId, x: i16, y: i16, player: u8) -> Option<Slot> {
        let player = player.min(11);
        self.rng.draw();
        let unit = self.allocate_unit(id, x, y, player)?;
        if self.units[unit].status_flags & status::GROUNDED_BUILDING != 0 {
            self.activate_unit_second(unit);
        } else {
            self.units.hidden.insert_second(&mut self.units.links, unit);
        }
        let sub_id = units::SUB_UNIT_1[id.index()];
        if id.0 > 0x69 || sub_id == NO_UNIT {
            self.units[unit].subunit = Slot::NONE;
            return Some(unit);
        }
        let Some(sub) = self.allocate_unit(UnitId(sub_id), x, y, player) else {
            // No slot for the turret (the pool one short): the body is destroyed at once, its
            // RNG draws and use counter spent, and the caller gets nothing (a producer retries).
            self.units[unit].subunit = Slot::NONE;
            self.destroy_unit(unit);
            return None;
        };
        self.units[unit].subunit = sub;
        self.units[sub].subunit = unit;
        // The subunit's main image takes the offset of entry 0 of the special overlay of the
        // parent's main image at its current frame (`get_image_overlay_offset`,
        // kind 2, then `image_set_offsets`).
        let (ps, ss) = (
            self.units[unit].flingy.sprite,
            self.units[sub].flingy.sprite,
        );
        if let (Some(pm), Some(sm)) = (
            self.sprites[ps].main_image.get(),
            self.sprites[ss].main_image.get(),
        ) && let Some(offset) = self.overlay_offset(pm, 2, 0)
        {
            self.images[sm].offset = offset;
        }
        Some(unit)
    }

    /// `create_unit_allocate_slot`: the head free slot, if the pool has room and
    /// the unit's extents are inside the map, and it initializes.
    fn allocate_unit(&mut self, id: UnitId, x: i16, y: i16, player: u8) -> Option<Slot> {
        let slot = self.units.pool.peek_free()?;
        if self.units.body_state[slot.index()] == super::BODY_DETACHED {
            self.flush_detached_deep();
        }
        let [l, t, r, b] = extents(id).map(i32::from);
        let (mw, mh) = self.map_size_i32();
        let (xi, yi) = (i32::from(x), i32::from(y));
        if xi - l < 0 || xi + r >= mw || yi - t < 0 || yi + b >= mh {
            return None;
        }
        if !self.initialize_unit(slot, id, x, y, player) {
            return None;
        }
        self.units.pool.commit(&mut self.units.links, slot);
        Some(slot)
    }

    /// `initialize_unit`. The use counter advance is the pool's commit.
    fn initialize_unit(&mut self, slot: Slot, id: UnitId, x: i16, y: i16, player: u8) -> bool {
        let u = &mut self.units[slot];
        u.worker = WorkerFields::default();
        u.resource = ResourceFields::default();
        u.building = BuildingFields::default();
        u.powerup = super::PowerupFields::default();
        // The Ghost view of the same union (+0x128).
        u.nuke_dot = Slot::NONE;
        u.larva_weights = [0; 4];
        u.order_queue = crate::list::List::EMPTY;
        self.units.queued_unit_targets[slot.index()] = 0;
        let u = &mut self.units[slot];
        u.previous_attacker = Slot::NONE;
        u.connected = Slot::NONE;
        // +0x170, inside the zeroed 0x160..0x187 (a Barracks placed in a reused slot, for one).
        u.rally = crate::flingy::Target::default();
        u.order_queue_count = 0;
        u.order_wait.0 = 0;
        u.previous_unit_id = 0;
        u.rank = 0;
        u.kills = 0;
        u.previous_hp = 1;
        u.death_timer = 0;
        u.stim_timer = 0;
        u.ensnare_timer = 0;
        u.effects = super::StatusEffects::default();
        u.invisibility_effects = 0;
        u.parasites = 0;
        u.blind = 0;
        // The same block holds the bullet spread word; Irradiate's credit is in the effects.
        u.spread_index = 0;
        u.held.spread_high = 0;
        u.held.unk125 = 0;
        u.status_flags = 0;
        u.order_flags = 0;
        u.pathing_flags = 0;
        // The AI pointer is cleared too: a stale AI record may have given the slot AI after its
        // last unit died.
        u.ai = crate::ai::UnitAi::None;
        if !self.initialize_unit_type(slot, id, x, y, player) {
            return false;
        }
        let u = &mut self.units[slot];
        u.build_queue = [NO_UNIT; 5];
        u.current_build_slot = 0;
        let card = if crate::command::can_rally(id.0) {
            0xe8
        } else {
            0xe7
        };
        self.set_buttons(slot, card);
        let wireframe = self.rng.draw();
        let max_hp = self.unit_hit_points(id.index());
        let u = &mut self.units[slot];
        u.wireframe_seed = wireframe as u8;
        u.flingy.hp = if is_subunit_type(id) {
            1
        } else {
            (max_hp as u32 / 10) as i32
        };
        u.order = if u.status_flags & status::GROUNDED_BUILDING != 0 {
            OrderId(units::HUMAN_AI_IDLE[id.index()])
        } else {
            order::NOTHING
        };
        u.order_target = Target::default();
        u.order_state = 0;
        u.order_fow_unit = NO_FOW;
        self.set_secondary_order(slot, order::NOTHING);
        self.units.players[usize::from(player)].push_head(&mut self.units.player_links, slot);
        self.count_unit(slot, 1);
        let sprite = self.units[slot].flingy.sprite;
        if self.units[slot].status_flags & status::GROUNDED_BUILDING != 0 {
            self.begin_collision_tracking(slot);
            self.switch_construction_image(slot, true);
            let sprite = self.units[slot].flingy.sprite;
            if sprite.is_some() {
                self.set_sprite_visibility(sprite, 0);
            }
        } else {
            // `unit_is_vulture_family`; `initialize_unit_type` zeroed the count
            // with the rest of the unit-specific block.
            if matches!(id.0, 0x02 | 0x13) {
                self.units[slot].mine_count = 3;
            }
            if sprite.is_some() {
                self.hide_sprite(sprite);
            }
        }
        self.units[slot].detection_status = u32::MAX;
        let sprite = self.units[slot].flingy.sprite;
        if is_subunit_type(id) {
            if sprite.is_some() {
                self.mark_turret_sprite(sprite);
            }
        } else if sprite.is_some() && self.sprites[sprite].flags & sprite_flags::HIDDEN == 0 {
            self.reveal_unit_area(slot);
        }
        true
    }

    /// `initialize_unit_type`.
    pub(super) fn initialize_unit_type(
        &mut self,
        slot: Slot,
        id: UnitId,
        x: i16,
        y: i16,
        player: u8,
    ) -> bool {
        let saved = self.context.unit;
        self.context.unit = slot;
        let fid = FlingyId(units::FLINGY[id.index()]);
        let pos = Point::new(x, y);
        {
            let f = &mut self.units[slot].flingy;
            f.flingy_id = fid;
            f.flags = 0;
            f.next_speed = 0;
            f.top_speed = flingy::SPEED[fid.index()];
            f.acceleration = flingy::ACCELERATION[fid.index()];
            f.turn_rate = flingy::TURN_RADIUS[fid.index()];
            f.movement_type = flingy::MOVEMENT_CONTROL[fid.index()];
            f.position = pos;
            f.exact_position = (i32::from(x) << 8, i32::from(y) << 8);
            if f.move_target.pos != pos {
                f.move_target.pos = pos;
                f.next_waypoint = pos;
                f.move_target.unit = Slot::NONE;
                f.flags = 1;
            }
            if f.facing_target != pos {
                f.facing_target = pos;
            }
            f.facing = 0;
            f.movement_direction = 0;
            f.hp = 1;
        }
        let sprite_id = SpriteId(flingy::SPRITE[fid.index()]);
        let Some(sprite) = self.create_sprite(sprite_id, x.into(), y.into(), player) else {
            self.context.unit = saved;
            return false;
        };
        self.units[slot].flingy.sprite = sprite;
        self.sprite_set_facing_direction(sprite, 0);
        let u = &mut self.units[slot];
        u.player = player;
        u.order_fow_unit = NO_FOW;
        u.order_timer.0 = 0;
        u.cooldowns = [0; 3];
        u.order_target = Target::default();
        u.order = order::FATAL;
        u.order_state = 0;
        u.flingy.order_signal = 0;
        u.worker = WorkerFields::default();
        u.resource = ResourceFields::default();
        u.building = BuildingFields::default();
        u.powerup = super::PowerupFields::default();
        u.mine_count = 0;
        u.hangar_inside = crate::list::List::EMPTY;
        u.hangar_outside = crate::list::List::EMPTY;
        u.hangar_parent = Slot::NONE;
        u.hangar_in_flight = false;
        self.units.hangar_links[slot.index()] = crate::list::Link::UNLINKED;
        let u = &mut self.units[slot];
        u.secondary_order_wait = 0;
        self.units.set_unit_id(slot, id);
        if self.step_sprite(sprite) != SpriteStep::Alive {
            self.units[slot].flingy.sprite = Slot::NONE;
        }
        self.context.unit = saved;
        self.finish_unit_type(slot, id);
        true
    }

    /// The rest of `initialize_unit_type`, after the extra image step.
    fn finish_unit_type(&mut self, slot: Slot, id: UnitId) {
        let i = id.index();
        let rf = rules_flags(id);
        let player = self.units[slot].player;
        let energy = if id.0 == SHIELD_BATTERY {
            0x6400
        } else {
            (i32::from(max_energy(id, |up| self.players.upgrade_level(player, up))) / 4) as u16
        };
        let elevation = units::ELEVATION_LEVEL[i];
        let sprite = self.units[slot].flingy.sprite;
        if sprite.is_some() {
            self.set_sprite_elevation(sprite, elevation);
        }
        let (max_hp, max_shields) = (self.unit_hit_points(i), self.unit_shields(i));
        let build_time = self.unit_build_time(i);
        let u: &mut Unit = &mut self.units[slot];
        u.last_attacking_player = 8;
        u.shields = i32::from(max_shields) << 8;
        u.energy = energy;
        let mut flags = u.status_flags;
        set_bit(
            &mut flags,
            status::GROUNDED_BUILDING,
            rf & special_ability::BUILDING != 0,
        );
        set_bit(&mut flags, status::FLYING, rf & special_ability::FLYER != 0);
        // The game copies units.dat's Full Auto-Attack bit to can-turn and Battle Reactions to
        // can-move (OpenBW names them can_turn and can_move).
        set_bit(
            &mut flags,
            status::CAN_TURN,
            rf & special_ability::FULL_AUTO_ATTACK != 0,
        );
        set_bit(
            &mut flags,
            status::CAN_MOVE,
            rf & special_ability::BATTLE_REACTIONS != 0,
        );
        set_bit(
            &mut flags,
            status::GROUND_UNIT,
            rf & special_ability::FLYER == 0,
        );
        u.pathing_flags = (u.pathing_flags & 0xfe) | u8::from(elevation < 12);
        if matches!(id.0, 0xc2..=0xc7 | 0xcc) {
            flags |= status::NO_COLLIDE;
        }
        if rf & special_ability::BUILDING != 0 {
            u.building.tech = 0x2c;
            u.building.upgrade = 0x3d;
        }
        u.movement_state = 0;
        u.move_target_update_timer.0 = 0;
        set_bit(
            &mut flags,
            status::INVINCIBLE,
            rf & special_ability::INVINCIBLE != 0,
        );
        u.status_flags = flags;
        self.units.wake_mover(slot);
        if self.may_leave_a_fog_sprite(slot) {
            let sprite = self.units[slot].flingy.sprite.get().map(Slot::index);
            self.fog_reserve.landed(sprite);
        }
        let states = self.unit_flame_states(slot);
        let u: &mut Unit = &mut self.units[slot];
        u.overlay_state = states;
        u.remaining_build_time = build_time.max(1);
        u.build_gain.0 = build_hp_gain(max_hp, build_time);
        if units::SHIELD_ENABLED[i] != 0 && flags & status::GROUNDED_BUILDING != 0 {
            let (shields, gain) = build_shield_gain(max_shields, build_time);
            u.shields = shields;
            u.build_gain.1 = gain;
        }
        self.apply_speed_upgrades(slot);
        self.update_unit_speed(slot);
    }

    /// `unit_set_secondary_order_if_changed`.
    pub(crate) fn set_secondary_order(&mut self, slot: Slot, id: OrderId) {
        self.wake_unit(slot);
        let u = &mut self.units[slot];
        if u.secondary_order != id {
            u.secondary_order = id;
            u.secondary_order_target = Target::default();
            u.secondary_order_state = 0;
        }
    }

    /// The supply a unit counts for in the all-units counters (`unit-timers.md` 3.10).
    pub(crate) fn counted_supply(&self, slot: Slot) -> i32 {
        let u = &self.units[slot];
        let mut id = u.unit_id;
        let queued = u.build_queue[usize::from(u.current_build_slot) % 5];
        if crate::players::is_egg(id) && queued != NO_UNIT {
            id = UnitId(queued);
        }
        let mut supply = i32::from(units::SUPPLY_REQUIRED[id.index()]);
        let two = rules_flags(id) & special_ability::TWO_UNITS_IN_ONE_EGG != 0;
        if two && (crate::players::is_egg(u.unit_id) || u.status_flags & status::COMPLETED == 0) {
            supply *= 2;
        }
        supply
    }

    /// `player_unit_counters_apply_b` for one unit: skips hallucinations and subunit types.
    pub(crate) fn count_unit(&mut self, slot: Slot, count: i32) {
        if count < 0 && self.units.dormant[slot.index()] == crate::dormant::dormancy::PARKED {
            self.materialize_deep_sleeper(slot);
        }
        let u = &self.units[slot];
        if u.status_flags & status::HALLUCINATION != 0 || is_subunit_type(u.unit_id) {
            return;
        }
        let (player, id) = (u.player, u.unit_id);
        let supply = self.counted_supply(slot);
        self.players.apply_all(player, id, supply, count);
    }

    /// `player_unit_counters_apply_a` for one unit; `score` is its third argument.
    pub(crate) fn count_completed(&mut self, slot: Slot, count: i32, score: bool) {
        let u = &self.units[slot];
        if u.status_flags & status::HALLUCINATION != 0 || is_subunit_type(u.unit_id) {
            return;
        }
        let (player, id) = (u.player, u.unit_id);
        self.players.apply_completed(player, id, count, score);
    }

    /// `switch_construction_image`: free every image and create the construction
    /// image (when `animated` and the rules have one) or the sprite's own image, Init inline,
    /// facing the unit's direction; a cloaked unit is drawn as it was, and every active status
    /// effect is reapplied, overlays and all. The unit is the context unit only while the image
    /// is replaced. The binary reads the facing before Init runs; reading it after
    /// is the same, since no image created here sets a direction in Init before its first wait.
    pub(crate) fn switch_construction_image(&mut self, slot: Slot, animated: bool) {
        let sprite = self.units[slot].flingy.sprite;
        if sprite.is_none() {
            return;
        }
        let cloak = self.cloak_draw_state(slot);
        let id = self.units[slot].unit_id;
        let construction = units::CONSTRUCTION_IMAGE[id.index()];
        let image = if animated && construction != 0 {
            ImageId(construction as u16)
        } else {
            ImageId(sprites::IMAGE[self.sprites[sprite].id.index()])
        };
        while let Some(i) = self.sprites[sprite].images.head().get() {
            self.end_image(i);
        }
        let saved = self.context.unit;
        self.context.unit = slot;
        self.create_image(sprite, image, (0, 0), crate::sprite::Placement::AfterMain);
        self.context.unit = saved;
        let facing = self.units[slot].flingy.facing;
        self.sprite_set_facing_direction(sprite, facing);
        if let Some(c) = cloak {
            self.restore_cloak_draw(slot, slot, c);
        }
        self.reapply_status_effects(slot);
        self.units[slot].overlay_state = self.unit_flame_states(slot);
    }

    /// `unit_set_buttons_if_allowed`: a disabled unit that is not a building takes
    /// only card 0xE4.
    pub(crate) fn set_buttons(&mut self, slot: Slot, card: u16) {
        let u = &mut self.units[slot];
        let building = rules_flags(u.unit_id) & special_ability::BUILDING != 0;
        if !crate::timers::is_disabled(u) || building || card == 0xe4 {
            u.buttons = card;
        }
    }

    /// `unit_set_iscript_animation` style request on a unit's sprite with the unit as the
    /// context unit.
    pub(crate) fn unit_set_animation(&mut self, slot: Slot, anim: Animation, force: bool) {
        let sprite = self.units[slot].flingy.sprite;
        if sprite.is_none() {
            return;
        }
        let saved = self.context.unit;
        self.context.unit = slot;
        self.sprite_set_animation(sprite, anim, force);
        self.context.unit = saved;
    }
}

fn set_bit(flags: &mut u32, bit: u32, on: bool) {
    if on {
        *flags |= bit;
    } else {
        *flags &= !bit;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_gains_match_the_real_frame_0_values() {
        // SCV, Command Center, mineral field (u16 truncation), Zerg Egg (build time 1).
        assert_eq!(build_hp_gain(15360, 300), 47);
        assert_eq!(build_hp_gain(384000, 1800), 192);
        assert_eq!(build_hp_gain(25_600_000, 1), 36864);
        assert_eq!(build_hp_gain(51200, 1), 46080);
        assert_eq!(build_hp_gain(5120, 300), 16);
        assert_eq!(build_hp_gain(100, 0), 1);
        // Nexus: 750 shields over 1800 frames.
        assert_eq!(build_shield_gain(750, 1800), (19200, 96));
    }

    #[test]
    fn flame_states_count_frame_0_of_the_damage_table() {
        use broodling_rules::lo::{LoKind, overlay_table};
        // The game reads 22 entries; every stock table has them.
        for i in 0..broodling_rules::generated::images::COUNT {
            if let Some(lo) = overlay_table(ImageId(i as u16), LoKind::Damage) {
                assert!(lo.per_frame >= 22, "image {i}");
            }
        }
        // A Pylon reads 4.
        let sprite = flingy::SPRITE[usize::from(units::FLINGY[0x9c])];
        let pylon = ImageId(sprites::IMAGE[usize::from(sprite)]);
        assert_eq!(crate::flames::flame_states(pylon), 4);
        assert_eq!(crate::flames::flame_states(ImageId(0)), 0);
    }

    #[test]
    fn max_energy_by_type() {
        assert_eq!(max_energy(UnitId(7), |_| 0), 0xc800);
        assert_eq!(max_energy(UnitId(0x01), |_| 1), 0xfa00);
        assert_eq!(max_energy(UnitId(0x01), |_| 0), 0xc800);
    }
}
