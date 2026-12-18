//! `order_cast_spell` (`spells.md` 1.3): the shared body of the spells cast through an animation
//! and a bullet.

use crate::combat::circular_distance;
use crate::events::Refusal;
use crate::flingy::flags as fl;
use crate::game::{Game, Inexact};
use crate::geom::xy_direction;
use crate::list::Slot;
use crate::orders::position_in_range;
use broodling_rules::generated::{orders, weapons};
use broodling_rules::iscript::Animation;

/// Pathing flag 0x2: the unit's path is not settled.
const PATH_UNSETTLED: u8 = 0x2;

impl Game {
    /// `order_cast_spell`, gated.
    pub(super) fn order_cast_spell(&mut self, unit: Slot) {
        let w = orders::WEAPON[self.units[unit].order.index()];
        if self.units[unit].order_state == 2 {
            let f = &mut self.units[unit].flingy;
            if f.order_signal & 2 != 0 {
                f.order_signal &= !2;
                return self.begin_next_queued_or_idle_order(unit);
            }
            let t = self.units[unit].order_target.unit;
            if t.is_some() {
                let p = self.unit_pos(t);
                self.units[unit].order_target.pos = p;
                self.set_facing_target(unit, p);
            }
            return;
        }
        if self.spell_order_is_invalid(unit) {
            self.event_cast_refused(unit, Refusal::InvalidTarget);
            self.stop_moving(unit);
            return self.begin_next_queued_or_idle_order(unit);
        }
        let cost = self.order_energy_cost(unit);
        if self.lacks_energy(unit, cost) {
            self.event_cast_refused(unit, Refusal::Energy);
            return self.begin_next_queued_or_idle_order(unit);
        }
        let s0 = self.units[unit].order_state;
        let t = self.units[unit].order_target.unit;
        if t.is_some() {
            self.units[unit].order_target.pos = self.unit_pos(t);
        }
        let in_range = self.spell_in_range(unit, w);
        if in_range {
            if self.units[unit].flingy.flags & fl::COASTING == 0 {
                self.stop_moving(unit);
            }
        } else if t.is_none() {
            if self.units[unit].move_target_update_timer.0 == 0 {
                let p = self.units[unit].order_target.pos;
                self.update_move_target_position(unit, p);
            }
        } else if s0 == 0 {
            self.update_move_target_unit(unit, t);
        } else {
            // This can activate the next order; the body carries on with it.
            self.update_move_target_unit_if_ready(unit, t);
        }
        let p = self.units[unit].order_target.pos;
        self.set_facing_target(unit, p);
        if self.units[unit].order_state == 0 {
            self.units[unit].order_state = 1;
        }
        if !in_range {
            if self.reached(unit) == 2 {
                self.event_cast_refused(unit, Refusal::Stuck);
                self.begin_next_queued_or_idle_order(unit);
            }
            return;
        }
        let u = &self.units[unit];
        if u.cooldowns[2] != 0
            || !self.can_fire_spell(unit, w)
            || self.units[unit].flingy.flags & fl::MOVING != 0
            || self.reached(unit) == 0
        {
            return;
        }
        let ai = self.unit_ai(unit) != crate::ai::UnitAi::None;
        if ai && self.ai_cast_target_taken(unit, w) {
            return self.begin_next_queued_or_idle_order(unit);
        }
        // `unit_spend_energy`: paid before the animation.
        self.spend_energy(unit, cost);
        let base = self.weapon_cooldown(unit, w);
        let jitter = (self.rng.draw() & 3) as u8;
        let u = &mut self.units[unit];
        u.cooldowns[2] = base.wrapping_add(jitter).wrapping_sub(1);
        u.flingy.flags |= fl::NO_WALK_ANIM_OR_ATTACKING;
        u.flingy.order_signal &= !2;
        let anim = orders::ANIMATION[u.order.index()];
        if anim != Animation::CastSpell as u8 {
            return self.mark_inexact(Inexact::NonStock("a spell order with another animation"));
        }
        self.unit_set_animation(unit, Animation::CastSpell, true);
        self.units[unit].order_state = 2;
        if ai {
            self.mark_ai_spell_cast(self.units[unit].player);
        }
    }

    /// `order_energy_cost` of the unit's order.
    fn order_energy_cost(&self, unit: Slot) -> u16 {
        self.energy_cost_of(self.units[unit].order.0)
    }

    /// `order_energy_cost`: the order's tech's energy, 0 for no tech.
    pub(crate) fn energy_cost_of(&self, order: u8) -> u16 {
        let tech = orders::TECH[usize::from(order)];
        if tech >= 0x2c {
            0
        } else {
            self.tech_energy(usize::from(tech)) << 8
        }
    }

    /// The caster sees its target and is within the weapon's range: the target unit box to box
    /// with the moving lead, or the order target position from the exact position with the
    /// stopping distance always added.
    fn spell_in_range(&self, unit: Slot, w: u8) -> bool {
        let u = &self.units[unit];
        let t = u.order_target.unit;
        let range = self.attack_range(unit, w);
        if t.is_some() {
            return self.can_see(unit, t) && self.target_in_range(unit, range, t);
        }
        let p = u.order_target.pos;
        let Some(i) = self.world.tile_at(i32::from(p.x), i32::from(p.y)) else {
            return false;
        };
        if self.world.tile_flag(i) & (1 << u.player) != 0 {
            return false;
        }
        let stop = crate::movement::stopping_distance(&u.flingy) >> 8;
        position_in_range(u.flingy.exact_position, p, range as i32 + stop)
    }

    /// `unit_can_fire_weapon(unit, w)`: not mid-attack, within range box to box or
    /// box to point (no lead), path settled, and facing within the attack angle; a facing
    /// failure sets the order wait to 0.
    fn can_fire_spell(&mut self, unit: Slot, w: u8) -> bool {
        if self.units[unit].flingy.flags & fl::NO_WALK_ANIM_OR_ATTACKING != 0
            || !self.weapon_reaches(unit, w)
            || self.units[unit].pathing_flags & PATH_UNSETTLED != 0
        {
            return false;
        }
        let f = &self.units[unit].flingy;
        if f.facing_target != f.position {
            let pos = self.unit_pos(unit);
            let dir = xy_direction(
                i32::from(f.facing_target.x) - i32::from(pos.x),
                i32::from(f.facing_target.y) - i32::from(pos.y),
            );
            if circular_distance(f.facing, dir) > weapons::ATTACK_ANGLE[usize::from(w)] {
                self.units[unit].order_wait.0 = 0;
                return false;
            }
        }
        true
    }
}
