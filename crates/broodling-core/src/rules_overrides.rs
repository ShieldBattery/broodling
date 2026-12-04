//! Rules data a map overwrites for its game.
//!
//! A Use Map Settings map's `UNIx`, `UPGx` and `TECx` sections replace fields of the global dat
//! tables for the one game (`docs/spec/map-init.md`). The baked tables stay shared; a game whose
//! map overwrites them carries a full copy of the overwritable fields, and every read of those
//! fields goes through the accessors here, except the computer AI's strength table, which the
//! game builds before the map's sections load. A game without one reads the baked tables.

use crate::game::Game;
use broodling_rules::generated::{techdata, units, upgrades, weapons};

/// The rules fields a Use Map Settings map may overwrite for its game (map-init: the `UNIx`,
/// `UPGx` and `TECx` sections), each a full copy starting from the baked tables.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RulesOverrides {
    pub unit_hit_points: [i32; units::COUNT],
    pub unit_shields: [u16; units::COUNT],
    pub unit_armor: [u8; units::COUNT],
    pub unit_build_time: [u16; units::COUNT],
    pub unit_minerals: [u16; units::COUNT],
    pub unit_gas: [u16; units::COUNT],
    pub weapon_damage: [u16; weapons::COUNT],
    pub weapon_bonus: [u16; weapons::COUNT],
    pub upgrade_mineral_base: [u16; upgrades::COUNT],
    pub upgrade_mineral_factor: [u16; upgrades::COUNT],
    pub upgrade_gas_base: [u16; upgrades::COUNT],
    pub upgrade_gas_factor: [u16; upgrades::COUNT],
    pub upgrade_time_base: [u16; upgrades::COUNT],
    pub upgrade_time_factor: [u16; upgrades::COUNT],
    pub tech_minerals: [u16; techdata::COUNT],
    pub tech_gas: [u16; techdata::COUNT],
    pub tech_time: [u16; techdata::COUNT],
    pub tech_energy: [u16; techdata::COUNT],
}

impl RulesOverrides {
    /// The baked tables' values, for a map's sections to overwrite.
    pub fn baked() -> Self {
        Self {
            unit_hit_points: units::HIT_POINTS,
            unit_shields: units::SHIELD_AMOUNT,
            unit_armor: units::ARMOR,
            unit_build_time: units::BUILD_TIME,
            unit_minerals: units::MINERAL_COST,
            unit_gas: units::VESPENE_COST,
            weapon_damage: weapons::DAMAGE_AMOUNT,
            weapon_bonus: weapons::DAMAGE_BONUS,
            upgrade_mineral_base: upgrades::MINERAL_COST_BASE,
            upgrade_mineral_factor: upgrades::MINERAL_COST_FACTOR,
            upgrade_gas_base: upgrades::GAS_COST_BASE,
            upgrade_gas_factor: upgrades::GAS_COST_FACTOR,
            upgrade_time_base: upgrades::RESEARCH_TIME_BASE,
            upgrade_time_factor: upgrades::RESEARCH_TIME_FACTOR,
            tech_minerals: techdata::MINERAL_COST,
            tech_gas: techdata::GAS_COST,
            tech_time: techdata::RESEARCH_TIME,
            tech_energy: techdata::ENERGY_COST,
        }
    }
}

/// One accessor per overwritable field: the game's copy when it has one, the baked table
/// otherwise. Each panics on an index out of range, as indexing the table does.
macro_rules! accessors {
    ($($(#[$doc:meta])* $name:ident: $ty:ty = $table:path;)*) => {
        impl Game {
            $(
                $(#[$doc])*
                #[inline]
                pub(crate) fn $name(&self, i: usize) -> $ty {
                    match &self.rules_overrides {
                        Some(o) => o.$name[i],
                        None => $table[i],
                    }
                }
            )*
        }
    };
}

accessors! {
    /// A unit type's maximum hit points, in 1/256ths.
    unit_hit_points: i32 = units::HIT_POINTS;
    /// A unit type's maximum shields, whole points.
    unit_shields: u16 = units::SHIELD_AMOUNT;
    unit_armor: u8 = units::ARMOR;
    unit_build_time: u16 = units::BUILD_TIME;
    unit_minerals: u16 = units::MINERAL_COST;
    unit_gas: u16 = units::VESPENE_COST;
    weapon_damage: u16 = weapons::DAMAGE_AMOUNT;
    /// A weapon's damage added per upgrade level.
    weapon_bonus: u16 = weapons::DAMAGE_BONUS;
    upgrade_mineral_base: u16 = upgrades::MINERAL_COST_BASE;
    upgrade_mineral_factor: u16 = upgrades::MINERAL_COST_FACTOR;
    upgrade_gas_base: u16 = upgrades::GAS_COST_BASE;
    upgrade_gas_factor: u16 = upgrades::GAS_COST_FACTOR;
    upgrade_time_base: u16 = upgrades::RESEARCH_TIME_BASE;
    upgrade_time_factor: u16 = upgrades::RESEARCH_TIME_FACTOR;
    tech_minerals: u16 = techdata::MINERAL_COST;
    tech_gas: u16 = techdata::GAS_COST;
    tech_time: u16 = techdata::RESEARCH_TIME;
    tech_energy: u16 = techdata::ENERGY_COST;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::start::tests::setup;

    const MARINE: usize = 0;
    const GAUSS_RIFLE: usize = 0;
    const STIM_PACKS: usize = 0;
    const INFANTRY_ARMOR: usize = 0;

    #[test]
    fn a_game_reads_its_overrides() {
        let mut o = RulesOverrides::baked();
        o.unit_hit_points[MARINE] = 1000 << 8;
        o.weapon_damage[GAUSS_RIFLE] = 77;
        o.tech_energy[STIM_PACKS] = 33;
        o.upgrade_mineral_base[INFANTRY_ARMOR] = 999;
        let mut s = setup();
        s.rules_overrides = Some(Box::new(o));
        let g = Game::start(&s).unwrap();
        assert_eq!(g.unit_hit_points(MARINE), 1000 << 8);
        assert_eq!(g.weapon_damage(GAUSS_RIFLE), 77);
        assert_eq!(g.tech_energy(STIM_PACKS), 33);
        assert_eq!(g.upgrade_mineral_base(INFANTRY_ARMOR), 999);
        // Fields the map leaves alone read as baked.
        assert_eq!(g.unit_shields(MARINE), units::SHIELD_AMOUNT[MARINE]);
        assert_eq!(g.unit_hit_points(1), units::HIT_POINTS[1]);
    }

    #[test]
    fn a_game_without_overrides_reads_the_baked_tables() {
        let g = Game::start(&setup()).unwrap();
        assert!(g.rules_overrides.is_none());
        assert_eq!(g.unit_hit_points(MARINE), units::HIT_POINTS[MARINE]);
        assert_eq!(
            g.weapon_damage(GAUSS_RIFLE),
            weapons::DAMAGE_AMOUNT[GAUSS_RIFLE]
        );
        assert_eq!(g.tech_energy(STIM_PACKS), techdata::ENERGY_COST[STIM_PACKS]);
        assert_eq!(
            g.upgrade_mineral_base(INFANTRY_ARMOR),
            upgrades::MINERAL_COST_BASE[INFANTRY_ARMOR]
        );
        assert_eq!(g.tech_time(STIM_PACKS), techdata::RESEARCH_TIME[STIM_PACKS]);
    }
}
