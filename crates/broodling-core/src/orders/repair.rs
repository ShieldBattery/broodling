//! Repair (0x22, every frame; `construction.md` 1.3.4, read from `order_repair`):
//! an SCV walks to a damaged mechanical Terran unit or building and restores its hit points at
//! the cost of a share of its price.

use crate::flingy::Target;
use crate::game::{Game, Inexact};
use crate::list::Slot;
use crate::orders::NO_FOW;
use crate::unit::status;
use broodling_rules::OrderId;
use broodling_rules::generated::units;
use broodling_rules::iscript::Animation;

const CONSTRUCTING: OrderId = OrderId(0x21);
/// units.dat special ability flag: mechanical.
const MECHANICAL: u32 = 0x4000_0000;
/// units.dat group flag: Terran.
const TERRAN_GROUP: u8 = 0x2;
/// How close the SCV must stay, box to box.
const REACH: i32 = 5;

impl Game {
    /// Repair (0x22), every frame.
    pub(crate) fn order_repair(&mut self, scv: Slot) {
        let t = self.units[scv].order_target.unit;
        // An SCV with AI repairs a unit that can move only while it follows the SCV.
        let strayed = |g: &Self| {
            g.unit_ai(scv) != crate::ai::UnitAi::None
                && g.units[t].status_flags & status::CAN_MOVE != 0
                && g.units[t].order_target.unit != scv
        };
        if t.is_none() || !self.repairable(t) || strayed(self) {
            return self.stop_repair(scv, t);
        }
        // `unit_race` is Terran only for the Terran group without the Zerg or Protoss bit.
        if units::STAR_EDIT_GROUP_FLAGS[self.units[t].unit_id.index()] & 0x7 != TERRAN_GROUP {
            // Not Terran: the same stop without the related clear.
            self.unit_set_animation(scv, Animation::WalkingToIdle, true);
            return self.begin_next_queued_or_idle_order(scv);
        }
        match self.units[scv].order_state {
            0 => {
                // The cost basis is computed and its affordability tested; the result is not
                // used.
                self.units[scv].order_state = 1;
                self.units[scv].worker.repair_timer = 0;
                self.repair_approach(scv, t);
            }
            1 => self.repair_approach(scv, t),
            6 => {
                if self.reached(scv) == 0 {
                    self.update_move_target_unit_if_ready(scv, t);
                    return;
                }
                if !self.units_within(scv, t, REACH) {
                    self.units[scv].order_state = 1;
                    return;
                }
                self.face_repair_target(scv, t);
                self.units[scv].order_state = 7;
                self.repair_tick(scv, t);
            }
            7 => {
                if !self.units_within(scv, t, REACH) {
                    self.units[scv].order_state = 1;
                    return;
                }
                self.face_repair_target(scv, t);
                if self.faces_target(scv) {
                    self.unit_set_animation(scv, Animation::AlmostBuilt, true);
                    self.units[scv].order_state = 8;
                }
                self.repair_tick(scv, t);
            }
            8 => {
                self.face_repair_target(scv, t);
                if !self.units_within(scv, t, REACH) || self.units[t].order.0 == 0x4a {
                    self.unit_set_animation(scv, Animation::GndAttkToIdle, true);
                    self.units[scv].order_state = 1;
                }
                self.repair_tick(scv, t);
            }
            _ => self.repair_tick(scv, t),
        }
    }

    /// The stop tests before the Terran one: damaged, not in stasis, not in a transport,
    /// mechanical, completed. (A computer SCV also needs a movable target to be coming to it.)
    fn repairable(&self, t: Slot) -> bool {
        let u = &self.units[t];
        u.flingy.hp < self.unit_hit_points(u.unit_id.index())
            && u.effects.stasis == 0
            && u.status_flags & status::LOADED == 0
            && units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()] & MECHANICAL != 0
            && u.status_flags & status::COMPLETED != 0
    }

    /// The stop: animation 0xC, the next order, and the target's related unit cleared unless it
    /// is in a transport.
    fn stop_repair(&mut self, scv: Slot, t: Slot) {
        self.unit_set_animation(scv, Animation::WalkingToIdle, true);
        self.begin_next_queued_or_idle_order(scv);
        if t.is_some() && self.units[t].status_flags & status::LOADED == 0 {
            self.units[t].connected = Slot::NONE;
        }
    }

    /// State 1: resume an unfinished building's construction, or head for the target.
    fn repair_approach(&mut self, scv: Slot, t: Slot) {
        if self.units[t].status_flags & status::COMPLETED == 0 {
            let target = Target {
                pos: self.unit_pos(t),
                unit: t,
            };
            return self.issue_immediate_order(scv, CONSTRUCTING, target, NO_FOW);
        }
        // Refused only for a unit with AI; the SCV then tries again next frame.
        if !self.set_unit_move_target_unit(scv, t) {
            return;
        }
        self.set_order_target_unit(scv, t);
        self.units[scv].order_state = 6;
    }

    fn set_order_target_unit(&mut self, scv: Slot, t: Slot) {
        self.units[scv].order_target = Target {
            pos: self.unit_pos(t),
            unit: t,
        };
    }

    fn face_repair_target(&mut self, scv: Slot, t: Slot) {
        let p = self.unit_pos(t);
        self.set_facing_target(scv, p);
        self.set_order_target_unit(scv, t);
    }

    /// One repair step: the repair timer counts down; at 0 the next share of the price is paid
    /// (or the repair stops for want of it) and the timer reloads. Then the target gains its
    /// build hit point gain, and a repaired target ends the order.
    fn repair_tick(&mut self, scv: Slot, t: Slot) {
        let w = &mut self.units[scv].worker;
        let timer = w.repair_timer;
        w.repair_timer = timer.wrapping_sub(1);
        if timer == 0 {
            let Some((m, g, c)) = self.repair_cost_basis(t) else {
                return self.mark_inexact(Inexact::NonStock("a repair target with no build gain"));
            };
            let p = usize::from(self.units[scv].player);
            let pl = &mut self.players;
            if i64::from(pl.minerals[p]) < i64::from(m) || i64::from(pl.gas[p]) < i64::from(g) {
                self.unit_set_animation(scv, Animation::WalkingToIdle, true);
                return self.begin_next_queued_or_idle_order(scv);
            }
            pl.minerals[p] = pl.minerals[p].wrapping_sub(m);
            pl.gas[p] = pl.gas[p].wrapping_sub(g);
            self.units[scv].worker.repair_timer = c;
        }
        let gain = i32::from(self.effective_build_gain(self.units[t].build_gain.0));
        self.add_hitpoints(t, gain);
        let u = &self.units[t];
        if u.flingy.hp >= self.unit_hit_points(u.unit_id.index()) {
            self.stop_repair(scv, t);
        }
    }

    /// `compute_build_cost_basis`: minerals, gas and frames per payment, from the target's price,
    /// its build hit point gain `G` and three times its maximum hit points `H`. `None` where the
    /// game has no defined result (a gain of 0).
    fn repair_cost_basis(&self, t: Slot) -> Option<(u32, u32, u16)> {
        let id = self.units[t].unit_id.index();
        let (m0, g0) = (
            u32::from(self.unit_minerals(id)),
            u32::from(self.unit_gas(id)),
        );
        let l = if m0 == 0 || g0 == 0 {
            m0.max(g0)
        } else {
            m0.min(g0)
        };
        if l == 0 {
            return Some((0, 0, 0xffff));
        }
        let gain = u32::from(self.effective_build_gain(self.units[t].build_gain.0));
        let h = self.unit_hit_points(id).wrapping_mul(3);
        let gl = gain.wrapping_mul(l) as i32;
        if gl == 0 || h == 0 {
            return None;
        }
        let c = (h / gl) as i16;
        if c != 0 {
            return Some(if l == m0 {
                (1, g0 / m0, c as u16)
            } else {
                (m0 / g0, 1, c as u16)
            });
        }
        let share = |cost: u32| {
            if cost == 0 {
                0
            } else {
                ((gain.wrapping_mul(cost) as i32) / h).max(1) as u32
            }
        };
        Some((share(m0), share(g0), 1))
    }
}
