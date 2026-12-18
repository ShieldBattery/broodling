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
use broodling_rules::special_ability;

/// The weapon id meaning none.
const NO_WEAPON: u8 = 0x82;
/// Larva, Zerg Egg, Cocoon, Lurker Egg: no strength.
const NO_STRENGTH: [u16; 4] = [0x23, 0x24, 0x3b, 0x61];
const BUNKER: u16 = 0x7d;

const fn isqrt_u128(n: u128) -> u128 {
    if n < 2 {
        return n;
    }
    let mut x = 1u128 << ((128 - n.leading_zeros()).div_ceil(2));
    loop {
        let next = (x + n / x) >> 1;
        if next >= x {
            return x;
        }
        x = next;
    }
}

const fn const_weapon_strength(id: usize, w: u8) -> u32 {
    let shields = if units::SHIELD_ENABLED[id] != 0 {
        units::SHIELD_AMOUNT[id] as u32
    } else {
        0
    };
    let health = ((units::HIT_POINTS[id] >> 8) as u32).wrapping_add(shields);
    if health == 0 {
        return 0;
    }
    let wi = w as usize;
    let raw_cd = weapons::WEAPON_COOLDOWN[wi] as u32;
    let cooldown = if raw_cd == 0 { 1 } else { raw_cd };
    let damage = weapons::DAMAGE_AMOUNT[wi] as u32;
    let count = weapons::PROJECTILE_COUNT[wi] as u32;
    let reach = (weapons::MAXIMUM_RANGE[wi] / cooldown)
        .wrapping_mul(count)
        .wrapping_mul(damage);
    let rate = ((count.wrapping_mul(damage) << 11) as i32).wrapping_div(cooldown as i32) as u32;
    let x = reach.wrapping_add(rate.wrapping_mul(health) >> 8) as u128;
    (isqrt_u128(x * 758 * 758) / 100) as u32
}

const fn const_type_strength(id: u16) -> [u32; 2] {
    if id == 0x23 || id == 0x24 || id == 0x3b || id == 0x61 {
        return [0, 0];
    }
    let attacker = match id {
        0x48 | 0x52 => 0x49,
        0x51 | 0x53 => 0x55,
        _ => match units::SUB_UNIT_1[id as usize] {
            228 => id,
            sub => sub,
        },
    };
    let aw = units::AIR_WEAPON[attacker as usize];
    let gw = units::GROUND_WEAPON[attacker as usize];
    let air = if aw == NO_WEAPON {
        1
    } else {
        adjust(id, const_weapon_strength(id as usize, aw))
    };
    let ground = if gw == NO_WEAPON {
        1
    } else {
        adjust(id, const_weapon_strength(id as usize, gw))
    };
    [
        if air == 1 && ground > air { 0 } else { air },
        if ground == 1 && air > ground {
            0
        } else {
            ground
        },
    ]
}

/// Precomputed `[air, ground]` base strength per unit type (built at compile time from the stock
/// dat tables, matching `resolve_built_unit_id`).
static TYPE_STRENGTH: [[u32; 2]; units::COUNT] = {
    let mut out = [[0; 2]; units::COUNT];
    let mut id = 0;
    while id < units::COUNT {
        out[id] = const_type_strength(id as u16);
        id += 1;
    }
    out
};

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

/// An unnamed function: the per-type adjustment of a weapon strength.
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

/// Compute the type table entry for `row` (0 air, 1 ground) from the stock dat tables.
fn compute_type_strength(id: u16, row: usize) -> u32 {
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

/// The type table entry for `row` (0 air, 1 ground), as `resolve_built_unit_id` fills it.
#[inline]
pub(crate) fn type_strength(id: u16, row: usize) -> u32 {
    let i = usize::from(id);
    if i < units::COUNT {
        TYPE_STRENGTH[i][row]
    } else {
        compute_type_strength(id, row)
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
    if units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()] & special_ability::SPELLCASTER != 0
        && !hallucination
    {
        base = base.wrapping_add(u32::from(u.energy >> 8) >> 1);
    }
    let divisor = if max == 0 { 1 } else { max };
    current_health(u).wrapping_mul(base) / divisor
}

impl Game {
    /// `unit_update_strength`.
    pub(crate) fn update_strength(&mut self, unit: crate::list::Slot) {
        let u = &self.units[unit];
        let id = u.unit_id.0;
        if NO_STRENGTH.contains(&id) {
            self.units[unit].strength = (0, 0);
            return;
        }
        let used = if id == BUNKER {
            self.transport_used_space(unit)
        } else {
            0
        };
        let u = &self.units[unit];
        let hallucination = u.status_flags & status::HALLUCINATION != 0;
        let max = max_health(self, u);
        let cur = current_health(u);
        if hallucination && (cur as i32) < (max as i32) {
            self.units[unit].strength = (0, 0);
            return;
        }
        let [mut air, mut ground] = if id == BUNKER {
            let marine = TYPE_STRENGTH[0];
            [used.wrapping_mul(marine[0]), used.wrapping_mul(marine[1])]
        } else {
            TYPE_STRENGTH[u.unit_id.index()]
        };
        if units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()] & special_ability::SPELLCASTER != 0
            && !hallucination
        {
            let bonus = u32::from(u.energy >> 8) >> 1;
            air = air.wrapping_add(bonus);
            ground = ground.wrapping_add(bonus);
        }
        let divisor = if max == 0 { 1 } else { max };
        let strength = (
            if air == 0 {
                0
            } else {
                (cur.wrapping_mul(air) / divisor) as u16
            },
            if ground == 0 {
                0
            } else {
                (cur.wrapping_mul(ground) / divisor) as u16
            },
        );
        debug_assert_eq!(
            strength,
            (
                unit_strength(self, u, 0, used),
                unit_strength(self, u, 1, used)
            )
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
        // A completed SCV reads air 0, ground 23.
        assert_eq!((type_strength(7, 0), type_strength(7, 1)), (0, 23));
        // No weapon on either side: 1 and 1.
        assert_eq!((type_strength(0xb0, 0), type_strength(0xb0, 1)), (1, 1));
        assert_eq!(type_strength(0x23, 1), 0);
    }

    #[test]
    fn type_table_matches_on_demand_for_every_unit_type() {
        for id in 0..units::COUNT {
            for row in 0..2 {
                assert_eq!(
                    type_strength(id as u16, row),
                    compute_type_strength(id as u16, row),
                    "id={id} row={row}"
                );
            }
        }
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
