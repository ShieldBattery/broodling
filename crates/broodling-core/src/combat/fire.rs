//! Firing and damage (`weapons.md` 1.2, 1.3, 1.5, 1.7, 1.9, 1.10, 5.2): the iscript attack
//! opcodes' weapon, the spawn point, the explosion of a bullet, the damage pipeline down to hit
//! points and shields, and the victim's reaction.
//!
//! A kill is recorded in the scores and the per-type deaths and kills (`scores`), and credited
//! to an enemy attacker's kill count.

use super::NO_WEAPON;
use crate::events::{DamageCause, Refusal, Spell};
use crate::finder::Rect;
use crate::game::{Game, Inexact};
use crate::geom::{DIRECTION_VECTORS, Point};
use crate::iscript::WeaponSlot;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::generated::{orders, units, weapons};
use broodling_rules::special_ability;
use broodling_rules::{OrderId, WeaponId};

/// The damage factor table `type * 5 + size`, 8.8 fixed.
const SIZE_FACTOR: [[u32; 5]; 5] = [
    [0, 0, 0, 0, 0],
    [0, 0x80, 0xc0, 0x100, 0],
    [0, 0x100, 0x80, 0x40, 0],
    [0, 0x100, 0x100, 0x100, 0],
    [0, 0x100, 0x100, 0x100, 0],
];

/// One hit's inputs to `do_weapon_damage` besides the target and the amount.
#[derive(Clone, Copy)]
pub(super) struct Hit {
    pub(super) weapon: u8,
    pub(super) divisor: u32,
    /// The bullet's or attacker's facing: the shield overlay's direction.
    pub(super) facing: u8,
    pub(super) attacker: Slot,
    pub(super) player: u8,
}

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
        self.event_attack(unit, w);
        let times = if weapons::PROJECTILE_COUNT[usize::from(w)] == 2 {
            2
        } else {
            1
        };
        for _ in 0..times {
            self.fire_weapon(unit, WeaponId(w));
        }
    }

    /// Iscript `CastSpell`: the current order's orders.dat weapon, if it has one
    /// and the spell order is still valid, through `attack_with_weapon` (once, or
    /// twice for a damage factor of 2).
    pub(crate) fn cast_spell(&mut self, unit: Slot) {
        let order = self.units[unit].order.index();
        let w = orders::WEAPON[order];
        if w >= NO_WEAPON {
            return;
        }
        if self.spell_order_is_invalid(unit) {
            return self.event_cast_refused(unit, Refusal::InvalidTarget);
        }
        self.event_spell(unit, Spell::Weapon(w));
        let times = if weapons::PROJECTILE_COUNT[usize::from(w)] == 2 {
            2
        } else {
            1
        };
        for _ in 0..times {
            self.fire_weapon(unit, WeaponId(w));
        }
    }

    /// `spell_order_is_invalid`: for a caster with AI, its own test of the target
    /// first (`ai_spell_order_refused`); then weapon targeting when the order uses it, else the
    /// tech's targeting; an order with no tech is valid.
    pub(crate) fn spell_order_is_invalid(&mut self, unit: Slot) -> bool {
        if self.unit_ai(unit) != crate::ai::UnitAi::None && self.ai_spell_order_refused(unit) {
            return true;
        }
        let order = self.units[unit].order.index();
        if orders::USE_WEAPON_TARGETING[order] != 0 {
            // `check_weapon_targeting_flags(unit, weapon, target)`.
            let w = usize::from(orders::WEAPON[order]);
            let t = self.units[unit].order_target.unit;
            if w >= 0x82 {
                return true;
            }
            let flags = weapons::TARGET_FLAGS[w];
            if t.is_none() {
                return flags & 0x40 == 0;
            }
            let own = self.units[t].player == self.units[unit].player;
            return !self.weapon_can_target(w, t) || (flags & 0x100 != 0 && !own);
        }
        let tech = orders::TECH[order];
        let target = self.units[unit].order_target;
        tech < 0x2c && !self.check_tech_targeting(unit, tech, target.unit, target.pos)
    }

    /// `fire_weapon`: the spawn point by behavior, then the bullet.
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
                let center = (l + (r - l) / 2, tp + (bt - tp) / 2);
                let me = self.unit_pos(unit);
                let seg = [center.0 as i16, center.1 as i16, me.x, me.y];
                let rect = Rect::new(l as i16, tp as i16, r as i16, bt as i16);
                match crate::path::legal::clip(seg, rect) {
                    Some(s) => Point::new(s[2], s[3]),
                    None => Point::new(center.0 as i16, center.1 as i16),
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

    /// `do_missile_damage(bullet)` (`weapons.md` 5.2): the explosion, by the
    /// weapon's weapons.dat effect.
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
                    // Missed: only a target with AI reacts, as to a hit with reveal.
                    let parent = b.parent;
                    if self.units[t].ai != crate::ai::UnitAi::None && parent.is_some() {
                        self.unit_was_hit(t, parent, true);
                    }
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
            2 | 3 | 5 => self.ground_splash(bullet),
            0x18 => self.air_splash(bullet),
            4 => self.lockdown_effect(bullet),
            8 => self.emp_effect(bullet),
            0xa => self.ensnare_effect(bullet),
            9 => self.irradiate_effect(bullet),
            0xb => self.plague_effect(bullet),
            0xc => self.stasis_field_effect(bullet),
            0xd => self.dark_swarm_effect(bullet),
            0xe => self.consume_effect(bullet),
            0x11 => self.disruption_web_effect(bullet),
            0x15 => self.optical_flare_effect(bullet),
            0x10 => self.restoration_effect(bullet),
            0xf => {
                // Yamato Gun: the target, if still set, is hit whether or not the bullet missed.
                let t = self.bullets[bullet].target.unit;
                if t.is_some() {
                    self.hit_unit(t, bullet, 1);
                }
            }
            0x16 => self.maelstrom_effect(bullet),
            0x12 => {
                let b = &self.bullets[bullet];
                let t = b.target.unit;
                if t.is_none() || b.flags & 0x1 != 0 {
                    return;
                }
                let hallucinated = b.flags & 0x2 != 0;
                self.hit_unit(t, bullet, 1);
                if !hallucinated {
                    self.corrosive_acid_effect(bullet);
                }
            }
            6 => self.parasite_effect(bullet),
            7 => self.spawn_broodlings_effect(bullet),
            other => self.mark_inexact(Inexact::Unsupported(unbuilt_explosion(other))),
        }
    }

    /// `hit_unit(target, bullet, divisor)`.
    pub(super) fn hit_unit(&mut self, t: Slot, bullet: Slot, divisor: u32) {
        let b = self.bullets[bullet];
        if b.flags & 0x2 != 0 {
            return self.hallucination_hit(t, b.weapon.0, b.flingy.facing, b.parent);
        }
        let w = b.weapon.index();
        let amount = if weapons::HIT_TYPE[w] == 5 {
            // Nuclear (`bullet_damage_amount`): two thirds of the target's whole max
            // hp plus max shields, at least 500.
            let id = self.units[t].unit_id.index();
            let mut m = crate::unit::strength::max_hp_displayed(self, &self.units[t]) as i32;
            if units::SHIELD_ENABLED[id] != 0 {
                m += i32::from(self.unit_shields(id));
            }
            ((m * 2 / 3).max(500) as u32) << 8
        } else {
            let level = self
                .players
                .upgrade_level(b.player, weapons::DAMAGE_UPGRADE[w]);
            u32::from(self.weapon_damage(w))
                .wrapping_add(u32::from(self.weapon_bonus(w)).wrapping_mul(u32::from(level)))
                << 8
        };
        let hit = Hit {
            weapon: w as u8,
            divisor,
            facing: b.flingy.facing,
            attacker: b.parent,
            player: b.player,
        };
        self.do_weapon_damage(t, amount, hit);
    }

    /// `apply_melee_weapon_damage`, iscript `AttackMelee`: the ground weapon's
    /// damage with its upgrade bonus to the order target, divisor 1, at the attacker's facing.
    /// A hallucination only pretends. An unburrowed Lurker's weapon is 0x82, which has no
    /// weapons.dat row, so its hit marks the run inexact.
    pub(crate) fn apply_melee_weapon_damage(&mut self, unit: Slot) {
        let u = &self.units[unit];
        let t = u.order_target.unit;
        if t.is_none() {
            return;
        }
        let w = if u.unit_id.0 == 0x67 && u.status_flags & status::BURROWED == 0 {
            0x82
        } else {
            units::GROUND_WEAPON[u.unit_id.index()]
        };
        if usize::from(w) < weapons::COUNT {
            self.event_attack(unit, w);
        }
        let u = &self.units[unit];
        if u.status_flags & status::HALLUCINATION != 0 {
            let facing = u.flingy.facing;
            return self.hallucination_hit(t, w, facing, unit);
        }
        if usize::from(w) >= weapons::COUNT {
            return self.mark_inexact(Inexact::Unsupported("an unburrowed Lurker's melee hit"));
        }
        let wi = usize::from(w);
        let level = self
            .players
            .upgrade_level(u.player, weapons::DAMAGE_UPGRADE[wi]);
        let bonus = self.weapon_bonus(wi).wrapping_mul(u16::from(level));
        let amount = (u32::from(self.weapon_damage(wi)) + u32::from(bonus)) << 8;
        let hit = Hit {
            weapon: w,
            divisor: 1,
            facing: u.flingy.facing,
            attacker: unit,
            player: u.player,
        };
        self.do_weapon_damage(t, amount, hit);
    }

    /// `do_weapon_damage` (`weapons.md` 1.7).
    pub(super) fn do_weapon_damage(&mut self, t: Slot, amount: u32, hit: Hit) {
        self.wake_unit(t);
        let Hit {
            weapon: w,
            divisor,
            facing,
            attacker,
            player,
        } = hit;
        let tu = &self.units[t];
        if tu.flingy.hp == 0 || tu.status_flags & status::INVINCIBLE != 0 {
            return;
        }
        let mut d = amount;
        // Power Overwhelming: an attack of a player that is not human does nothing
        // but the floors below.
        if self.cheat_cancels_damage(player) {
            d = 0;
        }
        let tu = &self.units[t];
        if tu.status_flags & status::HALLUCINATION != 0 {
            d = d.wrapping_mul(2);
        }
        d = (u32::from(tu.effects.acid_spore_count) << 8).wrapping_add(d / divisor.max(1));
        d = d.max(0x80);
        let m = u32::from(tu.effects.matrix_absorb);
        if m != 0 {
            // A fully absorbed hit still costs 0x80, of shields or through the floor below.
            let a = d.min(m);
            d -= a;
            self.damage_defensive_matrix(t, a);
        }
        let tu = &self.units[t];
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
            let armor = (u32::from(self.unit_armor(id)) + u32::from(self.armor_bonus(t))) << 8;
            d -= d.min(armor);
        }
        d = scale_for_size(damage_type, units::UNIT_SIZE[id], d);
        if s == 0 && d < 0x80 {
            d = 0x80;
        }
        self.event_hit(w, s);
        self.damage_unit(t, d, attacker, player, w != 0x22, DamageCause::Weapon);
        if s != 0 {
            let u = &mut self.units[t];
            u.shields -= s as i32;
            if damage_type != 0 && u.shields != 0 {
                self.show_shield_overlay(t, facing);
            }
        }
        self.update_strength(t);
    }

    /// `hallucination_hit(target, weapon, facing, attacker)` (`weapons.md` 1.8): no
    /// damage. A live, vulnerable target is hit by the attacker (reveal unless Irradiate) and,
    /// with at least one whole shield point against a typed weapon, flashes its shield. The
    /// attack alert is local and silent in a replay.
    fn hallucination_hit(&mut self, t: Slot, w: u8, facing: u8, attacker: Slot) {
        let tu = &self.units[t];
        if tu.flingy.hp == 0 || tu.status_flags & status::INVINCIBLE != 0 {
            return;
        }
        if attacker.is_some() {
            self.unit_was_hit(t, attacker, w != 0x22);
        }
        let tu = &self.units[t];
        if units::SHIELD_ENABLED[tu.unit_id.index()] == 0 || tu.shields < 0x100 {
            return;
        }
        match weapons::DAMAGE_TYPE.get(usize::from(w)) {
            Some(0) => {}
            Some(_) => self.show_shield_overlay(t, facing),
            // An unburrowed Lurker's weapon 0x82 has no row in the table.
            None => self.mark_inexact(Inexact::Unsupported("an unburrowed Lurker's melee hit")),
        }
    }

    /// `show_shield_overlay_for_direction` (`weapons.md` 1.8): image 0x1A8 at the
    /// head of the unit's sprite, offset from the main image's shield LO entry for the
    /// direction index `((facing - 0x7C) >> 3) & 0x1F`.
    fn show_shield_overlay(&mut self, t: Slot, facing: u8) {
        let sprite = self.units[t].flingy.sprite;
        let Some(main) = self.main_image_for_read(sprite) else {
            return;
        };
        let index = (facing.wrapping_sub(0x7c) >> 3) & 0x1f;
        self.assert_caught_up(main);
        let m = self.images[main];
        // The shield table is read at the main image's direction field, not its frame
        // (`sprites.md` 5.1; they differ on an animated building).
        let Some((x, y)) = broodling_rules::lo::shield_offset(m.id, u16::from(m.direction), index)
        else {
            return self.mark_inexact(Inexact::NonStock("a shield overlay with no offset"));
        };
        // Not negated for a flipped main image: the LO table is indexed by the hit direction,
        // which already covers both sides.
        let head = self.sprites[sprite].images.head();
        self.create_image(
            sprite,
            broodling_rules::ImageId(0x1a8),
            (x, y),
            crate::sprite::Placement::Before(head),
        );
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
    pub(crate) fn damage_unit(
        &mut self,
        t: Slot,
        d: u32,
        attacker: Slot,
        player: u8,
        reveal: bool,
        cause: DamageCause,
    ) {
        self.wake_unit(t);
        if self.units[t].flingy.hp == 0 {
            return;
        }
        self.event_damage(t, d, attacker, player, cause);
        if attacker.is_some() {
            self.unit_was_hit(t, attacker, reveal);
        }
        // Power Overwhelming: none of it from a player that is not human.
        let d = if self.cheat_cancels_damage(player) {
            0
        } else {
            d
        };
        let hp = self.units[t].flingy.hp;
        if (d as i32) < hp {
            self.units[t].flingy.hp = hp - d as i32;
            self.update_strength(t);
            self.update_flames(t);
            return;
        }
        // A transport that can carry units (an Overlord only with Ventral Sacs) and is not a
        // building kills its live passengers first, each recorded as killed by
        // `player`.
        if self.can_transport_units(t)
            && units::SPECIAL_ABILITY_FLAGS[self.units[t].unit_id.index()]
                & special_ability::BUILDING
                == 0
        {
            for i in 0..8 {
                let p = self.passenger(t, i);
                if p.is_some() && self.units[p].order.0 != 0 {
                    self.event_killed_by(p, attacker, player);
                    self.kill_unit(p);
                    self.record_unit_death(p, player);
                }
            }
        }
        self.units[t].flingy.hp = 0;
        self.event_killed_by(t, attacker, player);
        self.kill_unit(t);
        self.record_unit_death(t, player);
        if attacker.is_some() && self.units_are_enemies(attacker, t) {
            self.increment_kills(attacker);
        }
    }

    /// `increment_unit_kills`: saturating at 255, and an Interceptor credits its
    /// Carrier too while it has one (an orphan's parent is none).
    pub(super) fn increment_kills(&mut self, unit: Slot) {
        let u = &mut self.units[unit];
        u.kills = u.kills.saturating_add(1);
        let parent = u.hangar_parent;
        if u.unit_id.0 == 0x49 && parent.is_some() {
            self.increment_kills(parent);
        }
    }

    /// `unit_was_hit(victim, attacker, reveal)` (`weapons.md` 1.10).
    pub(super) fn unit_was_hit(&mut self, v: Slot, a: Slot, reveal: bool) {
        let ap = self.units[a].player;
        let vp = self.units[v].player;
        if ap == vp {
            return;
        }
        self.units[v].last_attacking_player = ap;
        // A victim with AI takes a first attacker as it is, bunker or not.
        if self.unit_ai(v) != crate::ai::UnitAi::None && self.units[v].previous_attacker.is_none() {
            self.set_previous_attacker(v, a);
        }
        self.ai_unit_was_hit(v, a, true, false);
        if reveal && vp < 8 && !self.invisible_to(a, vp) {
            self.reveal_around(a, 1 << vp, 1);
        }
        // From here on a unit firing from a bunker is the bunker, its related unit.
        let src = if self.units[a].status_flags & status::IN_BUNKER != 0 {
            self.units[a].connected
        } else {
            a
        };
        let current = self.units[v].previous_attacker;
        if self.should_switch_attack_target(v, current, src) {
            let vu = &self.units[v];
            let vid = vu.unit_id;
            let flags = units::SPECIAL_ABILITY_FLAGS[vid.index()];
            let burrowed = vu.status_flags & status::BURROWED != 0;
            if vid.0 == 0x23 {
            } else if burrowed && vu.effects.irradiate == 0 && vid.0 != 0x67 {
                // `begin_unburrow`, for a type that can burrow; it acts only on a unit in
                // Burrow or Burrowed, so a spider mine is left as it is.
                if flags & special_ability::BURROWABLE != 0 {
                    self.begin_unburrow(v);
                }
            } else if flags & special_ability::BUILDING != 0
                || (flags & special_ability::WORKER == 0 && self.can_attack_unit(v, src, true))
            {
                self.set_previous_attacker(v, src);
            } else if !(burrowed && vid.0 == 0x67) {
                self.flee(v, src);
            } else if self.unit_ai(v) != crate::ai::UnitAi::None {
                // A burrowed Lurker with AI flees unless irradiated; without AI it does nothing.
                if self.units[v].effects.irradiate == 0 {
                    self.flee(v, src);
                }
            }
        }
        if self.unit_ai(v) != crate::ai::UnitAi::None {
            return;
        }
        self.alert_neighbors(v, src);
    }

    /// The flee of `unit_was_hit`: an order whose orders.dat column 11 is set
    /// (the idle and guard orders; no gathering order), a unit that can move, a guard only on
    /// its home, and no Dark Swarm cover: Move at once to the reachable point away from the
    /// attacker.
    fn flee(&mut self, v: Slot, a: Slot) {
        let s = if units::SPECIAL_ABILITY_FLAGS[self.units[v].unit_id.index()]
            & special_ability::SUBUNIT
            != 0
        {
            self.units[v].subunit
        } else {
            v
        };
        let order = self.units[s].order.index();
        if orders::UNKNOWN_11.get(order).copied().unwrap_or(0) == 0
            || self.units[s].status_flags & status::CAN_MOVE == 0
            || !self.guard_ai_unit_at_home(s)
            || self.cover_score(s) == 0xff
        {
            return;
        }
        let p = self.flee_point(a, s);
        let target = crate::flingy::Target {
            pos: p,
            unit: Slot::NONE,
        };
        self.issue_immediate_order(s, OrderId(0x06), target, crate::orders::NO_FOW);
    }

    /// `find_reachable_position_near_target(attacker, victim)`: 192, 128, 64, 32
    /// then 16 pixels from the victim away from the attacker, clamped to the map; the first
    /// that a non-ground unit accepts, or a ground unit in the same region group that its
    /// player's reachability flood reaches (any player: for a human the flood's answer is the
    /// group test's, but it writes the cache); else the victim's own position. An accepted
    /// point becomes a guard's home.
    pub(crate) fn flee_point(&mut self, a: Slot, v: Slot) -> Point {
        let (ap, vp) = (self.unit_pos(a), self.unit_pos(v));
        let dir = crate::geom::xy_direction(
            i32::from(vp.x) - i32::from(ap.x),
            i32::from(vp.y) - i32::from(ap.y),
        );
        let (vx, vy) = DIRECTION_VECTORS[usize::from(dir)];
        let (mw, mh) = self.map_size_i32();
        let ground = self.units[v].pathing_flags & 1 != 0;
        for len in [192, 128, 64, 32, 16] {
            let x = (i32::from(vp.x) + ((vx * len) >> 8)).clamp(0, mw - 1);
            let y = (i32::from(vp.y) + ((vy * len) >> 8)).clamp(0, mh - 1);
            let p = Point::new(x as i16, y as i16);
            let same = || {
                self.world.terrain().is_none_or(|t| {
                    let r = t.regions();
                    r.group_at(vp.x as u16, vp.y as u16) == r.group_at(p.x as u16, p.y as u16)
                })
            };
            if !ground || (same() && self.ai_unit_can_reach_position(v, p)) {
                self.set_guard_ai_home(v, p);
                return p;
            }
        }
        vp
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

    /// The previous attacker written on a unit and, through its subunit field, on a turret,
    /// which also takes the unit's last attacking player.
    fn set_previous_attacker(&mut self, u: Slot, src: Slot) {
        self.units[u].previous_attacker = src;
        self.units.note_ref(src);
        let sub = self.units[u].subunit;
        if sub.is_some() && crate::collision::is_subunit_type(self.units[sub].unit_id) {
            let p = self.units[u].last_attacking_player;
            let s = &mut self.units[sub];
            s.last_attacking_player = p;
            s.previous_attacker = src;
        }
    }

    /// Step 8 of `unit_was_hit`: the victim's own nearby armed units take the attacker as their
    /// previous attacker.
    fn alert_neighbors(&mut self, v: Slot, src: Slot) {
        let p = self.unit_pos(v);
        let rect = Rect::new(
            p.x.wrapping_sub(96),
            p.y.wrapping_sub(96),
            p.x.wrapping_add(96),
            p.y.wrapping_add(96),
        );
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        let vp = self.units[v].player;
        // The loop body runs no unit-finder query, so the borrowed buffer is safe to hold.
        for &u in found.iter() {
            let r = &self.units[u];
            let id = r.unit_id;
            if u == v
                || r.player != vp
                || matches!(id.0, 0x47 | 0x56)
                || units::SPECIAL_ABILITY_FLAGS[id.index()] & special_ability::WORKER != 0
                || r.status_flags & status::BURROWED != 0
                || !self.has_attack_capability(u)
            {
                continue;
            }
            let cur = self.units[u].previous_attacker;
            if self.should_switch_attack_target(u, cur, src) {
                self.set_previous_attacker(u, src);
            }
        }
        found.clear();
        self.query.give(found);
    }
}

/// The inexact reason for an explosion type with no effect, by name: 0x13 (Mind Control), 0x14
/// (Feedback), 0x17 and anything above 0x18. The game stops on these with the fatal error
/// "CBullet: Damage", which the engine does not implement.
const fn unbuilt_explosion(kind: u8) -> &'static str {
    match kind {
        0x13 => "explosion 19 (Mind Control)",
        0x14 => "explosion 20 (Feedback)",
        _ => "an explosion type with no effect",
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

    #[test]
    fn an_interceptor_credits_its_carrier_until_orphaned() {
        let mut g = crate::testkit::game();
        let (carrier, child) = (Slot::new(0), Slot::new(1));
        g.units[carrier].unit_id = broodling_rules::UnitId(0x48);
        g.units[child].unit_id = broodling_rules::UnitId(0x49);
        g.units[child].hangar_parent = carrier;
        g.increment_kills(child);
        assert_eq!((g.units[child].kills, g.units[carrier].kills), (1, 1));
        g.units[child].hangar_parent = Slot::NONE;
        g.increment_kills(child);
        assert_eq!((g.units[child].kills, g.units[carrier].kills), (2, 1));
    }
}
