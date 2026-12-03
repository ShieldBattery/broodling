//! A unit with AI choosing what to attack (`computer-ai-military.md` 5):
//! `ai_update_attack_target` and its helpers, which the combat orders call in place of the
//! human retargeting for a unit whose AI pointer is set, and the computer's target-ignore test.

use super::UnitAi;
use crate::finder::Rect;
use crate::game::Game;
use crate::geom::{Point, approximate_distance};
use crate::list::Slot;
use crate::orders::idle::box_distance;
use crate::unit::status;
use broodling_rules::generated::{orders, units};
use broodling_rules::special_ability;

/// Status 0x80: the target-ignore flag (`computer-ai.md` 4.4).
pub(crate) const IGNORED: u32 = 0x80;
const CRITTERS: [u16; 6] = [0x59, 0x5a, 0x5d, 0x5e, 0x5f, 0x60];
const PATROL: u8 = 0x98;
const INTERCEPTOR: u16 = 0x49;
const BUNKER: u16 = 0x7d;
const WRAITH: u16 = 0x08;

fn critter(id: u16) -> bool {
    CRITTERS.contains(&id)
}

impl Game {
    /// `ai_should_ignore_target(unit, target)`: a computer's ground unit skips a
    /// target out of its range that carries the target-ignore flag.
    pub(crate) fn ai_should_ignore_target(&mut self, u: Slot, t: Slot) -> bool {
        self.units[t].status_flags & IGNORED != 0
            && self.units[u].status_flags & status::FLYING == 0
            && self.is_computer(self.units[u].player)
            && !self.target_in_current_weapon_range(u, t)
    }

    /// `ai_update_attack_target(unit, 0, allow_critters, check)`: the best of the
    /// unit's order target, its AI's target and its previous attacker, else an automatic
    /// target, is attacked. True when the unit has a target. A unit waiting for a transport
    /// (0x60) always checks the path to each candidate (`check`, which only Pick Up passes), and
    /// with no previous attacker and Attack Unit queued first it takes nothing.
    pub(crate) fn ai_update_attack_target(&mut self, u: Slot, critters: bool) -> bool {
        self.ai_update_attack_target_mode(u, false, critters)
    }

    /// The same with its second argument, `mode`, passed on to `attack_unit`: 1 only from a
    /// sieged tank's `attack_unit` (`ai_sieged_tank_out_of_range`).
    pub(crate) fn ai_update_attack_target_mode(
        &mut self,
        u: Slot,
        mode: bool,
        critters: bool,
    ) -> bool {
        if self.unit_ai(u) == UnitAi::None || !self.has_attack_capability(u) {
            return false;
        }
        if self.first_queued(u).is_some_and(|o| o.0 == PATROL) {
            return false;
        }
        let check = self.units[u].order.0 == 0x60;
        if check
            && self.units[u].previous_attacker.is_none()
            && self.first_queued(u).is_some_and(|o| o.0 == 0x0a)
        {
            return false;
        }
        let t = self.units[u].order_target.unit;
        if t.is_some() && self.units[u].status_flags & status::CAN_MOVE != 0 {
            let m = self.units[u].flingy.move_target.unit;
            if m.is_some() && self.units_are_enemies(u, m) && self.reached(u) == 2 {
                let x = &mut self.units[u];
                x.flingy.move_target.pos = x.flingy.position;
                x.status_flags &= !status::IMMOVABLE;
                self.units[t].status_flags |= IGNORED;
                if self.units[u].previous_attacker == t {
                    self.units[u].previous_attacker = Slot::NONE;
                }
                self.clear_order_target(u);
            }
        }
        let air = self.units[u].status_flags & status::FLYING != 0;
        let mut a = self.ai_target(u, air);
        if !self.valid_ai_target(u, a, critters, check) {
            a = self.ai_target(u, !air);
            if !self.valid_ai_target(u, a, critters, check) {
                a = Slot::NONE;
            }
        }
        let order = self.units[u].order;
        let mut o = if orders::USE_WEAPON_TARGETING[order.index()] != 0 {
            self.units[u].order_target.unit
        } else {
            Slot::NONE
        };
        if !self.valid_ai_target(u, o, critters, check) {
            o = Slot::NONE;
        }
        let pa = self.units[u].previous_attacker;
        if check && pa.is_some() && self.ai_unit_unreachable(u, pa) {
            self.units[u].previous_attacker = Slot::NONE;
        }
        let pa = self.units[u].previous_attacker;
        if pa.is_some() && !crate::timers::is_disabled(&self.units[pa]) {
            let pt = self.units[pa].order_target.unit;
            // The path is checked again only when the attacker is still kept.
            let gone = self.units[pa].unit_id.0 != BUNKER
                && (pt.is_none() || self.units[pt].player != self.units[u].player);
            if gone || (check && self.ai_unit_unreachable(u, pa)) {
                self.units[u].previous_attacker = Slot::NONE;
            }
            let pa = self.units[u].previous_attacker;
            if pa.is_none()
                || !self.can_attack_unit(u, pa, true)
                || (!critters && critter(self.units[pa].unit_id.0))
            {
                self.units[u].previous_attacker = Slot::NONE;
            }
        }
        let mut best = self.ai_choose_better_attack_target(u, o, a);
        let pa = self.units[u].previous_attacker;
        best = self.ai_choose_better_attack_target(u, best, pa);
        if best.is_none() {
            if !self.ai_can_pick_auto_target(u) {
                return false;
            }
            let s = if self.ai_try_return_home(u) {
                Slot::NONE
            } else {
                self.pick_auto_target(u).unwrap_or(Slot::NONE)
            };
            best = self.ai_choose_better_attack_target(u, Slot::NONE, s);
            if best.is_none()
                || (check && self.ai_unit_unreachable(u, best))
                || !self.can_attack_unit(u, best, true)
                || (!critters && critter(self.units[best].unit_id.0))
            {
                return false;
            }
        }
        if self.units[u].order_target.unit == best {
            return true;
        }
        if self.units[u].status_flags & status::IN_BUNKER != 0 {
            self.units[u].order_target.unit = best;
        } else {
            self.attack_unit_mode(u, best, true, mode);
        }
        if matches!(self.units[u].unit_id.0, 0x48 | 0x51..=0x53)
            && !self.target_in_current_weapon_range(u, best)
        {
            self.units[u].status_flags |= 0x08;
        }
        true
    }

    /// `unit_clear_order_target`: the unit's and its turret's.
    pub(super) fn clear_order_target(&mut self, u: Slot) {
        self.units[u].order_target.unit = Slot::NONE;
        let sub = self.units[u].subunit;
        if sub.is_some() && crate::collision::is_subunit_type(self.units[sub].unit_id) {
            self.units[sub].order_target.unit = Slot::NONE;
        }
    }

    /// The candidate test of `ai_update_attack_target`: with `check` the path to it first.
    fn valid_ai_target(&mut self, u: Slot, t: Slot, critters: bool, check: bool) -> bool {
        t.is_some()
            && !(check && self.ai_unit_unreachable(u, t))
            && self.can_attack_unit(u, t, true)
            && (critters || !critter(self.units[t].unit_id.0))
    }

    /// `ai_target_is_pathing_unreachable(unit, target)`: the target's position
    /// by `unit_cannot_reach_position`.
    fn ai_unit_unreachable(&mut self, u: Slot, t: Slot) -> bool {
        let at = self.unit_pos(t);
        self.ai_position_unreachable(u, at)
    }

    /// `ai_get_air_target` / `ai_get_ground_target`: a military
    /// unit's region target; any other unit with AI searches near itself.
    fn ai_target(&mut self, u: Slot, air: bool) -> Slot {
        if let UnitAi::Military(m) = self.unit_ai(u) {
            let rec = self.ai().military.rec[usize::from(m)];
            if rec.parent != u || self.unit_is_building(u) {
                return Slot::NONE;
            }
            let reg = self.ai().region(rec.region.0, rec.region.1);
            return if air {
                reg.air_target
            } else {
                reg.ground_target
            };
        }
        self.ai_pick_nearby_target(u, usize::from(!air))
    }

    /// `ai_pick_nearby_target(unit, row)`: `ai_pick_best_target` with the unit as
    /// attacker over its region's area grown by 0x120.
    fn ai_pick_nearby_target(&mut self, u: Slot, row: usize) -> Slot {
        let p = self.units[u].player;
        if usize::from(p) >= super::PLAYERS {
            return Slot::NONE;
        }
        let r = self.unit_region(u);
        let Some(t) = self.world.terrain() else {
            return Slot::NONE;
        };
        let a = t.regions().regions()[usize::from(r)].area;
        let g = 0x120;
        let rect = Rect::new(
            a.left.wrapping_sub(g),
            a.top.wrapping_sub(g),
            a.right.wrapping_add(g),
            a.bottom.wrapping_add(g),
        );
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        let mut best = (-1i64, Slot::NONE);
        for &c in found.iter() {
            if let Some(score) = self.ai_attacker_score(p, u, r, c, row)
                && score > best.0
            {
                best = (score, c);
            }
        }
        found.clear();
        self.query.give(found);
        best.1
    }

    /// A candidate's score in `ai_pick_best_target`'s attacker form, or none.
    fn ai_attacker_score(&mut self, p: u8, u: Slot, r: u16, c: Slot, row: usize) -> Option<i64> {
        let s = self.ai_target_score(p, c, row)?;
        if !self.can_attack_unit(u, c, true) || self.ai_should_ignore_target(u, c) {
            return None;
        }
        let placed = if let UnitAi::Guard(g) = self.unit_ai(u) {
            let home = self.ai().guards.rec[usize::from(g)].home;
            self.unit_region(c) == self.region_at_point(home)
                || (self.position_in_range(c, 0xc0, home) && self.position_in_range(u, 0xc0, home))
        } else {
            self.unit_region(c) == r || self.units_within(u, c, 0x120)
        };
        if !placed {
            return None;
        }
        // A Wraith hunts an active detector that can move: +1000 after the score.
        let bonus = self.units[u].unit_id.0 == WRAITH
            && self.active_detector(c)
            && self.units[c].status_flags & status::CAN_MOVE != 0;
        Some(i64::from(if bonus { s.wrapping_add(1000) } else { s }))
    }

    /// `unit_position_in_range(unit, d, point)`: the exact position within `d` pixels.
    pub(super) fn position_in_range(&self, u: Slot, d: i32, at: Point) -> bool {
        let (x, y) = self.units[u].flingy.exact_position;
        let dx = x.wrapping_sub(i32::from(at.x) << 8);
        let dy = y.wrapping_sub(i32::from(at.y) << 8);
        approximate_distance(dx, dy) >> 8 <= d
    }

    /// `ai_can_pick_auto_target(unit)`: not a military unit standing in its own
    /// region while that region sends reinforcements (state 7).
    fn ai_can_pick_auto_target(&self, u: Slot) -> bool {
        let UnitAi::Military(m) = self.unit_ai(u) else {
            return true;
        };
        let (p, r) = self.ai().military.rec[usize::from(m)].region;
        !(self.unit_region(u) == r && self.ai().region(p, r).state == 7)
    }

    /// `ai_try_return_home(unit, check_only = 1)`: whether a guard would go home.
    pub(super) fn ai_try_return_home(&mut self, u: Slot) -> bool {
        let UnitAi::Guard(g) = self.unit_ai(u) else {
            return false;
        };
        let x = &self.units[u];
        let id = x.unit_id;
        if crate::command::race_of(id) == 1
            && units::SPECIAL_ABILITY_FLAGS[id.index()] & special_ability::MECHANICAL != 0
            && x.flingy.hp != self.unit_hit_points(id.index())
        {
            return false;
        }
        if x.previous_attacker.is_some() {
            return false;
        }
        let home = self.ai().guards.rec[usize::from(g)].home;
        if self.unit_region(u) == self.region_at_point(home)
            || self.position_in_range(u, 0xc0, home)
        {
            return false;
        }
        let t = self.units[u].order_target.unit;
        if t.is_some() && self.target_in_current_weapon_range(u, t) {
            return false;
        }
        self.first_queued(u).is_none_or(|o| o.0 != PATROL)
    }

    /// `ai_normalize_attack_target(unit, t)`: an Interceptor stands for its
    /// Carrier when the unit can move or has the Carrier in range.
    pub(super) fn ai_normalize_attack_target(&mut self, u: Slot, t: Slot) -> Slot {
        if t.is_none() || self.units[t].unit_id.0 != INTERCEPTOR {
            return t;
        }
        let carrier = self.units[t].hangar_parent;
        if carrier.is_some()
            && (self.target_in_current_weapon_range(u, carrier)
                || self.units[u].status_flags & status::CAN_MOVE != 0)
        {
            return carrier;
        }
        t
    }

    fn loaded_bunker(&self, t: Slot) -> bool {
        self.units[t].unit_id.0 == BUNKER && self.has_passengers(t)
    }

    /// `ai_choose_better_attack_target(unit, f, s)`.
    fn ai_choose_better_attack_target(&mut self, u: Slot, f: Slot, s: Slot) -> Slot {
        let mut f = self.ai_normalize_attack_target(u, f);
        let mut s = self.ai_normalize_attack_target(u, s);
        for x in [&mut f, &mut s] {
            if x.is_some()
                && (self.ai_should_ignore_target(u, *x) || !self.can_attack_unit(u, *x, true))
            {
                *x = Slot::NONE;
            }
        }
        if f.is_none() {
            return s;
        }
        if s.is_none() {
            return f;
        }
        let armed_s = self.loaded_bunker(s) || self.has_attack_capability(s);
        if !armed_s && self.has_attack_capability(f) {
            return f;
        }
        if !self.loaded_bunker(f) && !self.has_attack_capability(f) && self.has_attack_capability(s)
        {
            return s;
        }
        if !self.ai_can_target_attack_this(u, f) && self.ai_can_target_attack_this(u, s) {
            return s;
        }
        if self.target_in_current_weapon_range(u, f) {
            return f;
        }
        if self.target_in_current_weapon_range(u, s) {
            return s;
        }
        let b = self.attacker_box(u);
        if box_distance(b, self.unit_box(f)) <= box_distance(b, self.unit_box(s)) {
            f
        } else {
            s
        }
    }

    /// `ai_target_is_pathing_unreachable(unit, t)`: a ground pather whose
    /// target lies in another ground group, or in a region the AI's reachability query
    /// rejects.
    pub(crate) fn ai_target_unreachable(&mut self, u: Slot, t: Slot) -> bool {
        let b = self.units[t].flingy.position;
        self.ai_position_unreachable(u, b)
    }

    /// `unit_cannot_reach_position(unit, x, y)`, the test of the target form.
    pub(crate) fn ai_position_unreachable(&mut self, u: Slot, b: Point) -> bool {
        if self.units[u].pathing_flags & 1 == 0 {
            return false;
        }
        let Some(terrain) = self.world.terrain_arc() else {
            return false;
        };
        let regions = terrain.regions();
        let a = self.units[u].flingy.position;
        let (s, d) = (
            regions.region_at(a.x as u16, a.y as u16),
            regions.region_at(b.x as u16, b.y as u16),
        );
        let all = regions.regions();
        if all[usize::from(s)].group != all[usize::from(d)].group {
            return true;
        }
        let p = self.units[u].player;
        !self.ai_regions_are_reachable(p, s, d)
    }
}
