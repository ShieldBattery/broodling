//! The traps' orders (`map-settings.md` 4): Hidden Gun (0xA7), the idle order of every trap
//! (Floor Missile Trap and the wall and floor traps, 0xCB and 0xD1 to 0xD5), with Hide Trap
//! (0xAA) and Reveal Trap (0xAB). A hidden trap is cloaked and passes through units; once it finds
//! a target it rises, attacks with its Tower Attack, and hides again.

use crate::flingy::Target;
use crate::game::Game;
use crate::list::Slot;
use crate::orders::NO_FOW;
use crate::timers::is_disabled;
use crate::unit::{NOT_COMPUTED, status};
use broodling_rules::OrderId;
use broodling_rules::generated::units;
use broodling_rules::iscript::Animation;

const HIDE_TRAP: OrderId = OrderId(0xaa);
const REVEAL_TRAP: OrderId = OrderId(0xab);
/// The traps whose sprite sinks to elevation 0 while hidden: Floor Missile Trap and Floor Gun
/// Trap.
const FLOOR_TRAPS: [u16; 2] = [0xcb, 0xd1];
/// A hidden trap's search period.
const SEARCH_PERIOD: u8 = 15;

impl Game {
    /// Hidden Gun (`order_trap`), gated. State 0 hides the trap: no collision,
    /// a floor trap sunk to elevation 0, cloaked (`set_unit_invisibility_flags(3)`, with no
    /// invisibility effect) with its detection to be computed. State 1 searches every 15 frames
    /// (`pick_random_target`); with a target the trap is shown again and gets Reveal Trap, then
    /// its attack order on the target and Hide Trap, queued.
    pub(super) fn order_trap(&mut self, unit: Slot) {
        let id = self.units[unit].unit_id;
        match self.units[unit].order_state {
            0 => {
                self.units[unit].status_flags |= status::NO_COLLIDE;
                if FLOOR_TRAPS.contains(&id.0) {
                    self.set_sprite_elevation(self.units[unit].flingy.sprite, 0);
                }
                self.units.wake_mover(unit);
                let u = &mut self.units[unit];
                u.status_flags |= status::INVISIBILITY;
                u.detection_status = NOT_COMPUTED;
                u.secondary_order_wait = 0;
                u.order_state = 1;
            }
            1 => {
                if is_disabled(&self.units[unit]) || self.units[unit].order_timer.0 != 0 {
                    return;
                }
                self.units[unit].order_timer.0 = SEARCH_PERIOD;
                let Some(target) = self.pick_random_target(unit) else {
                    return;
                };
                self.units[unit].status_flags &= !status::NO_COLLIDE;
                if FLOOR_TRAPS.contains(&id.0) {
                    let elevation = units::ELEVATION_LEVEL[id.index()];
                    self.set_sprite_elevation(self.units[unit].flingy.sprite, elevation);
                }
                self.units[unit].status_flags &= !status::INVISIBILITY;
                self.units[unit].secondary_order_wait = 0;
                self.issue_immediate_order_without_target(unit, REVEAL_TRAP);
                let attack = self.trap_attack(unit, target);
                self.prepare_issue_order(unit, attack.0, attack.1, NO_FOW, false);
                self.issue_order_without_target(unit, HIDE_TRAP, false);
            }
            _ => {}
        }
    }

    /// Hide Trap (`order_hide_trap`), gated. State 0: a target still in reach is
    /// attacked again at once, without the reveal; otherwise the hiding animation
    /// (SpecialState2). State 1 waits for its signal, then the idle order (Hidden Gun) hides it.
    pub(super) fn order_hide_trap(&mut self, unit: Slot) {
        match self.units[unit].order_state {
            0 => {
                if !is_disabled(&self.units[unit])
                    && let Some(target) = self.pick_random_target(unit)
                {
                    let (order, t) = self.trap_attack(unit, target);
                    self.issue_immediate_order(unit, order, t, NO_FOW);
                    self.issue_order_without_target(unit, HIDE_TRAP, false);
                    return self.begin_next_clearing(unit);
                }
                self.unit_set_animation(unit, Animation::SpecialState2, true);
                self.units[unit].flingy.order_signal &= !1;
                self.units[unit].order_state = 1;
            }
            1 => self.trap_animation_done(unit),
            _ => {}
        }
    }

    /// Reveal Trap (`order_reveal_trap`), gated: the rising animation
    /// (SpecialState1), then on its signal the queued attack.
    pub(super) fn order_reveal_trap(&mut self, unit: Slot) {
        match self.units[unit].order_state {
            0 => {
                self.unit_set_animation(unit, Animation::SpecialState1, true);
                self.units[unit].flingy.order_signal &= !1;
                self.units[unit].order_state = 1;
            }
            1 => self.trap_animation_done(unit),
            _ => {}
        }
    }

    /// State 1 of Hide and Reveal Trap: on signal bit 1, cleared, an empty queue gets the idle
    /// order, then the next order begins with the not-interruptible flag cleared.
    fn trap_animation_done(&mut self, unit: Slot) {
        let signal = self.units[unit].flingy.order_signal;
        if signal & 1 == 0 {
            return;
        }
        let queued = !self.units[unit].order_queue.is_empty();
        self.units[unit].flingy.order_signal = signal & !1;
        if !queued {
            let idle = units::RETURN_TO_IDLE[self.units[unit].unit_id.index()];
            self.issue_immediate_order_without_target(unit, OrderId(idle));
        }
        self.begin_next_clearing(unit);
    }

    /// The trap's attack order (units.dat, Tower Attack for every trap) on `target`.
    fn trap_attack(&self, unit: Slot, target: Slot) -> (OrderId, Target) {
        let order = OrderId(units::ATTACK_UNIT[self.units[unit].unit_id.index()]);
        let t = Target {
            pos: self.unit_pos(target),
            unit: target,
        };
        (order, t)
    }
}
