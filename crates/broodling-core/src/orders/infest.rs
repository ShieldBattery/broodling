//! A Queen infesting a Command Center (`spells.md` 3.7): Infest (0x1B) brings her to it, Infest
//! Inside (0x1D) hides her in it for 60 steps, and the Command Center's own 0x0F turns it into an
//! Infested Command Center of her player. Then the Infested Terran's suicide attack (0x86, 0x87).

use super::NO_FOW;
use super::build::position_in_range;
use crate::combat::can_be_infested;
use crate::death::SELF_DESTRUCTED;
use crate::events::{Refusal, Spell};
use crate::flingy::Target;
use crate::game::Game;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::generated::{units, weapons};
use broodling_rules::iscript::Animation;
use broodling_rules::{ImageId, OrderId, UnitId};

const INFESTATION: u8 = 0x0c;
const INFEST_INSIDE: OrderId = OrderId(0x1d);
const BEING_INFESTED: OrderId = OrderId(0x0f);
const MOVE: OrderId = OrderId(0x06);
/// The suicide weapon, whose outer splash radius is the detonation range.
const SUICIDE: usize = 0x36;
/// Steps a Queen stays inside.
const INSIDE_STEPS: u16 = 60;

impl Game {
    fn infestable(&self, t: Slot) -> bool {
        t.is_some() && can_be_infested(self, &self.units[t])
    }

    /// Infest (0x1B, `order_infest`), gated: move to the Command Center, then go in.
    pub(super) fn order_infest(&mut self, q: Slot) {
        let t = self.units[q].order_target.unit;
        match self.units[q].order_state {
            0 => {
                if !self.infestable(t) {
                    self.event_cast_refused(q, Refusal::InvalidTarget);
                    return self.begin_next_queued_or_idle_order(q);
                }
                if self.set_unit_move_target_unit(q, t) {
                    self.units[q].order_state = 1;
                }
            }
            1 => {
                let r = self.reached(q);
                if r == 0 {
                    if t.is_some() {
                        self.update_move_target_unit_if_ready(q, t);
                    }
                    return;
                }
                if !self.infestable(t) || r == 2 {
                    let reason = if r == 2 {
                        Refusal::Stuck
                    } else {
                        Refusal::InvalidTarget
                    };
                    self.event_cast_refused(q, reason);
                    return self.begin_next_queued_or_idle_order(q);
                }
                self.issue_targeting_unit(q, INFEST_INSIDE, t);
            }
            _ => {}
        }
    }

    /// Infest Inside (0x1D, `order_infest3`), gated and on every hidden step: hide in
    /// the Command Center and start its 0x0F, then after 60 steps come out beside it.
    pub(crate) fn order_infest_inside(&mut self, q: Slot) {
        match self.units[q].order_state {
            0 => {
                let t = self.units[q].order_target.unit;
                if !self.infestable(t) || self.units[t].order == BEING_INFESTED {
                    self.stop_moving_and_reset_target_waypoint(q);
                    return self.leave_infestation(q);
                }
                self.event_spell(q, Spell::Tech(INFESTATION));
                self.hide_unit(q);
                // After hiding, so the Command Center's reference to her survives.
                self.issue_targeting_unit(t, BEING_INFESTED, q);
                let u = &mut self.units[q];
                u.order_state = 3;
                u.remaining_build_time = INSIDE_STEPS;
            }
            3 => {
                let u = &mut self.units[q];
                if u.remaining_build_time != 0 {
                    u.remaining_build_time -= 1;
                    return;
                }
                let at = self.unit_pos(q);
                // No room: she tries again every step.
                let Some(p) = self.find_placement_near_point(q, at, false) else {
                    return;
                };
                self.move_unit(q, p);
                self.stop_moving_and_reset_target_waypoint(q);
                self.show_unit(q);
                self.leave_infestation(q);
            }
            _ => {}
        }
    }

    fn leave_infestation(&mut self, q: Slot) {
        if self.units[q].order_queue.is_empty() {
            let idle = OrderId(units::RETURN_TO_IDLE[self.units[q].unit_id.index()]);
            self.issue_order_without_target(q, idle, false);
        }
        self.begin_next_clearing(q);
    }

    /// 0x0F on the Command Center (`complete_unit_infestation`), gated: its
    /// infestability is tested at every gate, and on the fourth gate after the first it becomes
    /// the Queen's player's Infested Command Center.
    pub(super) fn order_being_infested(&mut self, cc: Slot) {
        let q = self.units[cc].order_target.unit;
        if q.is_none() || !can_be_infested(self, &self.units[cc]) {
            return self.begin_next_clearing(cc);
        }
        let u = &mut self.units[cc];
        if u.order_state == 0 {
            u.order_state = 2;
            u.remaining_build_time = 3;
            return;
        }
        let t = u.remaining_build_time;
        u.remaining_build_time = t.wrapping_sub(1);
        if t == 0 {
            self.event_tech_hit(cc, q, Spell::Tech(INFESTATION));
            self.complete_infestation(cc, self.units[q].player);
        }
    }

    /// The finish, in the game's order. Two of its effects are the game's own slips, kept: the
    /// training queue is cleared after the owner changes, so its refund goes to the infester,
    /// and the unit in production, like an add-on under construction, is left as it is.
    fn complete_infestation(&mut self, cc: Slot, player: u8) {
        if self.units[cc].building.addon.is_some() {
            self.detach_addon(cc);
        }
        if crate::command::can_rally(self.units[cc].unit_id.0) {
            // The rally position is kept; a rally unit that is the producer turns rally off.
            self.units[cc].rally.unit = cc;
            self.units.note_ref(cc);
        }
        let old = self.units[cc].unit_id;
        let new = UnitId(units::INFESTATION[old.index() - units::INFESTATION_FIRST]);
        self.record_unit_death(cc, player);
        let completed = self.units[cc].status_flags & status::COMPLETED != 0;
        self.count_unit(cc, -1);
        if completed {
            self.count_completed(cc, -1, false);
        }
        // The type alone: the sprite, images, flingy and collision stay the Command Center's.
        self.units.set_unit_id(cc, new);
        self.count_unit(cc, 1);
        if completed {
            self.count_completed(cc, 1, false);
        }
        self.unit_changing_player(cc, player, true);
        self.set_sprite_player_chain(cc, player);
        // `unit_set_secondary_order`: unconditional.
        let u = &mut self.units[cc];
        u.secondary_order = crate::orders::id::NOTHING;
        u.secondary_order_target = Target::default();
        u.secondary_order_state = 0;
        self.clear_build_queue(cc);
        self.clear_order_queue(cc);
        if self.units[cc].status_flags & status::GROUNDED_BUILDING != 0 {
            self.unit_set_animation(cc, Animation::WorkingToIdle, true);
        }
        let image = units::CONSTRUCTION_IMAGE[new.index()];
        if image < 0x3e7 {
            let sprite = self.units[cc].flingy.sprite;
            self.add_overlay_above_main_image(sprite, ImageId(image as u16));
        }
        let hp = self.unit_hit_points(new.index());
        self.set_hp(cc, hp);
        self.set_buttons(cc, new.0);
        self.begin_next_clearing(cc);
    }

    /// The detonation both suicide orders end in: the Infested Terran's SpecialState1 fires the
    /// weapon and signals the order at once.
    fn detonate(&mut self, u: Slot) {
        self.units[u].order_target.unit = u;
        self.units.note_ref(u);
        self.unit_set_animation(u, Animation::SpecialState1, true);
        let unit = &mut self.units[u];
        unit.status_flags |= status::ORDER_NOT_INTERRUPTIBLE;
        unit.order_state = 2;
        self.detonated(u);
    }

    fn detonated(&mut self, u: Slot) {
        if self.units[u].flingy.order_signal & 1 != 0 {
            self.units[u].status_flags |= SELF_DESTRUCTED;
            self.kill_unit(u);
        }
    }

    /// Sap Unit (0x86, `order_sap_unit`), gated. State 0 falls through into state 1
    /// in the same run, as both bodies' state 0 does.
    pub(super) fn order_sap_unit(&mut self, u: Slot) {
        let t = self.units[u].order_target.unit;
        if t.is_none() {
            return self.begin_next_queued_or_idle_order(u);
        }
        if !self.can_attack_unit(u, t, true) {
            let pos = self.unit_pos(t);
            let at = Target {
                pos,
                unit: Slot::NONE,
            };
            return self.issue_immediate_order(u, MOVE, at, NO_FOW);
        }
        match self.units[u].order_state {
            0 => {
                if !self.update_move_target_unit(u, t) {
                    return;
                }
                self.units[u].order_state = 1;
                self.sap_unit_closing(u, t);
            }
            1 => self.sap_unit_closing(u, t),
            2 => self.detonated(u),
            _ => {}
        }
    }

    /// Sap Unit's state 1: chase until within 4 (or stuck), then detonate within the splash.
    fn sap_unit_closing(&mut self, u: Slot, t: Slot) {
        let r = self.reached(u);
        if !self.units_within(u, t, 4) && r != 2 {
            let moving = self.units[t].flingy.flags & crate::flingy::flags::MOVING != 0;
            if moving && self.units_within(u, t, 0x100) {
                self.set_move_target_to_intercept(u, t);
            } else {
                self.update_move_target_unit_if_ready(u, t);
            }
            return;
        }
        self.stop_moving(u);
        let range = i32::from(weapons::OUTER_SPLASH_RADIUS[SUICIDE]);
        if !self.units_within(u, t, range) {
            return self.begin_next_queued_or_idle_order(u);
        }
        self.detonate(u);
    }

    /// Sap Location (0x87, `order_sap_location`), gated: to the point, then the
    /// detonation there.
    pub(super) fn order_sap_location(&mut self, u: Slot) {
        match self.units[u].order_state {
            0 | 1 => {
                if self.units[u].order_state == 0 {
                    let p = self.units[u].order_target.pos;
                    if !self.set_unit_move_target_position(u, p) {
                        return;
                    }
                    self.units[u].order_state = 1;
                }
                let r = self.reached(u);
                if r == 0 {
                    return;
                }
                let range = i32::from(weapons::OUTER_SPLASH_RADIUS[SUICIDE]);
                let exact = self.units[u].flingy.exact_position;
                let p = self.units[u].order_target.pos;
                if r == 2 && !position_in_range(exact, p, range) {
                    return self.begin_next_queued_or_idle_order(u);
                }
                self.detonate(u);
            }
            2 => self.detonated(u),
            _ => {}
        }
    }
}
