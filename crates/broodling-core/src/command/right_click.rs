//! Right click (`commands.md` 4.2): the action by unit type, the resolver table that turns an
//! action and a target into an order, and the per-unit issue.
//!
//! The binary's secondary-order global is written 0x17 before each resolver and
//! read after the issue, but no resolver writes it in build 13515, so the secondary issue it
//! guards never happens and is not modeled.

use super::group::GroupMove;
use crate::events::{Action, Phase, Refusal, point};
use crate::flingy::Target;
use crate::game::Game;
use crate::geom::Point;
use crate::list::Slot;
use crate::orders::NO_FOW;
use crate::unit::status;
use broodling_rules::OrderId;
use broodling_rules::generated::{orders, units};
use broodling_rules::special_ability;

/// The resolvers' "nothing" (skip the unit) and the worker resolver's "not a resource".
const NOTHING: u8 = 0x17;
const NOT_A_RESOURCE: u8 = 0xbd;
/// The rally results, handled by the command itself rather than issued.
const RALLY_TO_UNIT: u8 = 0x27;
const RALLY_TO_POINT: u8 = 0x28;
const QUEEN: u16 = 0x2d;
const MEDIC: u16 = 0x22;

/// Resume construction (0x21) and Repair (0x22).
const RESUME_CONSTRUCTION: u8 = 0x21;
const REPAIR: u8 = 0x22;

/// `unit_race`: group flag 0x1 Zerg (0), else 0x4 Protoss (2), else 0x2 Terran (1), else 4.
pub(crate) fn race_of(id: broodling_rules::UnitId) -> u8 {
    let g = units::STAR_EDIT_GROUP_FLAGS[id.index()];
    if g & 0x1 != 0 {
        0
    } else if g & 0x4 != 0 {
        2
    } else if g & 0x2 != 0 {
        1
    } else {
        4
    }
}

/// `unit_can_rally`.
pub(crate) const fn can_rally(id: u16) -> bool {
    matches!(
        id,
        0x6a | 0x6f | 0x71 | 0x72 | 0x82..=0x85 | 0x9a | 0x9b | 0xa0 | 0xa7
    )
}

/// Mineral fields 0xB0..0xB2.
pub(crate) const fn is_mineral_field(id: u16) -> bool {
    matches!(id, 0xb0..=0xb2)
}

/// Beacons and flag beacons (`unit_is_beacon`), which the move resolver does not
/// treat as targets.
const fn is_beacon(id: u16) -> bool {
    matches!(id, 0xc2..=0xc7)
}

fn rules_flags(id: broodling_rules::UnitId) -> u32 {
    units::SPECIAL_ABILITY_FLAGS[id.index()]
}

impl Game {
    /// `get_unit_right_click_action`.
    pub(crate) fn right_click_action(&self, unit: Slot) -> u8 {
        let u = &self.units[unit];
        if u.unit_id.0 == 0x67 && u.status_flags & status::BURROWED != 0 {
            return 3;
        }
        let action = units::RIGHT_CLICK_ACTION[u.unit_id.index()];
        if action == 0 && u.status_flags & status::GROUNDED_BUILDING != 0 && can_rally(u.unit_id.0)
        {
            return 2;
        }
        action
    }

    /// `unit_is_active_town_hall`: a landed resource depot that is completed, or
    /// an incomplete Lair or Hive, or a Hatchery morphing (`unit_is_morphing_zerg_building`:
    /// the current build slot holds a morph result).
    pub(crate) fn is_active_town_hall(&self, unit: Slot) -> bool {
        let u = &self.units[unit];
        let counted = u.status_flags & status::COMPLETED != 0
            || matches!(u.unit_id.0, 0x84 | 0x85)
            || (u.unit_id.0 == 0x83 && self.is_morphing_zerg_building(unit));
        counted
            && u.status_flags & status::GROUNDED_BUILDING != 0
            && rules_flags(u.unit_id) & special_ability::RESOURCE_DEPOT != 0
    }

    /// `unit_is_completed_gas_building_for_worker`.
    pub(crate) fn is_gas_building_for(&self, building: Slot, worker: Slot) -> bool {
        let b = &self.units[building];
        matches!(b.unit_id.0, 0x6e | 0x9d | 0x95)
            && b.status_flags & status::COMPLETED != 0
            && b.player == self.units[worker].player
    }

    /// Cargo flags with neither the gas nor the mineral bit: a powerup.
    pub(crate) fn carries_powerup(&self, unit: Slot) -> bool {
        let c = self.units[unit].worker.cargo_flags;
        c != 0 && c & 0x3 == 0
    }

    /// Whether `unit` could enter `target` as a transport (`unit_can_transport_units`, then
    /// `unit_can_enter_transport`; `unit-modes.md` 1.2).
    fn can_enter(&mut self, unit: Slot, target: Slot) -> bool {
        self.can_transport_units(target) && self.can_enter_transport(unit, target)
    }

    /// Action 1, move or attack.
    fn resolve_move_attack(&mut self, unit: Slot, target: Slot, fow: u16) -> u8 {
        if self.units[unit].status_flags & status::GROUNDED_BUILDING != 0 {
            return NOTHING;
        }
        if target.is_some() {
            let t = self.units[target].unit_id;
            if !is_beacon(t.0) && rules_flags(t) & special_ability::SINGLE_ENTITY == 0 {
                if self.units_are_enemies(unit, target) {
                    return 0x08;
                }
                if self.can_enter(unit, target) {
                    return 0x5c;
                }
                if self.units[target].status_flags & status::BURROWED == 0 {
                    return 0x31;
                }
                return 0x06;
            }
        }
        if target.is_none() && fow != NO_FOW {
            0x85
        } else {
            0x06
        }
    }

    /// `resolve_worker_resource_right_click_order`.
    fn resolve_worker(&self, unit: Slot, target: Slot) -> u8 {
        if target.is_none() {
            return NOT_A_RESOURCE;
        }
        let t = self.units[target].unit_id;
        if rules_flags(t) & special_ability::SINGLE_ENTITY != 0 {
            return 0x06;
        }
        let powerup = self.carries_powerup(unit);
        if is_mineral_field(t.0) {
            return if powerup { 0x06 } else { 0x55 };
        }
        if self.is_gas_building_for(target, unit) || t.0 == 0xbc {
            return if powerup { 0x06 } else { 0x51 };
        }
        if self.is_active_town_hall(target) && self.units[target].player == self.units[unit].player
        {
            let c = self.units[unit].worker.cargo_flags;
            if c & 0x2 != 0 {
                return 0x5a;
            }
            if c & 0x1 != 0 {
                return 0x54;
            }
        }
        NOT_A_RESOURCE
    }

    /// The resolver table.
    fn resolve_right_click(&mut self, action: u8, unit: Slot, target: Slot, fow: u16) -> u8 {
        match action {
            1 => self.resolve_move_attack(unit, target, fow),
            4 => match self.resolve_worker(unit, target) {
                NOT_A_RESOURCE => self.resolve_move_attack(unit, target, fow),
                o => o,
            },
            5 => self.resolve_harvest_repair(unit, target, fow),
            2 => self.resolve_move_only(unit, target, fow),
            3 => self.resolve_burrowed_lurker(unit, target),
            _ => NOTHING,
        }
    }

    /// Action 5, harvest and repair.
    fn resolve_harvest_repair(&mut self, unit: Slot, target: Slot, fow: u16) -> u8 {
        if target.is_none() {
            return self.resolve_move_attack(unit, target, fow);
        }
        match self.resolve_worker(unit, target) {
            NOT_A_RESOURCE => {}
            o => return o,
        }
        let t = &self.units[target];
        let player = self.units[unit].player;
        if t.status_flags & status::GROUNDED_BUILDING != 0
            && t.status_flags & status::COMPLETED == 0
        {
            let related = t.connected;
            let resumable = t.player == player
                && race_of(t.unit_id) == 1
                && rules_flags(t.unit_id) & special_ability::ADDON == 0
                && !(related.is_some() && self.units[related].order_target.unit == target);
            return if resumable {
                RESUME_CONSTRUCTION
            } else {
                self.resolve_move_attack(unit, target, fow)
            };
        }
        if self.players.alliances[usize::from(player)][usize::from(t.player)] == 0 {
            return self.resolve_move_attack(unit, target, fow);
        }
        if rules_flags(t.unit_id) & special_ability::BUILDING == 0 && self.can_enter(unit, target) {
            return 0x5c;
        }
        if self.repair_target_ok(target) {
            REPAIR
        } else if self.can_enter(unit, target) {
            0x5c
        } else {
            self.resolve_move_attack(unit, target, fow)
        }
    }

    /// `check_order_targeting(unit, 0x22, T)`: a completed, damaged, mechanical
    /// Terran unit. No owner test and no exclusion of the repairer itself.
    pub(crate) fn repair_target_ok(&self, target: Slot) -> bool {
        let t = &self.units[target];
        race_of(t.unit_id) == 1
            && rules_flags(t.unit_id) & special_ability::MECHANICAL != 0
            && t.status_flags & status::COMPLETED != 0
            && t.flingy.hp < self.unit_hit_points(t.unit_id.index())
    }

    /// Action 2, move without attacking.
    fn resolve_move_only(&mut self, unit: Slot, target: Slot, fow: u16) -> u8 {
        let u = &self.units[unit];
        if u.status_flags & status::GROUNDED_BUILDING != 0 {
            return match (can_rally(u.unit_id.0), target.is_some()) {
                (false, _) => NOTHING,
                (true, true) => RALLY_TO_UNIT,
                (true, false) => RALLY_TO_POINT,
            };
        }
        let id = u.unit_id;
        if target.is_none() {
            return if id.0 == QUEEN && fow != NO_FOW {
                0x85
            } else {
                0x06
            };
        }
        // `check_order_targeting(unit, 0x5E, target)`: an own unit that could enter
        // this transport.
        if self.can_transport_units(unit)
            && self.units[target].player == self.units[unit].player
            && self.can_enter_transport(target, unit)
        {
            return 0x5e;
        }
        if self.can_enter(unit, target) {
            return 0x5c;
        }
        if self.units[target].status_flags & status::BURROWED != 0 {
            return 0x06;
        }
        match id.0 {
            // `check_tech_targeting(Infestation)`, which reads no position: Infest, else Follow.
            QUEEN if self.check_tech_targeting(unit, 0x0c, target, Point::default()) => 0x1b,
            MEDIC => 0xb1,
            _ => 0x31,
        }
    }

    /// Action 3, a burrowed lurker: attack an enemy target, else its
    /// return-to-idle order.
    fn resolve_burrowed_lurker(&self, unit: Slot, target: Slot) -> u8 {
        if target.is_some() {
            let t = self.units[target].unit_id;
            if !is_beacon(t.0)
                && rules_flags(t) & special_ability::SINGLE_ENTITY == 0
                && self.units_are_enemies(unit, target)
            {
                return 0x08;
            }
        }
        units::RETURN_TO_IDLE[self.units[unit].unit_id.index()]
    }

    /// `unit_set_rally_target_from_unit`: the unit (itself if none) and its
    /// sprite position.
    pub(super) fn set_rally_to_unit(&mut self, unit: Slot, target: Slot) {
        let t = if target.is_some() { target } else { unit };
        let pos = self.unit_pos(t);
        self.units[unit].rally = Target { pos, unit: t };
        self.units.note_ref(t);
    }

    /// Whether the tile under `p` is visible to `player`: its flag bit `player` is clear.
    fn tile_visible_to(&self, p: Point, player: u8) -> bool {
        self.world
            .tile_at(i32::from(p.x), i32::from(p.y))
            .is_some_and(|i| self.world.tile_flag(i) & (1 << u32::from(player & 31)) == 0)
    }

    /// `find_unit_in_square_0x60(x, y, type)`: the first unit of the border query
    /// within ±0x60 of exactly that type whose placement box contains the point.
    fn find_unit_in_square_0x60(&mut self, p: Point, ty: u16) -> Option<Slot> {
        let rect = crate::finder::Rect::new(
            p.x.wrapping_sub(0x60),
            p.y.wrapping_sub(0x60),
            p.x.wrapping_add(0x60),
            p.y.wrapping_add(0x60),
        );
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        let hit = found.iter().copied().find(|&u| {
            let id = self.units[u].unit_id;
            if id.0 != ty {
                return false;
            }
            let [w, h] = units::PLACEBOX_SIZE[id.index()].map(i32::from);
            let s = self.sprites[self.units[u].flingy.sprite].pos;
            let inside = |half: i32, size: i32, at: i16, of: i16| {
                ((half - i32::from(at) + i32::from(of)) as u32) < size as u32
            };
            inside(w / 2, w, p.x, s.x) && inside(h / 2, h, p.y, s.y)
        });
        found.clear();
        self.query.give(found);
        hit
    }

    /// 0x85 Right Click Action (`order_right_click`), gated: walk to the remembered
    /// point, and once its tile is visible resolve the right click again there.
    pub(crate) fn order_right_click(&mut self, unit: Slot) {
        let p = self.units[unit].order_target.pos;
        if self.units[unit].order_state == 0 {
            // A refused move (a unit with AI) has Pick Up current, left in state 0.
            if self.set_unit_move_target_position(unit, p) {
                self.units[unit].order_state = 1;
            }
            return;
        }
        if self.units[unit].order_state != 1 || !self.tile_visible_to(p, self.units[unit].player) {
            return;
        }
        // `resolve_and_issue_unit_right_click_order`.
        let mut action = self.right_click_action(unit);
        if self.units[unit].status_flags & status::HALLUCINATION != 0 && matches!(action, 4 | 5) {
            action = 1;
        }
        let fow = self.units[unit].order_fow_unit;
        let target = self.find_unit_in_square_0x60(p, fow).unwrap_or(Slot::NONE);
        let order = self.resolve_right_click(action, unit, target, NO_FOW);
        if order == NOTHING {
            self.stop_moving_and_reset_target_waypoint(unit);
            return self.begin_next_queued_or_idle_order(unit);
        }
        let order = if order == 0x08 {
            OrderId(units::ATTACK_UNIT[self.units[unit].unit_id.index()])
        } else {
            OrderId(order)
        };
        let player = self.units[unit].player;
        if !self.check_order_requirements(order, player, unit) {
            let action = Action::Order(order.0);
            return self.event_declined(unit, player, action, point(p), Phase::Order);
        }
        match order.0 {
            RALLY_TO_UNIT | RALLY_TO_POINT => {
                if can_rally(self.units[unit].unit_id.0) {
                    let t = if order.0 == RALLY_TO_UNIT {
                        let r = if target.is_some() { target } else { unit };
                        Target {
                            pos: self.unit_pos(r),
                            unit: r,
                        }
                    } else {
                        Target {
                            pos: p,
                            unit: Slot::NONE,
                        }
                    };
                    self.units[unit].rally = t;
                    self.units.note_ref(t.unit);
                }
                return;
            }
            _ => {}
        }
        let t = if target.is_some() {
            Target {
                pos: self.unit_pos(target),
                unit: target,
            }
        } else {
            Target {
                pos: p,
                unit: Slot::NONE,
            }
        };
        self.prepend_order(unit, order, t);
        self.begin_next_queued_or_idle_order(unit);
    }

    /// `order_obscured_target` (0x09, 0x1C, 0x23, 0x36, 0x3C, 0x50, 0x72), gated:
    /// a targeted order given on a fogged unit. Walk to the point; once its tile is visible,
    /// look the remembered type up and prepend the orders.dat obscured order on it.
    pub(crate) fn order_obscured_target(&mut self, unit: Slot) {
        let p = self.units[unit].order_target.pos;
        if self.units[unit].order_state == 0 {
            // As 0x85: a refused move leaves the state alone.
            if self.units[unit].status_flags & status::CAN_MOVE == 0
                || self.set_unit_move_target_position(unit, p)
            {
                self.units[unit].order_state = 1;
            }
            return;
        }
        if !self.tile_visible_to(p, self.units[unit].player) {
            return;
        }
        let fow = self.units[unit].order_fow_unit;
        if let Some(t) = self.find_unit_in_square_0x60(p, fow) {
            let mut order = OrderId(orders::OBSCURED_ORDER[self.units[unit].order.index()]);
            let target = Target {
                pos: self.unit_pos(t),
                unit: t,
            };
            if order.0 == 0x08 {
                order = OrderId(units::ATTACK_UNIT[self.units[unit].unit_id.index()]);
                let sub = self.units[unit].subunit;
                if sub.is_some() && crate::collision::is_subunit_type(self.units[sub].unit_id) {
                    let so = OrderId(units::ATTACK_UNIT[self.units[sub].unit_id.index()]);
                    self.prepend_order(sub, so, target);
                    self.do_next_queued_order(sub);
                }
            }
            self.prepend_order(unit, order, target);
        }
        self.begin_next_queued_or_idle_order(unit);
    }

    /// `issue_right_click_to_command_selection`.
    pub(crate) fn command_right_click(
        &mut self,
        player: u8,
        pos: Point,
        target_tag: u32,
        fow: u16,
        queued: bool,
    ) {
        let (w, h) = self.map_size_i32();
        if i32::from(pos.x as u16) >= w || i32::from(pos.y as u16) >= h {
            return;
        }
        let target = self.unit_from_command_tag(target_tag).unwrap_or(Slot::NONE);
        let (sel, n) = self.command_selection();
        let group = self.prepare_group_move(&sel[..n], pos, true);
        let mut fow = fow;
        let mut target = target;
        if target.is_none() && fow != NO_FOW && self.tile_visible_to(pos, player) {
            // A remembered unit on a visible tile is looked up; the fog type is dropped either
            // way. On a fogged tile it is kept and the unit gets 0x85.
            target = self
                .find_unit_in_square_0x60(pos, fow)
                .unwrap_or(Slot::NONE);
            fow = NO_FOW;
        }
        for &unit in &sel[..n] {
            let mut action = self.right_click_action(unit);
            if self.units[unit].status_flags & status::HALLUCINATION != 0 && matches!(action, 4 | 5)
            {
                action = 1;
            }
            let order = self.resolve_right_click(action, unit, target, fow);
            // Rallies skip the requirement check and the user action flag.
            match order {
                NOTHING => continue,
                RALLY_TO_UNIT => {
                    if can_rally(self.units[unit].unit_id.0) {
                        self.set_rally_to_unit(unit, target);
                    }
                    continue;
                }
                _ => {}
            }
            if unit == target {
                continue;
            }
            if order == RALLY_TO_POINT {
                if can_rally(self.units[unit].unit_id.0) {
                    // `unit_set_rally_position`: the raw command point.
                    self.units[unit].rally = Target {
                        pos,
                        unit: Slot::NONE,
                    };
                }
                continue;
            }
            let mut order = OrderId(order);
            if order.0 == 0x08 {
                // The turret is issued its own attack-unit order on the target first, before
                // the parent's requirement check, queue honored.
                let sub = self.units[unit].subunit;
                if sub.is_some() {
                    let so = OrderId(units::ATTACK_UNIT[self.units[sub].unit_id.index()]);
                    let clicked = Target { pos, unit: target };
                    self.issue_command_order(sub, so, clicked, fow, &group, queued);
                }
                order = OrderId(units::ATTACK_UNIT[self.units[unit].unit_id.index()]);
            }
            let clicked = Target { pos, unit: target };
            if !self.command_may_order(order, player, unit, Some(clicked)) {
                continue;
            }
            self.issue_command_order(unit, order, clicked, fow, &group, queued);
            self.units[unit].order_flags |= 2;
        }
    }

    /// `unit_issue_or_queue_order_targeting_unit` / `_at_position`, then
    /// `unit_issue_or_queue_order_by_target_kind`. `clicked` is the command's
    /// target unit and raw point: with a unit, the order stores its current position; without
    /// one, a fog type keeps the raw point and anything else takes the group destination.
    pub(crate) fn issue_command_order(
        &mut self,
        unit: Slot,
        order: OrderId,
        clicked: Target,
        fow: u16,
        group: &GroupMove,
        queued: bool,
    ) {
        self.issue_command_order_as(unit, unit, order, clicked, fow, group, queued);
    }

    /// [`Self::issue_command_order`] with the group destination computed for `placed`: a
    /// targeted order's turret is sent to its parent's destination.
    #[allow(clippy::too_many_arguments)] // The game's inputs, plus the unit placed.
    pub(crate) fn issue_command_order_as(
        &mut self,
        unit: Slot,
        placed: Slot,
        order: OrderId,
        clicked: Target,
        fow: u16,
        group: &GroupMove,
        queued: bool,
    ) {
        let (target, pos) = (clicked.unit, clicked.pos);
        let (target, fow) = if target.is_some() {
            let p = self.unit_pos(target);
            (
                Target {
                    pos: p,
                    unit: target,
                },
                NO_FOW,
            )
        } else if fow != NO_FOW {
            (
                Target {
                    pos,
                    unit: Slot::NONE,
                },
                fow,
            )
        } else {
            let p = self.group_destination(group, placed);
            (
                Target {
                    pos: p,
                    unit: Slot::NONE,
                },
                NO_FOW,
            )
        };
        if !self.queues(unit, order, queued) {
            self.issue_immediate_order(unit, order, target, fow);
        } else if !self.orders.is_low() && self.units[unit].order_queue_count < 8 {
            self.append_queued_order(unit, order, target, fow);
        } else if unit == placed {
            let action = Action::Order(order.0);
            self.event_refused(
                unit,
                action,
                Some(target),
                Phase::Command,
                Refusal::QueueFull,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit;
    use broodling_rules::UnitId;

    fn unit(g: &mut Game, id: u16, player: u8) -> Slot {
        let u = g
            .create_unit(UnitId(id), 500, 500, player)
            .expect("created");
        g.units[u].status_flags |= status::COMPLETED;
        u
    }

    #[test]
    fn workers_resolve_resources_and_fall_back_to_move() {
        let mut g = testkit::game();
        let scv = unit(&mut g, 7, 0);
        let probe = unit(&mut g, 0x40, 0);
        let mineral = unit(&mut g, 0xb0, 11);
        let geyser = unit(&mut g, 0xbc, 11);
        assert_eq!(g.right_click_action(scv), 5);
        assert_eq!(g.right_click_action(probe), 4);
        for w in [scv, probe] {
            let a = g.right_click_action(w);
            assert_eq!(g.resolve_right_click(a, w, mineral, NO_FOW), 0x55);
            assert_eq!(g.resolve_right_click(a, w, geyser, NO_FOW), 0x51);
            assert_eq!(g.resolve_right_click(a, w, Slot::NONE, NO_FOW), 0x06);
            assert_eq!(g.resolve_right_click(a, w, Slot::NONE, 0x10), 0x85);
        }
        g.units[scv].worker.cargo_flags = 0x10;
        assert_eq!(
            g.resolve_right_click(5, scv, mineral, NO_FOW),
            0x06,
            "a powerup"
        );
    }

    #[test]
    fn town_halls_take_cargo_and_buildings_rally() {
        let mut g = testkit::game();
        let scv = unit(&mut g, 7, 0);
        let cc = unit(&mut g, 0x6a, 0);
        assert_eq!(
            g.right_click_action(cc),
            2,
            "a landed building that can rally"
        );
        assert!(g.is_active_town_hall(cc));
        g.units[scv].worker.cargo_flags = 2;
        assert_eq!(g.resolve_worker(scv, cc), 0x5a);
        g.units[scv].worker.cargo_flags = 1;
        assert_eq!(g.resolve_worker(scv, cc), 0x54);
        g.units[scv].worker.cargo_flags = 0;
        assert_eq!(g.resolve_worker(scv, cc), NOT_A_RESOURCE);
        let enemy = unit(&mut g, 7, 1);
        assert_eq!(g.resolve_move_attack(scv, enemy, NO_FOW), 0x08);
        let friend = unit(&mut g, 7, 0);
        assert_eq!(g.resolve_move_attack(scv, friend, NO_FOW), 0x31);
        assert_eq!(g.resolve_move_attack(cc, Slot::NONE, NO_FOW), NOTHING);
    }

    /// Right Click Action (0x85) and the obscured-target orders wait in state 0 on their move
    /// target: a refused move leaves Pick Up current in state 0.
    #[test]
    fn a_refused_walk_to_a_fogged_point_leaves_pick_up_in_state_0() {
        for order in [0x85, 0x09] {
            let mut g = testkit::island_game();
            let u = testkit::ai_unit(&mut g, 0x41, 600, 600);
            let t = Target {
                pos: testkit::ACROSS,
                unit: Slot::NONE,
            };
            g.issue_immediate_order(u, OrderId(order), t, NO_FOW);
            if order == 0x85 {
                g.order_right_click(u);
            } else {
                g.order_obscured_target(u);
            }
            let x = &g.units[u];
            assert_eq!((x.order, x.order_state), (OrderId(0x60), 0), "{order:#x}");
        }
    }
}
