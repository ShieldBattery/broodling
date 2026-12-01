//! Firing and damage (`weapons.md` 1.2, 1.3, 1.5, 1.7, 1.9, 1.10, 5.2): the iscript attack
//! opcodes' weapon, the spawn point, the explosion of a bullet, the damage pipeline down to hit
//! points and shields, and the victim's reaction.
//!
//! Scores, death statistics and the attacker's kill count are not kept: nothing in the
//! simulation reads them.

use super::NO_WEAPON;
use crate::finder::Rect;
use crate::game::{Game, Inexact};
use crate::geom::{DIRECTION_VECTORS, Point};
use crate::iscript::WeaponSlot;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::WeaponId;
use broodling_rules::generated::{units, weapons};

/// units.dat special ability flags read here.
const BUILDING: u32 = 0x1;
const WORKER: u32 = 0x8;
/// The damage factor table `type * 5 + size`, 8.8 fixed.
const SIZE_FACTOR: [[u32; 5]; 5] = [
    [0, 0, 0, 0, 0],
    [0, 0x80, 0xc0, 0x100, 0],
    [0, 0x100, 0x80, 0x40, 0],
    [0, 0x100, 0x100, 0x100, 0],
    [0, 0x100, 0x100, 0x100, 0],
];

/// `scale_damage_for_unit_size`: `(factor * d) >> 8`, unsigned.
pub(crate) fn scale_for_size(damage_type: u8, size: u8, d: u32) -> u32 {
    let f = SIZE_FACTOR
        .get(usize::from(damage_type))
        .and_then(|row| row.get(usize::from(size)))
        .copied()
        .unwrap_or(0);
    f.wrapping_mul(d) >> 8
}

impl Game {
    /// `fire_unit_weapon(unit, n)` for `AttackWith` / `Attack`: the ground or
    /// air weapon, fired once, or twice for a damage factor of 2.
    pub(crate) fn fire_unit_weapon(&mut self, unit: Slot, slot: WeaponSlot) {
        let w = match slot {
            WeaponSlot::Ground => self.ground_weapon(unit),
            WeaponSlot::Air => units::AIR_WEAPON[self.units[unit].unit_id.index()],
        };
        if w >= NO_WEAPON {
            return;
        }
        let times = if weapons::PROJECTILE_COUNT[usize::from(w)] == 2 {
            2
        } else {
            1
        };
        for _ in 0..times {
            self.fire_weapon(unit, WeaponId(w));
        }
    }

    /// `fire_weapon`: the spawn point by behaviour, then the bullet.
    fn fire_weapon(&mut self, unit: Slot, w: WeaponId) {
        let u = &self.units[unit];
        let (player, facing) = (u.player, u.flingy.facing);
        let pos = match weapons::BULLET_TYPE[w.index()] {
            2 => {
                let t = u.order_target.unit;
                if t.is_none() {
                    return;
                }
                let b = self.unit_box(t);
                let (iw, ih) = ((b.right - b.left) >> 2, (b.bottom - b.top) >> 2);
                let (l, tp, r, bt) = (b.left + iw, b.top + ih, b.right - iw, b.bottom - ih);
                let centre = (l + (r - l) / 2, tp + (bt - tp) / 2);
                let me = self.unit_pos(unit);
                let seg = [centre.0 as i16, centre.1 as i16, me.x, me.y];
                let rect = Rect::new(l as i16, tp as i16, r as i16, bt as i16);
                match crate::path::legal::clip(seg, rect) {
                    Some(s) => Point::new(s[2], s[3]),
                    None => Point::new(centre.0 as i16, centre.1 as i16),
                }
            }
            4 => u.order_target.pos,
            _ => {
                let sprite_pos = self.unit_pos(unit);
                let forward = i32::from(self.weapon_forward_offset[w.index()]);
                let upward = i32::from(weapons::UPWARD_OFFSET[w.index()]);
                let (vx, vy) = DIRECTION_VECTORS[usize::from(facing)];
                Point::new(
                    (i32::from(sprite_pos.x) + ((vx * forward) >> 8)) as i16,
                    (i32::from(sprite_pos.y) - upward + ((vy * forward) >> 8)) as i16,
                )
            }
        };
        if weapons::FLINGY[w.index()] != 0 {
            self.create_bullet(w, pos, player, facing, unit);
        }
    }

    /// `do_missile_damage(bullet)` (`weapons.md` 5.2) for the effects built: none
    /// and normal.
    pub(crate) fn do_missile_damage(&mut self, bullet: Slot) {
        let b = &self.bullets[bullet];
        let w = b.weapon;
        match weapons::HIT_TYPE[w.index()] {
            0 => {}
            1 => {
                let t = b.target.unit;
                if t.is_none() {
                    return;
                }
                if b.flags & 0x1 != 0 {
                    // Missed: only a computer-owned target reacts.
                    return;
                }
                // A bounce hits for 1, 3, then 9 as its bounces run down from 2.
                let divisor = if weapons::BULLET_TYPE[w.index()] == 7 {
                    match b.bounces_remaining {
                        1 => 3,
                        0 => 9,
                        _ => 1,
                    }
                } else {
                    1
                };
                self.hit_unit(t, bullet, divisor);
            }
            _ => self.mark_inexact(Inexact::Unsupported("a splash or spell explosion")),
        }
    }

    /// `hit_unit(target, bullet, divisor)`.
    fn hit_unit(&mut self, t: Slot, bullet: Slot, divisor: u32) {
        let b = self.bullets[bullet];
        if b.flags & 0x2 != 0 {
            return self.mark_inexact(Inexact::Unsupported("a hallucinated hit"));
        }
        let w = b.weapon.index();
        if weapons::HIT_TYPE[w] == 5 {
            return self.mark_inexact(Inexact::Unsupported("nuclear damage"));
        }
        let level = self
            .players
            .upgrade_level(b.player, weapons::DAMAGE_UPGRADE[w]);
        let amount = u32::from(weapons::DAMAGE_AMOUNT[w])
            .wrapping_add(u32::from(weapons::DAMAGE_BONUS[w]).wrapping_mul(u32::from(level)))
            << 8;
        self.do_weapon_damage(t, amount, w as u8, divisor, b.parent, b.player);
    }

    /// `do_weapon_damage` (`weapons.md` 1.7).
    fn do_weapon_damage(
        &mut self,
        t: Slot,
        amount: u32,
        w: u8,
        divisor: u32,
        attacker: Slot,
        player: u8,
    ) {
        let tu = &self.units[t];
        if tu.flingy.hp == 0 || tu.status_flags & status::INVINCIBLE != 0 {
            return;
        }
        let mut d = amount;
        if tu.status_flags & status::HALLUCINATION != 0 {
            d = d.wrapping_mul(2);
        }
        d = (u32::from(tu.effects.acid_spore_count) << 8).wrapping_add(d / divisor.max(1));
        d = d.max(0x80);
        if tu.effects.matrix_absorb != 0 {
            return self.mark_inexact(Inexact::Unsupported("a defensive matrix"));
        }
        let damage_type = weapons::DAMAGE_TYPE[usize::from(w)];
        let id = tu.unit_id.index();
        let mut s = 0u32;
        if units::SHIELD_ENABLED[id] != 0 && tu.shields >= 0x100 {
            if damage_type != 4 {
                let sa = u32::from(self.players.upgrade_level(tu.player, 0x0f)) << 8;
                d = if sa < d { d - sa } else { 0x80 };
            }
            s = d.min(tu.shields as u32);
            d -= s;
        }
        if damage_type != 4 {
            let armor = (u32::from(units::ARMOR[id]) + u32::from(self.armor_bonus(t))) << 8;
            d -= d.min(armor);
        }
        d = scale_for_size(damage_type, units::UNIT_SIZE[id], d);
        if s == 0 && d < 0x80 {
            d = 0x80;
        }
        self.damage_unit(t, d, attacker, player, w != 0x22);
        if s != 0 {
            let u = &mut self.units[t];
            u.shields -= s as i32;
            if damage_type != 0 && u.shields != 0 {
                // later: the shield overlay image (1.8), which takes an image slot.
                self.mark_inexact(Inexact::Unsupported("the shield hit overlay"));
            }
        }
    }

    /// `unit_armor_bonus`.
    fn armor_bonus(&self, t: Slot) -> u8 {
        let u = &self.units[t];
        let mut b = self
            .players
            .upgrade_level(u.player, units::ARMOR_UPGRADE[u.unit_id.index()]);
        if self.brood_war
            && ((u.unit_id.0 == 0x27 && self.players.upgrade_level(u.player, 0x34) != 0)
                || u.unit_id.0 == 0x30)
        {
            b = b.wrapping_add(2);
        }
        b
    }

    /// `damage_unit` (`weapons.md` 1.9).
    fn damage_unit(&mut self, t: Slot, d: u32, attacker: Slot, _player: u8, reveal: bool) {
        if self.units[t].flingy.hp == 0 {
            return;
        }
        if attacker.is_some() {
            self.unit_was_hit(t, attacker, reveal);
        }
        let hp = self.units[t].flingy.hp;
        if (d as i32) < hp {
            self.units[t].flingy.hp = hp - d as i32;
            if self.units[t].status_flags & status::COMPLETED != 0
                && self.units[t].status_flags & status::GROUNDED_BUILDING != 0
            {
                // later: the damage flames of a burning building (`unit-timers.md` 3.8).
                self.mark_inexact(Inexact::Unsupported("a damaged building's flames"));
            }
            return;
        }
        if units::SPACE_PROVIDED[self.units[t].unit_id.index()] != 0 {
            self.mark_inexact(Inexact::Unsupported(
                "a transport's passengers at its death",
            ));
        }
        self.units[t].flingy.hp = 0;
        self.kill_unit(t);
    }

    /// `unit_was_hit(victim, attacker, reveal)` (`weapons.md` 1.10), for a human
    /// victim.
    fn unit_was_hit(&mut self, v: Slot, a: Slot, reveal: bool) {
        let ap = self.units[a].player;
        let vp = self.units[v].player;
        if ap == vp {
            return;
        }
        self.units[v].last_attacking_player = ap;
        if reveal && vp < 8 && !self.invisible_to(a, vp) {
            self.reveal_around(a, 1 << vp, 1);
        }
        if self.units[a].status_flags & status::IN_BUNKER != 0 {
            self.mark_inexact(Inexact::Unsupported("an attacker in a bunker"));
        }
        let src = a;
        let current = self.units[v].previous_attacker;
        if self.should_switch_attack_target(v, current, src) {
            let vu = &self.units[v];
            let vid = vu.unit_id;
            let flags = units::SPECIAL_ABILITY_FLAGS[vid.index()];
            if vid.0 == 0x23 {
            } else if vu.status_flags & status::BURROWED != 0 {
                self.mark_inexact(Inexact::Unsupported("a burrowed unit hit"));
            } else if flags & BUILDING != 0
                || (flags & WORKER == 0 && self.can_attack_unit(v, src, true))
            {
                self.units[v].previous_attacker = src;
                let sub = self.units[v].subunit;
                if sub.is_some() && crate::collision::is_subunit_type(self.units[sub].unit_id) {
                    self.mark_inexact(Inexact::Unsupported("a turret's previous attacker"));
                }
            } else {
                // later: the flee move (`find_reachable_position_near_target`).
                self.mark_inexact(Inexact::Unsupported("a unit fleeing its attacker"));
            }
        }
        self.alert_neighbours(v, src);
    }

    /// `should_switch_attack_target(v, current, src)`.
    fn should_switch_attack_target(&mut self, v: Slot, current: Slot, src: Slot) -> bool {
        if src == current || !self.units_are_enemies(v, src) {
            return false;
        }
        current.is_none()
            || !self.can_attack_unit(v, current, true)
            || !self.units_are_enemies(v, current)
            || (!self.target_in_current_weapon_range(v, current)
                && self.target_in_current_weapon_range(v, src))
    }

    /// Step 8 of `unit_was_hit`: the victim's own nearby armed units take the attacker as their
    /// previous attacker.
    fn alert_neighbours(&mut self, v: Slot, src: Slot) {
        let p = self.unit_pos(v);
        let rect = Rect::new(
            p.x.wrapping_sub(96),
            p.y.wrapping_sub(96),
            p.x.wrapping_add(96),
            p.y.wrapping_add(96),
        );
        let mut found = core::mem::take(&mut self.query);
        self.finder.border_query(rect, &mut found);
        let list = found.clone();
        found.clear();
        self.query = found;
        let vp = self.units[v].player;
        for u in list {
            let r = &self.units[u];
            let id = r.unit_id;
            if u == v
                || r.player != vp
                || matches!(id.0, 0x47 | 0x56)
                || units::SPECIAL_ABILITY_FLAGS[id.index()] & WORKER != 0
                || r.status_flags & status::BURROWED != 0
                || !self.has_attack_capability(u)
            {
                continue;
            }
            let cur = self.units[u].previous_attacker;
            if self.should_switch_attack_target(u, cur, src) {
                self.units[u].previous_attacker = src;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_factors_follow_the_table() {
        assert_eq!(scale_for_size(3, 1, 0x600), 0x600, "normal on small");
        assert_eq!(
            scale_for_size(1, 1, 0x1400),
            0xa00,
            "explosive on small: half"
        );
        assert_eq!(
            scale_for_size(2, 3, 0x500),
            0x140,
            "concussive on large: quarter"
        );
        assert_eq!(
            scale_for_size(3, 0, 0x600),
            0,
            "independent size takes nothing"
        );
    }
}
