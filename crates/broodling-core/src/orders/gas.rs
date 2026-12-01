//! A worker inside a gas building (`gathering.md` 1.3 0x53, 1.6): entering hides it, and after
//! the order timer it comes out at an exit position facing the depot, carrying gas.

use super::gather::gid;
use super::id;
use crate::finder::Rect;
use crate::flingy::Target;
use crate::game::Game;
use crate::geom::{DIRECTION_VECTORS, Point, xy_direction};
use crate::list::Slot;
use crate::path::legal::clip;
use broodling_rules::OrderId;
use broodling_rules::generated::units;

/// Order timers inside the building and after a blocked exit.
const INSIDE: u8 = 37;
const BLOCKED_EXIT: u8 = 18;

impl Game {
    /// 0x53 (`order_harvest_gas`): gated while active, every frame while hidden.
    pub(crate) fn order_in_gas_building(&mut self, w: Slot) {
        let t = self.units[w].order_target.unit;
        let hidden = self.sprite_hidden(w);
        if !hidden && (t.is_none() || !self.is_gas_building_for(t, w) || self.carries_powerup(w)) {
            self.stop_moving_and_reset_target_waypoint(w);
            self.begin_next_clearing(w);
            if self.units[w].worker.is_harvesting != 0 {
                let r = self.units[w].worker.harvest_target;
                self.release_resource(w, r);
            }
            return;
        }
        self.gather_entry(w);
        match self.units[w].order_state {
            0 => {
                self.detach_and_hide(w);
                let u = &mut self.units[w];
                u.order_state = 5;
                u.order_timer = INSIDE;
            }
            5 if self.units[w].order_timer == 0 => self.leave_gas_building(w, t),
            _ => {}
        }
    }

    /// `detach_unit_references_and_reset_movement(W, 1)`: references and bullet
    /// targets cleared, out of the finder, active to hidden list (second position), sprites
    /// hidden, movement reset. Selections are kept.
    fn detach_and_hide(&mut self, w: Slot) {
        self.remove_references(w, false);
        self.clear_bullet_references(w);
        self.end_collision_tracking(w);
        self.units.active.unlink(&mut self.units.links, w);
        self.units.hidden.insert_second(&mut self.units.links, w);
        let sprite = self.units[w].flingy.sprite;
        if sprite.is_some() {
            self.hide_sprite(sprite);
        }
        let sub = self.units[w].subunit;
        if sub.is_some() && self.units[sub].flingy.sprite.is_some() {
            let s = self.units[sub].flingy.sprite;
            self.hide_sprite(s);
        }
        self.reset_unit_movement(w);
    }

    /// 0x53 state 5 at timer 0: the exit, the cargo, and the trip back.
    fn leave_gas_building(&mut self, w: Slot, t: Slot) {
        let Some((pos, dir)) = self.gas_exit_position(w, t) else {
            self.units[w].order_timer = BLOCKED_EXIT;
            return;
        };
        self.set_unit_direction(w, dir);
        self.move_unit(w, pos);
        self.show_unit(w);
        if t.is_some() {
            self.extract_resource(t, w);
        }
        if self.units[w].worker.is_harvesting != 0 {
            let r = self.units[w].worker.harvest_target;
            self.release_resource(w, r);
        }
        self.remove_first_queued(w, id::RESET_HARVEST_COLLISION);
        if self.units[w].order_queue.is_empty() {
            let next = if self.units[w].worker.cargo_flags & 0x1 != 0 {
                gid::RETURN_GAS
            } else {
                OrderId(units::RETURN_TO_IDLE[self.units[w].unit_id.index()])
            };
            self.issue_order_without_target(w, next, false);
        }
        self.prepend_order(w, id::RESET_HARVEST_COLLISION, Target::default());
        self.begin_next_clearing(w);
    }

    /// `find_gas_harvest_exit_position(W, G)` (`gathering.md` 1.6): the point and
    /// the facing W comes out with.
    fn gas_exit_position(&mut self, w: Slot, g: Slot) -> Option<(Point, u8)> {
        let depot = self.find_depot(w);
        let facing = self.units[w].flingy.facing;
        let (Some(d), true) = (depot, g.is_some()) else {
            let here = self.unit_pos(w);
            let p = self.find_placement_near_point_in(w, here, None, true)?;
            return Some((p, facing));
        };
        let (gp, dp) = (self.unit_pos(g), self.unit_pos(d));
        let dir = xy_direction(
            i32::from(dp.x) - i32::from(gp.x),
            i32::from(dp.y) - i32::from(gp.y),
        );
        let (vx, vy) = DIRECTION_VECTORS[usize::from(dir.wrapping_sub(0x40))];
        let (ox, oy) = (((vx << 5) >> 8) as i16, ((vy << 5) >> 8) as i16);
        let from = [gp.x.wrapping_add(ox), gp.y.wrapping_add(oy)];
        let mut to = [dp.x.wrapping_add(ox), dp.y.wrapping_add(oy)];
        let b = self.unit_box(g);
        let [l, t, r, bo] = units::BOUNDS[self.units[w].unit_id.index()];
        let bounds = Rect::new(
            (b.left as i16).wrapping_sub(1).wrapping_sub(r),
            (b.top as i16).wrapping_sub(1).wrapping_sub(bo),
            (b.right as i16).wrapping_add(1).wrapping_add(l),
            (b.bottom as i16).wrapping_add(1).wrapping_add(t),
        );
        if let Some(s) = clip([from[0], from[1], to[0], to[1]], bounds) {
            to = [s[2], s[3]];
        }
        let to = Point::new(to[0], to[1]);
        let p = match self.find_placement_near_point_in(w, to, Some(bounds), true) {
            Some(p) => p,
            None => self.find_placement_near_point_in(w, to, None, true)?,
        };
        Some((p, dir))
    }
}
