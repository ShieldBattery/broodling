//! The opcodes only the stock campaign scripts hold (`computer-ai-scripts.md` 5.4):
//! `give_money`, `enemyresources_jump`, `create_nuke`, `create_unit`, `help_iftrouble` and
//! `allies_watch`. `nuke_rate`, `fake_nuke` and `set_randomseed` write one field each in `ops`.

use crate::game::Game;
use broodling_rules::UnitId;

const NUCLEAR_SILO: u16 = 0x6c;
const NUCLEAR_MISSILE: UnitId = UnitId(0x0e);
/// `unit_cloaking_tech_id`'s none.
const NO_TECH: u8 = 0x2c;
/// The last resource area id `reserve_resource_area` tests.
const LAST_AREA: u8 = 249;

impl Game {
    /// `grant_ai_emergency_resources(p)`: minerals, then gas, below 500 (signed)
    /// each gain 2000.
    pub(super) fn ai_give_money(&mut self, p: usize) {
        for r in [&mut self.players.minerals[p], &mut self.players.gas[p]] {
            if (*r as i32) < 500 {
                *r = r.wrapping_add(2000);
            }
        }
    }

    /// `enemyresources_jump`'s test: the first active unit the player is an enemy of
    /// (`player_is_enemy_of_unit`) names a player, its owner byte, with at least `ore` minerals
    /// and `gas` gas (signed). No such unit: false.
    pub(super) fn ai_enemy_has_resources(&self, p: usize, ore: u16, gas: u16) -> bool {
        let Some(u) = self
            .units
            .walk(self.units.active)
            .find(|&u| self.player_is_enemy_of_unit(p, u))
        else {
            return false;
        };
        let q = usize::from(self.units[u].player);
        self.players.minerals[q] as i32 >= i32::from(ore)
            && self.players.gas[q] as i32 >= i32::from(gas)
    }

    /// `create_nuke`: the player's first Nuclear Silo, in player list order, without a ready
    /// missile (one still training counts), gets a new Nuclear Missile at its position,
    /// completed, hidden, attached (`unit_attach_nuke`: the silo's missile and
    /// ready flag, the missile's related unit) and given AI as the silo's trained unit.
    pub(super) fn ai_create_nuke(&mut self, p: u8) {
        let Some(silo) = self.units.player_units(p).find(|&s| {
            let u = &self.units[s];
            u.unit_id.0 == NUCLEAR_SILO && u.building.silo_ready == 0
        }) else {
            return;
        };
        let at = self.unit_pos(silo);
        let owner = self.units[silo].player;
        let Some(nuke) = self.create_unit(NUCLEAR_MISSILE, at.x, at.y, owner) else {
            return;
        };
        self.complete_unit_without_placement(nuke);
        self.hide_unit(nuke);
        let b = &mut self.units[silo].building;
        b.silo_nuke = nuke;
        b.silo_ready = 1;
        self.units[nuke].connected = silo;
        self.units.note_ref(silo);
        self.add_ai_to_trained_unit(silo, nuke);
    }

    /// `create_unit`: the unit as the Create Unit trigger makes it
    /// (`create_unit_at_clamped_map_position`), then cloaked at once if it has a cloaking tech
    /// its owner may use.
    pub(super) fn ai_create_unit(&mut self, p: u8, id: u16, x: u16, y: u16) {
        let made = self.create_unit_at_map_position(UnitId(id), i32::from(x), i32::from(y), p);
        let Some(u) = made else {
            return;
        };
        let tech = self.cloaking_tech_of(u);
        let owner = self.units[u].player;
        if tech != NO_TECH && self.check_tech_use_requirements(tech, owner, u) {
            self.unit_set_cloaked(u);
        }
    }

    /// `mark_mutual_allied_ai_regions(p)`: for each player of the first eight
    /// allied with `p` both ways (itself included), each region from 1 where `p`'s region is
    /// not in state 0 and the ally's is goes to state 4.
    pub(super) fn ai_help_iftrouble(&mut self, p: u8) {
        let count = self.ai().region_count;
        for i in 0..8u8 {
            let a = &self.players.alliances;
            if a[usize::from(p)][usize::from(i)] == 0 || a[usize::from(i)][usize::from(p)] == 0 {
                continue;
            }
            for r in 1..count {
                if self.ai().region(p, r).state != 0 && self.ai().region(i, r).state == 0 {
                    self.change_ai_region_state(i, r, 4);
                }
            }
        }
    }

    /// `allies_watch`'s reservation (`reserve_resource_area`): an area from 1 to
    /// 249 already occupied or reserved refuses; otherwise it is reserved. True when reserved.
    /// An id past the map's areas names a slot of the game's table no area uses; the engine
    /// keeps no such slot and marks the run inexact.
    pub(super) fn ai_reserve_resource_area(&mut self, area: u8) -> bool {
        let areas = &mut self.ai_mut().resource_areas.areas;
        let slot = usize::from(area)
            .checked_sub(1)
            .and_then(|i| areas.get_mut(i));
        match slot {
            Some(a) if area <= LAST_AREA => {
                if a.occupied || a.reserved {
                    return false;
                }
                a.reserved = true;
                true
            }
            _ => {
                self.ai_unbuilt("allies_watch past the resource areas");
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::resource_areas::ResourceArea;

    fn ai_game() -> crate::game::Game {
        let mut g = crate::testkit::game();
        g.ai = Some(Box::new(super::super::AiState::new(4)));
        g
    }

    /// Each resource below 500 gains 2000, read as signed: a negative balance gains too.
    #[test]
    fn give_money_tops_up_each_resource_below_500() {
        let mut g = ai_game();
        g.players.minerals[1] = 499;
        g.players.gas[1] = 500;
        g.players.minerals[2] = (-5i32) as u32;
        g.players.gas[2] = 0x8000_0000;
        g.ai_give_money(1);
        g.ai_give_money(2);
        assert_eq!((g.players.minerals[1], g.players.gas[1]), (2499, 500));
        assert_eq!(g.players.minerals[2], 1995);
        assert_eq!(g.players.gas[2], 0x8000_0000 + 2000);
    }

    /// A free area is reserved once; an occupied one, or one already reserved, refuses.
    #[test]
    fn allies_watch_reserves_a_free_area_once() {
        let mut g = ai_game();
        let occupied = ResourceArea {
            occupied: true,
            ..ResourceArea::default()
        };
        g.ai_mut().resource_areas.areas = vec![occupied, ResourceArea::default()];
        assert!(!g.ai_reserve_resource_area(1));
        assert!(g.ai_reserve_resource_area(2));
        assert!(g.ai().resource_areas.areas[1].reserved);
        assert!(!g.ai_reserve_resource_area(2));
    }
}
