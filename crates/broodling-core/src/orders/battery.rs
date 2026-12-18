//! The Shield Battery (`spells-protoss.md` 1.11): the battery's order 0x43 and secondary 0x44,
//! the recharged unit's 0x42 and the overlay remover 0x5B. No draws.

use crate::finder::Rect;
use crate::game::Game;
use crate::list::Slot;
use crate::timers::is_disabled;
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::iscript::Animation;
use broodling_rules::{ImageId, OrderId};

const FOLLOW: OrderId = OrderId(0x31);
pub(super) const RECHARGE_SHIELDS_UNIT: OrderId = OrderId(0x42);
const SHIELD_BATTERY: OrderId = OrderId(0x44);
const RECHARGE_DONE: OrderId = OrderId(0x5b);
/// Half the side of the square around the 0x43 order's target point, and the reach at which a
/// recharging unit stops short of its battery.
const REACH: i16 = 0x80;
/// The recharge overlay, by size (`+ size index`), and the range 0x5B frees.
const OVERLAY: u16 = 0x170;
/// Shields gained, and energy spent, per frame at most (1/256).
const GAIN: i32 = 0x500;
const COST: i32 = 0x280;

impl Game {
    /// `can_shield_battery_recharge(target, battery)`. A target with AI is refused
    /// while in 0x42 or 0x60, or with 0x42 queued first.
    pub(crate) fn can_shield_battery_recharge(&self, t: Slot, battery: Slot) -> bool {
        let u = &self.units[t];
        if u.ai != crate::ai::UnitAi::None
            && (matches!(u.order.0, 0x42 | 0x60)
                || self
                    .order_queue(t)
                    .next()
                    .is_some_and(|o| o.order.0 == 0x42))
        {
            return false;
        }
        let b = &self.units[battery];
        let i = u.unit_id.index();
        u.player == b.player
            && units::SHIELD_ENABLED[i] != 0
            && u.status_flags & status::COMPLETED != 0
            && u.status_flags & status::CAN_MOVE != 0
            && u.status_flags & status::GROUNDED_BUILDING == 0
            && crate::command::race_of(u.unit_id) == 2
            && u.shields < i32::from(self.unit_shields(i)) << 8
            && b.status_flags & status::COMPLETED != 0
            && b.energy != 0
            && !is_disabled(b)
            && !matches!(u.unit_id.0, 0x49 | 0x55)
    }

    /// 0x43 (`order_recharge_shields_area`), the battery's, gated: a qualifying
    /// target unit, else every qualifying unit with an edge within 128 of the target point, is
    /// sent to Follow the battery.
    pub(super) fn order_recharge_shields_area(&mut self, battery: Slot) {
        self.set_secondary_order(battery, SHIELD_BATTERY);
        let t = self.units[battery].order_target.unit;
        if t.is_some() && self.can_shield_battery_recharge(t, battery) {
            self.issue_immediate_order_targeting(t, FOLLOW, battery);
        } else {
            let p = self.units[battery].order_target.pos;
            let rect = Rect::new(
                p.x.wrapping_sub(REACH),
                p.y.wrapping_sub(REACH),
                p.x.wrapping_add(REACH),
                p.y.wrapping_add(REACH),
            );
            let mut found = self.query.take();
            self.finder.border_query(rect, &mut found);
            for &u in &found {
                if self.can_shield_battery_recharge(u, battery) {
                    self.issue_immediate_order_targeting(u, FOLLOW, battery);
                }
            }
            self.query.give(found);
        }
        self.begin_next_queued_or_idle_order(battery);
    }

    /// 0x42 (`order_recharge_shields_unit`), the recharged unit's, every frame: walk
    /// to the battery, put up the overlay with 0x5B prepended to take it down, then take shields
    /// for energy until full or the battery is dry.
    pub(super) fn order_recharge_shields_unit(&mut self, unit: Slot) {
        let b = self.units[unit].order_target.unit;
        if b.is_none() || self.units[b].energy == 0 || is_disabled(&self.units[b]) {
            return self.begin_next_queued_or_idle_order(unit);
        }
        match self.units[unit].order_state {
            0 => {
                // A refused move (a unit with AI) has Pick Up current, left in state 0.
                if self.set_unit_move_target_unit(unit, b) {
                    self.units[unit].order_state = 1;
                }
                return;
            }
            1 => {
                match self.reached(unit) {
                    0 if self.units_within(unit, b, i32::from(REACH)) => {}
                    0 => return,
                    1 => {}
                    _ => return self.begin_next_queued_or_idle_order(unit),
                }
                self.stop_moving_and_reset_target_waypoint(unit);
                self.units[unit].order_state = 2;
                self.begin_recharge(unit, b);
            }
            2 => self.begin_recharge(unit, b),
            3 => {}
            _ => return,
        }
        self.recharge(unit, b);
    }

    /// State 2 of 0x42: the battery's secondary, the overlay and 0x5B; on to state 3.
    fn begin_recharge(&mut self, unit: Slot, b: Slot) {
        self.set_secondary_order(b, SHIELD_BATTERY);
        let sprite = self.units[unit].flingy.sprite;
        let id = ImageId(OVERLAY + self.overlay_size_index(unit));
        self.add_overlay_above_main_image(sprite, id);
        self.prepend_order(unit, RECHARGE_DONE, Default::default());
        self.units[unit].order_state = 3;
    }

    /// State 3 of 0x42: one frame's shields for energy.
    fn recharge(&mut self, unit: Slot, b: Slot) {
        if self.units[b].order_target.unit.is_none() {
            self.units[b].order_target.unit = unit;
            self.units.note_ref(unit);
        }
        let max = i32::from(self.unit_shields(self.units[unit].unit_id.index())) << 8;
        let shields = self.units[unit].shields;
        let (gain, cost) = recharge_step(max.wrapping_sub(shields), self.units[b].energy);
        self.units[unit].shields = shields.wrapping_add(gain).min(max);
        // `unit_spend_energy`; the cost is at most the energy.
        self.spend_energy(b, cost as u16);
        if self.units[unit].shields >= max || self.units[b].energy == 0 {
            if self.units[b].order_target.unit == unit {
                self.units[b].order_target.unit = Slot::NONE;
            }
            self.begin_next_queued_or_idle_order(unit);
        }
    }

    /// 0x5B (`order_harvest_interrupted_shield_recharge`), every frame: the recharge
    /// overlay comes off; with an empty queue the return-to-idle order is queued.
    pub(super) fn order_recharge_done(&mut self, unit: Slot) {
        let sprite = self.units[unit].flingy.sprite;
        if let Some(i) = self.first_image_in_range(sprite, OVERLAY, OVERLAY + 2) {
            self.end_image(i);
        }
        if self.units[unit].order_queue.is_empty() {
            let idle = OrderId(units::RETURN_TO_IDLE[self.units[unit].unit_id.index()]);
            self.issue_order_without_target(unit, idle, false);
        }
        self.begin_next_clearing(unit);
    }

    /// Secondary 0x44 (`order_shield_battery`): the Working animation while the
    /// battery's order target names a unit in 0x42.
    pub(super) fn order_shield_battery(&mut self, battery: Slot) {
        let t = self.units[battery].order_target.unit;
        match self.units[battery].secondary_order_state {
            0 => {
                if t.is_some() {
                    self.unit_set_animation(battery, Animation::IsWorking, true);
                    self.units[battery].secondary_order_state = 1;
                }
            }
            1 => {
                if t.is_none() {
                    self.units[battery].secondary_order_state = 2;
                } else if self.units[t].order != RECHARGE_SHIELDS_UNIT {
                    self.units[battery].order_target.unit = Slot::NONE;
                    self.units[battery].secondary_order_state = 2;
                }
            }
            2 => {
                if t.is_none() {
                    self.unit_set_animation(battery, Animation::WorkingToIdle, true);
                    self.units[battery].secondary_order_state = 0;
                } else {
                    self.units[battery].secondary_order_state = 1;
                }
            }
            _ => {}
        }
    }
}

/// One frame's shield gain and energy cost (both 1/256) for a shield gap and the battery's
/// energy: 5 shields for 2.5 energy, less near the top, and twice what energy is left at most.
fn recharge_step(gap: i32, energy: u16) -> (i32, i32) {
    let (gain, cost) = if gap < GAIN {
        (gap, gap / 2)
    } else {
        (GAIN, COST)
    };
    let energy = i32::from(energy);
    if cost <= energy {
        (gain, cost)
    } else {
        (energy * 2, energy)
    }
}

#[cfg(test)]
mod tests {
    use super::recharge_step;

    #[test]
    fn a_frame_gives_two_shields_per_energy() {
        // A full frame: 5 shields for 2.5 energy.
        assert_eq!(recharge_step(0x5000, 0xc800), (0x500, 0x280));
        // Near the top the gap is filled for half of it, rounded down.
        assert_eq!(recharge_step(0x3ff, 0xc800), (0x3ff, 0x1ff));
        // A battery with less than the cost gives twice what it has.
        assert_eq!(recharge_step(0x5000, 0x100), (0x200, 0x100));
        assert_eq!(recharge_step(0x101, 0x7f), (0xfe, 0x7f));
    }

    /// A refused walk to the battery leaves Pick Up current in state 0.
    #[test]
    fn a_refused_recharge_leaves_pick_up_in_state_0() {
        use super::RECHARGE_SHIELDS_UNIT;
        use crate::testkit::{ACROSS, ai_unit, island_game};
        let mut g = island_game();
        let u = ai_unit(&mut g, 0x41, 600, 600);
        let b = ai_unit(&mut g, 0xac, ACROSS.x, ACROSS.y);
        g.units[b].ai = crate::ai::UnitAi::None;
        g.units[b].energy = 0x1000;
        g.issue_immediate_order_targeting(u, RECHARGE_SHIELDS_UNIT, b);
        g.order_recharge_shields_unit(u);
        let x = &g.units[u];
        assert_eq!((x.order.0, x.order_state), (0x60, 0));
    }
}
