//! A unit's air and ground strength (unit +0x1D0, +0x1D2): the computer AI's measure of what a
//! unit is worth in a fight. Nothing in a human game reads them, but they are synced unit state.
//!
//! `unit_update_strength` stores `unit_calculate_strength(unit, row)`
//! for row 0 (air) and row 1 (ground). The per-type base is the table `resolve_built_unit_id`
//! builds once at load from units.dat and weapons.dat; it is computed here on
//! demand instead. The table is built before the map's sections load (`init_game_map` calls it
//! right after `init_units`), so it reads the dat files as shipped, never a map's `UNIx`
//! overrides; a unit's own maximum hit points and shields do read them.

use super::{Unit, status};
use crate::game::Game;
use broodling_rules::generated::{units, weapons};

/// units.dat special ability flag: spellcaster.
const SPELLCASTER: u32 = 0x20_0000;
/// The weapon id meaning none.
const NO_WEAPON: u8 = 0x82;
/// Larva, Zerg Egg, Cocoon, Lurker Egg: no strength.
const NO_STRENGTH: [u16; 4] = [0x23, 0x24, 0x3b, 0x61];
const BUNKER: u16 = 0x7d;

/// `compute_unit_weapon_strength(type, weapon)`: `trunc(sqrt(x) * 758 / 100)` in
/// doubles, with `x` from the weapon's range, cooldown, damage and projectile count and the
/// type's hit points and shields, all in 32-bit integer arithmetic, from the dat files as shipped.
fn weapon_strength(id: usize, w: u8) -> u32 {
    let shields = if units::SHIELD_ENABLED[id] != 0 {
        u32::from(units::SHIELD_AMOUNT[id])
    } else {
        0
    };
    let health = ((units::HIT_POINTS[id] >> 8) as u32).wrapping_add(shields);
    if health == 0 {
        return 0;
    }
    let wi = usize::from(w);
    // A zero cooldown has no defined result; no stock weapon has one.
    let cooldown = u32::from(weapons::WEAPON_COOLDOWN[wi]).max(1);
    let damage = u32::from(weapons::DAMAGE_AMOUNT[wi]);
    let count = u32::from(weapons::PROJECTILE_COUNT[wi]);
    let reach = (weapons::MAXIMUM_RANGE[wi] / cooldown)
        .wrapping_mul(count)
        .wrapping_mul(damage);
    let rate = ((count.wrapping_mul(damage) << 11) as i32).wrapping_div(cooldown as i32) as u32;
    let x = reach.wrapping_add(rate.wrapping_mul(health) >> 8);
    (f64::from(x).sqrt() * 758.0 / 100.0) as i64 as u32
}

/// an unnamed function: the per-type adjustment of a weapon strength.
const fn adjust(id: u16, s: u32) -> u32 {
    match id {
        0x07 | 0x29 | 0x40 => s >> 2,
        0x0d | 0x49 | 0x55 => 0,
        0x20 | 0x2b | 0x41 => s.wrapping_mul(2),
        0x2f | 0x32 => s >> 4,
        0x53 => s / 10,
        _ => s,
    }
}

/// The type table entry for `row` (0 air, 1 ground), as `resolve_built_unit_id` fills it.
pub(crate) fn type_strength(id: u16, row: usize) -> u32 {
    if NO_STRENGTH.contains(&id) {
        return 0;
    }
    let attacker = match id {
        0x48 | 0x52 => 0x49,
        0x51 | 0x53 => 0x55,
        _ => match units::SUB_UNIT_1[usize::from(id)] {
            228 => id,
            sub => sub,
        },
    };
    let side = |w: u8| {
        if w == NO_WEAPON {
            1
        } else {
            adjust(id, weapon_strength(usize::from(id), w))
        }
    };
    let air = side(units::AIR_WEAPON[usize::from(attacker)]);
    let ground = side(units::GROUND_WEAPON[usize::from(attacker)]);
    if row == 0 {
        if air == 1 && ground > air { 0 } else { air }
    } else if ground == 1 && air > ground {
        0
    } else {
        ground
    }
}

/// `unit_hitpoints_displayed`: whole hit points, rounded up.
pub(crate) const fn hp_displayed(u: &Unit) -> u32 {
    (u.flingy.hp.wrapping_add(0xff) >> 8) as u32
}

/// `unit_max_hitpoints_displayed`: the type's whole hit points, or the current
/// ones when that is 0, at least 1.
pub(crate) fn max_hp_displayed(g: &Game, u: &Unit) -> u32 {
    let m = (g.unit_hit_points(u.unit_id.index()) >> 8) as u32;
    if m != 0 { m } else { hp_displayed(u).max(1) }
}

fn max_shields(g: &Game, u: &Unit) -> u32 {
    let i = u.unit_id.index();
    if units::SHIELD_ENABLED[i] != 0 {
        u32::from(g.unit_shields(i))
    } else {
        0
    }
}

/// `unit_max_health`: the displayed maximum hit points plus the type's shields.
pub(crate) fn max_health(g: &Game, u: &Unit) -> u32 {
    max_hp_displayed(g, u).wrapping_add(max_shields(g, u))
}

/// `unit_current_health`: displayed hit points plus whole shields.
pub(crate) fn current_health(u: &Unit) -> u32 {
    let shields = if units::SHIELD_ENABLED[u.unit_id.index()] != 0 {
        (u.shields >> 8) as u32
    } else {
        0
    };
    hp_displayed(u).wrapping_add(shields)
}

/// `unit_calculate_strength(unit, row)`, as the unit stores it (`u16`).
/// `used_space` is a Bunker's `transport_used_space`.
pub(crate) fn unit_strength(g: &Game, u: &Unit, row: usize, used_space: u32) -> u16 {
    strength_wide(g, u, row, used_space) as u16
}

/// `unit_calculate_strength(unit, row)` at its full `u32` width, as the AI's
/// region recount sums it.
pub(crate) fn strength_wide(g: &Game, u: &Unit, row: usize, used_space: u32) -> u32 {
    let id = u.unit_id.0;
    if NO_STRENGTH.contains(&id) {
        return 0;
    }
    let hallucination = u.status_flags & status::HALLUCINATION != 0;
    let max = max_health(g, u);
    if hallucination && (current_health(u) as i32) < (max as i32) {
        return 0;
    }
    let mut base = if id == BUNKER {
        used_space.wrapping_mul(type_strength(0, row))
    } else {
        type_strength(id, row)
    };
    if units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()] & SPELLCASTER != 0 && !hallucination {
        base = base.wrapping_add(u32::from(u.energy >> 8) >> 1);
    }
    let divisor = if max == 0 { 1 } else { max };
    current_health(u).wrapping_mul(base) / divisor
}

impl Game {
    /// `unit_update_strength`.
    pub(crate) fn update_strength(&mut self, unit: crate::list::Slot) {
        let used = if self.units[unit].unit_id.0 == BUNKER {
            self.transport_used_space(unit)
        } else {
            0
        };
        let u = &self.units[unit];
        let strength = (
            unit_strength(self, u, 0, used),
            unit_strength(self, u, 1, used),
        );
        self.units[unit].strength = strength;
    }

    /// `transport_used_space`: the space required by each of the eight passenger
    /// slots that resolves.
    pub(crate) fn transport_used_space(&self, t: crate::list::Slot) -> u32 {
        (0..8)
            .map(|i| self.passenger(t, i))
            .filter(|p| p.is_some())
            .map(|p| u32::from(units::SPACE_REQUIRED[self.units[p].unit_id.index()]))
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use broodling_rules::UnitId;

    #[test]
    fn type_table_follows_the_witnesses() {
        // Pole Star frame 2206: a completed SCV reads air 0, ground 23.
        assert_eq!((type_strength(7, 0), type_strength(7, 1)), (0, 23));
        // No weapon on either side: 1 and 1.
        assert_eq!((type_strength(0xb0, 0), type_strength(0xb0, 1)), (1, 1));
        assert_eq!(type_strength(0x23, 1), 0);
    }

    #[test]
    fn a_full_scv_has_its_type_strength() {
        let mut u = Unit {
            unit_id: UnitId(7),
            ..Unit::default()
        };
        u.flingy.hp = units::HIT_POINTS[7];
        let g = crate::testkit::game();
        assert_eq!(unit_strength(&g, &u, 1, 0), 23);
        u.flingy.hp = units::HIT_POINTS[7] / 2;
        assert_eq!(unit_strength(&g, &u, 1, 0), 11);
    }
}
