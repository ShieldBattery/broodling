//! Instructions that act on the context unit: movement, turning, attacks and the conditions
//! (iscript spec 5.5 to 5.7).
//!
//! The binary (build 13515) runs every one of these on the context **unit**, not the context
//! flingy; only `SignalOrder` and `OrderDone` use the flingy. None null-checks the unit except
//! where noted, so a missing unit marks the run inexact.

use super::{Flow, WeaponSlot};
use crate::flingy::flags as fflags;
use crate::game::{Game, Inexact};
use crate::geom::{self, DIRECTION_VECTORS, Point};
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::iscript::Instr;

/// Unit ids for which a speed bonus gives the fixed speed 0x6ab: 0x46,
/// 0x50 and 0x58 (the Scout and its heroes).
const FIXED_SPEED_UNITS: [u16; 3] = [0x46, 0x50, 0x58];

/// `+1` per speed bonus (stim, speed upgrade), `-1` for ensnare.
fn speed_modifier(unit: &crate::unit::Unit) -> i32 {
    i32::from(unit.stim_timer != 0) + i32::from(unit.status_flags & status::SPEED_UPGRADE != 0)
        - i32::from(unit.ensnare_timer != 0)
}

/// Circular distance between two directions (binary: `d = (u8)(b - a)`, then `d` or `256 - d`).
fn direction_distance(a: u8, b: u8) -> u32 {
    let d = u32::from(b.wrapping_sub(a));
    if d <= 0x80 { d } else { 0x100 - d }
}

impl Game {
    /// `unit_modified_top_speed`: the speed for `Move`.
    #[inline]
    pub fn modified_top_speed(&self, unit: Slot, speed: u32) -> u32 {
        let u = &self.units[unit];
        let bonus = u.stim_timer != 0 || u.status_flags & status::SPEED_UPGRADE != 0;
        let slow = u.ensnare_timer != 0;
        if !bonus && !slow {
            return speed;
        }
        match speed_modifier(u) {
            k if k > 0 => {
                if FIXED_SPEED_UNITS.contains(&u.unit_id.0) {
                    0x6ab
                } else {
                    (speed + (speed >> 1)).max(0x355)
                }
            }
            k if k < 0 => speed >> 1,
            _ => speed,
        }
    }

    /// `unit_modified_iscript_speed`: applied by the walking-speed measurement on
    /// top of what `Move` reports.
    pub(crate) fn modified_iscript_speed(&self, unit: Slot, speed: i32) -> i32 {
        match speed_modifier(&self.units[unit]) {
            k if k > 0 => speed.wrapping_mul(2),
            k if k < 0 => {
                let s = speed as u32;
                s.wrapping_sub(s >> 2) as i32
            }
            _ => speed,
        }
    }

    /// `flingy_set_direction`: facing, movement direction and velocity direction
    /// all become `d`; velocity from the current speed; the facing target becomes the sprite's
    /// position; every image is re-faced.
    pub fn set_unit_direction(&mut self, unit: Slot, d: u8) {
        let sprite = self.units[unit].flingy.sprite;
        let f = &mut self.units[unit].flingy;
        f.movement_direction = d;
        f.facing = d;
        f.new_direction = d;
        f.velocity = geom::velocity(d, f.current_speed);
        if sprite.is_none() {
            self.mark_inexact(Inexact::NullContext("turning a unit with no sprite"));
            return;
        }
        self.units[unit].flingy.facing_target = self.sprites[sprite].pos;
        self.sprite_set_facing_direction(sprite, d);
    }

    /// Instructions that need the context unit, and the creating ones.
    pub(super) fn execute_unit(&mut self, image: Slot, instr: Instr, pc: &mut u16) -> Flow {
        use Instr as I;
        match instr {
            I::Move(d) => {
                if let Some(unit) = self.unit_or_mark("Move") {
                    let s = self.modified_top_speed(unit, u32::from(d) << 8);
                    self.units[unit].flingy.set_speed(s as i32);
                }
            }
            I::SetFlingySpeed(v) => {
                if let Some(unit) = self.unit_or_mark("SetFlingySpeed") {
                    self.units[unit].flingy.top_speed = u32::from(v);
                }
            }
            I::SetFlingyDirection(d) => {
                if let Some(unit) = self.unit_or_mark("SetFlingyDirection") {
                    self.set_unit_direction(unit, d.wrapping_shl(3));
                }
            }
            I::TurnClockwise(n) => self.turn(n.wrapping_shl(3), false),
            I::TurnCounterClockwise(n) => self.turn(n.wrapping_shl(3), true),
            I::TurnOnceClockwise => {
                if let Some(unit) = self.unit_or_mark("TurnOnceClockwise")
                    && self.units[unit].order_target.unit.is_none()
                {
                    self.turn(8, false);
                }
            }
            I::TurnRandom(n) => {
                // One draw (source 6): counter-clockwise if its low two bits are 1.
                let ccw = self.rng.draw() & 3 == 1;
                self.turn(n.wrapping_shl(3), ccw);
            }
            I::SetSpawnFrame(d) => self.set_spawn_frame(d),
            I::GotoRepeatAttack => {
                // Null-checked in the game.
                if let Some(unit) = self.context_unit() {
                    self.units[unit].flingy.flags &= !fflags::NO_WALK_ANIM_OR_ATTACKING;
                }
            }
            I::AttackWith(n) => {
                let slot = if n == 1 {
                    WeaponSlot::Ground
                } else {
                    WeaponSlot::Air
                };
                self.attack_with(slot);
                return Flow::ContinueCheck;
            }
            I::Attack => {
                if let Some(unit) = self.unit_or_mark("Attack") {
                    let target = self.units[unit].order_target.unit;
                    if target.is_some() {
                        let air = self.units[target].status_flags & status::FLYING != 0;
                        self.attack_with(if air {
                            WeaponSlot::Air
                        } else {
                            WeaponSlot::Ground
                        });
                    }
                }
                return Flow::ContinueCheck;
            }
            I::AttackShiftProjectiles(offset) => {
                if let Some(unit) = self.unit_or_mark("AttackShiftProjectiles")
                    && let Some(w) = self.unit_weapon(unit, WeaponSlot::Ground)
                {
                    self.weapon_forward_offset[usize::from(w)] = offset;
                }
                self.attack_with(WeaponSlot::Ground);
                return Flow::ContinueCheck;
            }
            I::CastSpell => {
                if let Some(unit) = self.unit_or_mark("CastSpell") {
                    self.cast_spell(unit);
                }
                return Flow::ContinueCheck;
            }
            I::UseWeapon(w) => {
                if let Some(unit) = self.unit_or_mark("UseWeapon") {
                    self.fire_weapon_at_order_target(unit, w);
                }
                return Flow::ContinueCheck;
            }
            I::AttackMelee(count) => {
                if let Some(unit) = self.unit_or_mark("AttackMelee") {
                    self.apply_melee_weapon_damage(unit);
                }
                self.draw_sound_index(count);
                return Flow::ContinueCheck;
            }
            I::DoMissileDamage | I::DoGroundDamage => {
                // Whether the game null-checks the bullet here was not read from the binary;
                // without a context bullet nothing happens.
                if let Some(bullet) = self.context.bullet.get() {
                    self.do_missile_damage(bullet);
                }
                return Flow::ContinueCheck;
            }
            I::TriggerTargetRangeConditionalJump { distance, target } => {
                if self.target_within_range(u32::from(distance)) {
                    *pc = target;
                }
            }
            I::TriggerTargetArcConditionalJump {
                angle,
                tolerance,
                target,
            } => {
                if self.target_within_arc(angle, u32::from(tolerance)) {
                    *pc = target;
                }
            }
            I::CurrentDirectionConditionalJump {
                angle,
                tolerance,
                target,
            } => {
                if let Some(unit) = self.unit_or_mark("CurrentDirectionConditionalJump")
                    && direction_distance(angle, self.units[unit].flingy.facing)
                        < u32::from(tolerance)
                {
                    *pc = target;
                }
            }
            I::LiftOffConditionalJump(target) => {
                if let Some(unit) = self.unit_or_mark("LiftOffConditionalJump")
                    && self.units[unit].status_flags & status::FLYING != 0
                {
                    *pc = target;
                }
            }
            _ => {
                self.execute_create(image, instr);
                return Flow::ContinueCheck;
            }
        }
        Flow::Continue
    }

    /// Turn the context unit's facing by `by`, through `flingy_set_direction`.
    fn turn(&mut self, by: u8, counter_clockwise: bool) {
        let Some(unit) = self.unit_or_mark("turn") else {
            return;
        };
        let facing = self.units[unit].flingy.facing;
        let d = if counter_clockwise {
            facing.wrapping_sub(by)
        } else {
            facing.wrapping_add(by)
        };
        self.set_unit_direction(unit, d);
    }

    /// `SetSpawnFrame(d)`: the facing target becomes the point 16 pixels from the
    /// exact position along direction `d * 8`.
    fn set_spawn_frame(&mut self, d: u8) {
        let Some(unit) = self.unit_or_mark("SetSpawnFrame") else {
            return;
        };
        let Some(&(vx, vy)) = DIRECTION_VECTORS.get(usize::from(d) << 3) else {
            // No entry in the 256-entry table.
            self.mark_inexact(Inexact::NonStock("SetSpawnFrame beyond direction 31"));
            return;
        };
        let f = &mut self.units[unit].flingy;
        let x = (((vx << 12) >> 8) + f.exact_position.0) >> 8;
        let y = (((vy << 12) >> 8) + f.exact_position.1) >> 8;
        f.facing_target = Point::new(x as i16, y as i16);
    }

    /// `AttackWith`: nothing without an order target; otherwise the weapon is fired.
    fn attack_with(&mut self, slot: WeaponSlot) {
        let Some(unit) = self.unit_or_mark("AttackWith") else {
            return;
        };
        if self.units[unit].order_target.unit.is_some() {
            self.fire_unit_weapon(unit, slot);
        }
    }

    /// `TriggerTargetRangeConditionalJump`'s test (binary 0x3a handler): the order target's
    /// collision box inset by a quarter of its size on each side, the segment from its center
    /// to the unit's sprite position clipped to it, and the approximate distance from the unit's
    /// exact position to the clipped end, in pixels, at most `distance`.
    ///
    /// The box and center are `distance_to_order_target_inset_rect`, the clip is
    /// `clip_line_to_rect` (Cohen–Sutherland, the center on reject) and the test is
    /// `unit_position_in_range`.
    fn target_within_range(&mut self, distance: u32) -> bool {
        let Some(unit) = self.unit_or_mark("TriggerTargetRangeConditionalJump") else {
            return false;
        };
        let target = self.units[unit].order_target.unit;
        if target.is_none() {
            return false;
        }
        let t = &self.units[target];
        let [l, u, r, d] = units::BOUNDS[t.unit_id.index()].map(i32::from);
        let pos = self.sprites[t.flingy.sprite].pos;
        let (px, py) = (i32::from(pos.x), i32::from(pos.y));
        let (mut x0, mut y0, mut x1, mut y1) = (px - l, py - u, px + r, py + d);
        let (mw, mh) = ((x1 - x0) / 4, (y1 - y0) / 4);
        (x0, y0, x1, y1) = (x0 + mw, y0 + mh, x1 - mw, y1 - mh);
        let center = (x0 + (x1 - x0) / 2, y0 + (y1 - y0) / 2);
        let me = self.sprites[self.units[unit].flingy.sprite].pos;
        let end = clip_to_box(center, (i32::from(me.x), i32::from(me.y)), (x0, y0, x1, y1));
        let exact = self.units[unit].flingy.exact_position;
        let dist = geom::approximate_distance((end.0 << 8) - exact.0, (end.1 << 8) - exact.1) >> 8;
        dist as u32 <= distance
    }

    /// `TriggerTargetArcConditionalJump`'s test: the direction from the unit's sprite to the
    /// target's sprite is strictly within `tolerance` of `angle`.
    fn target_within_arc(&mut self, angle: u8, tolerance: u32) -> bool {
        let Some(unit) = self.unit_or_mark("TriggerTargetArcConditionalJump") else {
            return false;
        };
        let target = self.units[unit].order_target.unit;
        if target.is_none() {
            return false;
        }
        let from = self.sprites[self.units[unit].flingy.sprite].pos;
        let to = self.sprites[self.units[target].flingy.sprite].pos;
        let dir = geom::xy_direction(
            i32::from(to.x) - i32::from(from.x),
            i32::from(to.y) - i32::from(from.y),
        );
        direction_distance(angle, dir) < tolerance
    }
}

/// Clip the segment `from -> to` to the box: the end that lies outside is moved onto the box
/// edge. If the segment misses the box, `from` (the center) is returned.
fn clip_to_box(from: (i32, i32), to: (i32, i32), b: (i32, i32, i32, i32)) -> (i32, i32) {
    let (x0, y0, x1, y1) = b;
    let code = |(x, y): (i32, i32)| {
        u8::from(y < y0) << 3 | u8::from(y > y1) << 2 | u8::from(x > x1) << 1 | u8::from(x < x0)
    };
    let (mut a, mut z) = (from, to);
    let (mut ca, mut cz) = (code(a), code(z));
    loop {
        if ca | cz == 0 {
            return z;
        }
        if ca & cz != 0 {
            return from;
        }
        let c = if ca != 0 { ca } else { cz };
        let (dx, dy) = (z.0 - a.0, z.1 - a.1);
        let p = if c & 8 != 0 {
            (a.0 + (y0 - a.1) * dx / dy, y0)
        } else if c & 4 != 0 {
            (a.0 + (y1 - a.1) * dx / dy, y1)
        } else if c & 2 != 0 {
            (x1, a.1 + (x1 - a.0) * dy / dx)
        } else {
            (x0, a.1 + (x0 - a.0) * dy / dx)
        };
        if ca != 0 {
            a = p;
            ca = code(a);
        } else {
            z = p;
            cz = code(z);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direction_distance_is_circular() {
        assert_eq!(direction_distance(0, 10), 10);
        assert_eq!(direction_distance(10, 0), 10);
        assert_eq!(direction_distance(250, 4), 10);
        assert_eq!(direction_distance(0, 0x80), 0x80);
    }

    #[test]
    fn clip_moves_the_outside_end_onto_the_box() {
        assert_eq!(clip_to_box((0, 0), (100, 0), (-10, -10, 10, 10)), (10, 0));
        assert_eq!(clip_to_box((0, 0), (5, 5), (-10, -10, 10, 10)), (5, 5));
    }
}
