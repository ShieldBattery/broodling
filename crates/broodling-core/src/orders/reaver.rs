//! The Reaver and its Scarabs (`special-units.md` 1.9, 1.11): Reaver idle, Fight and Hold (0x3A,
//! 0x3D, 0x3E, gated), Reaver Stop (0x07, gated) and the Scarab's Strafe Unit (0x41, every frame).
//! Reaver Attack (0x3B) is the Carrier's Attack body (`carrier.rs`).

use super::carrier::SCARAB_INTERVAL;
use super::hangar::SCARAB;
use crate::combat::CANNOT_ATTACK;
use crate::death::SELF_DESTRUCTED;
use crate::flingy::flags as fl;
use crate::game::{Game, Inexact};
use crate::geom::xy_direction;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::OrderId;
use broodling_rules::generated::{units, weapons};
use broodling_rules::iscript::Animation;

const REAVER_IDLE: OrderId = OrderId(0x3a);
/// Self Destructing: `kill_unit` at the Scarab's next order step.
const SELF_DESTRUCT: OrderId = OrderId(0xa5);
/// A Scarab dies this many timer steps after its first body, if not before.
const SCARAB_LIFETIME: u16 = 90;
/// Within this of a moving target a Scarab aims ahead of it.
const INTERCEPT_RANGE: i32 = 0x100;

impl Game {
    /// 0x3A Reaver, 0x3D Reaver Fight, 0x3E Reaver Hold
    /// (`order_reaver_idle_attack_unit_or_hold_position`). A unit with AI not ready
    /// to launch, its order timer run out, takes Computer AI (0x9C).
    pub(super) fn order_reaver(&mut self, unit: Slot) {
        if !self.reaver_engage(unit) {
            self.hangar_ai_idle(unit);
        }
    }

    /// The hangar step with the path limit `2R`; ready, a Reaver facing its target with no
    /// Scarab in flight launches one on it. Whether the step was ready.
    pub(super) fn reaver_engage(&mut self, unit: Slot) -> bool {
        let r = self.hangar_range(unit);
        if !self.hangar_step(unit, r, (r * 2) as i32) {
            return false;
        }
        if !self.reaver_faces_target(unit) {
            self.units[unit].order_wait = 0;
            return true;
        }
        if self.units[unit].status_flags & CANNOT_ATTACK != 0
            || !self.units[unit].hangar_outside.is_empty()
        {
            return true;
        }
        let s = self.launch_hangar_child(unit);
        if s.is_none() {
            return true;
        }
        let order = OrderId(units::ATTACK_UNIT[usize::from(SCARAB)]);
        let t = self.units[unit].order_target.unit;
        self.issue_targeting_unit(s, order, t);
        self.units[s].hangar_parent = unit;
        self.units[unit].order_timer = SCARAB_INTERVAL;
        true
    }

    /// The facing test of the Reaver's launch: the facing must be the direction to the order
    /// target position or one more, compared as integers, so 255 does not accept 0.
    fn reaver_faces_target(&mut self, unit: Slot) -> bool {
        let p = self.units[unit].order_target.pos;
        self.set_facing_target(unit, p);
        let from = self.unit_pos(unit);
        let dir = xy_direction(
            i32::from(p.x) - i32::from(from.x),
            i32::from(p.y) - i32::from(from.y),
        );
        let d = i32::from(self.units[unit].flingy.facing) - i32::from(dir);
        (0..=1).contains(&d)
    }

    /// 0x07 Reaver Stop (`order_reaver_stop`): every Scarab in flight destroys
    /// itself, then 0x3A on the current target.
    pub(super) fn order_reaver_stop(&mut self, unit: Slot) {
        self.stop_moving_and_reset_target_waypoint(unit);
        let mut cur = self.units[unit].hangar_outside.head();
        while let Some(c) = cur.get() {
            cur = self.units.hangar_links[c.index()].next;
            self.issue_immediate_order_without_target(c, SELF_DESTRUCT);
        }
        let t = self.units[unit].order_target.unit;
        self.issue_targeting_unit(unit, REAVER_IDLE, t);
    }

    /// 0x41 Strafe Unit (`order_scarab_attack`), every frame.
    pub(super) fn order_scarab_attack(&mut self, unit: Slot) {
        match self.units[unit].order_state {
            0 => {
                self.shorten_death_timer(unit, SCARAB_LIFETIME);
                self.units[unit].status_flags |= status::NO_COLLIDE;
                self.units[unit].order_timer = 7;
                let t = self.units[unit].order_target.unit;
                if t.is_some() {
                    self.update_move_target_unit(unit, t);
                } else {
                    // Only the point waits on its move target, refused for a
                    // Scarab holding AI.
                    let p = self.units[unit].order_target.pos;
                    if !self.set_unit_move_target_position(unit, p) {
                        return;
                    }
                }
                self.units[unit].order_state = 2;
            }
            2 => {
                if self.units[unit].order_timer == 0 {
                    self.units[unit].status_flags &= !status::NO_COLLIDE;
                    self.units[unit].order_state = 3;
                }
                self.scarab_close_in(unit);
            }
            3 => self.scarab_close_in(unit),
            6 if self.units[unit].flingy.order_signal & 1 != 0 => {
                self.units[unit].status_flags |= SELF_DESTRUCTED;
                self.kill_unit(unit);
            }
            _ => {}
        }
    }

    /// States 2 and 3 of 0x41: chase the target (aiming ahead of a moving one close by) and
    /// detonate within half the inner splash radius of it, or at the move target without one.
    fn scarab_close_in(&mut self, unit: Slot) {
        let t = self.units[unit].order_target.unit;
        let there = if t.is_some() {
            if self.units_within(unit, t, INTERCEPT_RANGE)
                && self.units[t].flingy.flags & fl::MOVING != 0
            {
                self.set_move_target_to_intercept(unit, t);
            } else {
                self.update_move_target_unit_if_ready(unit, t);
            }
            // The game reads the order target again here. A
            // Scarab that lost sight of its target at its move target began the next order,
            // 0x41 with no target, whose outcome the engine cannot know (`special-units.md`
            // 1.11).
            let t = self.units[unit].order_target.unit;
            if t.is_none() {
                return self.mark_inexact(Inexact::Unsupported("a scarab with no target"));
            }
            let w = units::GROUND_WEAPON[self.units[unit].unit_id.index()];
            let reach = weapons::INNER_SPLASH_RADIUS[usize::from(w)] >> 1;
            self.units_within(unit, t, i32::from(reach))
        } else {
            self.reached(unit) != 0
        };
        if there {
            self.units[unit].order_target.pos = self.unit_pos(unit);
            self.unit_set_animation(unit, Animation::SpecialState1, true);
            self.units[unit].order_state = 6;
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::flingy::Target;
    use crate::list::Slot;
    use crate::testkit::{ACROSS, ai_unit, island_game};
    use broodling_rules::OrderId;

    /// A Scarab's first step at a point waits on its move target: a refused move (here a Scarab
    /// given AI) leaves Pick Up current in state 0.
    #[test]
    fn a_refused_scarab_point_leaves_pick_up_in_state_0() {
        let mut g = island_game();
        let s = ai_unit(&mut g, 0x55, 600, 600);
        let t = Target {
            pos: ACROSS,
            unit: Slot::NONE,
        };
        g.issue_immediate_order(s, OrderId(0x41), t, crate::orders::NO_FOW);
        g.order_scarab_attack(s);
        let x = &g.units[s];
        assert_eq!((x.order.0, x.order_state), (0x60, 0));
    }
}
