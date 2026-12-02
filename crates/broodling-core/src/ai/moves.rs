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
        if !self.attack_move_publish(u, o) || self.units[u].order_timer != 0 {
            return;
        }
        self.units[u].order_timer = 15;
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
        if !self.attack_move_publish(u, o) || self.units[u].order_timer != 0 {
            return;
        }
        self.units[u].order_timer = 15;
        // `get_ai_region_slowest_military_unit`: only flag 0x20 ever sets it.
        if let Some(m) = self.own_military(u) {
            let (p, r) = self.ai().military.rec[usize::from(m)].region;
            if self.ai().region(p, r).slowest_military.is_some() {
                self.ai_unbuilt("an AI harass move's slowest unit");
                return;
            }
        }
        if self.ai_region_has_pending_transport_load(u) {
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
    /// its record's region is ordered to the exact centre (0x9E, Heal Move for a Medic); no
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
            pos: self.region_centre(id),
            unit: Slot::NONE,
        };
        self.issue_immediate_order(u, OrderId(order), target, crate::orders::NO_FOW);
    }
}
