//! The gathering order bodies (`gathering.md` 1.2, 1.3) and the harvester's collision reset
//! (`orders.md` 1.6.7). The searches, the claim and the waiting list, extraction and deposit are
//! in `gather_state`.

use crate::flingy::Target;
use crate::game::Game;
use crate::geom::{DIRECTION_VECTORS, Point, xy_direction};
use crate::list::Slot;
use crate::orders::id as order;
use crate::unit::status;
use broodling_rules::OrderId;
use broodling_rules::generated::units;
use broodling_rules::iscript::Animation;

/// Gathering order ids.
pub(crate) mod gid {
    use broodling_rules::OrderId;
    pub const HARVEST_GAS_MOVE: OrderId = OrderId(0x51);
    pub const WAIT_FOR_GAS: OrderId = OrderId(0x52);
    pub const IN_GAS_BUILDING: OrderId = OrderId(0x53);
    pub const RETURN_GAS: OrderId = OrderId(0x54);
    pub const MOVE_TO_MINERALS: OrderId = OrderId(0x55);
    pub const WAIT_FOR_MINERALS: OrderId = OrderId(0x56);
    pub const MINING: OrderId = OrderId(0x57);
    pub const MINING_INTERRUPTED: OrderId = OrderId(0x58);
    pub const WAITING_INTERRUPTED: OrderId = OrderId(0x59);
    pub const RETURN_MINERALS: OrderId = OrderId(0x5a);
}

/// `unit_first_queued_order_in_mask_0x7dd`: 0x4F, 0x51, 0x52, 0x53, 0x55..0x59, the orders
/// that move to, wait at or work a resource. ShieldBattery's `is_uncollided_harvest_order` is
/// the same set.
pub(crate) const fn in_gather_mask(o: u8) -> bool {
    let d = o.wrapping_sub(0x4f);
    d <= 10 && 0x7dd & (1 << d) != 0
}

/// `flingy_direction_speed_components(direction, speed)`: per axis `(v * speed) >> 8`.
pub(crate) fn direction_offset(direction: u8, speed: i32) -> Point {
    let (vx, vy) = DIRECTION_VECTORS[usize::from(direction)];
    Point::new(((vx * speed) >> 8) as i16, ((vy * speed) >> 8) as i16)
}

impl Game {
    /// The entry step: set the gathering flag and put the harvester reset at the queue head.
    pub(super) fn gather_entry(&mut self, unit: Slot) {
        if self.units[unit].status_flags & status::GATHERING == 0 {
            self.units[unit].status_flags |= status::GATHERING;
            self.prepend_order(unit, order::RESET_HARVEST_COLLISION, Target::default());
        }
    }

    /// `unit_move_target_reached_state`: 0 away from the move target, 1 there, 2 there while
    /// immovable.
    pub(crate) fn reached(&self, unit: Slot) -> u8 {
        if !self.at_move_target(unit) {
            0
        } else if self.units[unit].status_flags & status::IMMOVABLE != 0 {
            2
        } else {
            1
        }
    }

    /// Stop, then begin the next order.
    fn stop_and_begin_next(&mut self, unit: Slot) {
        self.stop_moving_and_reset_target_waypoint(unit);
        self.begin_next_queued_or_idle_order(unit);
    }

    /// `unit_begin_next_queued_or_idle_order_clearing_flag_1000`.
    pub(crate) fn begin_next_clearing(&mut self, unit: Slot) {
        self.units[unit].status_flags &= !status::ORDER_NOT_INTERRUPTIBLE;
        self.begin_next_queued_or_idle_order(unit);
    }

    /// `prepend_order_targeting_unit(order, target)`: the target's current position with it.
    pub(crate) fn prepend_targeting(&mut self, unit: Slot, o: OrderId, target: Slot) {
        let pos = if target.is_some() {
            self.unit_pos(target)
        } else {
            Point::default()
        };
        self.prepend_order(unit, o, Target { pos, unit: target });
    }

    /// The order target unit, if its type passes `ok`.
    fn target_of_type(&self, unit: Slot, ok: impl Fn(u16) -> bool) -> Slot {
        let t = self.units[unit].order_target.unit;
        if t.is_some() && ok(self.units[t].unit_id.0) {
            t
        } else {
            Slot::NONE
        }
    }

    /// Move to a unit and record it as the harvest target (states 0 of 0x4F/0x51/0x55). Like
    /// every gather move below, nothing more happens when a unit with AI refuses the move.
    fn move_to_harvest_target(&mut self, unit: Slot, target: Slot, next_state: u8) {
        if !self.set_unit_move_target_unit(unit, target) {
            return;
        }
        let u = &mut self.units[unit];
        u.order_state = next_state;
        u.worker.harvest_target_pos = u.order_target.pos;
        u.worker.current_harvest_target = target;
        self.units.note_ref(target);
    }

    /// Retarget to another mineral field: move there, and it becomes the current harvest
    /// target, the order target and the harvest target position.
    fn retarget_mineral(&mut self, unit: Slot, field: Slot) {
        if !self.set_unit_move_target_unit(unit, field) {
            return;
        }
        let pos = self.unit_pos(field);
        let u = &mut self.units[unit];
        u.worker.current_harvest_target = field;
        u.order_target = Target { pos, unit: field };
        u.worker.harvest_target_pos = pos;
        self.units.note_ref(field);
    }

    /// 0x4F and 0x51 (`order_harvest_or_harvest_gas_move`).
    pub(crate) fn order_harvest_move(&mut self, unit: Slot) {
        if self.carries_powerup(unit) {
            return self.stop_and_begin_next(unit);
        }
        self.gather_entry(unit);
        let t = self.units[unit].order_target.unit;
        match self.units[unit].order_state {
            0 => {
                if t.is_none() {
                    return self.stop_and_begin_next(unit);
                }
                if crate::command::is_mineral_field(self.units[t].unit_id.0) {
                    let target = self.units[unit].order_target;
                    self.prepend_order(unit, gid::MOVE_TO_MINERALS, target);
                    return self.begin_next_queued_or_idle_order(unit);
                }
                self.move_to_harvest_target(unit, t, 3);
            }
            3 => {
                let reached = self.reached(unit);
                if reached == 0 {
                    return;
                }
                if t.is_none() || !self.is_gas_building_for(t, unit) {
                    return self.stop_and_begin_next(unit);
                }
                if reached == 2 {
                    self.units[unit].order_state = 0;
                } else if self.units[unit].worker.cargo_flags & 0x1 != 0 {
                    self.issue_immediate_order_without_target(unit, gid::RETURN_GAS);
                } else {
                    self.prepend_targeting(unit, gid::WAIT_FOR_GAS, t);
                    self.begin_next_queued_or_idle_order(unit);
                }
            }
            _ => {}
        }
    }

    /// 0x52 (`order_harvest_gas_start`).
    pub(crate) fn order_wait_for_gas(&mut self, unit: Slot) {
        let t = self.units[unit].order_target.unit;
        if t.is_none() || !self.is_gas_building_for(t, unit) || self.carries_powerup(unit) {
            return self.stop_and_begin_next(unit);
        }
        if self.units[unit].order_state == 0 {
            self.begin_gathering_or_wait(unit, t);
        }
    }

    /// 0x55 (`order_harvest_minerals_move`).
    pub(crate) fn order_move_to_minerals(&mut self, unit: Slot) {
        if self.carries_powerup(unit) {
            return self.stop_and_begin_next(unit);
        }
        self.gather_entry(unit);
        let mut t = self.target_of_type(unit, crate::command::is_mineral_field);
        if t.is_none() {
            let w = &mut self.units[unit].worker;
            let origin = if w.harvest_target_pos != Point::default() {
                let p = w.harvest_target_pos;
                w.harvest_target_pos = Point::default();
                p
            } else {
                self.unit_pos(unit)
            };
            let Some(field) = self.find_mineral_field(unit, origin, false) else {
                return self.stop_and_begin_next(unit);
            };
            let pos = self.unit_pos(field);
            let u = &mut self.units[unit];
            u.order_target = Target { pos, unit: field };
            u.order_state = 0;
            self.units.note_ref(field);
            t = field;
        }
        if self.units[unit].order_state == 0 {
            self.move_to_harvest_target(unit, t, 1);
            return;
        }
        if self.units[unit].order_state == 1 {
            if !(self.units_within(unit, t, 10) || self.reached(unit) != 0) {
                return;
            }
            if self.units[t].resource.has_awaiting_workers != 0 {
                let pos = self.unit_pos(unit);
                if let Some(free) = self.find_mineral_field(unit, pos, true)
                    && free != t
                {
                    self.retarget_mineral(unit, free);
                    return;
                }
            }
            self.units[unit].order_state = 3;
        }
        if self.units[unit].order_state != 3 {
            return;
        }
        match self.reached(unit) {
            0 => {}
            2 => {
                let pos = self.unit_pos(unit);
                match self.find_mineral_field(unit, pos, false) {
                    None => self.begin_next_queued_or_idle_order(unit),
                    Some(field) => self.retarget_mineral(unit, field),
                }
            }
            _ if self.units[unit].worker.cargo_flags & 0x2 != 0 => {
                self.issue_immediate_order_without_target(unit, gid::RETURN_MINERALS);
            }
            _ => {
                self.set_facing_target(unit, self.units[unit].order_target.pos);
                self.prepend_targeting(unit, gid::WAIT_FOR_MINERALS, t);
                self.begin_next_queued_or_idle_order(unit);
            }
        }
    }

    /// 0x56 (`order_harvest_minerals_start`).
    pub(crate) fn order_wait_for_minerals(&mut self, unit: Slot) {
        let t = self.target_of_type(unit, crate::command::is_mineral_field);
        if t.is_none() {
            return self.issue_immediate_order_without_target(unit, gid::MOVE_TO_MINERALS);
        }
        if self.units[unit].order_state == 0 {
            self.begin_gathering_or_wait(unit, t);
        }
    }

    /// 0x57 (`order_harvest_minerals`).
    pub(crate) fn order_mining(&mut self, unit: Slot) {
        let t = self.target_of_type(unit, crate::command::is_mineral_field);
        if t.is_none() {
            if self.units[unit].worker.is_harvesting != 0 {
                let r = self.units[unit].worker.harvest_target;
                self.release_resource(unit, r);
            }
            self.remove_first_queued(unit, gid::MINING_INTERRUPTED);
            return self.issue_immediate_order_without_target(unit, gid::MOVE_TO_MINERALS);
        }
        self.gather_entry(unit);
        if self.units[unit].order_state == 0 {
            let f = &self.units[unit].flingy;
            let (p, ft) = (f.position, f.facing_target);
            let dir = xy_direction(
                i32::from(ft.x) - i32::from(p.x),
                i32::from(ft.y) - i32::from(p.y),
            );
            if ft != p && f.facing != dir {
                return;
            }
            let o = direction_offset(f.facing, 20);
            let u = &mut self.units[unit];
            u.order_target.pos = Point::new(p.x.wrapping_add(o.x), p.y.wrapping_add(o.y));
            u.order_state = 4;
        }
        match self.units[unit].order_state {
            4 => {
                self.unit_set_animation(unit, Animation::AlmostBuilt, true);
                let u = &mut self.units[unit];
                u.order_timer.0 = 75;
                u.order_state = 5;
            }
            5 if self.units[unit].order_timer.0 == 0 => {
                self.unit_set_animation(unit, Animation::GndAttkToIdle, true);
                self.extract_resource(t, unit);
                self.release_resource(unit, t);
                self.remove_first_queued(unit, gid::MINING_INTERRUPTED);
                let next = if self.units[unit].worker.cargo_flags & 0x2 != 0 {
                    gid::RETURN_MINERALS
                } else {
                    gid::MOVE_TO_MINERALS
                };
                self.issue_immediate_order_without_target(unit, next);
            }
            _ => {}
        }
    }

    /// 0x58 (`order_harvest_minerals_interrupted`), every frame.
    pub(crate) fn order_mining_interrupted(&mut self, unit: Slot) {
        if self.units[unit].worker.is_harvesting != 0 {
            let r = self.units[unit].worker.harvest_target;
            self.release_resource(unit, r);
        }
        self.begin_next_clearing(unit);
    }

    /// 0x59 (`order_harvest_minerals_unknown`), every frame: leave the waiting list, with no
    /// membership test.
    pub(crate) fn order_waiting_interrupted(&mut self, unit: Slot) {
        let r = self.units[unit].worker.harvest_target;
        if r.is_some() {
            self.unlink_waiter(r, unit);
        }
        self.begin_next_clearing(unit);
    }

    /// 0x54 and 0x5A (`order_return_resources`).
    pub(crate) fn order_return_resources(&mut self, unit: Slot) {
        let c = self.units[unit].worker.cargo_flags;
        if c & 0x3 == 0 {
            return self.stop_and_begin_next(unit);
        }
        self.gather_entry(unit);
        let mut d = self.units[unit].order_target.unit;
        if d.is_none() || !self.is_active_town_hall(d) {
            d = Slot::NONE;
            self.units[unit].order_state = 0;
        }
        match self.units[unit].order_state {
            0 => {
                if d.is_none() {
                    match self.find_depot(unit) {
                        None if self.units[unit].ai != crate::ai::UnitAi::None => {
                            let ai = OrderId(0x9c);
                            self.issue_immediate_order_without_target(unit, ai);
                            return;
                        }
                        None => {
                            self.units[unit].order_wait.0 = 75;
                            return;
                        }
                        Some(found) => d = found,
                    }
                }
                self.units[unit].order_target.unit = d;
                self.units.note_ref(d);
                if self.set_unit_move_target_unit(unit, d) {
                    self.units[unit].order_state = 1;
                }
            }
            1 => match self.reached(unit) {
                0 => {}
                2 => {
                    let u = &mut self.units[unit];
                    u.order_target.unit = Slot::NONE;
                    u.order_state = 0;
                }
                _ => {
                    let next = if self.units[unit].ai != crate::ai::UnitAi::None {
                        OrderId(0x9c)
                    } else if c & 0x1 != 0 {
                        gid::HARVEST_GAS_MOVE
                    } else {
                        gid::MOVE_TO_MINERALS
                    };
                    let h = self.units[unit].worker.current_harvest_target;
                    self.prepend_targeting(unit, next, h);
                    self.begin_next_queued_or_idle_order(unit);
                    self.deposit_cargo(unit);
                    if matches!(self.units[d].unit_id.0, 0x83..=0x85) {
                        self.update_larva_weights(d, unit);
                    }
                }
            },
            _ => {}
        }
    }

    /// 0x97 (`order_reset_collision_harvester`), every frame.
    pub(crate) fn order_reset_harvest_collision(&mut self, unit: Slot) {
        if self.first_queued(unit).is_some_and(|o| in_gather_mask(o.0)) {
            self.issue_order_without_target(unit, order::RESET_HARVEST_COLLISION, false);
            self.begin_next_clearing(unit);
            // ShieldBattery hooks the whole body, so this follows the activation: done before
            // it, the head it moves is activated at once and the harvester never leaves 0x97.
            if self.logic_fix(crate::ruleset::LogicFix::HarvestCollisionRestore) {
                self.requeue_collision_reset_first(unit);
            }
            return;
        }
        self.units[unit].status_flags &= !(status::NO_COLLIDE | status::GATHERING);
        self.mark_overlapping_units(unit);
        if self.units[unit].order_queue.is_empty() {
            let idle = OrderId(units::RETURN_TO_IDLE[self.units[unit].unit_id.index()]);
            self.issue_order_without_target(unit, idle, false);
        }
        self.reset_unit_movement(unit);
        self.begin_next_clearing(unit);
    }

    /// ShieldBattery's `HarvestCollisionRestore` (`game_thread.rs`
    /// `order_reset_collision_harvester`), after the head harvest order is activated: the
    /// collision reset just queued again at the end goes to the front of the queue once a
    /// non-harvest order is queued behind the harvest orders.
    fn requeue_collision_reset_first(&mut self, unit: Slot) {
        let links = &self.orders.links;
        let queue = self.units[unit].order_queue;
        let Some(requeued) = queue.tail().get() else {
            return;
        };
        if self.orders.arena[requeued].order != order::RESET_HARVEST_COLLISION {
            return;
        }
        let first_other = queue
            .iter(links)
            .find(|&o| !in_gather_mask(self.orders.arena[o].order.0));
        if first_other.is_some_and(|o| o != requeued) {
            let u = &mut self.units[unit];
            u.order_queue.unlink(&mut self.orders.links, requeued);
            u.order_queue.push_head(&mut self.orders.links, requeued);
        }
    }

    /// 0x96 (`order_reset_collision`), every frame.
    pub(crate) fn order_reset_collision(&mut self, unit: Slot) {
        let id = self.units[unit].unit_id;
        let sprite = self.units[unit].flingy.sprite;
        if sprite.is_some() {
            self.set_sprite_elevation(sprite, units::ELEVATION_LEVEL[id.index()]);
        }
        let u = &mut self.units[unit];
        u.status_flags |= status::GROUND_UNIT;
        u.status_flags &= !(status::NO_COLLIDE | status::GATHERING);
        self.mark_overlapping_units(unit);
        self.reset_unit_movement(unit);
        if self.units[unit].order_queue.is_empty() {
            let idle = OrderId(units::RETURN_TO_IDLE[id.index()]);
            self.issue_order_without_target(unit, idle, false);
        }
        self.begin_next_clearing(unit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gather_mask_is_0x7dd_from_0x4f() {
        let inside: Vec<u8> = (0..=0xffu8).filter(|&o| in_gather_mask(o)).collect();
        assert_eq!(
            inside,
            vec![0x4f, 0x51, 0x52, 0x53, 0x55, 0x56, 0x57, 0x58, 0x59]
        );
    }

    #[test]
    fn the_mining_point_is_20_pixels_ahead() {
        assert_eq!(direction_offset(0, 20), Point::new(0, -20));
        assert_eq!(direction_offset(64, 20), Point::new(20, 0));
        assert_eq!(direction_offset(128, 20), Point::new(0, 20));
        // Facing 61: an SCV at (3988, 212) mines at (4007, 210).
        assert_eq!(direction_offset(61, 20), Point::new(19, -2));
    }
}
