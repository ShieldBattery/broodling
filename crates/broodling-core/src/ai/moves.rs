//! The orders a region's military moves with (`computer-ai-military.md` 4.6): AI Attack Move
//! (0x9D) and AI Harass Move (0x9E), both gated. Neither tests the AI pointer itself: a human
//! unit given 0x9D by a crafted command runs it with the human retaliation and acquisition.

use super::UnitAi;
use crate::flingy::Target;
use crate::game::Game;
use crate::geom::approximate_distance;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::OrderId;

const MEDIC: u16 = 0x22;
const HEAL_MOVE: u8 = 0xb1;
const AI_HARASS_MOVE: u8 = 0x9e;
/// Pick Up (AI): a unit waiting for its transport.
const PICK_UP: u8 = 0x60;
/// Beyond this distance from its point, a harassing unit that stopped in the point's region
/// gives up instead of walking on.
const HARASS_GIVE_UP: i32 = 0x60;

impl Game {
    /// The unit's own military record, when it is not a building (the four tests of
    /// `unit_has_valid_nonbuilding_military_ai`).
    fn own_military(&self, u: Slot) -> Option<u16> {
        let UnitAi::Military(m) = self.unit_ai(u) else {
            return None;
        };
        (self.ai().military.rec[usize::from(m)].parent == u && !self.unit_is_building(u))
            .then_some(m)
    }

    /// 0x9D AI Attack Move (`order_ai_attack_move`): Attack Move that ends on
    /// entering its point's region and walks on to the point when it stops short.
    pub(crate) fn order_ai_attack_move(&mut self, u: Slot) {
        let o = self.units[u].order;
        if !self.attack_move_publish(u, o) || self.units[u].order_timer.0 != 0 {
            return;
        }
        self.units[u].order_timer.0 = 15;
        let to = self.units[u].order_target.pos;
        if self.unit_region(u) == self.region_at_point(to) {
            self.stop_moving_and_reset_target_waypoint(u);
            return self.begin_next_queued_or_idle_order(u);
        }
        if self.reached(u) != 0
            && self.unit_pos(u) != to
            && !self.set_unit_move_target_position(u, to)
        {
            if self.ai_position_unreachable(u, to) {
                self.stop_moving_and_reset_target_waypoint(u);
            }
            return;
        }
        self.acquire_auto_attack_target(u, o);
    }

    /// 0x9E AI Harass Move (`order_ai_harass_move`): a stop outside its record's
    /// region sends the unit back there; a stop in the point's region, on the point or more
    /// than 0x60 from it, ends the order; any other stop walks on to the point.
    pub(crate) fn order_ai_harass_move(&mut self, u: Slot) {
        let o = self.units[u].order;
        if !self.attack_move_publish(u, o) || self.units[u].order_timer.0 != 0 {
            return;
        }
        self.units[u].order_timer.0 = 15;
        // The slowest unit (flag 0x20 only) waits for the group; the others wait for it.
        let slowest = self.own_region_slowest(u);
        let wait = if slowest == u {
            self.ai_harass_should_wait_for_group(u)
        } else {
            if slowest.is_some() && !self.ai_harass_unit_may_advance(u) {
                self.update_move_target_unit(u, slowest);
                return;
            }
            self.ai_region_has_pending_transport_load(u)
        };
        if wait {
            return self.stop_moving_and_reset_target_waypoint(u);
        }
        self.return_ai_unit_to_assigned_region(u);
        if self.reached(u) == 0 {
            return self.acquire_auto_attack_target(u, o);
        }
        // The order target may be the one the return just issued.
        let to = self.units[u].order_target.pos;
        let at = self.unit_pos(u);
        let far = || {
            approximate_distance(
                i32::from(at.x) - i32::from(to.x),
                i32::from(at.y) - i32::from(to.y),
            ) > HARASS_GIVE_UP
        };
        if self.unit_region(u) == self.region_at_point(to) && (at == to || far()) {
            // The acquisition still runs, on the order that follows.
            self.begin_next_queued_or_idle_order(u);
        } else if !self.set_unit_move_target_position(u, to) {
            return;
        }
        self.acquire_auto_attack_target(u, o);
    }

    /// `get_ai_region_slowest_military_unit(unit)`: its own record's region's
    /// slowest unit, which only flag 0x20 sets (`ai_region_update_slowest_military`).
    fn own_region_slowest(&self, u: Slot) -> Slot {
        self.own_military(u).map_or(Slot::NONE, |m| {
            let (p, r) = self.ai().military.rec[usize::from(m)].region;
            self.ai().region(p, r).slowest_military
        })
    }

    /// Whether unit `u` of region `(p, r)` need not wait for the region's slowest unit `s`:
    /// the shared tail of `ai_harass_unit_may_advance` and `ai_harass_should_wait_for_group`.
    /// No `s`, one loaded, `u` itself, a region in state 2, `s` in a region under 60 tiles or
    /// out of `u`'s reach, `s` within 0x80, or `u` within 0x180 of the region's center.
    fn harass_may_advance(&mut self, u: Slot, p: u8, r: u16) -> bool {
        let reg = *self.ai().region(p, r);
        let s = reg.slowest_military;
        if s.is_none() || self.units[s].status_flags & status::LOADED != 0 {
            return true;
        }
        let sr = self.unit_region(s);
        let tiles = self
            .world
            .terrain()
            .map_or(0, |x| x.regions().regions()[usize::from(sr)].tile_count);
        let player = self.units[u].player;
        let ur = self.unit_region(u);
        if s == u
            || reg.state == 2
            || tiles < 60
            || !self.ai_regions_are_reachable(player, ur, sr)
            || self.distance_between(s, u) <= 0x80
        {
            return true;
        }
        let at = self.unit_pos(u);
        let c = self.region_center(reg.id);
        approximate_distance(
            i32::from(at.x) - i32::from(c.x),
            i32::from(at.y) - i32::from(c.y),
        ) <= 0x180
    }

    /// `ai_harass_unit_may_advance(unit)`: true without an own military record.
    fn ai_harass_unit_may_advance(&mut self, u: Slot) -> bool {
        let Some(m) = self.own_military(u) else {
            return true;
        };
        let (p, r) = self.ai().military.rec[usize::from(m)].region;
        self.harass_may_advance(u, p, r)
    }

    /// `ai_harass_should_wait_for_group(unit)`, for the region's slowest unit:
    /// outside state 2, another unit of its record's region within 0x180, reachable from it,
    /// that may not advance (`harass_may_advance`) and is more than 0x100 away.
    fn ai_harass_should_wait_for_group(&mut self, u: Slot) -> bool {
        let Some(m) = self.own_military(u) else {
            return false;
        };
        let (p, r) = self.ai().military.rec[usize::from(m)].region;
        if self.ai().region(p, r).state == 2 {
            return false;
        }
        let mut x = self.ai().region(p, r).military;
        while x != super::NONE {
            let b = self.ai().military.rec[usize::from(x)].parent;
            x = self.ai().military.next[usize::from(x)];
            if b == u {
                continue;
            }
            let d = self.distance_between(b, u);
            if d > 0x180 {
                continue;
            }
            let (ur, br) = (self.unit_region(u), self.unit_region(b));
            if !self.ai_regions_are_reachable(self.units[u].player, ur, br) {
                continue;
            }
            let Some(bm) = self.own_military(b) else {
                continue;
            };
            let (bp, brr) = self.ai().military.rec[usize::from(bm)].region;
            if !self.harass_may_advance(b, bp, brr) && d > 0x100 {
                return true;
            }
        }
        false
    }

    /// `approximate_distance` between two units' positions.
    fn distance_between(&self, a: Slot, b: Slot) -> u32 {
        let (pa, pb) = (self.unit_pos(a), self.unit_pos(b));
        approximate_distance(
            i32::from(pa.x) - i32::from(pb.x),
            i32::from(pa.y) - i32::from(pb.y),
        ) as u32
    }

    /// `ai_region_has_pending_transport_load(unit)`: another unit of its
    /// record's region, not in state 2, waits for a transport (0x60) outside one.
    fn ai_region_has_pending_transport_load(&self, u: Slot) -> bool {
        let Some(m) = self.own_military(u) else {
            return false;
        };
        let ai = self.ai();
        let (p, r) = ai.military.rec[usize::from(m)].region;
        let reg = ai.region(p, r);
        if reg.state == 2 {
            return false;
        }
        ai.military.iter(reg.military).any(|x| {
            let c = ai.military.rec[usize::from(x)].parent;
            let cu = &self.units[c];
            c != u && cu.order.0 == PICK_UP && cu.status_flags & status::LOADED == 0
        })
    }

    /// `return_ai_unit_to_assigned_region(unit)`: a stopped military unit outside
    /// its record's region is ordered to the exact center (0x9E, Heal Move for a Medic); no
    /// jitter, no draw.
    fn return_ai_unit_to_assigned_region(&mut self, u: Slot) {
        let Some(m) = self.own_military(u) else {
            return;
        };
        let (p, r) = self.ai().military.rec[usize::from(m)].region;
        let id = self.ai().region(p, r).id;
        if self.reached(u) == 0 || self.unit_region(u) == id {
            return;
        }
        let order = if self.units[u].unit_id.0 == MEDIC {
            HEAL_MOVE
        } else {
            AI_HARASS_MOVE
        };
        let target = Target {
            pos: self.region_center(id),
            unit: Slot::NONE,
        };
        self.issue_immediate_order(u, OrderId(order), target, crate::orders::NO_FOW);
    }
}
