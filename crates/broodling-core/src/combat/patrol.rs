//! Patrol (0x98; `combat-orders.md`, read from `order_patrol`): walk between two
//! points, turning on an enemy that attacked or came into range.

use crate::flingy::Target;
use crate::game::Game;
use crate::list::Slot;
use crate::orders::{NO_FOW, QueuedOrder};
use crate::unit::status;
use broodling_rules::OrderId;

const PATROL: OrderId = OrderId(0x98);
const MEDIC: u16 = 0x22;

impl Game {
    /// Patrol (0x98), gated.
    pub(crate) fn order_patrol(&mut self, unit: Slot) {
        if self.units[unit].order_state == 0 {
            // A Patrol issued alone queues its way back: Patrol again at once to the same
            // target, then Patrol to where the unit stands now.
            if self.first_queued(unit) != Some(PATROL) {
                let t = self.units[unit].order_target;
                self.issue_immediate_order(unit, PATROL, t, NO_FOW);
                let here = Target {
                    pos: self.unit_pos(unit),
                    unit: Slot::NONE,
                };
                return self.append_patrol(unit, here);
            }
            let p = self.units[unit].order_target.pos;
            // It fails only on the computer AI's path.
            self.set_unit_move_target_position(unit, p);
            self.units[unit].order_state = 1;
        }
        let p = self.units[unit].previous_attacker;
        if p.is_some() {
            let owner = self.units[unit].player;
            if self.units_are_enemies(unit, p)
                && !self.sprite_hidden(p)
                && self.units[p].status_flags & status::INVINCIBLE == 0
                && !self.invisible_to(p, owner)
            {
                self.interrupt_to_attack(unit, PATROL, p);
                self.units[unit].previous_attacker = Slot::NONE;
                self.begin_next_clearing(unit);
                return self.flag_auto_attack(unit);
            }
        }
        if self.units[unit].order_timer != 0 {
            return;
        }
        self.units[unit].order_timer = 15;
        if self.units[unit].unit_id.0 == MEDIC
            && let Some(h) = self.find_medic_heal_target(unit)
            && self.units[unit].order_target.unit.is_none()
        {
            // As a retaliation, with Medic Heal on the injured unit and no previous attacker.
            let current = self.units[unit].order_target;
            self.prepend_order(unit, PATROL, current);
            let heal = Target {
                pos: self.unit_pos(h),
                unit: h,
            };
            self.prepend_order(unit, OrderId(0xb0), heal);
            self.units[unit].previous_attacker = Slot::NONE;
            self.begin_next_clearing(unit);
            return self.flag_auto_attack(unit);
        }
        let reached = self.reached(unit);
        if reached != 0 {
            let pos = if reached == 2 {
                self.units[unit].order_target.pos
            } else {
                self.unit_pos(unit)
            };
            self.append_patrol(
                unit,
                Target {
                    pos,
                    unit: Slot::NONE,
                },
            );
            return self.begin_next_clearing(unit);
        }
        if self.acquisition_range_of(unit) == 0 {
            return;
        }
        let Some(t) = self.pick_auto_target(unit) else {
            return;
        };
        self.interrupt_to_attack(unit, PATROL, t);
        self.begin_next_clearing(unit);
        self.flag_auto_attack(unit);
    }

    /// `append_order_at_position(unit, 0x98, ..)`.
    fn append_patrol(&mut self, unit: Slot, target: Target) {
        self.append_order(
            unit,
            QueuedOrder {
                order: PATROL,
                fow: NO_FOW,
                target,
            },
        );
    }
}
