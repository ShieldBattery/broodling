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
const MOVE: broodling_rules::OrderId = broodling_rules::OrderId(0x06);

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
                self.schedule_ai_attack_timeout(p, 0);
            }
        }
    }

    /// `schedule_ai_attack_region_timeout(p, delay)`: the attack time becomes
    /// `delay` (20 for 0) less 180 seconds from now, wrapping; with delay 0 only an unset one.
    fn schedule_ai_attack_timeout(&mut self, p: usize, delay: u32) {
        let now = self.triggers.elapsed_seconds;
        let a = &mut self.ai_mut().players[p];
        if delay == 0 && a.last_attack_second != 0 {
            return;
        }
        let d = if delay == 0 { 20 } else { delay };
        a.last_attack_second = now.wrapping_add(d).wrapping_sub(180);
    }

    /// `send_suicide b`: the attack cleared with its time, then
    /// `dispatch_ai_attack_force(p, b)`, then the attack time 5 seconds on. With `b` zero
    /// that is the dispatch; otherwise each unit not engaged by its order target chases an
    /// enemy (`update_order_target_chase`).
    pub(super) fn ai_send_suicide(&mut self, p: usize, orders_only: bool) {
        self.ai_attack_clear(p, true);
        if orders_only {
            let mut u = self.units.players[p].head();
            while let Some(unit) = u.get() {
                let r = &self.units[unit];
                if !self.removed_or_dying(unit)
                    && !crate::collision::is_subunit_type(r.unit_id)
                    && !matches!(r.unit_id.0, 0x0e | 0x23)
                    && !self.unit_hidden(unit)
                    && !self.ai_can_target_attack_this(unit, Slot::NONE)
                {
                    self.update_order_target_chase(unit);
                }
                u = crate::list::next_of(&self.units.player_links, unit);
            }
        } else {
            self.dispatch_ai_attack_force(p);
        }
        self.schedule_ai_attack_timeout(p, 5);
    }

    /// `update_order_target_chase(unit)`, for a unit that can move or is
    /// burrowed: from its order target when that is an enemy, else from the first unit of a
    /// random enemy player (one draw either way), that player's units from there are searched
    /// for the nearest (squared distance, ties to the first) live one the unit can attack (any,
    /// when it cannot attack); after an empty search, the next enemy player's. The unit attacks
    /// it, or moves to it, and leaves its AI.
    fn update_order_target_chase(&mut self, u: Slot) {
        let r = &self.units[u];
        if r.status_flags & (status::CAN_MOVE | status::BURROWED) == 0 {
            return;
        }
        let mut starts = [Slot::NONE; PLAYERS];
        let mut n = 0;
        let t = r.order_target.unit;
        if t.is_some() && self.units_are_enemies(u, t) {
            starts[0] = t;
            n = 1;
        } else {
            for i in 0..PLAYERS {
                if let Some(f) = self.units.players[i].head().get()
                    && self.units_are_enemies(u, f)
                {
                    starts[n] = f;
                    n += 1;
                }
            }
            if n == 0 {
                return;
            }
        }
        let mut k = usize::from(self.rng.draw()) % n;
        let armed = self.has_attack_capability(u);
        for _ in 0..n {
            let at = if k < n { k } else { 0 };
            let mut best = (u32::MAX, Slot::NONE);
            let mut j = starts[at];
            while let Some(x) = j.get() {
                if !self.removed_or_dying(x) && (!armed || self.can_attack_unit(u, x, true)) {
                    let (a, b) = (self.unit_pos(u), self.unit_pos(x));
                    let dx = i32::from(b.x) - i32::from(a.x);
                    let dy = i32::from(b.y) - i32::from(a.y);
                    let d = dy.wrapping_mul(dy).wrapping_add(dx.wrapping_mul(dx)) as u32;
                    if d < best.0 {
                        best = (d, x);
                    }
                }
                j = crate::list::next_of(&self.units.player_links, x);
            }
            if best.1.is_some() {
                if armed {
                    self.attack_unit(u, best.1, false);
                } else {
                    let pos = self.unit_pos(best.1);
                    let target = crate::flingy::Target {
                        pos,
                        unit: Slot::NONE,
                    };
                    self.issue_immediate_order(u, MOVE, target, crate::orders::NO_FOW);
                }
                self.ai_remove_unit(u, false);
                return;
            }
            k = at + 1;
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
