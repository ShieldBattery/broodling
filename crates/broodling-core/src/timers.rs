//! `step_unit_timers` (`unit-timers.md` 3.2): countdowns, regeneration, the
//! status tick and the death timer, in the game's order.

use crate::events::DamageCause;
use crate::game::Game;
use crate::list::Slot;
use crate::orders::id as order;
use crate::sprite::sprite_flags;
use crate::unit::{Unit, max_energy, status};
use broodling_rules::OrderId;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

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

/// What `step_unit_timers` reads from a unit's type beyond the countdowns, one bit each.
pub(crate) mod class {
    pub const SHIELDS: u8 = 0x1;
    /// Zergling and Devouring One (step 3).
    pub const ZERGLING: u8 = 0x2;
    pub const REGENERATES: u8 = 0x4;
    pub const SPELLCASTER: u8 = 0x8;
    /// `unit_race` 1: the Terran group flag, without Zerg or Protoss (step 11).
    pub const TERRAN: u8 = 0x10;
    pub const FLYING_BUILDING: u8 = 0x20;
}

/// [`class`] per unit type, from units.dat.
pub(crate) static TIMER_CLASS: [u8; units::COUNT] = {
    let mut out = [0; units::COUNT];
    let mut i = 0;
    while i < units::COUNT {
        let rf = units::SPECIAL_ABILITY_FLAGS[i];
        let mut c = 0;
        if units::SHIELD_ENABLED[i] != 0 {
            c |= class::SHIELDS;
        }
        if i == 0x25 || i == 0x36 {
            c |= class::ZERGLING;
        }
        if rf & special_ability::REGENERATES_HP != 0 {
            c |= class::REGENERATES;
        }
        if rf & special_ability::SPELLCASTER != 0 {
            c |= class::SPELLCASTER;
        }
        if units::STAR_EDIT_GROUP_FLAGS[i] & TERRAN != 0 {
            c |= class::TERRAN;
        }
        if rf & special_ability::FLYING_BUILDING != 0 {
            c |= class::FLYING_BUILDING;
        }
        out[i] = c;
        i += 1;
    }
    out
};

/// Whether every status tick row would find its timer at 0, so that the tick changes nothing.
/// The acid spore row also finds nothing only with the count and all nine timers at 0.
#[inline(always)]
pub(crate) fn status_idle(u: &Unit) -> bool {
    let e = &u.effects;
    let w0 = u64::from_ne_bytes([
        e.matrix,
        e.lockdown,
        e.irradiate,
        e.stasis,
        e.plague,
        e.storm,
        e.maelstrom,
        e.acid_spore_count,
    ]);
    let w1 = u64::from_ne_bytes([
        e.acid_spores[0],
        e.acid_spores[1],
        e.acid_spores[2],
        e.acid_spores[3],
        e.acid_spores[4],
        e.acid_spores[5],
        e.acid_spores[6],
        e.acid_spores[7],
    ]);
    let tail = u64::from(e.acid_spores[8] | u.stim_timer | u.ensnare_timer);
    (w0 | w1 | tail) == 0
}

impl Game {
    /// `step_unit_timers` for one unit. The type's [`class`] decides which of the steps after
    /// the countdowns can do anything; the rare ones run out of line.
    pub(crate) fn step_unit_timers(&mut self, unit: Slot) {
        let ui = unit.index();
        let rules = self.rules_overrides.as_deref();
        let u = &mut self.units.records[ui];
        let id = u.unit_id.index();
        let class = TIMER_CLASS[id];
        u.order_timer.0 = countdown(u.order_timer.0);
        // Weapon cooldowns are almost always all 0 between attacks.
        if (u.cooldowns[0] | u.cooldowns[1] | u.cooldowns[2]) != 0 {
            u.cooldowns[0] = countdown(u.cooldowns[0]);
            u.cooldowns[1] = countdown(u.cooldowns[1]);
            u.cooldowns[2] = countdown(u.cooldowns[2]);
        }
        if class & class::SHIELDS != 0 {
            let max = i32::from(match rules {
                Some(o) => o.unit_shields[id],
                None => units::SHIELD_AMOUNT[id],
            }) << 8;
            if u.shields != max {
                u.shields = regenerate_shields(u.shields, max);
            }
        }
        if class & class::ZERGLING != 0 && u.cooldowns[0] == 0 {
            u.order_wait.0 = 0;
        }
        u.effects.being_healed = 0;
        let flags = u.status_flags;
        if flags & status::COMPLETED == 0 {
            let sprite = u.flingy.sprite;
            if sprite.is_none() || self.sprites[sprite].flags & sprite_flags::HIDDEN == 0 {
                let u = &mut self.units.records[ui];
                let cycle = u.effects.cycle.0.wrapping_add(1);
                if cycle >= 8 {
                    u.effects.cycle.0 = 0;
                    if !status_idle(u) {
                        self.status_tick(unit);
                    }
                } else {
                    u.effects.cycle.0 = cycle;
                }
            }
            return;
        }
        let cycle = u.effects.cycle.0.wrapping_add(1);
        // The tick's rows each do nothing at a timer of 0.
        if cycle >= 8 {
            u.effects.cycle.0 = 0;
            if !status_idle(u) {
                self.status_tick(unit);
            }
        } else {
            u.effects.cycle.0 = cycle;
        }
        if class & (class::REGENERATES | class::SPELLCASTER) != 0 {
            if class & class::REGENERATES != 0 {
                let hp = self.units.records[ui].flingy.hp;
                let max_hp = match self.rules_overrides.as_deref() {
                    Some(o) => o.unit_hit_points[id],
                    None => units::HIT_POINTS[id],
                };
                if hp > 0 && hp != max_hp {
                    self.add_hitpoints(unit, 4);
                }
            }
            if class & class::SPELLCASTER != 0
                && self.units.records[ui].status_flags & status::HALLUCINATION == 0
            {
                self.step_energy(unit);
            }
        }
        let u = &mut self.units.records[ui];
        u.move_target_update_timer.0 = countdown(u.move_target_update_timer.0);
        if u.death_timer != 0 && self.step_death_timer(unit) {
            return;
        }
        if class & class::TERRAN != 0 {
            let u = &self.units.records[ui];
            if u.status_flags & status::GROUNDED_BUILDING != 0
                || class & class::FLYING_BUILDING != 0
            {
                // A building at a positive maximum never burns; at -255 to 0 it can.
                let max = match self.rules_overrides.as_deref() {
                    Some(o) => o.unit_hit_points[id],
                    None => units::HIT_POINTS[id],
                };
                if u.flingy.hp != max || max <= 0 {
                    self.burn(unit, id);
                } else {
                    debug_assert!(!burns(u.flingy.hp, max));
                }
            }
        }
    }

    /// Step 10, the death timer being nonzero: decrement it, and kill the unit if it read 1.
    /// True if the unit was killed.
    #[inline(never)]
    fn step_death_timer(&mut self, unit: Slot) -> bool {
        let u = &mut self.units[unit];
        let read = u.death_timer;
        u.death_timer -= 1;
        if read == 1 {
            self.kill_unit(unit);
            return true;
        }
        false
    }

    /// Step 11 for a Terran building: burn at a third of its hit points or below.
    #[inline(never)]
    fn burn(&mut self, unit: Slot, id: usize) {
        let u = &self.units[unit];
        if burns(u.flingy.hp, self.unit_hit_points(id)) {
            let player = u.last_attacking_player;
            self.damage_unit(unit, 20, Slot::NONE, player, true, DamageCause::Burning);
        }
    }

    /// Whether the unit's sprite is hidden (`unit_is_hidden`, sprite flag 0x20).
    pub(crate) fn unit_hidden(&self, unit: Slot) -> bool {
        let s = self.units[unit].flingy.sprite;
        s.is_some() && self.sprites[s].flags & sprite_flags::HIDDEN != 0
    }

    /// Step 8: energy for a completed spellcaster that is not a hallucination.
    #[inline(never)]
    fn step_energy(&mut self, unit: Slot) {
        let u = &self.units[unit];
        let cap = if u.unit_id.0 == 0x3f && u.order.0 == 0x6a && u.order_state == 0 {
            0x3200
        } else {
            max_energy(u.unit_id, |up| self.players.upgrade_level(u.player, up))
        };
        let cost = cloak_upkeep(u.unit_id.0);
        let lacks = self.lacks_energy(unit, cost);
        let u = &mut self.units[unit];
        if u.status_flags & status::INVISIBILITY == 0
            || u.status_flags & status::PASSIVELY_CLOAKED != 0
        {
            if u.energy != cap {
                u.energy = u.energy.saturating_add(8).min(cap);
            }
        } else if !lacks {
            self.spend_energy(unit, cost);
        } else if u.secondary_order == CLOAK {
            self.set_secondary_order(unit, order::NOTHING);
        }
    }

    /// `unit_shorten_death_timer`: set if unset or longer.
    pub(crate) fn shorten_death_timer(&mut self, unit: Slot, timer: u16) {
        self.wake_unit(unit);
        let u = &mut self.units[unit];
        if u.death_timer == 0 || timer < u.death_timer {
            u.death_timer = timer;
        }
    }

    /// `unit_add_hitpoints`: add and clamp to the rules maximum.
    pub(crate) fn add_hitpoints(&mut self, unit: Slot, n: i32) {
        let max = self.unit_hit_points(self.units[unit].unit_id.index());
        let u = &mut self.units[unit];
        u.flingy.hp = u.flingy.hp.wrapping_add(n).min(max);
        if self.units[unit].status_flags & status::COMPLETED != 0 {
            self.update_strength(unit);
        }
        self.update_flames(unit);
    }

    /// `step_unit_status_effect_timers` (`unit-timers.md` 3.3).
    #[inline(never)]
    fn status_tick(&mut self, unit: Slot) {
        self.stasis_tick(unit);
        let u = &mut self.units[unit];
        if u.stim_timer != 0 {
            u.stim_timer -= 1;
            if u.stim_timer == 0 {
                self.update_unit_speed(unit);
            }
        }
        let u = &mut self.units[unit];
        if u.ensnare_timer != 0 {
            u.ensnare_timer -= 1;
            if u.ensnare_timer == 0 {
                self.expire_ensnare(unit);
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
        self.lockdown_tick(unit);
        self.maelstrom_tick(unit);
        self.plague_tick(unit);
        let e = &mut self.units[unit].effects;
        e.storm = e.storm.saturating_sub(1);
        self.acid_spore_tick(unit);
    }

    /// `kill_unit` (orders spec 1.6.1): clear the queue, order flag 1, issue Die at
    /// the current order target's position, activate it.
    pub(crate) fn kill_unit(&mut self, unit: Slot) {
        self.drop_powerup(unit);
        self.clear_order_queue(unit);
        self.units[unit].order_flags |= 1;
        let target = crate::flingy::Target {
            pos: self.units[unit].order_target.pos,
            unit: Slot::NONE,
        };
        self.prepare_issue_order(unit, order::DIE, target, crate::orders::NO_FOW, true);
        self.do_next_queued_order(unit);
        self.ai_remove_unit(unit, true);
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

    /// A map can give a type hit points from -255 to 0 (in 256ths), where a building at its
    /// maximum still burns: at -1 the burn's damage kills a Supply Depot at once.
    #[test]
    fn a_terran_building_at_a_burning_maximum_burns() {
        const SUPPLY_DEPOT: u16 = 0x6d;
        for m in (-0x2_0000..0x2_0000).chain((0..=i32::MAX - 0xff).step_by(0x1_0001)) {
            assert_eq!(burns(m, m), (-255..=0).contains(&m), "{m}");
        }
        let mut g = crate::testkit::game();
        let mut o = crate::rules_overrides::RulesOverrides::baked();
        o.unit_hit_points[usize::from(SUPPLY_DEPOT)] = -1;
        g.rules_overrides = Some(Box::new(o));
        let depot = g
            .create_unit(broodling_rules::UnitId(SUPPLY_DEPOT), 800, 800, 0)
            .expect("created");
        assert!(g.finish_unit(depot), "placed");
        assert_eq!(g.units[depot].flingy.hp, -1);
        g.step_frame(&[]);
        assert_eq!(g.units[depot].order, order::DIE);
    }

    #[test]
    fn timer_classes_follow_units_dat() {
        use class::*;
        // Ghost, Zergling, Hydralisk, Zealot, Barracks, Mineral Field 1.
        assert_eq!(TIMER_CLASS[0x01], SPELLCASTER | TERRAN);
        assert_eq!(TIMER_CLASS[0x25], ZERGLING | REGENERATES);
        assert_eq!(TIMER_CLASS[0x26], REGENERATES);
        assert_eq!(TIMER_CLASS[0x41], SHIELDS);
        assert_eq!(TIMER_CLASS[0x6f], TERRAN | FLYING_BUILDING);
        assert_eq!(TIMER_CLASS[0xb0], 0);
    }

    #[test]
    fn cloak_costs() {
        assert_eq!(cloak_upkeep(0x01), 10);
        assert_eq!(cloak_upkeep(0x08), 13);
        assert_eq!(cloak_upkeep(0x07), 0);
    }
}
