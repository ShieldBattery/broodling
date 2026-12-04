//! How a region picks its targets (`computer-ai.md` 6.6): `ai_region_update_target`,
//!the best air and ground units standing in the region, and
//! `ai_target_score`, the score each candidate gets. Nothing here draws.

use super::NONE;
use super::regions::CRITTERS;
use crate::finder::Rect;
use crate::game::Game;
use crate::list::Slot;
use crate::unit::status;
use crate::unit::strength::{current_health, max_health};
use broodling_rules::generated::units;
use broodling_rules::special_ability;

const HALLUCINATION: u32 = 0x4000_0000;

impl Game {
    /// `ai_region_update_target`: the best air and ground targets among the
    /// units standing in the region, then the region's military ordered at them.
    pub(super) fn ai_region_update_target(&mut self, p: u8, r: u16) {
        let (air, ground) = self.ai_pick_region_targets(p, r);
        let reg = self.ai_mut().region_mut(p, r);
        reg.air_target = air;
        reg.ground_target = ground;
        if (air.is_some() || ground.is_some()) && reg.military != NONE {
            self.ai_region_order_military(p, r);
        }
    }

    /// `ai_pick_best_target(p, none, r, units in r, row)` for the air row, then
    /// for the ground row; each runs its own border query over the region's area.
    ///
    /// Once the generation window is closed (`unit-finder.md` 4.6) the second query is left
    /// out: no mark can match the generation then, so both find every unit with an edge in the
    /// area, in the same order, and each leaves the area's marks 0. Nothing moves in between:
    /// scoring borrows the game immutably.
    fn ai_pick_region_targets(&mut self, p: u8, r: u16) -> (Slot, Slot) {
        let Some(t) = self.world.terrain() else {
            return (Slot::NONE, Slot::NONE);
        };
        let a = t.regions().regions()[usize::from(r)].area;
        let area = Rect::new(a.left, a.top, a.right, a.bottom);
        let mut found = self.query.take();
        self.finder.border_query(area, &mut found);
        let air = self.ai_best_region_target(p, r, &found, 0);
        if self.finder.generation_window_open() {
            self.finder.border_query(area, &mut found);
        }
        let ground = self.ai_best_region_target(p, r, &found, 1);
        found.clear();
        self.query.give(found);
        (air, ground)
    }

    /// The best scoring of `found` standing in `r`, the first of equals.
    fn ai_best_region_target(&self, p: u8, r: u16, found: &[Slot], row: usize) -> Slot {
        let mut best = (-1i64, Slot::NONE);
        for &u in found {
            if self.unit_region(u) != r {
                continue;
            }
            if let Some(score) = self.ai_target_score(p, u, row)
                && i64::from(score) > best.0
            {
                best = (i64::from(score), u);
            }
        }
        best.1
    }

    /// A candidate's score, or none for one that cannot be a target. The score divides by the
    /// unit's current health, shields included, and a hallucination below its maximum health
    /// is dropped.
    pub(super) fn ai_target_score(&self, p: u8, u: Slot, row: usize) -> Option<u32> {
        let unit = &self.units[u];
        let id = unit.unit_id.0;
        let critter = CRITTERS.contains(&id);
        if !(self.player_is_enemy_of_unit(usize::from(p), u) || critter) {
            return None;
        }
        if unit.status_flags & status::INVINCIBLE != 0 || self.invisible_to(u, p) {
            return None;
        }
        let hallucination = unit.status_flags & HALLUCINATION != 0;
        if hallucination && (current_health(unit) as i32) < (max_health(self, unit) as i32) {
            return None;
        }
        if critter && self.campaign(p) {
            return None;
        }
        if matches!(id, 0x23 | 0x24 | 0x3b | 0x61) {
            return Some(0);
        }
        if critter {
            return Some(1);
        }
        let strength = crate::unit::strength::type_strength;
        let mut s = if id == 0x7d {
            self.loaded_count(u) * strength(0, row)
        } else {
            strength(id, row)
        };
        if !hallucination
            && units::SPECIAL_ABILITY_FLAGS[usize::from(id)] & special_ability::SPELLCASTER != 0
        {
            s += u32::from(unit.energy >> 8) / 2;
        }
        match id {
            0x01 if (0x7b..=0x81).contains(&unit.order.0) => s = 1000,
            0x02 => s += u32::from(unit.mine_count) * 100,
            // `transport_used_space`: the passengers' space, 100 a slot.
            0x0b | 0x2a | 0x39 | 0x45 => {
                let used: u32 = (0..8)
                    .map(|i| self.passenger(u, i))
                    .filter(|x| x.is_some())
                    .map(|x| u32::from(units::SPACE_REQUIRED[self.units[x].unit_id.index()]))
                    .sum();
                s += used * 100;
            }
            0x1e => s += s / 4,
            0x22 => s += strength(0, row),
            0x54 => s += 50,
            _ => {}
        }
        let hp = current_health(&self.units[u]).max(1);
        let score = (s << 7) / hp;
        Some(if score == 0 {
            1 + u32::from(self.units[u].status_flags & status::CAN_MOVE != 0)
        } else {
            score
        })
    }

    /// Units in a bunker or transport.
    fn loaded_count(&self, u: Slot) -> u32 {
        (0..8).filter(|&i| self.passenger(u, i).is_some()).count() as u32
    }
}
