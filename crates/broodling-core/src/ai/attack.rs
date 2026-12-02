//! The 360-second strength comparison and the attack it may start
//! (`computer-ai-military.md` 6, `computer-ai-attacks.md` 5): flag 0x200, the attack test,
//! the dispatch, and the attack clear.

use super::{PLAYERS, UnitAi, flag};
use crate::game::Game;
use crate::list::Slot;
use crate::setup::player_kind;
use crate::unit::status;
use broodling_rules::generated::units;

/// The army size, and the game age in elapsed seconds, from which the attack test may pass.
const ATTACK_STRENGTH: u32 = 6000;
const ATTACK_SECONDS: u32 = 2700;
/// units.dat special ability flags.
const BUILDING: u32 = 0x1;
const WORKER: u32 = 0x8;

impl Game {
    /// `update_ai_player_strength_flags_and_attacks`, each spending turn from 360
    /// elapsed seconds while no player has flag 0x20: every player's ground strength sums, then
    /// for each computer flag 0x200 and the attack test.
    pub(super) fn update_ai_strength_and_attacks(&mut self) {
        if self.triggers.elapsed_seconds < 360
            || self
                .ai()
                .players
                .iter()
                .any(|a| a.flags & flag::CAMPAIGN != 0)
        {
            return;
        }
        // A: all owned; B: the army of each player and its victory allies; C: everything of the
        // players at war with it either way; D: the strongest B not allied to it.
        let (mut a, mut b, mut c, mut d) = (
            [0u32; PLAYERS],
            [0u32; PLAYERS],
            [0u32; PLAYERS],
            [0u32; PLAYERS],
        );
        let al = |x: usize, y: usize| self.players.alliances[x][y];
        for u in self.units.walk(self.units.active) {
            if self.removed_or_dying(u) {
                continue;
            }
            let unit = &self.units[u];
            let s = usize::from(unit.player);
            if s >= PLAYERS {
                continue;
            }
            let g = u32::from(unit.strength.1);
            a[s] = a[s].wrapping_add(g);
            let flags = units::SPECIAL_ABILITY_FLAGS[unit.unit_id.index()];
            if flags & (WORKER | BUILDING) == 0 {
                for (i, v) in b.iter_mut().enumerate() {
                    if s == i || al(s, i) == 2 {
                        *v = v.wrapping_add(g);
                    }
                }
            }
            for (i, v) in c.iter_mut().enumerate() {
                if al(i, s) == 0 || al(s, i) == 0 {
                    *v = v.wrapping_add(g);
                }
            }
        }
        for (j, &bj) in b.iter().enumerate() {
            for (i, v) in d.iter_mut().enumerate() {
                if al(j, i) == 0 {
                    *v = (*v).max(bj);
                }
            }
        }
        for p in 0..PLAYERS {
            if self.players.kinds[p] != player_kind::COMPUTER {
                continue;
            }
            let f = &mut self.ai_mut().players[p].flags;
            if a[p] > d[p] {
                *f |= flag::ARMY_COMPARED;
            } else {
                *f &= !flag::ARMY_COMPARED;
            }
            let ready = b[p] >= ATTACK_STRENGTH || self.triggers.elapsed_seconds >= ATTACK_SECONDS;
            if ready && c[p] != 0 && b[p] > c[p].wrapping_add(c[p]) {
                self.dispatch_ai_attack_force(p);
                self.schedule_ai_attack_timeout(p);
            }
        }
    }

    /// `schedule_ai_attack_region_timeout(p, 0)`: an unset attack time becomes
    /// 160 seconds before now (20 less 180), wrapping.
    fn schedule_ai_attack_timeout(&mut self, p: usize) {
        let now = self.triggers.elapsed_seconds;
        let a = &mut self.ai_mut().players[p];
        if a.last_attack_second == 0 {
            a.last_attack_second = now.wrapping_add(20).wrapping_sub(180);
        }
    }

    /// `dispatch_ai_attack_force(p, 0)`, while the dispatch cooldown is out: over
    /// the player's units, each with AI that is not a transport (nor, without flag 0x20, in a
    /// Bunker), a guard is first made military in the region it stands in; then the first
    /// guard or military unit outside a defending or attacking region clears the attack and
    /// prepares one from where it stands (again for the next such unit while that fails). Once
    /// a staging region is chosen, it and every such unit after it join that region.
    fn dispatch_ai_attack_force(&mut self, p: usize) {
        if self.ai().players[p].cooldowns[0] != 0 {
            return;
        }
        let campaign = self.campaign(p as u8);
        let mut staging = None;
        let mut u = self.units.players[p].head();
        while let Some(unit) = u.get() {
            if self.dispatch_ai_attack_unit(p, unit, campaign) {
                if staging.is_none() {
                    self.ai_attack_clear(p, false);
                    let at = self.units[unit].flingy.position;
                    let at = (i32::from(at.x), i32::from(at.y));
                    if !self.ai_attack_prepare(p as u8, at, false, true) {
                        self.ai_mut().players[p].cooldowns[0] = 24;
                        staging = Some(self.ai().players[p].attack_grouping_region - 1);
                    }
                }
                if let Some(r) = staging {
                    self.ai_remove_unit(unit, false);
                    self.add_military_ai((p as u8, r), unit, true);
                }
            }
            u = crate::list::next_of(&self.units.player_links, unit);
        }
    }

    /// One unit of the dispatch, its guard made military: whether it goes to the attack.
    fn dispatch_ai_attack_unit(&mut self, p: usize, u: Slot, campaign: bool) -> bool {
        let ai = self.unit_ai(u);
        if self.removed_or_dying(u) || ai == UnitAi::None || self.can_transport_units(u) {
            return false;
        }
        if self.units[u].status_flags & status::IN_BUNKER != 0 && !campaign {
            return false;
        }
        let here = self.unit_region(u);
        match ai {
            UnitAi::Guard(g) => {
                // The guard record stays in its list, empty.
                let parent = self.ai().guards.rec[usize::from(g)].parent;
                if parent.is_some() {
                    self.units[parent].held.ai = UnitAi::None;
                    self.add_military_ai((p as u8, here), parent, true);
                }
                self.ai_mut().guards.rec[usize::from(g)].parent = Slot::NONE;
                match self.unit_ai(u) {
                    UnitAi::Military(m) => self.military_region_is_free(m),
                    _ => true,
                }
            }
            UnitAi::Military(m) => self.military_region_is_free(m),
            _ => false,
        }
    }

    /// Whether a military record's region is in none of states 1, 2, 8 and 9.
    fn military_region_is_free(&self, m: u16) -> bool {
        let (rp, r) = self.ai().military.rec[usize::from(m)].region;
        !matches!(self.ai().region(rp, r).state, 1 | 2 | 8 | 9)
    }

    /// `ai_attack_clear(p, clear_time)`: the attack force and region cleared (and
    /// the attack time with `clear_time`), then every region in state 8 back to 0.
    pub(super) fn ai_attack_clear(&mut self, p: usize, clear_time: bool) {
        if p >= PLAYERS {
            return;
        }
        let a = &mut self.ai_mut().players[p];
        a.attack_force = [0; 64];
        a.attack_grouping_region = 0;
        if clear_time {
            a.last_attack_second = 0;
        }
        self.clear_ai_attack_region_states(p as u8);
    }

    /// `clear_ai_attack_region_states(p)`: each region in state 8, in index
    /// order, as `change_ai_region_state(region, 0)` leaves a region not in state 0.
    fn clear_ai_attack_region_states(&mut self, p: u8) {
        for r in 1..self.ai().region_count {
            let reg = self.ai().region(p, r);
            if reg.state == 8 && reg.id != 0 {
                self.change_ai_region_state(p, r, 0);
            }
        }
    }
}
