//! `step_unit_timers` (`unit-timers.md` 3.2): countdowns, regeneration, the
//! status tick and the death timer, in the game's order.
//!
//! Status effects are applied only by spells, which do not exist yet, so every effect timer is 0
//! in a game this engine runs. Their countdowns are kept exactly; each expiry and each tick of
//! damage is a hook that marks the run inexact.

use crate::game::{Game, Inexact};
use crate::list::Slot;
use crate::orders::id as order;
use crate::sprite::sprite_flags;
use crate::unit::{Unit, max_energy, status};
use broodling_rules::OrderId;
use broodling_rules::generated::units;

/// units.dat special ability flags read here.
mod flag {
    pub const FLYING_BUILDING: u32 = 0x20;
    pub const REGENERATES: u32 = 0x80;
    pub const SPELLCASTER: u32 = 0x20_0000;
}

/// units.dat group flag: Terran.
const TERRAN: u8 = 0x2;
/// Secondary order Cloak.
const CLOAK: OrderId = OrderId(0x6d);

/// Decrement if not 0.
pub(crate) const fn countdown(v: u8) -> u8 {
    v.saturating_sub(1)
}

/// Shield regeneration (step 2): `min(shields + 7, max)` unless already at the maximum, signed.
pub(crate) const fn regenerate_shields(shields: i32, max: i32) -> i32 {
    if shields == max {
        shields
    } else if shields + 7 < max {
        shields + 7
    } else {
        max
    }
}

/// The burn test (step 11): displayed hit points at or below a third of the displayed maximum.
/// The division is signed 32-bit and the comparison unsigned.
pub(crate) fn burns(hp: i32, max_raw: i32) -> bool {
    let displayed = (hp + 0xff) >> 8;
    let mut max = max_raw >> 8;
    if max == 0 {
        max = if displayed != 0 { displayed } else { 1 };
    }
    (displayed.wrapping_mul(100).wrapping_div(max)) as u32 <= 33
}

/// `unit_cloak_upkeep_cost`.
pub(crate) const fn cloak_upkeep(unit: u16) -> u16 {
    match unit {
        0x01 | 0x10 | 0x33 | 0x63 | 0x64 | 0x68 => 10,
        0x08 | 0x15 => 13,
        _ => 0,
    }
}

impl Game {
    /// `step_unit_timers` for one unit.
    pub(crate) fn step_unit_timers(&mut self, unit: Slot) {
        let hidden = self.unit_hidden(unit);
        let u = &mut self.units[unit];
        let id = u.unit_id.index();
        u.order_timer = countdown(u.order_timer);
        for c in &mut u.cooldowns {
            *c = countdown(*c);
        }
        if units::SHIELD_ENABLED[id] != 0 {
            let max = i32::from(units::SHIELD_AMOUNT[id]) << 8;
            u.shields = regenerate_shields(u.shields, max);
        }
        if matches!(u.unit_id.0, 0x25 | 0x36) && u.cooldowns[0] == 0 {
            u.order_wait = 0;
        }
        u.effects.being_healed = 0;
        let completed = u.status_flags & status::COMPLETED != 0;
        if completed || !hidden {
            u.effects.cycle = u.effects.cycle.wrapping_add(1);
            if u.effects.cycle >= 8 {
                u.effects.cycle = 0;
                self.status_tick(unit);
            }
        }
        if !completed {
            return;
        }
        let rf = units::SPECIAL_ABILITY_FLAGS[id];
        let u = &self.units[unit];
        if rf & flag::REGENERATES != 0 && u.flingy.hp > 0 && u.flingy.hp != units::HIT_POINTS[id] {
            self.add_hitpoints(unit, 4);
        }
        if rf & flag::SPELLCASTER != 0 && self.units[unit].status_flags & status::HALLUCINATION == 0
        {
            self.step_energy(unit);
        }
        let u = &mut self.units[unit];
        u.move_target_update_timer = countdown(u.move_target_update_timer);
        if u.death_timer != 0 {
            let read = u.death_timer;
            u.death_timer -= 1;
            if read == 1 {
                self.kill_unit(unit);
                return;
            }
        }
        let u = &self.units[unit];
        let terran = units::STAR_EDIT_GROUP_FLAGS[id] & TERRAN != 0;
        let building =
            u.status_flags & status::GROUNDED_BUILDING != 0 || rf & flag::FLYING_BUILDING != 0;
        if terran && building && burns(u.flingy.hp, units::HIT_POINTS[id]) {
            let player = u.last_attacking_player;
            self.damage_unit(unit, 20, Slot::NONE, player, true);
        }
    }

    /// Whether the unit's sprite is hidden (`unit_is_hidden`, sprite flag 0x20).
    pub(crate) fn unit_hidden(&self, unit: Slot) -> bool {
        let s = self.units[unit].flingy.sprite;
        s.is_some() && self.sprites[s].flags & sprite_flags::HIDDEN != 0
    }

    /// Step 8: energy for a completed spellcaster that is not a hallucination.
    fn step_energy(&mut self, unit: Slot) {
        let u = &self.units[unit];
        let cap = if u.unit_id.0 == 0x3f && u.order.0 == 0x6a && u.order_state == 0 {
            0x3200
        } else {
            max_energy(u.unit_id, |up| self.players.upgrade_level(u.player, up))
        };
        let cost = cloak_upkeep(u.unit_id.0);
        let u = &mut self.units[unit];
        if u.status_flags & status::INVISIBILITY == 0
            || u.status_flags & status::PASSIVELY_CLOAKED != 0
        {
            if u.energy != cap {
                u.energy = u.energy.saturating_add(8).min(cap);
            }
        } else if u.energy >= cost {
            u.energy -= cost;
        } else if u.secondary_order == CLOAK {
            self.set_secondary_order(unit, order::NOTHING);
        }
    }

    /// `unit_shorten_death_timer`: set if unset or longer.
    pub(crate) fn shorten_death_timer(&mut self, unit: Slot, timer: u16) {
        let u = &mut self.units[unit];
        if u.death_timer == 0 || timer < u.death_timer {
            u.death_timer = timer;
        }
    }

    /// `unit_add_hitpoints`: add and clamp to the rules maximum.
    pub(crate) fn add_hitpoints(&mut self, unit: Slot, n: i32) {
        let u = &mut self.units[unit];
        let max = units::HIT_POINTS[u.unit_id.index()];
        u.flingy.hp = u.flingy.hp.wrapping_add(n).min(max);
        if self.units[unit].status_flags & status::COMPLETED != 0 {
            self.update_strength(unit);
        }
        self.update_flames(unit);
    }

    /// `step_unit_status_effect_timers` (`unit-timers.md` 3.3). Stim, the matrix,
    /// irradiate and storm are built; every other expiry and damage tick is a hook.
    fn status_tick(&mut self, unit: Slot) {
        let u = &mut self.units[unit];
        let e = &u.effects;
        // Stasis comes first in the game's order and is not built; any other unbuilt effect is
        // reported once the built ones have ticked, which they do not depend on.
        let unbuilt = e.stasis != 0
            || u.ensnare_timer != 0
            || e.lockdown != 0
            || e.maelstrom != 0
            || e.plague != 0
            || e.acid_spores.iter().any(|&s| s != 0);
        if u.stim_timer != 0 {
            u.stim_timer -= 1;
            if u.stim_timer == 0 {
                self.update_unit_speed(unit);
            }
        }
        let e = &mut self.units[unit].effects;
        if e.matrix != 0 {
            e.matrix -= 1;
            if e.matrix == 0 {
                // Absorbing everything left ends the matrix without a flash.
                let left = u32::from(e.matrix_absorb);
                self.damage_defensive_matrix(unit, left);
            }
        }
        self.irradiate_tick(unit);
        let e = &mut self.units[unit].effects;
        e.storm = e.storm.saturating_sub(1);
        if unbuilt {
            // later: stasis, ensnare, lockdown, maelstrom, plague and acid
            // spores (`unit-timers.md` 3.3 to 3.5).
            self.mark_inexact(Inexact::Unsupported("status effect ticks and expiry"));
        }
    }

    /// `kill_unit` (orders spec 1.6.1): clear the queue, order flag 1, issue Die at
    /// the current order target's position, activate it.
    pub(crate) fn kill_unit(&mut self, unit: Slot) {
        if self.units[unit].worker.powerup.is_some() {
            self.mark_inexact(Inexact::Unsupported("dropping a carried powerup"));
        }
        self.clear_order_queue(unit);
        self.units[unit].order_flags |= 1;
        let target = crate::flingy::Target {
            pos: self.units[unit].order_target.pos,
            unit: Slot::NONE,
        };
        self.prepare_issue_order(unit, order::DIE, target, crate::orders::NO_FOW, true);
        self.do_next_queued_order(unit);
    }

    /// `kill_unit_without_death_animation`: order flag 4, then `kill_unit`; the
    /// Die order hides and destroys the unit (`orders.md` 1.6.1).
    pub(crate) fn kill_without_death_animation(&mut self, unit: Slot) {
        self.units[unit].order_flags |= crate::death::NO_DEATH_ANIMATION;
        self.kill_unit(unit);
    }
}

/// Whether a unit is disabled (`unit_is_disabled`): flag 0x400 or a lockdown,
/// stasis or maelstrom timer.
pub(crate) const fn is_disabled(u: &Unit) -> bool {
    u.status_flags & status::DISABLED != 0
        || u.effects.lockdown != 0
        || u.effects.stasis != 0
        || u.effects.maelstrom != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countdowns_stop_at_zero() {
        assert_eq!(countdown(0), 0);
        assert_eq!(countdown(1), 0);
        assert_eq!(countdown(15), 14);
    }

    #[test]
    fn shields_regenerate_by_seven_to_the_maximum() {
        assert_eq!(regenerate_shields(100, 200), 107);
        assert_eq!(regenerate_shields(195, 200), 200);
        assert_eq!(regenerate_shields(200, 200), 200);
        // Above the maximum (signed compare) drops to it.
        assert_eq!(regenerate_shields(300, 200), 200);
    }

    #[test]
    fn burning_starts_at_a_third() {
        // Command Center, 1500 hp: 495 displayed is 33%, 496 is 33.06% -> 33 (truncating).
        let max = 1500 << 8;
        assert!(burns(495 << 8, max));
        assert!(burns(509 << 8, max));
        assert!(!burns(510 << 8, max));
        assert!(!burns(1500 << 8, max));
    }

    #[test]
    fn cloak_costs() {
        assert_eq!(cloak_upkeep(0x01), 10);
        assert_eq!(cloak_upkeep(0x08), 13);
        assert_eq!(cloak_upkeep(0x07), 0);
    }
}
