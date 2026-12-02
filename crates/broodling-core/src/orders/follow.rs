//! Follow (0x31, `order_follow`), gated, which hands a qualifying follower to a
//! Shield Battery's recharge or a Nydus Canal, and the timer-gated move-to-unit update it
//! shares with the attack and spell orders (`unit_update_move_target_unit_if_ready`).
//!No draws.

use crate::game::Game;
use crate::list::Slot;
use crate::setup::player_kind;
use crate::unit::status;
use crate::unit::strength::{hp_displayed, max_hp_displayed};

/// Follow re-checks every 8th frame: the timer is set to 7 and lowered before each order step.
const FOLLOW_PERIOD: u8 = 7;
/// Beyond this box gap the follower keeps moving; within it, it stops.
const FOLLOW_RANGE: i32 = 0x60;
/// The update acts within this gap even when the target is not visible.
const UPDATE_RANGE: i32 = 0x1c0;
const NYDUS_CANAL: u16 = 0x86;
const SHIELD_BATTERY: u16 = 0xac;
const ENTER_NYDUS_CANAL: broodling_rules::OrderId = broodling_rules::OrderId(0x2f);

impl Game {
    /// 0x31 Follow.
    pub(super) fn order_follow(&mut self, unit: Slot) {
        let t = self.units[unit].order_target.unit;
        if t.is_none() {
            return self.begin_next_queued_or_idle_order(unit);
        }
        // A unit with AI follows (an SCV, to be repaired) only while damaged.
        if self.units[unit].held.ai != crate::ai::UnitAi::None {
            let u = &self.units[unit];
            if hp_displayed(u) == max_hp_displayed(self, u) {
                return self.begin_next_queued_or_idle_order(unit);
            }
        }
        if self.units[unit].order_state == 0 {
            if !self.set_unit_move_target_unit(unit, t) {
                return;
            }
            match self.units[t].unit_id.0 {
                NYDUS_CANAL if self.can_enter_nydus_canal(unit, t) => {
                    return self.issue_immediate_order_targeting(unit, ENTER_NYDUS_CANAL, t);
                }
                SHIELD_BATTERY if self.can_shield_battery_recharge(unit, t) => {
                    let to = super::battery::RECHARGE_SHIELDS_UNIT;
                    return self.issue_immediate_order_targeting(unit, to, t);
                }
                _ => self.units[unit].order_state = 1,
            }
        }
        if self.units[unit].order_timer != 0 {
            return;
        }
        self.units[unit].order_timer = FOLLOW_PERIOD;
        let b = self.units[t].player;
        if self.units_are_enemies(unit, t) && self.can_attack_unit(unit, t, true) {
            // An enemy the follower can attack ends the follow in Guard.
            return self.issue_immediate_order_without_target(unit, broodling_rules::OrderId(0x02));
        }
        if self.units[unit].status_flags & status::FLYING == 0 && !self.same_group_units(unit, t) {
            return self.stop_moving_and_reset_target_waypoint(unit);
        }
        let kind = self.players.kinds.get(usize::from(b)).copied().unwrap_or(0);
        if matches!(kind, player_kind::RESCUE_PASSIVE | player_kind::UNUSED)
            && !self.units_within(unit, t, 1)
        {
            self.set_unit_move_target_unit(unit, t);
            return;
        }
        if !self.units_within(unit, t, FOLLOW_RANGE) {
            self.update_move_target_unit_if_ready(unit, t);
        } else if self.units[t].status_flags & status::GROUNDED_BUILDING != 0
            || !self.units[unit].order_queue.is_empty()
        {
            self.begin_next_queued_or_idle_order(unit);
        } else {
            self.stop_moving_and_reset_target_waypoint(unit);
        }
    }

    /// `unit_can_enter_nydus_canal(unit, canal)`: a completed canal with a
    /// completed exit, the same owner, and a Zerg ground unit.
    fn can_enter_nydus_canal(&self, unit: Slot, canal: Slot) -> bool {
        let (u, c) = (&self.units[unit], &self.units[canal]);
        let exit = c.building.nydus_partner;
        c.status_flags & status::COMPLETED != 0
            && exit.is_some()
            && self.units[exit].status_flags & status::COMPLETED != 0
            && u.player == c.player
            && u.status_flags & status::FLYING == 0
            && crate::command::race_of(u.unit_id) == 0
    }

    /// `unit_update_move_target_unit_if_ready`: nothing while the update timer runs; else the
    /// move-to-unit update if the target is visible to the unit's player or within 0x1C0, or
    /// the next order if the unit stands at its move target. False when it went idle, or when a
    /// unit with AI refused the move.
    pub(crate) fn update_move_target_unit_if_ready(&mut self, unit: Slot, t: Slot) -> bool {
        if self.units[unit].move_target_update_timer != 0 {
            return true;
        }
        let player = self.units[unit].player;
        let sprite = self.units[t].flingy.sprite;
        let visible =
            sprite.is_some() && u32::from(self.sprites[sprite].visibility) & (1 << player) != 0;
        if visible || self.units_within(unit, t, UPDATE_RANGE) {
            return self.update_move_target_unit(unit, t);
        }
        if self.reached(unit) == 1 {
            self.begin_next_queued_or_idle_order(unit);
            return false;
        }
        true
    }

    /// `are_units_in_same_pathing_group`.
    pub(crate) fn same_group_units(&self, a: Slot, b: Slot) -> bool {
        let Some(t) = self.world.terrain() else {
            return true;
        };
        let (p, q) = (self.unit_pos(a), self.unit_pos(b));
        let r = t.regions();
        r.group_at(p.x as u16, p.y as u16) == r.group_at(q.x as u16, q.y as u16)
    }
}
