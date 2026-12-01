//! Transports and bunkers (`unit-modes.md` 1.2 to 1.5): who may enter what, loading, and the
//! passenger's and the transport's pickup orders.

use crate::flingy::Target;
use crate::game::Game;
use crate::list::Slot;
use crate::timers::is_disabled;
use crate::unit::status;
use broodling_rules::OrderId;
use broodling_rules::generated::units;
use broodling_rules::iscript::Animation;

const ENTER_TRANSPORT: OrderId = OrderId(0x5c);
const PICKUP_IDLE: OrderId = OrderId(0x5d);
const PICKUP_TRANSPORT: OrderId = OrderId(0x5e);
const PICKUP_AI: OrderId = OrderId(0x60);
const OVERLORD: u16 = 0x2a;
const VENTRAL_SACS: u8 = 0x18;
/// units.dat special ability flag: subunit.
const SUBUNIT: u32 = 0x10;

impl Game {
    /// `unit_can_transport_units`: not a hallucination, an Overlord only with
    /// Ventral Sacs, and some space provided.
    pub(crate) fn can_transport_units(&self, t: Slot) -> bool {
        let u = &self.units[t];
        if u.status_flags & status::HALLUCINATION != 0 {
            return false;
        }
        if u.unit_id.0 == OVERLORD && self.players.upgrade_level(u.player, VENTRAL_SACS) == 0 {
            return false;
        }
        units::SPACE_PROVIDED[u.unit_id.index()] != 0
    }

    /// `unit_can_enter_transport(p, t)`.
    pub(crate) fn can_enter_transport(&self, p: Slot, t: Slot) -> bool {
        let (pu, tu) = (&self.units[p], &self.units[t]);
        if tu.status_flags & status::COMPLETED == 0
            || is_disabled(tu)
            || pu.status_flags & status::BURROWED != 0
            || pu.player != tu.player
        {
            return false;
        }
        let need = u32::from(units::SPACE_REQUIRED[pu.unit_id.index()]);
        if tu.status_flags & status::GROUNDED_BUILDING != 0
            && (crate::command::race_of(pu.unit_id) != 1 || need > 1)
        {
            return false;
        }
        let space = u32::from(units::SPACE_PROVIDED[tu.unit_id.index()]);
        let used: u32 = (0..space as usize)
            .map(|i| self.passenger(t, i))
            .filter(|s| s.is_some())
            .map(|s| u32::from(units::SPACE_REQUIRED[self.units[s].unit_id.index()]))
            .sum();
        need <= space.wrapping_sub(used)
    }

    /// The unit in passenger slot `i`, if it resolves (`unit_from_unique_id`: the
    /// generation matches and the unit is neither removed nor in Die state 1).
    pub(crate) fn passenger(&self, t: Slot, i: usize) -> Slot {
        let tag = self.units[t].passengers.get(i).copied().unwrap_or(0);
        if tag == 0 {
            return Slot::NONE;
        }
        let shift = crate::command::tag_shift(self.units.pool.capacity());
        let index = (tag & ((1 << shift) - 1)) as usize;
        if index == 0 || index > self.units.records.len() {
            return Slot::NONE;
        }
        let slot = Slot::new(index - 1);
        let u = &self.units[slot];
        let removed = u.flingy.sprite.is_none();
        let dying = u.order.0 == 0 && u.order_state == 1;
        if removed || dying || u32::from(self.units.pool.counter(slot)) != tag >> shift {
            return Slot::NONE;
        }
        slot
    }

    /// `load_unit_into_transport(p, t)`.
    fn load_unit_into_transport(&mut self, p: Slot, t: Slot) {
        let space = usize::from(units::SPACE_PROVIDED[self.units[t].unit_id.index()]);
        let Some(i) = (0..space.min(8)).find(|&i| self.passenger(t, i).is_none()) else {
            return;
        };
        self.units[p].connected = t;
        self.units[t].passengers[i] = self.unit_tag(p);
        self.units[p].status_flags |= status::LOADED;
        self.hide_unit(p);
        self.unit_set_animation(p, Animation::WalkingToIdle, true);
        if self.units[t].status_flags & status::GROUNDED_BUILDING == 0 {
            return;
        }
        let tpos = self.unit_pos(t);
        let sub = self.units[p].subunit;
        let u = &mut self.units[p];
        u.status_flags = (u.status_flags | status::IN_BUNKER) & !status::CAN_MOVE;
        self.reset_unit_movement(p);
        let turret = sub.is_some()
            && units::SPECIAL_ABILITY_FLAGS[self.units[sub].unit_id.index()] & SUBUNIT != 0;
        if turret {
            self.move_unit(sub, tpos);
            let s = &mut self.units[sub];
            s.status_flags = (s.status_flags | status::IN_BUNKER) & !status::CAN_MOVE;
            self.reset_unit_movement(sub);
        } else {
            self.move_unit(p, tpos);
        }
    }

    /// 0x5C Enter Transport (`order_enter_transport`), gated.
    pub(super) fn order_enter_transport(&mut self, unit: Slot) {
        let t = self.units[unit].order_target.unit;
        if t.is_none() || !self.can_transport_units(t) || !self.can_enter_transport(unit, t) {
            return self.begin_next_queued_or_idle_order(unit);
        }
        if self.units[unit].order_state == 0 && self.units[t].order != PICKUP_TRANSPORT {
            if self.units[t].status_flags & status::CAN_MOVE != 0 {
                let target = Target {
                    pos: self.unit_pos(unit),
                    unit,
                };
                self.prepend_order(t, PICKUP_TRANSPORT, target);
                self.do_next_queued_order(t);
            }
            self.units[unit].order_state = 1;
        }
        let tpos = self.unit_pos(t);
        self.set_facing_target(unit, tpos);
        self.update_move_target_unit_if_ready(unit, t);
        if self.units_within(unit, t, 1) {
            self.load_unit_into_transport(unit, t);
        }
    }

    /// 0x5E Pick Up (`order_load_unit_transport`), the transport, gated.
    pub(super) fn order_load_unit_transport(&mut self, t: Slot) {
        let p = self.units[t].order_target.unit;
        if p.is_none() {
            return self.begin_next_queued_or_idle_order(t);
        }
        if self.units[t].order_state != 0 {
            return;
        }
        if !self.can_enter_transport(p, t) {
            return self.begin_next_queued_or_idle_order(t);
        }
        if self.units[t].order_timer != 0 {
            return;
        }
        self.units[t].order_timer = 7;
        if !self.units_within(t, p, 1) {
            self.set_unit_move_target_unit(t, p);
            return;
        }
        self.stop_moving_and_reset_target_waypoint(t);
        if !matches!(self.units[p].order, ENTER_TRANSPORT | PICKUP_AI) {
            let target = Target {
                pos: self.unit_pos(t),
                unit: t,
            };
            self.issue_immediate_order(p, ENTER_TRANSPORT, target, super::NO_FOW);
        }
        let target = Target {
            pos: self.unit_pos(p),
            unit: p,
        };
        self.prepend_order(t, PICKUP_IDLE, target);
        self.do_next_queued_order(t);
    }

    /// 0x5D Pick Up idle (`order_transport_idle`; `orders.md` 1.6.8), gated.
    pub(super) fn order_transport_idle(&mut self, t: Slot) {
        let p = self.units[t].order_target.unit;
        if p.is_some() && self.can_enter_transport(p, t) {
            let target = Target {
                pos: self.unit_pos(p),
                unit: p,
            };
            self.prepend_order(t, PICKUP_TRANSPORT, target);
            self.do_next_queued_order(t);
        }
    }

    /// 0x5F Pick Up, a bunker (`order_load_unit_bunker`), gated.
    pub(super) fn order_load_unit_bunker(&mut self, b: Slot) {
        let p = self.units[b].order_target.unit;
        if p.is_some() && self.can_enter_transport(p, b) {
            let target = Target {
                pos: self.unit_pos(b),
                unit: b,
            };
            self.issue_immediate_order(p, ENTER_TRANSPORT, target, super::NO_FOW);
        }
        self.begin_next_queued_or_idle_order(b);
    }
}
