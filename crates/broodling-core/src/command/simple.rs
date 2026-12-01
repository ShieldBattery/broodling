//! Simple orders (`commands.md` 4.6): one order for every selected unit, in slot order, that
//! passes `check_order_requirements` for it, queued or issued at once by the common queue rule.

use crate::flingy::Target;
use crate::game::Game;
use crate::orders::NO_FOW;
use broodling_rules::OrderId;
use broodling_rules::generated::orders;

/// Orders a queued command cannot be queued behind (`unit_issue_or_queue_order_by_target_kind`).
const UNQUEUEABLE_CURRENT: [u8; 6] = [0x02, 0x03, 0x17, 0x5d, 0x98, 0xaf];
const STOP: OrderId = OrderId(0x01);
const RETURN_GAS: OrderId = OrderId(0x54);
const RETURN_MINERALS: OrderId = OrderId(0x5a);

impl Game {
    /// Issue `order` with no target, queued when `queued` and the queue rule allows it.
    fn issue_or_queue_without_target(
        &mut self,
        unit: crate::list::Slot,
        order: OrderId,
        queued: bool,
    ) {
        let current = self.units[unit].order.0;
        let queue = queued
            && orders::QUEUEABLE[order.index()] == 1
            && !UNQUEUEABLE_CURRENT.contains(&current);
        if !queue {
            self.issue_immediate_order_without_target(unit, order);
        } else if !self.orders.is_low() && self.units[unit].order_queue_count < 8 {
            self.append_queued_order(unit, order, Target::default(), NO_FOW);
        }
    }

    /// Return cargo (0x1e): 0x5a for a worker carrying minerals, 0x54 for gas;
    /// other units are skipped.
    pub(crate) fn command_return_cargo(&mut self, player: u8, queued: bool) {
        let (sel, n) = self.command_selection(player);
        for &unit in &sel[..n] {
            let c = self.units[unit].worker.cargo_flags;
            let order = if c & 0x2 != 0 {
                RETURN_MINERALS
            } else if c & 0x1 != 0 {
                RETURN_GAS
            } else {
                continue;
            };
            if self.check_order_requirements(order, player, unit) {
                self.issue_or_queue_without_target(unit, order, queued);
            }
        }
    }

    /// Hold Position (0x2b): the hold order of the type's family.
    pub(crate) fn command_hold_position(&mut self, player: u8, queued: bool) {
        let (sel, n) = self.command_selection(player);
        for &unit in &sel[..n] {
            let order = OrderId(match self.units[unit].unit_id.0 {
                0x48 | 0x52 => 0x39,
                0x53 | 0x51 => 0x3e,
                0x2d | 0x31 => 0x6c,
                0x2f | 0x32 => 0x88,
                0x22 => 0xb2,
                _ => 0x6b,
            });
            if self.check_order_requirements(order, player, unit) {
                self.issue_or_queue_without_target(unit, order, queued);
            }
        }
    }

    /// Siege (0x26) and Unsiege (0x25): every tank (0x05, 0x17) not
    /// already in Siege Mode, or every sieged tank (0x1E, 0x19) not already in Tank Mode, that
    /// may use tech 5 gets 0x62 or 0x63. No order requirement check.
    pub(crate) fn command_siege(&mut self, player: u8, siege: bool, queued: bool) {
        let (sel, n) = self.command_selection(player);
        let (family, order): (&[u16], OrderId) = if siege {
            (&[0x05, 0x17], OrderId(0x62))
        } else {
            (&[0x1e, 0x19], OrderId(0x63))
        };
        for &unit in &sel[..n] {
            let u = &self.units[unit];
            if !family.contains(&u.unit_id.0) || u.order == order {
                continue;
            }
            if self.check_tech_use_requirements(5, player, unit) {
                self.issue_or_queue_without_target(unit, order, queued);
            }
        }
    }

    /// Stop (0x1a): order 0x01.
    pub(crate) fn command_stop(&mut self, player: u8, queued: bool) {
        let (sel, n) = self.command_selection(player);
        for &unit in &sel[..n] {
            if self.check_order_requirements(STOP, player, unit) {
                self.issue_or_queue_without_target(unit, STOP, queued);
            }
        }
    }
}
