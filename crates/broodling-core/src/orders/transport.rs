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
use broodling_rules::special_ability;

const ENTER_TRANSPORT: OrderId = OrderId(0x5c);
const PICKUP_IDLE: OrderId = OrderId(0x5d);
const PICKUP_TRANSPORT: OrderId = OrderId(0x5e);
const PICKUP_AI: OrderId = OrderId(0x60);
const UNLOAD: OrderId = OrderId(0x6f);
const OVERLORD: u16 = 0x2a;
const VENTRAL_SACS: u8 = 0x18;
const REAVER: u16 = 0x53;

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
    pub(crate) fn load_unit_into_transport(&mut self, p: Slot, t: Slot) {
        let space = usize::from(units::SPACE_PROVIDED[self.units[t].unit_id.index()]);
        let Some(i) = (0..space.min(8)).find(|&i| self.passenger(t, i).is_none()) else {
            return;
        };
        // The load sound is local; an SCV with AI leaves its town's repair duty.
        if self.units[p].held.ai != crate::ai::UnitAi::None {
            self.ai_clear_town_repair_scv(p);
        }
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
            && units::SPECIAL_ABILITY_FLAGS[self.units[sub].unit_id.index()]
                & special_ability::SUBUNIT
                != 0;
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

    /// 0x5E Pick Up (`order_load_unit_transport`), the transport, gated. A
    /// passenger with AI that has left Pick Up (0x60) ends it; a transport with AI at its
    /// passenger waits there in state 1 for the passenger to board.
    pub(super) fn order_load_unit_transport(&mut self, t: Slot) {
        let p = self.units[t].order_target.unit;
        if p.is_none()
            || (self.units[p].held.ai != crate::ai::UnitAi::None
                && self.units[p].order != PICKUP_AI)
        {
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
        if self.units[t].held.ai != crate::ai::UnitAi::None {
            self.units[t].order_state = 1;
            return;
        }
        let target = Target {
            pos: self.unit_pos(p),
            unit: p,
        };
        self.prepend_order(t, PICKUP_IDLE, target);
        self.do_next_queued_order(t);
    }

    /// 0x5D Pick Up idle (`order_transport_idle`; `orders.md` 1.6.8), gated: a unit
    /// with nothing to pick up that has AI takes immediate Computer AI.
    pub(super) fn order_transport_idle(&mut self, t: Slot) {
        let p = self.units[t].order_target.unit;
        if p.is_some() && self.can_enter_transport(p, t) {
            let target = Target {
                pos: self.unit_pos(p),
                unit: p,
            };
            self.prepend_order(t, PICKUP_TRANSPORT, target);
            self.do_next_queued_order(t);
        } else if let Some(o) = self.ai_idle_order(t) {
            self.issue_immediate_order_without_target(t, o);
        }
    }

    /// `transport_has_loaded_units`: any of the eight slots resolves.
    pub(crate) fn has_passengers(&self, t: Slot) -> bool {
        (0..8).any(|i| self.passenger(t, i).is_some())
    }

    /// `try_unload_unit(p)` (`unit-modes.md` 1.4), also run inline by 0x6F.
    pub(crate) fn try_unload_unit(&mut self, p: Slot) -> bool {
        let t = self.units[p].connected;
        if t.is_none() {
            return false;
        }
        let landed = self.units[t].status_flags & status::GROUNDED_BUILDING != 0;
        if (self.units[t].order_timer != 0 && !landed) || is_disabled(&self.units[t]) {
            return false;
        }
        // `find_transport_unload_position`: the passenger is moved onto the
        // transport first, and stays there when no position is found.
        let tpos = self.unit_pos(t);
        self.move_unit(p, tpos);
        let Some(out) = self.find_placement_near_point(p, tpos, false) else {
            return false;
        };
        self.units[t].order_timer = 15;
        self.move_unit(p, out);
        let sub = self.units[p].subunit;
        if sub.is_some() {
            self.move_unit(sub, out);
        }
        self.reset_unbreakable_iscript(p);
        self.remove_unit_from_transport(p, false);
        // A unit with AI goes back to Computer AI.
        let idle = self.ai_idle_order(p).unwrap_or(OrderId(
            units::RETURN_TO_IDLE[self.units[p].unit_id.index()],
        ));
        self.issue_immediate_order_without_target(p, idle);
        if landed {
            return true;
        }
        if self.units[p].unit_id.0 == REAVER {
            self.units[p].order_timer = 30;
            return true;
        }
        let g = self.ground_weapon(p);
        if g != crate::combat::NO_WEAPON {
            self.units[p].cooldowns[0] = self.weapon_cooldown(p, g);
        }
        let a = units::AIR_WEAPON[self.units[p].unit_id.index()];
        if a != crate::combat::NO_WEAPON {
            self.units[p].cooldowns[1] = self.weapon_cooldown(p, a);
        }
        self.units[p].cooldowns[2] = 30;
        true
    }

    /// `remove_unit_from_transport(p, place)`: shown while still flagged as
    /// loaded, or with `place` (a passenger dying inside) moved onto the transport and left
    /// hidden; then the slot, the link and the flags cleared. With `place` and no transport only
    /// the flags are cleared.
    pub(crate) fn remove_unit_from_transport(&mut self, p: Slot, place: bool) {
        if self.units[p].status_flags & status::LOADED == 0 {
            return;
        }
        let t = self.units[p].connected;
        if t.is_some() {
            let tag = self.unit_tag(p);
            let space = usize::from(units::SPACE_PROVIDED[self.units[t].unit_id.index()]);
            // With no slot holding the id the game has no defined result; a loaded unit is always
            // in a slot of its transport, so that case is never reached.
            let slot = self.units[t].passengers[..space.min(8)]
                .iter()
                .position(|&s| s == tag);
            if place {
                let tpos = self.unit_pos(t);
                self.move_unit(p, tpos);
            } else {
                // The unload sound is local.
                self.show_unit(p);
            }
            if let Some(i) = slot {
                self.units[t].passengers[i] = 0;
            }
            self.units[p].connected = Slot::NONE;
        }
        self.units[p].status_flags &= !status::LOADED;
        self.leave_bunker(p);
        let sub = self.units[p].subunit;
        if sub.is_some()
            && units::SPECIAL_ABILITY_FLAGS[self.units[sub].unit_id.index()]
                & special_ability::SUBUNIT
                != 0
        {
            self.leave_bunker(sub);
        }
    }

    /// `unit_clear_flag_0x20_and_reset_movement`: in-bunker cleared, can move
    /// re-read from units.dat (`unit_sync_flags_from_units_dat`, which assigns
    /// that one bit), and the movement reset.
    fn leave_bunker(&mut self, u: Slot) {
        // units.dat's Battle Reactions bit (0x8000000) is the one the game copies to can-move.
        let can_move = units::SPECIAL_ABILITY_FLAGS[self.units[u].unit_id.index()]
            & special_ability::BATTLE_REACTIONS
            != 0;
        let r = &mut self.units[u];
        r.status_flags &= !(status::IN_BUNKER | status::CAN_MOVE);
        if can_move {
            r.status_flags |= status::CAN_MOVE;
        }
        self.reset_unit_movement(u);
    }

    /// 0x6F Unload (`order_unload`), gated: a bunker empties in one call, any
    /// other transport puts out its first passenger and keeps the order while more remain.
    pub(super) fn order_unload(&mut self, t: Slot) {
        let landed = self.units[t].status_flags & status::GROUNDED_BUILDING != 0;
        if !landed && self.units[t].order_timer != 0 {
            return;
        }
        let (mut seen, mut ok) = (false, false);
        for i in 0..8 {
            let p = self.passenger(t, i);
            if p.is_none() {
                continue;
            }
            seen = true;
            ok = self.try_unload_unit(p);
            if !landed {
                break;
            }
        }
        if seen && ok && !landed && self.has_passengers(t) {
            return;
        }
        // A transport with AI whose unload failed is redirected instead.
        if seen && !ok && !landed && self.units[t].held.ai != crate::ai::UnitAi::None {
            return self.redirect_ai_transport_after_failed_unload(t);
        }
        self.begin_next_queued_or_idle_order(t);
    }

    /// 0x70 Move Unload (`order_move_unload`), gated: a target unit becomes its
    /// position once; within 16 of the point Unload is prepended and activated, else the
    /// transport moves there, and one with AI may unload early (`ai_move_unload_early`).
    pub(super) fn order_move_unload(&mut self, t: Slot) {
        let u = &self.units[t];
        if u.order_state == 0 && u.order_target.unit.is_some() {
            let p = self.unit_pos(u.order_target.unit);
            let u = &mut self.units[t];
            u.order_state = 1;
            u.order_target.pos = p;
            u.order_target.unit = Slot::NONE;
        }
        let u = &self.units[t];
        let p = u.order_target.pos;
        if crate::orders::position_in_range(u.flingy.exact_position, p, 16) {
            self.prepend_order(t, UNLOAD, Target::default());
            self.do_next_queued_order(t);
            return;
        }
        self.set_unit_move_target_position(t, p);
        if self.units[t].held.ai != crate::ai::UnitAi::None {
            self.ai_move_unload_early(t);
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
