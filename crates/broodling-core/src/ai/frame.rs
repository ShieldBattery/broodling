//! `step_ai_frame` (`computer-ai.md` 4.1): the AI's part of the object step.

use super::{PLAYERS, REGION_SLOTS, flag};
use crate::game::Game;
use crate::setup::player_kind;
use crate::unit::status;

/// Region steps a frame.
const REGION_STEPS: u32 = 333;
/// Unit status flag 0x80: the AI's target-ignore mark, cleared on every unit periodically.
const IGNORE_TARGET: u32 = 0x80;
/// Elapsed seconds after which the spending turn comes every 38 frames instead of 8.
const LATE_SECONDS: u32 = 4500;

impl Game {
    /// `step_ai_frame`: the scripts, then, in a game with a computer, the region step, the
    /// resource area recount, the target-ignore reset and the spending turn.
    pub(crate) fn step_ai_frame(&mut self) {
        self.step_ai_scripts();
        if self.ai.is_none() {
            return;
        }
        self.step_ai_regions();
        self.step_resource_area_statistics();
        self.step_ai_ignore_reset();
        let late = self.triggers.elapsed_seconds >= LATE_SECONDS;
        let c = &mut self.ai_mut().counters;
        let old = c.spending;
        c.spending = old.wrapping_sub(1);
        if old != 0 {
            return;
        }
        c.spending = if late { 37 } else { 7 };
        self.ai_spend_money();
        self.step_ai_expansion_planner();
        self.update_ai_strength_and_attacks();
    }

    /// `step_ai_regions`: 333 steps through 2500 region slots per player, each
    /// stepping a region of the map for a computer player. Wrapping past the last player
    /// recounts the enemy strength every computer sees in each region; any wrap to a computer
    /// without the campaign flag targets an expansion.
    ///
    /// A run of steps that steps no region (the slots past the map's regions, or a player who
    /// is not a computer) is taken at once, up to the wrap.
    fn step_ai_regions(&mut self) {
        let count = u32::from(self.ai().region_count);
        let mut left = REGION_STEPS;
        while left != 0 {
            let (p, r) = {
                let c = &self.ai().counters;
                (c.region_player, c.region)
            };
            let steps = if r < count && self.players.kinds[p as usize] == player_kind::COMPUTER {
                self.ai_step_region(p as u8, r as u16);
                1
            } else {
                // A cursor past the last slot never wraps: it is taken a step at a time.
                left.min(REGION_SLOTS.saturating_sub(r).max(1))
            };
            left -= steps;
            let c = &mut self.ai_mut().counters;
            c.region += steps;
            if c.region != REGION_SLOTS {
                continue;
            }
            c.region = 1;
            c.region_player += 1;
            if c.region_player == PLAYERS as u32 {
                c.region_player = 0;
                self.recount_ai_enemy_strength();
            }
            let p = self.ai().counters.region_player as usize;
            if self.players.kinds[p] == player_kind::COMPUTER
                && self.ai().players[p].flags & flag::CAMPAIGN == 0
            {
                self.ai_target_expansion(p as u8);
            }
        }
    }

    /// The enemy strength recount at the region step's wrap: each region's enemy air and
    /// ground strength, for every player, from 0; then each active unit with a strength adds
    /// it, air or ground by its own flying flag, in its region for each computer it is an
    /// enemy of (u16 wrapping).
    fn recount_ai_enemy_strength(&mut self) {
        let Some(terrain) = self.world.terrain() else {
            return;
        };
        let regions = terrain.regions();
        let mut ai = self.ai.take().expect("AI state");
        let n = usize::from(ai.region_count);
        for p in 0..PLAYERS {
            for r in ai.regions[p * n..(p + 1) * n].iter_mut().skip(1) {
                r.enemy_air_strength = 0;
                r.enemy_ground_strength = 0;
            }
        }
        for u in self.units.walk(self.units.active) {
            let unit = &self.units[u];
            let s = unit.strength.0.max(unit.strength.1);
            if s == 0 || self.removed_or_dying(u) {
                continue;
            }
            let pos = unit.flingy.position;
            let region = usize::from(regions.region_at(pos.x as u16, pos.y as u16));
            let air = unit.status_flags & status::FLYING != 0;
            for k in 0..PLAYERS {
                if self.players.kinds[k] != player_kind::COMPUTER
                    || k == usize::from(unit.player)
                    || !self.player_is_enemy_of_unit(k, u)
                {
                    continue;
                }
                let Some(r) = ai.regions.get_mut(k * n + region) else {
                    continue;
                };
                if air {
                    r.enemy_air_strength = r.enemy_air_strength.wrapping_add(s);
                } else {
                    r.enemy_ground_strength = r.enemy_ground_strength.wrapping_add(s);
                }
            }
        }
        self.ai = Some(ai);
    }

    /// `player_is_enemy_of_unit(p, u)`: `p` is not allied to the unit's player (its sprite's
    /// for player 11's, as `units_are_enemies` reads it) *(inferred)*.
    pub(super) fn player_is_enemy_of_unit(&self, p: usize, u: crate::list::Slot) -> bool {
        let cu = &self.units[u];
        let owner = if cu.player == 11 && cu.flingy.sprite.is_some() {
            self.sprites[cu.flingy.sprite].player
        } else {
            cu.player
        };
        self.players.alliances[p].get(usize::from(owner)) == Some(&0)
    }

    /// The target-ignore reset: a countdown of 300 frames, first at the 16th step; every
    /// seventh time, or the first time after a request, every active unit loses status flag
    /// 0x80.
    fn step_ai_ignore_reset(&mut self) {
        let c = &mut self.ai_mut().counters;
        if c.ignore_reset != 0 {
            c.ignore_reset -= 1;
            return;
        }
        c.ignore_reset = 300;
        if c.ignore_reset2 != 0 {
            c.ignore_reset2 -= 1;
            if c.ignore_request == 0 {
                return;
            }
        }
        c.ignore_reset2 = 6;
        c.ignore_request = 0;
        let mut walk = crate::list::ChooseAfter::new(&self.units.active);
        while let Some(u) = walk.advance(&self.units.links) {
            self.units[u].status_flags &= !IGNORE_TARGET;
        }
    }

    /// `ai_target_expansion`: nothing until a script has armed an expansion
    /// attack (`set_attacks` and `target_expansion`); the armed case is not built and marks
    /// the run inexact.
    fn ai_target_expansion(&mut self, p: u8) {
        let a = &self.ai().players[usize::from(p)];
        if a.unk_attack != 0 && a.flags & 0x800 != 0 {
            self.ai_unbuilt("ai_target_expansion");
        }
    }

    /// `ai_spend_money`: the turn of the next player, if it is a started
    /// computer.
    fn ai_spend_money(&mut self) {
        let c = &mut self.ai_mut().counters;
        c.spending_player = (c.spending_player + 1) % PLAYERS as u32;
        let p = c.spending_player as usize;
        if self.players.kinds[p] != player_kind::COMPUTER
            || self.ai().players[p].flags & flag::STARTED == 0
        {
            return;
        }
        self.ai_spend_turn(p);
    }

    /// `step_ai_expansion_planner`: the next player's towns, if it has any.
    fn step_ai_expansion_planner(&mut self) {
        let c = &mut self.ai_mut().counters;
        c.expansion_player = (c.expansion_player + 1) % PLAYERS as u32;
        let p = c.expansion_player as usize;
        if self.ai().town_lists[p] == super::NONE {
            return;
        }
        self.ai_expansion_turn(p);
    }

    /// `step_resource_area_statistics` (`gathering.md` 2.5): every 451 frames.
    fn step_resource_area_statistics(&mut self) {
        let ai = self.ai_mut();
        if ai.resource_areas.used_count() == 0 {
            return;
        }
        if ai.resource_areas.frames_till_update != 0 {
            ai.resource_areas.frames_till_update -= 1;
            return;
        }
        ai.resource_areas.frames_till_update = 450;
        let mut areas = std::mem::take(&mut ai.resource_areas.areas);
        self.recount_resource_areas(&mut areas);
        self.ai_mut().resource_areas.areas = areas;
    }
}
