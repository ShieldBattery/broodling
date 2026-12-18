//! Attacks from where the unit stands (`combat-orders.md` 1.5, 1.7): `unit_try_stationary_attack`
//! and Bunker Guard, the order of a unit inside a bunker.

use super::attack::AUTO_ATTACK;
use super::{NO_WEAPON, circular_distance};
use crate::flingy::{Target, flags as fl};
use crate::game::Game;
use crate::geom::xy_direction;
use crate::list::Slot;
use crate::orders::idle::box_distance;
use crate::timers::is_disabled;
use crate::unit::status;
use broodling_rules::generated::{units, weapons};
use broodling_rules::iscript::Animation;
use broodling_rules::{OrderId, SpriteId};

const TOWER_ATTACK: OrderId = OrderId(0x13);

/// `unit_is_firebat_family`: the flame instead of the muzzle flash.
const fn firebat(id: u16) -> bool {
    matches!(id, 0x20 | 0x0a)
}

/// The units that fire from a bunker: `unit_is_marine_family`,
/// `unit_is_ghost_family` or the firebat family.
const fn fires_from_bunker(id: u16) -> bool {
    matches!(id, 0x00 | 0x14 | 0x01 | 0x10 | 0x63 | 0x64 | 0x68) || firebat(id)
}

impl Game {
    /// Bunker Guard (0x05, `order_bunker_guard`), gated, for hidden units.
    pub(crate) fn order_bunker_guard(&mut self, unit: Slot) {
        if !fires_from_bunker(self.units[unit].unit_id.0) {
            return;
        }
        self.units[unit].status_flags |= AUTO_ATTACK;
        let sub = self.units[unit].subunit;
        if sub.is_some() {
            self.units[sub].status_flags |= AUTO_ATTACK;
        }
        if self.try_stationary_attack(unit) {
            let p = self.units[unit].order_target.pos;
            self.set_facing_target(unit, p);
            return;
        }
        if self.units[unit].order_timer.0 != 0 {
            return;
        }
        self.units[unit].order_timer.0 = 15;
        let t = self.pick_random_target(unit);
        self.units[unit].order_target.unit = t.unwrap_or(Slot::NONE);
        if let Some(t) = t {
            self.units.note_ref(t);
            self.units[unit].order_wait.0 = 0;
        }
    }

    /// Hold Position (0x6B), gated.
    pub(crate) fn order_hold_position(&mut self, unit: Slot) {
        if self.units[unit].order_state == 0 {
            self.stop_moving_and_reset_target_waypoint(unit);
            self.units[unit].status_flags |= AUTO_ATTACK;
            let sub = self.units[unit].subunit;
            if sub.is_some() {
                self.units[sub].status_flags |= AUTO_ATTACK;
            }
            self.units[unit].order_state = 1;
        }
        if self.try_stationary_attack(unit) {
            let sub = self.units[unit].subunit;
            let turret =
                sub.is_some() && crate::collision::is_subunit_type(self.units[sub].unit_id);
            // A unit with a turret leaves the facing to it, except the Goliath family
            // (`unit_is_goliath_family`, tested on the unit itself).
            let goliath = matches!(self.units[unit].unit_id.0, 0x03 | 0x11);
            if !turret || goliath {
                let p = self.units[unit].order_target.pos;
                self.set_facing_target(unit, p);
            }
            return;
        }
        if self.units[unit].order_timer.0 != 0 {
            return;
        }
        self.units[unit].order_timer.0 = 15;
        let t = self.pick_random_target(unit);
        self.units[unit].order_target.unit = t.unwrap_or(Slot::NONE);
        if let Some(t) = t {
            self.units.note_ref(t);
            self.units[unit].order_wait.0 = 0;
        }
    }

    /// Tower Guard (0x12), gated: the idle order of Missile Turrets, Photon
    /// Cannons and the colonies.
    pub(crate) fn order_tower_guard(&mut self, unit: Slot) {
        if is_disabled(&self.units[unit]) || self.units[unit].order_timer.0 != 0 {
            return;
        }
        self.units[unit].order_timer.0 = 15;
        let t = self.pick_random_target(unit).unwrap_or(Slot::NONE);
        self.units[unit].order_target.unit = t;
        self.units.note_ref(t);
        if t.is_none() {
            return;
        }
        let target = Target {
            pos: self.unit_pos(t),
            unit: t,
        };
        self.issue_immediate_order(unit, TOWER_ATTACK, target, crate::orders::NO_FOW);
        self.units[unit].status_flags |= AUTO_ATTACK;
        let sub = self.units[unit].subunit;
        if sub.is_some() {
            self.units[sub].status_flags |= AUTO_ATTACK;
        }
    }

    /// Tower Attack (0x13), gated.
    pub(crate) fn order_tower_attack(&mut self, unit: Slot) {
        if is_disabled(&self.units[unit]) || !self.try_stationary_attack(unit) {
            return self.begin_next_queued_or_idle_order(unit);
        }
        let pos = self.unit_pos(unit);
        self.update_move_target_position(unit, pos);
        let p = self.units[unit].order_target.pos;
        self.set_facing_target(unit, p);
    }

    /// `unit_try_stationary_attack`: whether the unit is still attacking.
    pub(crate) fn try_stationary_attack(&mut self, unit: Slot) -> bool {
        let t = self.units[unit].order_target.unit;
        if t.is_none() {
            return false;
        }
        self.update_attack_target(unit);
        let t = self.units[unit].order_target.unit;
        if t.is_none() || !self.can_see(unit, t) || !self.can_attack_unit(unit, t, true) {
            return false;
        }
        let tpos = self.unit_pos(t);
        self.units[unit].order_target.pos = tpos;
        if self.weapon_holder(unit) != unit {
            return true;
        }
        let (w, idx, anim) = if self.units[t].status_flags & status::FLYING != 0 {
            (
                units::AIR_WEAPON[self.units[unit].unit_id.index()],
                1usize,
                Animation::AirAttkRpt,
            )
        } else {
            (self.ground_weapon(unit), 0usize, Animation::GndAttkRpt)
        };
        let c = self.units[unit].cooldowns[idx];
        if c != 0 {
            let u = &mut self.units[unit];
            if u.order_wait.0 > c - 1 {
                u.order_wait.0 = c - 1;
            }
            return true;
        }
        if self.units[unit].flingy.flags & fl::NO_WALK_ANIM_OR_ATTACKING != 0 {
            return true;
        }
        if w == NO_WEAPON {
            return false;
        }
        let d = box_distance(self.attacker_box(unit), self.unit_box(t));
        let minr = weapons::MINIMUM_RANGE[usize::from(w)];
        if (minr != 0 && d < minr) || d > self.attack_range(unit, w) {
            return false;
        }
        let pos = self.unit_pos(unit);
        let p = self.units[unit].order_target.pos;
        let dir = xy_direction(
            i32::from(p.x) - i32::from(pos.x),
            i32::from(p.y) - i32::from(pos.y),
        );
        let facing = self.units[unit].flingy.facing;
        if circular_distance(facing, dir) > weapons::ATTACK_ANGLE[usize::from(w)] {
            if self.units[unit].status_flags & status::CAN_TURN != 0 {
                self.units[unit].order_wait.0 = 0;
                return true;
            }
            return false;
        }
        if self.units[unit].status_flags & status::CANNOT_ATTACK != 0 {
            return false;
        }
        if self.units[unit].status_flags & status::IN_BUNKER != 0 {
            self.bunker_flash(unit);
        }
        self.bullets.last_spawner = Slot::NONE;
        self.units[unit].flingy.flags |= fl::NO_WALK_ANIM_OR_ATTACKING;
        let base = self.weapon_cooldown(unit, w);
        let jitter = (self.rng.draw() & 3) as u8;
        let c2 = base.wrapping_add(jitter).wrapping_sub(1);
        self.units[unit].cooldowns[0] = c2;
        self.units[unit].cooldowns[1] = c2;
        self.unit_set_animation(unit, anim, true);
        true
    }

    /// The muzzle flash: a lone sprite at the unit's position plus
    /// the bunker main image's attack overlay entry for the facing's eighth, one level above the
    /// unit.
    fn bunker_flash(&mut self, unit: Slot) {
        let bunker = self.units[unit].connected;
        if bunker.is_none() {
            return;
        }
        let bs = self.units[bunker].flingy.sprite;
        let Some(main) = self.sprites[bs].main_image.get() else {
            return;
        };
        let u = &self.units[unit];
        let (id, facing) = (u.unit_id.0, u.flingy.facing);
        let k = (facing.wrapping_add(16) >> 5) & 7;
        let Some((ox, oy)) = self.overlay_offset(main, 0, k as i8) else {
            return;
        };
        let (sprite, dir) = if firebat(id) {
            (0x17a, ((facing.wrapping_add(8) >> 4) & 15) << 4)
        } else {
            (0x179, (k * 2) << 4)
        };
        let pos = self.unit_pos(unit);
        let elevation = self.sprites[self.units[unit].flingy.sprite].elevation;
        let x = i32::from(pos.x) + i32::from(ox);
        let y = i32::from(pos.y) + i32::from(oy);
        if let Some(s) = self.create_lone_sprite(SpriteId(sprite), x, y, 0) {
            self.sprites[s].elevation = elevation.wrapping_add(1);
            self.sprite_set_facing_direction(s, dir);
            self.update_visibility_point(s);
        }
    }
}
