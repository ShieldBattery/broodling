//! The Carrier and its Interceptors (`special-units.md` 1.8, 1.10): Carrier idle, Fight and Hold
//! (0x32, 0x38, 0x39), Attack (0x35), the hangar attack-move 0x37 of both families, Stop (0x34),
//! and the Interceptor's Strafe Unit (0x40) and Return (0x45). All gated.

use super::hangar::{INTERCEPTOR, is_reaver_family};
use crate::combat::AUTO_ATTACK;
use crate::game::Game;
use crate::geom::Point;
use crate::list::Slot;
use crate::orders::position_in_range;
use crate::unit::status;
use broodling_rules::OrderId;
use broodling_rules::generated::units;

const CARRIER_IDLE: OrderId = OrderId(0x32);
const MOVE: OrderId = OrderId(0x06);
const NOTHING: OrderId = OrderId(0x17);
const INTERCEPTOR_ATTACK: OrderId = OrderId(0x40);
const INTERCEPTOR_RETURN: OrderId = OrderId(0x45);
/// Unit flag 0x8: retaliating, restored with 0x08000000 around a hangar attack's activation.
const RETALIATING: u32 = 0x8;
/// The Carrier waits this long after each launch.
const LAUNCH_INTERVAL: u8 = 7;
/// The Reaver waits this long after each launch.
pub(super) const SCARAB_INTERVAL: u8 = 60;
/// An Interceptor strafes past its target within this distance.
const STRAFE_RANGE: u32 = 50;

impl Game {
    /// The acquisition range in pixels, the hangar orders' launch range.
    pub(super) fn hangar_range(&self, unit: Slot) -> u32 {
        u32::from(self.acquisition_range_of(unit)) << 5
    }

    /// 0x32 Carrier, 0x38 Carrier Fight, 0x39 Carrier Hold
    /// (`order_carrier_idle_attack_unit_or_hold_position`). A unit with AI not
    /// ready to launch, its order timer run out, takes Computer AI (0x9C).
    pub(super) fn order_carrier(&mut self, unit: Slot) {
        let r = self.hangar_range(unit);
        if self.hangar_step(unit, r, 0) {
            self.launch_interceptor(unit);
        } else {
            self.hangar_ai_idle(unit);
        }
    }

    /// The idle hangar orders' tail for a unit with AI whose order timer has run out.
    pub(super) fn hangar_ai_idle(&mut self, unit: Slot) {
        if self.unit_ai(unit) != crate::ai::UnitAi::None && self.units[unit].order_timer == 0 {
            self.issue_immediate_order_without_target(unit, OrderId(0x9c));
        }
    }

    /// The launch of 0x32/0x38/0x39 and 0x37: full shields, one elevation under the Carrier,
    /// Strafe Unit on its target, and the Carrier's order timer 7.
    fn launch_interceptor(&mut self, unit: Slot) {
        let c = self.launch_hangar_child(unit);
        if c.is_none() {
            return;
        }
        self.units[c].shields = i32::from(self.unit_shields(self.units[c].unit_id.index())) << 8;
        let base = self.sprites[self.units[unit].flingy.sprite].elevation;
        let sprite = self.units[c].flingy.sprite;
        self.set_sprite_elevation_relative(sprite, base, -1);
        let t = self.units[unit].order_target.unit;
        self.issue_targeting_unit(c, INTERCEPTOR_ATTACK, t);
        self.units[unit].order_timer = LAUNCH_INTERVAL;
    }

    /// 0x35 Carrier Attack (`order_carrier_attack`) and, without the retarget, 0x3B
    /// Reaver Attack (`order_reaver_attack`): on to the Fight order (Hold kept),
    /// with flags 0x8 and 0x08000000 restored after its activation.
    pub(super) fn order_hangar_attack(&mut self, unit: Slot) {
        let t = self.units[unit].order_target.unit;
        if t.is_none() {
            return self.begin_next_queued_or_idle_order(unit);
        }
        if !self.can_attack_unit(unit, t, true) {
            let p = self.units[unit].order_target.pos;
            let target = crate::flingy::Target {
                pos: p,
                unit: Slot::NONE,
            };
            return self.issue_immediate_order(unit, MOVE, target, crate::orders::NO_FOW);
        }
        let saved = self.units[unit].status_flags;
        let id = self.units[unit].unit_id.0;
        if !is_reaver_family(id) {
            self.retarget_hangar_children(unit);
        }
        let t = self.units[unit].order_target.unit;
        let o = self.units[unit].order.0;
        let fight = if is_reaver_family(id) {
            if o == 0x3e { 0x3e } else { 0x3d }
        } else if o == 0x39 {
            0x39
        } else {
            0x38
        };
        let pos = if t.is_some() {
            self.unit_pos(t)
        } else {
            Point::default()
        };
        let target = crate::flingy::Target { pos, unit: t };
        self.prepend_order(unit, OrderId(fight), target);
        self.do_next_queued_order(unit);
        let keep = RETALIATING | AUTO_ATTACK;
        let u = &mut self.units[unit];
        u.status_flags = (u.status_flags & !keep) | (saved & keep);
    }

    /// 0x37 (`order_carrier_move`), both families: move to the order target
    /// position once, then engage as 0x32 or 0x3A on the way; a Reaver with a target is
    /// rewritten to 0x3D.
    pub(super) fn order_hangar_move(&mut self, unit: Slot) {
        if self.units[unit].order_state == 0 {
            let p = self.units[unit].order_target.pos;
            // Refused only for a unit with AI: the order waits in state 0.
            if !self.set_unit_move_target_position(unit, p) {
                return;
            }
            self.units[unit].order_state = 1;
        }
        if !is_reaver_family(self.units[unit].unit_id.0) {
            return self.order_carrier(unit);
        }
        if !self.reaver_engage(unit) {
            self.hangar_ai_idle(unit);
        }
        if self.units[unit].order_target.unit.is_some() {
            self.units[unit].order = OrderId(0x3d);
        }
    }

    /// 0x34 Carrier Stop (`order_carrier_stop`): every Interceptor in flight
    /// returns, then 0x32 on the current target.
    pub(super) fn order_carrier_stop(&mut self, unit: Slot) {
        self.stop_moving_and_reset_target_waypoint(unit);
        let mut cur = self.units[unit].hangar_outside.head();
        while let Some(c) = cur.get() {
            cur = self.units.hangar_links[c.index()].next;
            self.issue_immediate_order_without_target(c, INTERCEPTOR_RETURN);
        }
        let t = self.units[unit].order_target.unit;
        self.issue_targeting_unit(unit, CARRIER_IDLE, t);
    }

    /// `scatter_unit_spawn_position(unit, p, k)`: a random point around `p`,
    /// mirrored off the map edges and clamped as an Interceptor's, becomes the move target.
    fn strafe_point(&mut self, unit: Slot, p: Point, k: i32) {
        let mut dx = self.rng.draw_range(-127, 128).wrapping_mul(k);
        let mut dy = self.rng.draw_range(-127, 128).wrapping_mul(k);
        let [l, t, r, b] = units::BOUNDS[usize::from(INTERCEPTOR)].map(i32::from);
        let (w, h) = self.map_size_i32();
        let x = i32::from(p.x) + dx;
        if x < l || x >= w - r {
            dx = -dx;
        }
        let y = i32::from(p.y) + dy;
        if y < t || y >= h - b {
            dy = -dy;
        }
        let x = i32::from(p.x.wrapping_add(dx as i16));
        let y = i32::from(p.y.wrapping_add(dy as i16));
        let x = if x < l {
            l
        } else if x >= w - r {
            w - r - 1
        } else {
            x
        };
        let y = if y < t {
            t
        } else if y >= h - b - 32 {
            h - b - 33
        } else {
            y
        };
        self.set_unit_move_target_position(unit, Point::new(x as i16, y as i16));
    }

    /// 0x40 Strafe Unit (`order_interceptor_attack`).
    pub(super) fn order_interceptor_attack(&mut self, unit: Slot) {
        let parent = self.units[unit].hangar_parent;
        let low = (u32::from(self.unit_shields(usize::from(INTERCEPTOR))) << 8) >> 2;
        if parent.is_some() && self.units[unit].shields < low as i32 {
            return self.issue_immediate_order_without_target(unit, INTERCEPTOR_RETURN);
        }
        let t = self.units[unit].order_target.unit;
        if (t.is_none() || self.units[t].status_flags & status::INVINCIBLE != 0)
            && !self.retaliate(unit)
        {
            return self.issue_immediate_order_without_target(unit, INTERCEPTOR_RETURN);
        }
        let t = self.units[unit].order_target.unit;
        self.units[unit].order_target.pos = self.unit_pos(t);
        if parent.is_some() {
            // The leash: the target must stay in reach of the Carrier.
            let leash = (u32::from(self.acquisition_range_of(parent)) + 2) << 5;
            if !self.target_in_range(parent, leash, t) {
                return self.issue_immediate_order_without_target(unit, INTERCEPTOR_RETURN);
            }
        }
        let target = self.units[unit].order_target.pos;
        match self.units[unit].order_state {
            0 => {
                if parent.is_none() {
                    return self.kill_unit(unit);
                }
                self.strafe_point(unit, target, 3);
                self.units[unit].order_timer = 15;
                self.units[unit].order_state = 1;
                self.interceptor_rise(unit);
            }
            1 => self.interceptor_rise(unit),
            3 => self.interceptor_pass(unit),
            4 => {
                let mt = self.units[unit].flingy.move_target.pos;
                if position_in_range(self.units[unit].flingy.exact_position, mt, 50) {
                    self.strafe_point(unit, target, 2);
                    self.units[unit].order_state = 5;
                }
            }
            5 => {
                let mt = self.units[unit].flingy.move_target.pos;
                // The game waits on the move target here; an Interceptor flies, so
                // no refusal reaches it.
                if position_in_range(self.units[unit].flingy.exact_position, mt, 50)
                    && self.set_unit_move_target_position(unit, target)
                {
                    self.units[unit].order_state = 3;
                }
            }
            _ => {}
        }
    }

    /// State 1 of 0x40: when the timer runs out, two elevations up and on to state 3.
    fn interceptor_rise(&mut self, unit: Slot) {
        if self.units[unit].order_timer != 0 {
            return;
        }
        let sprite = self.units[unit].flingy.sprite;
        let base = self.sprites[sprite].elevation;
        self.set_sprite_elevation_relative(sprite, base, 2);
        self.units[unit].order_state = 3;
        self.interceptor_pass(unit);
    }

    /// State 3 of 0x40: fire if in range, then past the target or towards it.
    fn interceptor_pass(&mut self, unit: Slot) {
        let t = self.units[unit].order_target.unit;
        if self.target_in_current_weapon_range(unit, t) {
            self.do_attack(unit);
        }
        let target = self.units[unit].order_target.pos;
        if self.target_in_range(unit, STRAFE_RANGE, t) {
            self.strafe_point(unit, target, 1);
            self.units[unit].order_state = 4;
        } else {
            self.set_unit_move_target_position(unit, target);
        }
    }

    /// 0x45 Return (`order_interceptor_return`): to the Carrier, two elevations under
    /// it once within 60, docked within 10.
    pub(super) fn order_interceptor_return(&mut self, unit: Slot) {
        let parent = self.units[unit].hangar_parent;
        if parent.is_none() {
            return self.kill_unit(unit);
        }
        let q = self.unit_pos(parent);
        let exact = self.units[unit].flingy.exact_position;
        if self.units[unit].order_state == 0 && position_in_range(exact, q, 60) {
            self.units[unit].order_state = 1;
            if self.units[unit].unit_id.0 == INTERCEPTOR {
                let base = self.sprites[self.units[parent].flingy.sprite].elevation;
                let sprite = self.units[unit].flingy.sprite;
                self.set_sprite_elevation_relative(sprite, base, -2);
            }
        }
        if !position_in_range(exact, q, 10) {
            self.set_unit_move_target_position(unit, q);
            return;
        }
        let links = &mut self.units.hangar_links;
        let p = &mut self.units.records[parent.index()];
        p.hangar_outside.unlink(links, unit);
        p.hangar_inside.push_head(links, unit);
        self.units[unit].hangar_in_flight = false;
        self.hide_unit(unit);
        self.issue_immediate_order_without_target(unit, NOTHING);
    }
}
