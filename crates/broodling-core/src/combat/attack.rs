//! The attack orders (`combat-orders.md` 1.3 to 1.7): retargeting, issuing an attack, Attack
//! Move's acquisition, closing in and the attack decision.

use super::{NO_WEAPON, circular_distance};
use crate::flingy::{Target, flags as fl};
use crate::game::Game;
use crate::geom::xy_direction;
use crate::list::Slot;
use crate::orders::idle::box_distance;
use crate::unit::status;
use broodling_rules::OrderId;
use broodling_rules::generated::{units, weapons};
use broodling_rules::iscript::Animation;

/// Unit flag 0x08000000: the attack came from the unit itself.
pub(crate) const AUTO_ATTACK: u32 = 0x0800_0000;
/// Pathing flag 0x2: the path is not settled.
const PATH_UNSETTLED: u8 = 0x2;
const MOVE: OrderId = OrderId(0x06);

impl Game {
    /// Set the auto-attack flag on the unit and the unit in its raw subunit field.
    pub(crate) fn flag_auto_attack(&mut self, unit: Slot) {
        self.units[unit].status_flags |= AUTO_ATTACK;
        let sub = self.units[unit].subunit;
        if sub.is_some() {
            self.units[sub].status_flags |= AUTO_ATTACK;
        }
    }

    /// The box an attacker's range is measured from (`unit_collision_rect_distance`
    /// and its point form): a turret's is its base unit's.
    pub(crate) fn attacker_box(&self, unit: Slot) -> crate::finder::FinderBox {
        if crate::collision::is_subunit_type(self.units[unit].unit_id) {
            self.unit_box(self.units[unit].subunit)
        } else {
            self.unit_box(unit)
        }
    }

    /// The units.dat attack-unit order of a unit.
    fn attack_unit_order(&self, unit: Slot) -> OrderId {
        OrderId(units::ATTACK_UNIT[self.units[unit].unit_id.index()])
    }

    /// The target with its current position (`*_targeting_unit`).
    fn target_of(&self, t: Slot) -> Target {
        Target {
            pos: self.unit_pos(t),
            unit: t,
        }
    }

    /// `attack_unit(unit, target, auto, 0)`.
    pub(crate) fn attack_unit(&mut self, unit: Slot, target: Slot, auto: bool) {
        self.attack_unit_mode(unit, target, auto, false);
    }

    /// `attack_unit(unit, target, auto, mode)`: `mode` is 1 only from `ai_update_attack_target`
    /// in mode 1, and is read only by the tail for a sieged tank.
    pub(crate) fn attack_unit_mode(&mut self, unit: Slot, target: Slot, auto: bool, mode: bool) {
        // An Interceptor with a Carrier is attacked through its Carrier.
        let parent = self.units[target].hangar_parent;
        let target = if self.units[target].unit_id.0 == 0x49 && parent.is_some() {
            parent
        } else {
            target
        };
        let order = self.attack_unit_order(unit);
        let t = self.target_of(target);
        self.issue_immediate_order(unit, order, t, crate::orders::NO_FOW);
        if auto {
            self.flag_auto_attack(unit);
        }
        let sub = self.units[unit].subunit;
        if sub.is_some() && crate::collision::is_subunit_type(self.units[sub].unit_id) {
            // The turret is issued its own attack order a second time (after the activation's
            // mapping), and flagged likewise.
            let order = self.attack_unit_order(sub);
            self.issue_immediate_order(sub, order, t, crate::orders::NO_FOW);
            if auto {
                self.flag_auto_attack(sub);
            }
        }
        self.ai_sieged_tank_out_of_range(unit, target, mode);
    }

    /// Turret Guard (0x04), every frame: the turret faces where its parent faces
    /// and acquires on its own.
    pub(crate) fn order_turret_guard(&mut self, unit: Slot) {
        let parent = self.units[unit].subunit;
        if parent.is_some() {
            self.units[unit].flingy.facing_target = self.units[parent].flingy.facing_target;
        }
        if self.retaliate(unit) {
            return;
        }
        let u = &mut self.units[unit];
        if u.order_timer.0 != 0 {
            return;
        }
        u.order_timer.0 = 15;
        if parent.is_some() {
            self.units[unit].flingy.facing_target = self.units[parent].flingy.facing_target;
        }
        if self.acquisition_range_of(unit) == 0 {
            return;
        }
        if let Some(t) = self.pick_auto_target(unit) {
            self.attack_unit(unit, t, true);
        }
    }

    /// Turret Attack (0x16), every frame.
    pub(crate) fn order_turret_attack(&mut self, unit: Slot) {
        self.update_attack_target(unit);
        let t = self.units[unit].order_target.unit;
        if t.is_some() {
            self.units[unit].order_target.pos = self.unit_pos(t);
        }
        if !self.can_attack_unit(unit, t, true) || !self.can_see(unit, t) {
            let guard = OrderId(units::RETURN_TO_IDLE[self.units[unit].unit_id.index()]);
            return self.issue_immediate_order_without_target(unit, guard);
        }
        if self.ai_turret_sieges(unit) {
            return;
        }
        let parent = self.units[unit].subunit;
        if !self.target_in_current_weapon_range(unit, t) && parent.is_some() {
            let p = &self.units[parent];
            if p.order != self.attack_unit_order(parent) || self.right_click_action(parent) == 3 {
                let guard = OrderId(units::RETURN_TO_IDLE[self.units[unit].unit_id.index()]);
                return self.issue_immediate_order_without_target(unit, guard);
            }
        }
        let p = self.units[unit].order_target.pos;
        self.set_facing_target(unit, p);
        let parent_moving = parent.is_some() && self.units[parent].flingy.flags & fl::MOVING != 0;
        if !parent_moving {
            self.do_attack(unit);
        }
    }

    /// Attack Fixed Range (0x0B), gated: the Lurker's attack, which never moves.
    /// A unit with AI takes the automatic target each time and, out of range, Attack Moves to
    /// where it is rather than giving up.
    pub(crate) fn order_attack_fixed_range(&mut self, unit: Slot) {
        let ai = self.unit_ai(unit) != crate::ai::UnitAi::None;
        if ai {
            let t = self.pick_auto_target(unit).unwrap_or(Slot::NONE);
            self.units[unit].order_target.unit = t;
            self.units.note_ref(t);
        } else {
            self.update_attack_target(unit);
        }
        let t = self.units[unit].order_target.unit;
        if t.is_some() {
            self.units[unit].order_target.pos = self.unit_pos(t);
        }
        if !self.can_attack_unit(unit, t, true) {
            return self.begin_next_queued_or_idle_order(unit);
        }
        if !self.target_in_current_weapon_range(unit, t) {
            if ai {
                let target = Target {
                    pos: self.units[unit].order_target.pos,
                    unit: Slot::NONE,
                };
                return self.issue_immediate_order(
                    unit,
                    OrderId(0x0e),
                    target,
                    crate::orders::NO_FOW,
                );
            }
            return self.begin_next_queued_or_idle_order(unit);
        }
        let p = self.units[unit].order_target.pos;
        self.set_facing_target(unit, p);
        self.do_attack(unit);
    }

    /// Stay In Range (0x15), gated: the attack order of a Goliath or tank-mode
    /// Siege Tank, whose turret does the firing.
    pub(crate) fn order_stay_in_range(&mut self, unit: Slot) {
        let t = self.units[unit].order_target.unit;
        if t.is_none() {
            self.stop_moving_and_reset_target_waypoint(unit);
            return self.begin_next_queued_or_idle_order(unit);
        }
        self.units[unit].order_target.pos = self.unit_pos(t);
        if !self.can_attack_unit(unit, t, true) {
            // A player's own attack (not an automatic one) walks on to where the target was.
            if self.units[unit].status_flags & AUTO_ATTACK == 0 {
                let p = Target {
                    pos: self.units[unit].order_target.pos,
                    unit: Slot::NONE,
                };
                self.prepend_order(unit, OrderId(0x06), p);
            }
            return self.begin_next_queued_or_idle_order(unit);
        }
        let inside = self.target_in_current_weapon_range(unit, t);
        if self.units[unit].order_state == 0 {
            // The first run neither stops nor retargets a unit already in range. A unit with
            // AI refused the move has Pick Up current by then: the step ends.
            if !inside && !self.update_move_target_unit(unit, t) {
                return;
            }
            self.units[unit].order_state = 1;
        } else if inside {
            self.stop_moving_and_reset_target_waypoint(unit);
        } else if !self.update_move_target_unit_if_ready(unit, t) {
            return;
        }
        let id = self.units[unit].unit_id.0;
        if matches!(id, 0x03 | 0x11) && self.units[unit].flingy.flags & fl::MOVING == 0 {
            let (p, q) = (self.unit_pos(unit), self.unit_pos(t));
            let dir = xy_direction(
                i32::from(q.x) - i32::from(p.x),
                i32::from(q.y) - i32::from(p.y),
            );
            let d = dir.wrapping_sub(self.units[unit].flingy.facing) as i8;
            if d.unsigned_abs() >= 0x20 {
                self.set_facing_target(unit, q);
            }
        }
    }

    /// `retaliate_against_previous_attacker`: true when it attacked. A unit with
    /// AI does nothing here and keeps its previous attacker.
    pub(crate) fn retaliate(&mut self, unit: Slot) -> bool {
        let p = self.units[unit].previous_attacker;
        if p.is_none() || self.unit_ai(unit) != crate::ai::UnitAi::None {
            return false;
        }
        if self.units_are_enemies(unit, p) && self.can_attack_unit(unit, p, true) {
            self.attack_unit(unit, p, true);
            self.units[unit].status_flags |= status::RETALIATING;
            return true;
        }
        self.units[unit].previous_attacker = Slot::NONE;
        false
    }

    /// Prepend `order` with the current target, then the attack order on `t` before it, and
    /// begin it (the shared tail of Attack Move's acquisition and retaliation).
    pub(super) fn interrupt_to_attack(&mut self, unit: Slot, order: OrderId, t: Slot) {
        let current = self.units[unit].order_target;
        self.prepend_order(unit, order, current);
        let attack = self.attack_unit_order(unit);
        let tt = self.target_of(t);
        self.prepend_order(unit, attack, tt);
    }

    /// `acquire_auto_attack_target(unit, order)`.
    pub(crate) fn acquire_auto_attack_target(&mut self, unit: Slot, order: OrderId) {
        if self.acquisition_range_of(unit) == 0 {
            return;
        }
        if self.unit_ai(unit) != crate::ai::UnitAi::None {
            self.ai_update_attack_target(unit, false);
            return;
        }
        let Some(t) = self.pick_auto_target(unit) else {
            return;
        };
        self.stop_moving(unit);
        self.interrupt_to_attack(unit, order, t);
        self.begin_next_clearing(unit);
        self.flag_auto_attack(unit);
    }

    /// `attack_move_publish_destination_and_retaliate(unit, order)`: whether the
    /// caller goes on (not when a unit with AI refused the move).
    pub(crate) fn attack_move_publish(&mut self, unit: Slot, order: OrderId) -> bool {
        if self.units[unit].order_state == 0 {
            let p = self.units[unit].order_target.pos;
            if !self.set_unit_move_target_position(unit, p) {
                return false;
            }
            self.units[unit].order_state = 1;
        }
        let p = self.units[unit].previous_attacker;
        if p.is_none() {
            return true;
        }
        let owner = self.units[unit].player;
        let pu = &self.units[p];
        if !self.units_are_enemies(unit, p)
            || self.sprite_hidden(p)
            || pu.status_flags & status::INVINCIBLE != 0
            || self.invisible_to(p, owner)
        {
            return true;
        }
        if self.unit_ai(unit) != crate::ai::UnitAi::None {
            return !self.ai_update_attack_target(unit, false);
        }
        self.stop_moving(unit);
        self.interrupt_to_attack(unit, order, p);
        self.units[unit].previous_attacker = Slot::NONE;
        self.begin_next_clearing(unit);
        self.flag_auto_attack(unit);
        false
    }

    /// Attack Move (0x0E), gated.
    pub(crate) fn order_attack_move(&mut self, unit: Slot) {
        const ATTACK_MOVE: OrderId = OrderId(0x0e);
        if !self.attack_move_publish(unit, ATTACK_MOVE) {
            return;
        }
        if self.units[unit].order_timer.0 != 0 {
            return;
        }
        self.units[unit].order_timer.0 = 15;
        if self.reached(unit) != 0 {
            return self.begin_next_queued_or_idle_order(unit);
        }
        self.acquire_auto_attack_target(unit, ATTACK_MOVE);
    }

    /// Attack Unit (0x0A), gated: a computer's unit not attacking a building
    /// first lets a guard away from home go back (`ai_try_return_home(unit, 0)`), which ends
    /// the turn; a unit with AI in reach of its target may stim.
    pub(crate) fn order_attack_unit(&mut self, unit: Slot) {
        if self.is_computer(self.units[unit].player) {
            let t = self.units[unit].order_target.unit;
            if (t.is_none() || !self.unit_is_building(t)) && self.ai_return_home(unit) {
                return;
            }
        }
        self.update_attack_target(unit);
        if self.update_attack_target_movement(unit) {
            if self.unit_ai(unit) != crate::ai::UnitAi::None {
                self.try_ai_stim(unit);
            }
            self.do_attack(unit);
        }
    }

    /// `try_ai_stim_against_order_target`: a Marine or Firebat with no speed
    /// boost and at least half its hit points stims against a target of at least 100 health
    /// that can hit it, once it is in range, if Stim Packs is usable.
    fn try_ai_stim(&mut self, unit: Slot) {
        let u = &self.units[unit];
        let t = u.order_target.unit;
        if !matches!(u.unit_id.0, 0x00 | 0x20) || t.is_none() {
            return;
        }
        let boost = i32::from(u.stim_timer != 0)
            + i32::from(u.status_flags & status::SPEED_UPGRADE != 0)
            - i32::from(u.ensnare_timer != 0);
        if boost > 0 {
            return;
        }
        use crate::unit::strength::{current_health, hp_displayed, max_hp_displayed};
        if (hp_displayed(u) as i32) < (max_hp_displayed(self, u) as i32) / 2 {
            return;
        }
        if !self.can_attack_unit(t, unit, true)
            || !self.target_in_current_weapon_range(unit, t)
            || !self.check_tech_use_requirements(0, self.units[unit].player, unit)
            || current_health(&self.units[t]) < 100
        {
            return;
        }
        self.try_activate_stim(unit);
    }

    /// `update_attack_target(unit)`: a unit with AI keeps a friendly target and
    /// retargets through its AI; a computer's unit drops ignored targets.
    pub(crate) fn update_attack_target(&mut self, unit: Slot) {
        if self.units[unit].status_flags & AUTO_ATTACK == 0 {
            return;
        }
        let ai = self.unit_ai(unit) != crate::ai::UnitAi::None;
        let mut best = i32::MAX;
        let mut sel = self.units[unit].order_target.unit;
        if sel.is_some() {
            if ai && !self.units_are_enemies(unit, sel) {
                return;
            }
            if !self.can_attack_unit(unit, sel, true) || self.ai_should_ignore_target(unit, sel) {
                sel = Slot::NONE;
            } else {
                best = i32::from(self.target_priority(unit, sel));
                if best == 0 {
                    if self.target_in_current_weapon_range(unit, sel) {
                        return;
                    }
                    best = 1;
                }
            }
        }
        let p = self.units[unit].previous_attacker;
        if p.is_some() {
            if !self.can_attack_unit(unit, p, true)
                || !self.units_are_enemies(unit, p)
                || self.ai_should_ignore_target(unit, p)
            {
                self.units[unit].previous_attacker = Slot::NONE;
            } else {
                let mut pp = i32::from(self.target_priority(unit, p));
                if pp == 0 && !self.target_in_current_weapon_range(unit, p) {
                    pp = 1;
                }
                if pp < best {
                    sel = p;
                    best = pp;
                }
            }
        }
        if (sel.is_none() || best != 0) && ai && self.ai_update_attack_target(unit, true) {
            return;
        }
        if (sel.is_none() || best != 0)
            && let Some((c, _)) = self.pick_auto_target_below(unit, best.min(6) as u8)
        {
            sel = c;
        }
        if sel.is_some() && !self.can_attack_unit(unit, sel, true) {
            return;
        }
        self.units[unit].order_target.unit = sel;
        self.units.note_ref(sel);
        let sub = self.units[unit].subunit;
        if sub.is_some() {
            let so = self.units[sub].order;
            if so == self.attack_unit_order(sub) || so.0 == 0x6b {
                self.units[sub].order_target.unit = sel;
            }
        }
    }

    /// `unit_target_in_current_weapon_range(unit, T)`.
    pub(crate) fn target_in_current_weapon_range(&mut self, unit: Slot, t: Slot) -> bool {
        if t.is_none() {
            return true;
        }
        if !self.can_see(unit, t) {
            return false;
        }
        let w = self.weapon_holder(unit);
        let weapon = if self.units[t].status_flags & status::FLYING != 0 {
            units::AIR_WEAPON[self.units[w].unit_id.index()]
        } else {
            self.ground_weapon(w)
        };
        if weapon >= NO_WEAPON {
            return false;
        }
        let minr = weapons::MINIMUM_RANGE[usize::from(weapon)];
        if minr != 0 && self.units_within(w, t, minr as i32) {
            return false;
        }
        let range = self.attack_range(unit, weapon);
        self.target_in_range(w, range, t)
    }

    /// The target is visible to the unit's owner and detected (`unit_target_visibility_mask`).
    pub(crate) fn can_see(&self, unit: Slot, t: Slot) -> bool {
        let owner = self.units[unit].player;
        let sprite = self.units[t].flingy.sprite;
        sprite.is_some()
            && u32::from(self.sprites[sprite].visibility) & (1 << owner) != 0
            && !self.invisible_to(t, owner)
    }

    /// `unit_target_in_range(unit, d, target)`: box to box, with the moving lead.
    pub(crate) fn target_in_range(&self, unit: Slot, d: u32, t: Slot) -> bool {
        let (f, g) = (&self.units[unit].flingy, &self.units[t].flingy);
        let mut d = d as i32;
        if f.flags & fl::MOVING != 0
            && (g.flags & fl::MOVING == 0
                || circular_distance(f.movement_direction, g.movement_direction) > 0x20)
        {
            d += crate::movement::stopping_distance(f) >> 8;
        }
        // `unit_is_within_distance_of_unit`: a turret measures from its base's box.
        self.units_within(unit, t, d)
    }

    /// `unit_update_attack_target_movement`: whether to try the attack.
    fn update_attack_target_movement(&mut self, unit: Slot) -> bool {
        let t = self.units[unit].order_target.unit;
        let ai = self.unit_ai(unit) != crate::ai::UnitAi::None;
        if !self.can_attack_unit(unit, t, true) {
            if t.is_none() || self.units[unit].status_flags & AUTO_ATTACK != 0 {
                self.stop_moving(unit);
            } else if !ai {
                // A commanded attack on a unit it can no longer attack: walk to where it is.
                let tt = Target {
                    pos: self.unit_pos(t),
                    unit: Slot::NONE,
                };
                self.prepend_order(unit, MOVE, tt);
            }
            self.begin_next_queued_or_idle_order(unit);
            return false;
        }
        let tpos = self.unit_pos(t);
        self.units[unit].order_target.pos = tpos;
        self.set_facing_target(unit, tpos);
        if self.units[unit].order_state == 0 {
            // A unit with AI refusing the move stays in state 0.
            if !self.target_in_current_weapon_range(unit, t)
                && !self.update_move_target_unit(unit, t)
            {
                return false;
            }
            self.units[unit].order_state = 1;
            return true;
        }
        if !self.outside_attack_range(unit, t) {
            if self.units[unit].unit_id.0 == 0x2f {
                // A Scourge keeps closing in: its weapon is its own explosion.
                self.pursue_with_prediction(unit, t);
            } else {
                self.stop_moving(unit);
            }
            return true;
        }
        let u = &self.units[unit];
        let air = |s: u32| s & status::FLYING != 0;
        let give_up = if ai {
            // A unit with AI gives up on a target out of reach, retargeting first.
            let stuck = self.ai_target_unreachable(unit, t) || self.reached(unit) == 2;
            if stuck && self.ai_update_attack_target(unit, true) {
                return false;
            }
            stuck
        } else {
            (u.status_flags & AUTO_ATTACK != 0
                && u.status_flags & status::RETALIATING == 0
                && !air(u.status_flags)
                && air(self.units[t].status_flags))
                || self.reached(unit) == 2
        };
        if give_up {
            self.stop_moving_and_reset_target_waypoint(unit);
            self.begin_next_queued_or_idle_order(unit);
            return false;
        }
        let gw = self.ground_weapon(unit);
        let melee = gw != NO_WEAPON && weapons::FLINGY[usize::from(gw)] == 0;
        if melee || self.units[unit].unit_id.0 == 0x2f {
            self.pursue_with_prediction(unit, t);
        } else {
            self.update_move_target_unit_if_ready(unit, t);
        }
        false
    }

    /// `is_outside_attack_range`: not visible, or beyond the weapon's range with
    /// the moving lead; no minimum range. No weapon for the target counts as in range at any
    /// distance, so a Carrier or a Reaver closing in on Attack Unit stops.
    pub(crate) fn outside_attack_range(&mut self, unit: Slot, t: Slot) -> bool {
        if !self.can_see(unit, t) {
            return true;
        }
        let w = self.weapon_holder(unit);
        let weapon = if self.units[t].status_flags & status::FLYING != 0 {
            units::AIR_WEAPON[self.units[w].unit_id.index()]
        } else {
            self.ground_weapon(w)
        };
        if weapon == NO_WEAPON {
            return false;
        }
        let range = self.attack_range(unit, weapon);
        !self.target_in_range(w, range, t)
    }

    /// `do_attack(unit, 5)` and `do_attack_main`.
    pub(crate) fn do_attack(&mut self, unit: Slot) {
        self.bullets.last_spawner = Slot::NONE;
        if self.units[unit].status_flags & status::CANNOT_ATTACK != 0 {
            return;
        }
        let t = self.units[unit].order_target.unit;
        let (w, idx, anim) = if t.is_some() && self.units[t].status_flags & status::FLYING != 0 {
            (
                units::AIR_WEAPON[self.units[unit].unit_id.index()],
                1usize,
                Animation::AirAttkRpt,
            )
        } else {
            (self.ground_weapon(unit), 0usize, Animation::GndAttkRpt)
        };
        if w == NO_WEAPON {
            return;
        }
        let c = self.units[unit].cooldowns[idx];
        if c != 0 {
            let u = &mut self.units[unit];
            if u.order_wait.0 > c - 1 {
                u.order_wait.0 = c - 1;
            }
            return;
        }
        if self.units[unit].flingy.flags & fl::NO_WALK_ANIM_OR_ATTACKING != 0 {
            return;
        }
        if !self.weapon_reaches(unit, w) || self.units[unit].pathing_flags & PATH_UNSETTLED != 0 {
            return;
        }
        let f = &self.units[unit].flingy;
        if f.facing_target != f.position {
            let pos = self.unit_pos(unit);
            let dir = xy_direction(
                i32::from(f.facing_target.x) - i32::from(pos.x),
                i32::from(f.facing_target.y) - i32::from(pos.y),
            );
            if self.units[unit].unit_id.0 == 0x67 {
                // A Lurker turns at once and fires: only its facing byte.
                self.units[unit].flingy.facing = dir;
            } else if circular_distance(f.facing, dir) > weapons::ATTACK_ANGLE[usize::from(w)] {
                self.units[unit].order_wait.0 = 0;
                return;
            }
        }
        self.units[unit].flingy.flags |= fl::NO_WALK_ANIM_OR_ATTACKING;
        let base = self.weapon_cooldown(unit, w);
        let jitter = (self.rng.draw() & 3) as u8;
        let c2 = base.wrapping_add(jitter).wrapping_sub(1);
        self.units[unit].cooldowns[0] = c2;
        self.units[unit].cooldowns[1] = c2;
        self.unit_set_animation(unit, anim, true);
    }

    /// The range part of `unit_can_fire_weapon`: box to box to the order target
    /// unit, or box to point to the order target position, within the minimum and the attack
    /// range, with no moving lead.
    pub(crate) fn weapon_reaches(&self, unit: Slot, w: u8) -> bool {
        let t = self.units[unit].order_target.unit;
        let b = self.attacker_box(unit);
        let d = if t.is_some() {
            box_distance(b, self.unit_box(t))
        } else {
            let p = self.units[unit].order_target.pos;
            super::box_point_distance(b, p.x.into(), p.y.into())
        };
        let minr = weapons::MINIMUM_RANGE[usize::from(w)];
        !(minr != 0 && d < minr) && d <= self.attack_range(unit, w)
    }

    /// `unit_weapon_cooldown` (`unit-timers.md` 3.7): the weapon's cooldown, clamped 5 to 250.
    pub(crate) fn weapon_cooldown(&mut self, unit: Slot, w: u8) -> u8 {
        let u = &self.units[unit];
        let base = u32::from(weapons::WEAPON_COOLDOWN[usize::from(w)]);
        let mut c = base + (base >> 3).max(3) * u32::from(u.effects.acid_spore_count);
        // `unit_cooldown_speed_modifier`: stim and the cooldown upgrade against
        // ensnare.
        let m = i32::from(u.stim_timer != 0)
            + i32::from(u.status_flags & status::COOLDOWN_UPGRADE != 0)
            - i32::from(u.ensnare_timer != 0);
        if m > 0 {
            c >>= 1;
        } else if m < 0 {
            c += c >> 2;
        }
        c.clamp(5, 250) as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use broodling_rules::UnitId;

    /// A Reaver on Attack Unit stops at once, its target far beyond any range, while a Dragoon
    /// at the same distance is still out of range (scenario `hangar-attack`).
    #[test]
    fn no_weapon_for_the_target_is_in_range() {
        let mut g = crate::testkit::game();
        let (a, t) = (Slot::new(0), Slot::new(1));
        g.units[t].unit_id = UnitId(0x27);
        for (u, x) in [(a, 288), (t, 480)] {
            let pos = crate::geom::Point::new(x, 240);
            let sprite = g.sprites.alloc().unwrap();
            g.sprites[sprite].visibility = 0xff;
            g.sprites[sprite].pos = pos;
            g.units[u].flingy.sprite = sprite;
            g.units[u].flingy.position = pos;
        }
        for (id, outside) in [(0x53, false), (0x48, false), (0x42, true)] {
            g.units[a].unit_id = UnitId(id);
            assert_eq!(g.outside_attack_range(a, t), outside, "unit {id:#x}");
        }
        g.units[t].status_flags |= status::FLYING;
        g.units[a].unit_id = UnitId(0x48);
        assert!(!g.outside_attack_range(a, t), "a Carrier against the air");
    }

    /// Stay In Range's first step waits on its move target: a refused move leaves Pick Up
    /// current in state 0.
    #[test]
    fn a_refused_stay_in_range_leaves_pick_up_in_state_0() {
        use crate::testkit::{ACROSS, ai_unit, island_game};
        let mut g = island_game();
        let u = ai_unit(&mut g, 0x03, 600, 600);
        let t = g.create_unit(UnitId(0x41), ACROSS.x, ACROSS.y, 1).unwrap();
        g.complete_unit_without_placement(t);
        let target = Target {
            pos: ACROSS,
            unit: t,
        };
        g.issue_immediate_order(u, OrderId(0x15), target, crate::orders::NO_FOW);
        g.order_stay_in_range(u);
        let x = &g.units[u];
        assert_eq!((x.order, x.order_state), (OrderId(0x60), 0));
    }
}
