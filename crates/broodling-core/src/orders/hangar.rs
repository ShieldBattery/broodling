//! Hangars (`special-units.md` 1.4 to 1.7, `death.md` 1.6): the Carrier's Interceptors and the
//! Reaver's Scarabs. The two lists and their counts, the Train Fighter command and secondary
//! order (0x3F), launching, the hangar step both families' orders share, and what a parent's or a
//! child's death does to the links.
//!
//! A parent keeps its completed children on two lists, inside and in flight, each newest first
//! over [`crate::unit::Units::hangar_links`]; the counts the game stores beside the heads are the
//! lists' lengths. A child in production is on neither list but already names its parent.

use crate::combat::AUTO_ATTACK;
use crate::events::{Action, Phase};
use crate::flingy::{Target, flags as fl};
use crate::game::Game;
use crate::list::{Link, Slot};
use crate::orders::NO_FOW;
use crate::production::NO_UNIT;
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::special_ability;
use broodling_rules::{OrderId, UnitId};

pub(crate) const INTERCEPTOR: u16 = 0x49;
pub(crate) const SCARAB: u16 = 0x55;
/// Secondary order Train Fighter.
const TRAIN_FIGHTER: OrderId = OrderId(0x3f);
/// Carrier Capacity and Reaver Capacity.
const CARRIER_CAPACITY: u8 = 0x2b;
const REAVER_CAPACITY: u8 = 0x24;
/// An Interceptor is repaired by this much (1/256 hit points) per frame inside.
const REPAIR: i32 = 0x80;
/// How far ahead of the Reaver a Scarab comes out.
const SCARAB_LAUNCH_OFFSET: i32 = 25;

/// `unit_is_carrier_family`: Carrier and Gantrithor.
pub(crate) const fn is_carrier_family(id: u16) -> bool {
    matches!(id, 0x48 | 0x52)
}

/// `unit_is_reaver_family`: Reaver and Warbringer.
pub(crate) const fn is_reaver_family(id: u16) -> bool {
    matches!(id, 0x53 | 0x51)
}

/// `unit_uses_hangar`.
pub(crate) const fn uses_hangar(id: u16) -> bool {
    is_carrier_family(id) || is_reaver_family(id)
}

/// The attack order a hangar order is rewritten to (`unit_get_hangar_attack_order`):
/// Carrier Fight 0x38 (or 0x39 kept), Reaver Fight 0x3D (or 0x3E kept).
const fn hangar_attack_order(id: u16, order: u8) -> u8 {
    if is_reaver_family(id) {
        if order == 0x3e { 0x3e } else { 0x3d }
    } else if order == 0x39 {
        0x39
    } else {
        0x38
    }
}

/// `get_hangar_fighter_unit_id`: what a hangar user of type `id` holds.
const fn hangar_fighter(id: u16) -> UnitId {
    UnitId(if is_carrier_family(id) {
        INTERCEPTOR
    } else {
        SCARAB
    })
}

impl Game {
    /// `unit_hangar_inside_child_count`.
    pub(crate) fn hangar_inside_count(&self, unit: Slot) -> u8 {
        self.units[unit].hangar_inside.len(&self.units.hangar_links) as u8
    }

    /// `unit_hangar_child_count`: inside plus in flight, a `u8` add.
    pub(crate) fn hangar_child_count(&self, unit: Slot) -> u8 {
        let out = self.units[unit]
            .hangar_outside
            .len(&self.units.hangar_links) as u8;
        self.hangar_inside_count(unit).wrapping_add(out)
    }

    /// `unit_max_hangar_capacity`.
    fn max_hangar_capacity(&self, unit: Slot) -> u8 {
        let u = &self.units[unit];
        let hero = units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()] & special_ability::HERO != 0;
        let level = |up: u8| self.players.upgrade_level(u.player, up) != 0;
        if is_carrier_family(u.unit_id.0) {
            if hero || level(CARRIER_CAPACITY) {
                8
            } else {
                4
            }
        } else if is_reaver_family(u.unit_id.0) {
            if hero || level(REAVER_CAPACITY) {
                10
            } else {
                5
            }
        } else {
            0
        }
    }

    /// Requirement 0xFF0E (check_unit_requirements): a Carrier's
    /// children, or a Reaver's Scarabs **inside** only, plus the fighters queued (all five
    /// slots), a `u8` sum below the capacity. A Scarab in flight leaves room. A
    /// unit without a hangar starts from 0xFF and always fails.
    pub(crate) fn hangar_has_space(&self, unit: Slot) -> bool {
        let id = self.units[unit].unit_id.0;
        let held = if is_carrier_family(id) {
            self.hangar_child_count(unit)
        } else if is_reaver_family(id) {
            self.hangar_inside_count(unit)
        } else {
            return false;
        };
        let queued = self.units[unit]
            .build_queue
            .iter()
            .filter(|&&t| t == INTERCEPTOR || t == SCARAB)
            .count() as u8;
        held.wrapping_add(queued) < self.max_hangar_capacity(unit)
    }

    /// `issue_immediate_order_targeting_unit`: the target's position with it, or
    /// (0, 0) for none.
    pub(super) fn issue_targeting_unit(&mut self, unit: Slot, order: OrderId, t: Slot) {
        let pos = if t.is_some() {
            self.unit_pos(t)
        } else {
            crate::geom::Point::default()
        };
        self.issue_immediate_order(unit, order, Target { pos, unit: t }, NO_FOW);
    }

    /// Train Fighter (0x27, `recv_train_fighter`): every selected hangar user that
    /// passes the fighter's unit requirements queues it, paid at once; the secondary order is
    /// set to 0x3F afresh unless a fighter is already in production (state 2).
    pub(crate) fn command_train_fighter(&mut self, player: u8) {
        let (sel, n) = self.command_selection();
        for &unit in &sel[..n] {
            let id = self.units[unit].unit_id.0;
            if uses_hangar(id) && !self.train_fighter(unit, player) && self.events_enabled() {
                let fighter = hangar_fighter(id);
                let action = Action::Train(fighter.0);
                // Requirements that pass leave no error.
                if self.requirement_error != 0 {
                    self.event_declined(unit, player, action, None, Phase::Command);
                } else {
                    self.event_unqueued(unit, action, fighter);
                }
            }
        }
    }

    /// One fighter for a hangar user (`get_hangar_fighter_unit_id`): queued, paid at once, if
    /// it passes the fighter's unit requirements; then the secondary order 0x3F afresh unless a
    /// fighter is already in production (state 2). The computer's Carrier and Reaver ask the
    /// same on each Computer AI turn. Whether it was queued.
    pub(crate) fn train_fighter(&mut self, unit: Slot, player: u8) -> bool {
        let fighter = hangar_fighter(self.units[unit].unit_id.0);
        if !self.check_unit_requirements(fighter, player, unit)
            || !self.prepare_build_unit(unit, fighter)
        {
            return false;
        }
        self.event_production_queued(unit, fighter);
        if self.units[unit].secondary_order_state != 2 {
            // `unit_set_secondary_order`: unconditional, so a hangar that was
            // repairing (state 3) starts over at state 0.
            self.wake_unit(unit);
            let u = &mut self.units[unit];
            u.secondary_order = TRAIN_FIGHTER;
            u.secondary_order_target = Target::default();
            u.secondary_order_state = 0;
        }
        true
    }

    /// Secondary order Train Fighter (`order_train_fighter`),
    /// every frame, hidden or not.
    pub(crate) fn order_train_fighter(&mut self, unit: Slot) {
        if !uses_hangar(self.units[unit].unit_id.0) {
            return;
        }
        match self.units[unit].secondary_order_state {
            0 | 1 => {
                let u = &self.units[unit];
                let t = u.build_queue[usize::from(u.current_build_slot)];
                if t == NO_UNIT {
                    let u = &mut self.units[unit];
                    u.secondary_order_state = 3;
                    u.secondary_order_target.unit = Slot::NONE;
                    return;
                }
                // `try_start_queued_unit_training`.
                let child = self.create_trained_unit(unit, UnitId(t));
                self.units[unit].secondary_order_target.unit = child;
                self.units.note_ref(child);
                if child.is_none() {
                    self.units[unit].secondary_order_state = 1;
                } else {
                    self.units[child].hangar_parent = unit;
                    self.units[unit].secondary_order_state = 2;
                    self.event_production_started(unit, child);
                }
            }
            2 => {
                let child = self.units[unit].secondary_order_target.unit;
                if child.is_some() {
                    self.step_train(child, false);
                    if self.units[child].status_flags & status::COMPLETED == 0 {
                        return;
                    }
                    self.add_fighter_to_hangar(unit, child);
                    let u = &mut self.units[unit];
                    u.build_queue[usize::from(u.current_build_slot)] = NO_UNIT;
                    u.current_build_slot = (u.current_build_slot + 1) % 5;
                }
                let u = &mut self.units[unit];
                u.secondary_order_target.unit = Slot::NONE;
                u.secondary_order_state = 0;
            }
            3 if is_reaver_family(self.units[unit].unit_id.0) => {
                self.units[unit].secondary_order_state = 4;
            }
            3 => {
                // One damaged Interceptor inside, the first in list order, per frame.
                let max = self.unit_hit_points(INTERCEPTOR as usize);
                let hurt = self.units[unit]
                    .hangar_inside
                    .iter(&self.units.hangar_links)
                    .find(|&c| self.units[c].flingy.hp < max);
                if let Some(c) = hurt {
                    self.add_hitpoints(c, REPAIR);
                }
            }
            _ => {}
        }
    }

    /// The hangar count of `apply_unit_properties`: up to the capacity, each
    /// fighter (`get_hangar_fighter_unit_id`) created at the unit, completed without placement,
    /// parented and put inside. A unit without a hangar gets none.
    pub(crate) fn fill_hangar(&mut self, unit: Slot, count: u8) {
        if !uses_hangar(self.units[unit].unit_id.0) {
            return;
        }
        for _ in 0..count.min(self.max_hangar_capacity(unit)) {
            self.add_hangar_fighter(unit, false);
        }
    }

    /// One fighter of the unit's type (`get_hangar_fighter_unit_id`) created at the unit,
    /// completed without placement, parented and put inside; with `checked`, only while the
    /// requirements of the fighter type allow one (Modify Unit Hangar Count). `None` when that
    /// test fails; else whether the fighter was made (`create_unit` can fail, its draw spent).
    pub(crate) fn add_hangar_fighter(&mut self, unit: Slot, checked: bool) -> Option<bool> {
        let fighter = hangar_fighter(self.units[unit].unit_id.0);
        let player = self.units[unit].player;
        if checked && !self.check_unit_requirements(fighter, player, unit) {
            return None;
        }
        let pos = self.unit_pos(unit);
        let Some(child) = self.create_unit(fighter, pos.x, pos.y, player) else {
            return Some(false);
        };
        self.event_created_by(child, unit);
        self.complete_unit_without_placement(child);
        self.units[child].hangar_parent = unit;
        self.add_fighter_to_hangar(unit, child);
        Some(true)
    }

    /// `add_fighter_to_hangar`: hidden, at the head of the inside list.
    pub(crate) fn add_fighter_to_hangar(&mut self, parent: Slot, child: Slot) {
        self.hide_unit(child);
        let links = &mut self.units.hangar_links;
        self.units.records[parent.index()]
            .hangar_inside
            .push_head(links, child);
        self.units[child].hangar_in_flight = false;
    }

    /// `unit_select_and_launch_hangar_child`: the launched child, or none.
    pub(super) fn launch_hangar_child(&mut self, parent: Slot) -> Slot {
        let links = &self.units.hangar_links;
        let completed = |c: Slot| self.units[c].status_flags & status::COMPLETED != 0;
        let mut inside = self.units[parent].hangar_inside.iter(links);
        let Some(first) = inside.find(|&c| completed(c)) else {
            return Slot::NONE;
        };
        // The first one's hit points are never updated: the last later child beating them wins.
        let h0 = self.units[first].flingy.hp;
        let sel = inside
            .filter(|&c| completed(c) && self.units[c].flingy.hp > h0)
            .last()
            .unwrap_or(first);
        let id = self.units[sel].unit_id.0;
        if id == INTERCEPTOR
            && self.units[sel].flingy.hp < self.unit_hit_points(usize::from(id)) / 2
        {
            return Slot::NONE;
        }
        let mut pos = self.unit_pos(parent);
        if id == SCARAB {
            // `flingy_direction_speed_components`, then the Reaver's facing.
            let facing = self.units[parent].flingy.facing;
            let (dx, dy) = crate::geom::velocity(facing, SCARAB_LAUNCH_OFFSET);
            pos.x = pos.x.wrapping_add(dx as i16);
            pos.y = pos.y.wrapping_add(dy as i16);
            self.set_unit_direction(sel, facing);
        }
        let links = &mut self.units.hangar_links;
        let p = &mut self.units.records[parent.index()];
        p.hangar_inside.unlink(links, sel);
        p.hangar_outside.push_head(links, sel);
        self.move_unit(sel, pos);
        self.show_unit(sel);
        self.units[sel].hangar_in_flight = true;
        sel
    }

    /// `unit_unlink_hangar_child`, for a completed child that dies: off its
    /// parent's list, or, orphaned, its links zeroed.
    pub(crate) fn unlink_hangar_child(&mut self, child: Slot) {
        let parent = self.units[child].hangar_parent;
        let in_flight = self.units[child].hangar_in_flight;
        let links = &mut self.units.hangar_links;
        if parent.is_none() {
            links[child.index()] = Link::UNLINKED;
            return;
        }
        let p = &mut self.units.records[parent.index()];
        let list = if in_flight {
            &mut p.hangar_outside
        } else {
            &mut p.hangar_inside
        };
        list.unlink(links, child);
    }

    /// `unit_clear_hangar_children`, for a dying parent: the children inside are
    /// orphaned and killed; those in flight are orphaned, and each Interceptor's death timer is
    /// shortened to a draw of 15..=45 (source 0x27), in list order.
    pub(crate) fn clear_hangar_children(&mut self, parent: Slot) {
        while let Some(c) = {
            let links = &mut self.units.hangar_links;
            self.units.records[parent.index()]
                .hangar_inside
                .pop_head(links)
        } {
            self.units[c].hangar_parent = Slot::NONE;
            self.event_dies_with(c);
            self.kill_unit(c);
        }
        while let Some(c) = {
            let links = &mut self.units.hangar_links;
            self.units.records[parent.index()]
                .hangar_outside
                .pop_head(links)
        } {
            self.units[c].hangar_parent = Slot::NONE;
            if self.units[c].unit_id.0 != SCARAB {
                let t = self.rng.draw_range(15, 45) as u16;
                self.shorten_death_timer(c, t);
            }
        }
    }

    /// `unit_retarget_deployed_hangar_children`: every child in flight, from the
    /// head, goes one elevation under the parent and attacks the parent's target.
    pub(super) fn retarget_hangar_children(&mut self, parent: Slot) {
        let mut cur = self.units[parent].hangar_outside.head();
        while let Some(c) = cur.get() {
            cur = self.units.hangar_links[c.index()].next;
            let base = self.sprites[self.units[parent].flingy.sprite].elevation;
            self.set_sprite_elevation_relative(self.units[c].flingy.sprite, base, -1);
            let order = OrderId(units::ATTACK_UNIT[self.units[c].unit_id.index()]);
            let t = self.units[parent].order_target.unit;
            self.issue_targeting_unit(c, order, t);
        }
    }

    /// Forget the order target unit, and the previous attacker if it is the same unit.
    fn drop_hangar_target(&mut self, unit: Slot) {
        let u = &mut self.units[unit];
        if u.order_target.unit == u.previous_attacker {
            u.previous_attacker = Slot::NONE;
        }
        u.order_target.unit = Slot::NONE;
    }

    /// The path limit `l` passes for the order target position: none (0), or beyond the
    /// estimate (signed).
    fn within_path_limit(&mut self, unit: Slot, l: i32) -> bool {
        if l == 0 {
            return true;
        }
        let to = self.units[unit].order_target.pos;
        l > self.estimate_unit_path_distance(unit, to)
    }

    /// `unit_update_hangar_target_and_check_launch_ready(unit, r, l)`
    /// (special-units.md 1.7): whether to launch now. A refused move (a unit with AI) is not
    /// ready.
    pub(super) fn hangar_step(&mut self, unit: Slot, r: u32, l: i32) -> bool {
        let hold = matches!(self.units[unit].order.0, 0x39 | 0x3e);
        if hold && self.units[unit].flingy.flags & fl::MOVING != 0 {
            self.stop_moving(unit);
        }
        let t = self.units[unit].order_target.unit;
        if t.is_some() {
            if self.units[t].status_flags & status::INVINCIBLE != 0
                || !self.can_attack_unit(unit, t, true)
            {
                self.drop_hangar_target(unit);
            } else {
                self.units[unit].order_target.pos = self.unit_pos(t);
                if self.can_see(unit, t)
                    && self.target_in_range(unit, r, t)
                    && self.within_path_limit(unit, l)
                {
                    self.stop_moving(unit);
                } else if (hold || self.units[unit].status_flags & AUTO_ATTACK != 0)
                    // A computer's unit sent after a target out of its range (the AI's
                    // retargeting sets flag 0x8) follows it instead.
                    && !(self.is_computer(self.units[unit].player)
                        && self.units[unit].status_flags & status::RETALIATING != 0)
                {
                    self.drop_hangar_target(unit);
                    return false;
                } else {
                    let p = self.units[unit].order_target.pos;
                    if !self.set_unit_move_target_position(unit, p) {
                        return false;
                    }
                }
            }
        }
        if self.hangar_child_count(unit) == 0 {
            self.stop_moving(unit);
            self.begin_next_queued_or_idle_order(unit);
            return false;
        }
        if self.units[unit].order_timer.0 != 0 {
            return false;
        }
        let before = self.units[unit].order_target.unit;
        if before.is_none() && !self.units[unit].order_queue.is_empty() {
            self.do_next_queued_order(unit);
            return false;
        }
        if before.is_none() || self.units[unit].status_flags & AUTO_ATTACK != 0 {
            self.update_attack_target(unit);
            if is_carrier_family(self.units[unit].unit_id.0)
                && self.units[unit].order_target.unit != before
            {
                self.retarget_hangar_children(unit);
            }
        }
        let id = self.units[unit].unit_id.0;
        let t = self.units[unit].order_target.unit;
        if t.is_some() {
            if !hold {
                let o = self.units[unit].order.0;
                self.units[unit].order = OrderId(hangar_attack_order(id, o));
            }
            return self.can_see(unit, t)
                && self.target_in_range(unit, r, t)
                && self.within_path_limit(unit, l);
        }
        let Some(f) = self.pick_random_target(unit) else {
            let u = &mut self.units[unit];
            if !hold && u.order.0 != 0x37 {
                u.order = OrderId(if is_reaver_family(id) { 0x3a } else { 0x32 });
            }
            return false;
        };
        if !hold {
            let o = self.units[unit].order.0;
            self.units[unit].order = OrderId(hangar_attack_order(id, o));
        }
        self.units[unit].order_target.pos = self.unit_pos(f);
        self.flag_auto_attack(unit);
        if !self.within_path_limit(unit, l) {
            return false;
        }
        self.units[unit].order_target.unit = f;
        self.units.note_ref(f);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit;

    /// A Carrier record in slot 0 and children in slots 1.. on bare records (no sprites).
    fn carrier(children: usize) -> (Game, Slot, Vec<Slot>) {
        let mut g = testkit::game();
        let p = Slot::new(0);
        g.units[p].unit_id = UnitId(0x48);
        let kids: Vec<Slot> = (1..=children).map(Slot::new).collect();
        for &c in &kids {
            g.units[c].unit_id = UnitId(INTERCEPTOR);
            g.units[c].order = crate::orders::id::NOTHING;
            g.units[c].status_flags |= status::COMPLETED;
            g.units[c].hangar_parent = p;
        }
        (g, p, kids)
    }

    fn inside(g: &Game, p: Slot) -> Vec<Slot> {
        g.units[p]
            .hangar_inside
            .iter(&g.units.hangar_links)
            .collect()
    }

    #[test]
    fn hold_survives_the_attack_rewrite() {
        assert_eq!(hangar_attack_order(0x48, 0x32), 0x38);
        assert_eq!(hangar_attack_order(0x52, 0x39), 0x39);
        assert_eq!(hangar_attack_order(0x53, 0x3a), 0x3d);
        assert_eq!(hangar_attack_order(0x51, 0x3e), 0x3e);
    }

    #[test]
    fn queued_fighters_count_against_the_capacity() {
        let (mut g, p, kids) = carrier(3);
        for &c in &kids {
            g.add_fighter_to_hangar(p, c);
        }
        assert_eq!(
            inside(&g, p),
            vec![kids[2], kids[1], kids[0]],
            "newest first"
        );
        assert_eq!(g.hangar_child_count(p), 3);
        assert!(g.hangar_has_space(p), "3 of 4");
        // Any queue slot holds a fighter, not only those from the current one.
        g.units[p].build_queue[4] = INTERCEPTOR;
        assert!(!g.hangar_has_space(p), "3 and 1 queued of 4");
        g.units[p].unit_id = UnitId(0x3c);
        assert!(!g.hangar_has_space(p), "no hangar, no space");
    }

    /// A Reaver with four Scarabs inside and one in flight trains a fifth.
    #[test]
    fn a_reaver_counts_only_the_scarabs_inside() {
        let (mut g, p, kids) = carrier(5);
        g.units[p].unit_id = UnitId(0x53);
        for &c in &kids[..4] {
            g.add_fighter_to_hangar(p, c);
        }
        let links = &mut g.units.hangar_links;
        g.units.records[0].hangar_outside.push_head(links, kids[4]);
        assert!(g.hangar_has_space(p), "4 inside of 5");
        g.units[p].unit_id = UnitId(0x48);
        assert!(!g.hangar_has_space(p), "a Carrier counts the one in flight");
    }

    #[test]
    fn a_dying_child_leaves_its_list_and_an_orphan_its_links() {
        let (mut g, p, kids) = carrier(3);
        for &c in &kids {
            g.add_fighter_to_hangar(p, c);
        }
        g.unlink_hangar_child(kids[1]);
        assert_eq!(inside(&g, p), vec![kids[2], kids[0]]);
        g.units[kids[0]].hangar_parent = Slot::NONE;
        g.unlink_hangar_child(kids[0]);
        assert_eq!(g.units.hangar_links[kids[0].index()], Link::UNLINKED);
    }

    #[test]
    fn a_dying_parent_kills_inside_and_times_out_interceptors_in_flight() {
        let (mut g, p, kids) = carrier(3);
        g.add_fighter_to_hangar(p, kids[0]);
        let links = &mut g.units.hangar_links;
        g.units.records[0].hangar_outside.push_head(links, kids[1]);
        g.units.records[0].hangar_outside.push_head(links, kids[2]);
        g.units[kids[2]].unit_id = UnitId(SCARAB);
        let seed = g.rng.seed();
        g.clear_hangar_children(p);
        assert!(g.units[p].hangar_inside.is_empty() && g.units[p].hangar_outside.is_empty());
        assert_eq!(g.units[kids[0]].order, crate::orders::id::DIE);
        let mut r = crate::rng::Rng::new(seed);
        assert_eq!(
            g.units[kids[1]].death_timer,
            r.draw_range(15, 45) as u16,
            "one draw, for the Interceptor only"
        );
        assert_eq!(g.rng.seed(), r.seed());
        assert_eq!(g.units[kids[2]].death_timer, 0);
        assert!(kids.iter().all(|&c| g.units[c].hangar_parent.is_none()));
    }
}
