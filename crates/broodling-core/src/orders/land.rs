//! A flying Terran building landing (`construction.md` 1.7.2): order 0x47, its footprint
//! reservation, the landing dust, and what it does to the units under it.

use super::lift::{LIFT_SPEED, LIFTOFF};
use crate::events::{Action, Phase, Refusal, point};
use crate::finder::Rect;
use crate::flingy::Target;
use crate::game::Game;
use crate::geom::Point;
use crate::list::Slot;
use crate::orders::NO_FOW;
use crate::unit::status;
use broodling_rules::OrderId;
use broodling_rules::generated::{images, units};
use broodling_rules::iscript::Animation;

const LAND: OrderId = OrderId(0x47);
const PLACE_ADDON: OrderId = OrderId(0x24);
/// The LO table kind of the landing dust.
const LANDING_DUST: u8 = 3;

impl Game {
    /// 0x47 (`order_building_land`), every frame.
    pub(super) fn order_building_land(&mut self, unit: Slot) {
        let target = self.units[unit].order_target;
        if self.units[unit].status_flags & status::GROUNDED_BUILDING != 0 {
            self.issue_immediate_order_without_target(unit, LIFTOFF);
            self.prepare_issue_order(unit, LAND, target, NO_FOW, false);
            let idle = self.idle_order(unit);
            self.issue_order_without_target(unit, idle, false);
            return;
        }
        let sprite = self.units[unit].flingy.sprite;
        match self.units[unit].order_state {
            0 => {
                let y_offset = self.last_image_y_offset(sprite).unwrap_or(0);
                let p = Point::new(target.pos.x, target.pos.y.wrapping_sub(i16::from(y_offset)));
                self.set_unit_move_target_position(unit, p);
                self.units[unit].order_state = 1;
            }
            1 => {
                if !self.at_move_target(unit) {
                    return;
                }
                let u = &self.units[unit];
                let ty = u.unit_id;
                let [pw, ph] = units::PLACEBOX_SIZE[ty.index()].map(i32::from);
                let tx = ((i32::from(target.pos.x) - pw / 2) >> 5) as i16;
                let tile_y = ((i32::from(target.pos.y) - ph / 2) >> 5) as i16;
                let code = self.placement_state(unit, u.player, tx, tile_y, ty, true);
                if code != 0 {
                    let (action, reason) = (Action::Land(ty.0), Refusal::Placement(code));
                    self.event_refused(unit, action, point(target.pos), Phase::Arrival, reason);
                    if self.first_queued(unit) == Some(PLACE_ADDON) {
                        self.remove_first_queued(unit, PLACE_ADDON);
                    }
                    return self.begin_next_queued_or_idle_order(unit);
                }
                self.set_footprint_occupied_at(unit, target.pos, true);
                self.units[unit].building.is_landing = 1;
                self.set_unit_move_target_position(unit, target.pos);
                self.freeze_shadow(sprite, true);
                let u = &mut self.units[unit];
                u.status_flags |= status::ORDER_NOT_INTERRUPTIBLE;
                u.flingy.top_speed = LIFT_SPEED as u32;
                u.flingy.set_speed(LIFT_SPEED);
                u.order_state = 2;
            }
            2 => {
                if self.facing_ready(unit) {
                    self.unit_set_animation(unit, Animation::Landing, true);
                    self.units[unit].order_state = 3;
                    self.landed(unit, target.pos);
                }
            }
            3 => self.landed(unit, target.pos),
            _ => {}
        }
    }

    /// 0x47 state 3: at the move target with order signal 0x10, the building comes down.
    fn landed(&mut self, unit: Slot, at: Point) {
        if !self.at_move_target(unit) || self.units[unit].flingy.order_signal & 0x10 == 0 {
            return;
        }
        self.units[unit].flingy.order_signal &= !0x10;
        self.set_footprint_occupied_at(unit, at, false);
        self.end_collision_tracking(unit);
        let u = &mut self.units[unit];
        u.status_flags =
            (u.status_flags & !(status::CAN_TURN | status::CAN_MOVE)) | status::GROUNDED_BUILDING;
        // A landing can leave a fog sprite of its own (sprites spec 8.2).
        let sprite = self.units[unit].flingy.sprite.get().map(|s| s.index());
        self.fog_reserve.landed(sprite);
        self.reset_unit_movement(unit);
        let sprite = self.units[unit].flingy.sprite;
        self.set_sprite_elevation(sprite, 4);
        // `unit_set_air_flag(unit, 0)`: the flag, then the movement reset again.
        self.units[unit].status_flags &= !status::FLYING;
        self.reset_unit_movement(unit);
        self.move_unit(unit, at);
        self.begin_collision_tracking(unit);
        self.set_shadow_y_offset(sprite, 0);
        self.freeze_shadow(sprite, false);
        self.landing_dust(sprite);
        self.units[unit].building.is_landing = 0;
        let rect = {
            let b = self.unit_box(unit);
            Rect::new(b.left as i16, b.top as i16, b.right as i16, b.bottom as i16)
        };
        self.crush_under(unit, rect);
        self.fix_landing_queue(unit);
        self.lift_for_blockers(unit, rect);
        self.begin_next_clearing(unit);
        if let Some(a) = self.find_matching_addon(unit) {
            self.link_building_to_addon(unit, a);
        }
    }

    /// `unit_create_landing_dust_overlay`: as the lift-off dust, from the landing
    /// LO table, after the move.
    fn landing_dust(&mut self, sprite: Slot) {
        let Some(main) = self.sprites[sprite].main_image.get() else {
            return;
        };
        if images::LANDING_DUST_OVERLAY[self.images[main].id.index()] == 0 {
            return;
        }
        self.dust_pass(sprite, main, LANDING_DUST, 0, false);
        self.dust_pass(sprite, main, LANDING_DUST, 0x10, true);
    }

    /// Whether `other` counts as stuck under a landing building: no eligible right-click
    /// action and an attack capability.
    fn pinned_under(&mut self, other: Slot) -> bool {
        let landed = self.units[other].status_flags & status::GROUNDED_BUILDING != 0;
        let eligible = !landed && !matches!(self.right_click_action(other), 0 | 3);
        !eligible && self.has_attack_capability(other)
    }

    /// The crush pass (`landing_kill_footprint_candidate`): every other unit in the
    /// box that is not an enemy dies if burrowed or pinned.
    fn crush_under(&mut self, unit: Slot, rect: Rect) {
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        for &other in found.iter() {
            if other == unit || self.units_are_enemies(unit, other) {
                continue;
            }
            if self.units[other].status_flags & status::BURROWED != 0 || self.pinned_under(other) {
                self.kill_unit(other);
            }
        }
        found.clear();
        self.query.give(found);
    }

    /// The queue after landing: a Move or Follow head gets a lift-off before it; otherwise the
    /// queue is emptied back to a Place Add-On head, and an empty queue gets the idle order.
    fn fix_landing_queue(&mut self, unit: Slot) {
        if matches!(self.first_queued(unit), Some(OrderId(0x06 | 0x31))) {
            // `insert_order_before_without_target`: no target and no fow, before the head.
            return self.prepend_order(unit, LIFTOFF, Target::default());
        }
        loop {
            let q = self.units[unit].order_queue;
            let Some(tail) = q.tail().get() else {
                break;
            };
            if q.head().get() == Some(tail) && self.orders.arena[tail].order == PLACE_ADDON {
                break;
            }
            self.remove_queued_order(unit, tail);
        }
        if self.units[unit].order_queue.is_empty() {
            let idle = self.idle_order(unit);
            self.issue_immediate_order_without_target(unit, idle);
        }
    }

    /// The blocked pass: any other live unit pinned in the box makes the building lift again.
    fn lift_for_blockers(&mut self, unit: Slot, rect: Rect) {
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        let mut blocked = false;
        for &other in found.iter() {
            if other != unit && self.units[other].order.0 != 0 && self.pinned_under(other) {
                blocked = true;
                break;
            }
        }
        found.clear();
        self.query.give(found);
        if blocked {
            self.issue_immediate_order_without_target(unit, LIFTOFF);
            let idle = self.idle_order(unit);
            self.issue_order_without_target(unit, idle, false);
        }
    }

    /// The type's return-to-idle order.
    fn idle_order(&self, unit: Slot) -> OrderId {
        OrderId(units::RETURN_TO_IDLE[self.units[unit].unit_id.index()])
    }
}
