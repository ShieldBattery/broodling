//! The Siege Tank's modes (`unit-modes.md` 1.12, 1.13): Siege Mode 0x62, Tank Mode 0x63 and the
//! sieged tank's Watch Target 0x64.

use crate::finder::Rect;
use crate::flingy::Target;
use crate::game::Game;
use crate::geom::{DIRECTION_VECTORS, Point, xy_direction};
use crate::list::Slot;
use crate::orders::NO_FOW;
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::iscript::Animation;
use broodling_rules::{OrderId, UnitId};

/// The turret's order while its tank changes mode (no body).
const NOTHING_WAIT: OrderId = OrderId(0x18);
const WATCH_TARGET: OrderId = OrderId(0x64);
/// Flingy flag 0x2: moving.
const MOVING: u8 = 0x2;

impl Game {
    /// `flingy_set_facing_target_toward_direction32`: a point about 16 pixels out
    /// along the 32-step direction `d`, written only if it changed.
    pub(super) fn face_toward_direction32(&mut self, unit: Slot, d: u8) {
        let (vx, vy) = DIRECTION_VECTORS[usize::from(d.wrapping_shl(3))];
        let f = &mut self.units[unit].flingy;
        let (ex, ey) = f.exact_position;
        let p = Point::new(
            ((((vx << 12) >> 8) + ex) >> 8) as i16,
            ((((vy << 12) >> 8) + ey) >> 8) as i16,
        );
        if f.facing_target != p {
            f.facing_target = p;
        }
    }

    /// `unit_is_aligned_with_move_waypoint`: the facing target is the position, or
    /// the facing points at it.
    pub(super) fn aligned(&self, unit: Slot) -> bool {
        let f = &self.units[unit].flingy;
        let (p, t) = (f.position, f.facing_target);
        t == p
            || f.facing
                == xy_direction(
                    i32::from(t.x) - i32::from(p.x),
                    i32::from(t.y) - i32::from(p.y),
                )
    }

    /// `unit_set_subunit_iscript_animation(tank, anim)`: forced, on the turret,
    /// with the turret as the context unit.
    fn turret_animation(&mut self, tank: Slot, anim: Animation) {
        let s = self.units[tank].subunit;
        if s.is_none() {
            return;
        }
        let saved = self.context.unit;
        self.context.unit = s;
        self.unit_set_animation(s, anim, true);
        self.context.unit = saved;
    }

    /// The turret holds 0x18 on its tank while the mode changes, and turns to its rest facing.
    fn turret_waits(&mut self, tank: Slot) {
        let s = self.units[tank].subunit;
        let target = Target {
            pos: self.unit_pos(tank),
            unit: tank,
        };
        self.issue_immediate_order(s, NOTHING_WAIT, target, NO_FOW);
        let d = units::UNIT_DIRECTION[self.units[s].unit_id.index()];
        self.face_toward_direction32(s, d);
        self.turret_animation(tank, Animation::SpecialState1);
    }

    /// The end of both modes for the turret: its idle order if its queue is empty, then begin
    /// next clearing.
    fn turret_resumes(&mut self, tank: Slot) {
        let s = self.units[tank].subunit;
        if s.is_none() {
            return;
        }
        if self.units[s].order_queue.is_empty() {
            let idle = OrderId(units::RETURN_TO_IDLE[self.units[s].unit_id.index()]);
            self.issue_order_without_target(s, idle, false);
        }
        self.begin_next_clearing(s);
    }

    /// 0x62 Siege Mode (`order_siege_mode`), every frame.
    pub(super) fn order_siege_mode(&mut self, tank: Slot) {
        if self.units[tank].order_state == 0 {
            if !matches!(self.units[tank].unit_id.0, 0x05 | 0x17) {
                return self.begin_next_queued_or_idle_order(tank);
            }
            if self.units[tank].flingy.flags & MOVING != 0 {
                self.stop_moving_and_reset_target_waypoint(tank);
            }
            self.units[tank].order_state = 1;
        }
        if self.units[tank].order_state == 1 {
            let s = self.units[tank].subunit;
            if self.units[tank].flingy.flags & MOVING != 0
                || self.units[s].flingy.flags & MOVING != 0
                || self.units[s].status_flags & status::NO_BREAK != 0
            {
                return;
            }
            let d = units::UNIT_DIRECTION[self.units[tank].unit_id.index()];
            self.face_toward_direction32(tank, d);
            self.turret_waits(tank);
            self.units[tank].order_state = 2;
            if self.landed_building_under(tank) {
                return self.kill_unit(tank);
            }
        }
        if self.units[tank].order_state == 2 {
            let s = self.units[tank].subunit;
            if !self.aligned(tank) || !self.aligned(s) {
                return;
            }
            let to = if self.units[tank].unit_id.0 == 0x05 {
                0x1e
            } else {
                0x19
            };
            self.transform_unit(tank, UnitId(to));
            self.units[tank].order_state = 3;
        }
        if self.units[tank].order_state != 3 || self.units[tank].flingy.order_signal & 1 == 0 {
            return;
        }
        self.units[tank].flingy.order_signal &= !1;
        let idle = OrderId(units::RETURN_TO_IDLE[self.units[tank].unit_id.index()]);
        match self.first_queued(tank) {
            None => self.issue_order_without_target(tank, idle, false),
            Some(WATCH_TARGET) => {}
            Some(_) => self.issue_immediate_order_without_target(tank, idle),
        }
        self.begin_next_clearing(tank);
        self.turret_resumes(tank);
    }

    /// The building check of Siege Mode's state 1: the first unit over the tank's collision box
    /// that is not the tank, is a landed building and collides.
    fn landed_building_under(&mut self, tank: Slot) -> bool {
        let b = self.unit_box(tank);
        let rect = Rect::new(b.left as i16, b.top as i16, b.right as i16, b.bottom as i16);
        let mut found = self.query.take();
        self.finder.area_query(rect, &mut found);
        let hit = found.iter().any(|&u| {
            let f = self.units[u].status_flags;
            u != tank && f & status::GROUNDED_BUILDING != 0 && f & status::NO_COLLIDE == 0
        });
        found.clear();
        self.query.give(found);
        hit
    }

    /// 0x63 Tank Mode (`order_tank_mode`), every frame.
    pub(super) fn order_tank_mode(&mut self, tank: Slot) {
        if self.units[tank].order_state == 0 {
            if !matches!(self.units[tank].unit_id.0, 0x1e | 0x19) {
                return self.begin_next_queued_or_idle_order(tank);
            }
            let s = self.units[tank].subunit;
            if self.units[s].status_flags & status::NO_BREAK != 0 {
                return;
            }
            self.turret_waits(tank);
            self.units[tank].order_state = 2;
        }
        if self.units[tank].order_state == 2 {
            let s = self.units[tank].subunit;
            if !self.aligned(s) {
                return;
            }
            self.unit_set_animation(tank, Animation::SpecialState2, true);
            self.turret_animation(tank, Animation::SpecialState2);
            self.units[tank].flingy.order_signal &= !1;
            self.units[tank].order_state = 3;
        }
        if self.units[tank].order_state != 3 || self.units[tank].flingy.order_signal & 1 == 0 {
            return;
        }
        self.units[tank].flingy.order_signal &= !1;
        let to = if self.units[tank].unit_id.0 == 0x1e {
            0x05
        } else {
            0x17
        };
        self.transform_unit(tank, UnitId(to));
        if self.units[tank].order_queue.is_empty() {
            let idle = OrderId(units::RETURN_TO_IDLE[self.units[tank].unit_id.index()]);
            self.issue_order_without_target(tank, idle, false);
        }
        self.begin_next_clearing(tank);
        self.turret_resumes(tank);
    }

    /// 0x64 Watch Target (`order_watch_target`), gated: the sieged tank keeps its
    /// target while it can be attacked and is in range (or the tank is not an immobile
    /// attacker); else its idle order at the target point.
    pub(super) fn order_watch_target(&mut self, tank: Slot) {
        let t = self.units[tank].order_target.unit;
        if t.is_some()
            && self.can_attack_unit(tank, t, true)
            && (self.target_in_current_weapon_range(tank, t) || self.right_click_action(tank) != 3)
        {
            return;
        }
        // `unit_begin_idle_order_at_position_if_queue_empty`.
        if self.units[tank].order_queue.is_empty() {
            let ai = self.ai_idle_order(tank);
            let idle = ai.unwrap_or(OrderId(
                units::RETURN_TO_IDLE[self.units[tank].unit_id.index()],
            ));
            let at = Target {
                pos: if ai.is_some() {
                    crate::geom::Point::default()
                } else {
                    self.units[tank].order_target.pos
                },
                unit: Slot::NONE,
            };
            self.issue_immediate_order(tank, idle, at, NO_FOW);
        } else {
            self.do_next_queued_order(tank);
        }
    }
}
