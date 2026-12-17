//! The idle order bodies every game runs from its first frame (orders spec 1.6.2 to 1.6.8):
//! Stop, Guard, Player Guard, Nothing, Move, the Hatchery's creep and larva orders, and Larva.

use crate::creep::SpreadResult;
use crate::finder::{FinderBox, Rect};
use crate::flingy::flags as fl;
use crate::game::{Game, Inexact};
use crate::geom::{Point, approximate_distance};
use crate::list::Slot;
use crate::orders::id;
use crate::setup::player_kind;
use crate::terrain::flags::bit;
use broodling_rules::generated::{units, weapons};
use broodling_rules::{OrderId, UnitId};

const LARVA: UnitId = UnitId(0x23);
const HIVE: UnitId = UnitId(0x85);
const SPREAD_CREEP: OrderId = OrderId(0x66);
const SPAWNING_LARVA: OrderId = OrderId(0x4e);
const PLAYER_GUARD: OrderId = OrderId(0x03);

/// Hatchery, Lair, Hive.
const fn is_hatchery_family(unit: UnitId) -> bool {
    matches!(unit.0, 0x83..=0x85)
}

/// `unit_point_is_on_adjusted_target_border` as the binary computes it, with the
/// target's collision box and the mover's extents `[left, top, right, bottom]`: the left and top
/// bounds are pushed out by the mover's right and bottom extents plus one, the right bound by the
/// mover's left **and top** extents plus two, and the bottom is not expanded at all. So a point
/// on the true lower or right border is not kept.
pub(crate) fn on_adjusted_border(p: Point, target: FinderBox, mover: [i32; 4]) -> bool {
    let [l, t, r, b] = mover;
    let (x0, x1, y0, y1) = (
        target.left - r - 1,
        target.right + l + 1 + t + 1,
        target.top - b - 1,
        target.bottom,
    );
    let (x, y) = (i32::from(p.x), i32::from(p.y));
    ((x == x0 || x == x1) && (y0..=y1).contains(&y))
        || ((y == y0 || y == y1) && (x0..=x1).contains(&x))
}

/// `larva_set_parent_edge`: the side of the hatchery's box the point is on.
pub(crate) fn larva_parent_edge(b: FinderBox, x: i32, y: i32) -> u8 {
    if x < b.left {
        0
    } else if y < b.top {
        1
    } else if x <= b.right {
        3
    } else {
        2
    }
}

/// Box-to-box distance (combat-orders spec 1.1): right and bottom made exclusive, gaps clamped
/// at 0, `approximate_distance`.
pub(crate) fn box_distance(a: FinderBox, b: FinderBox) -> u32 {
    let gap = |al: i32, ar: i32, bl: i32, br: i32| {
        let g = al - (br + 1);
        if g < 0 { (bl - (ar + 1)).max(0) } else { g }
    };
    approximate_distance(
        gap(a.left, a.right, b.left, b.right),
        gap(a.top, a.bottom, b.top, b.bottom),
    ) as u32
}

/// The acquisition range of a type (combat-orders spec 1.1): the raw column of the type or its
/// turret raised to its weapons' ranges in tiles, as `compute_unit_max_weapon_range` leaves it.
pub(crate) fn acquisition_range(unit: UnitId) -> u8 {
    let i = unit.index();
    let s = match units::SUB_UNIT_1[i] {
        0xe4 => i,
        s => usize::from(s),
    };
    let range = |w: u8| {
        if usize::from(w) < weapons::COUNT.min(0x82) {
            (weapons::MAXIMUM_RANGE[usize::from(w)] >> 5) as u8
        } else {
            0
        }
    };
    units::TARGET_ACQUISITION_RANGE[s]
        .max(range(units::GROUND_WEAPON[s]))
        .max(range(units::AIR_WEAPON[s]))
}

impl Game {
    /// `unit_begin_next_queued_or_idle_order`.
    pub(crate) fn begin_next_queued_or_idle_order(&mut self, unit: Slot) {
        if !self.units[unit].order_queue.is_empty() {
            self.units[unit].order_flags |= 1;
            self.do_next_queued_order(unit);
        } else {
            // A unit with AI goes back to Computer AI, whoever owns it.
            let idle = self.ai_idle_order(unit).unwrap_or(OrderId(
                units::RETURN_TO_IDLE[self.units[unit].unit_id.index()],
            ));
            self.issue_immediate_order_without_target(unit, idle);
        }
    }

    /// Stop (0x01).
    pub(super) fn order_stop(&mut self, unit: Slot) {
        self.stop_moving_and_reset_target_waypoint(unit);
        self.reset_unbreakable_iscript(unit);
        self.begin_next_queued_or_idle_order(unit);
    }

    /// Guard (0x02): one draw (source 0x1D) for the order timer, then Player Guard for a
    /// non-computer owner (player 11 included).
    pub(super) fn order_guard(&mut self, unit: Slot) {
        let t = self.rng.draw_range(0, 15) as u8;
        let u = &mut self.units[unit];
        u.order_timer.0 = t;
        if self.players.kinds[usize::from(u.player)] == player_kind::COMPUTER {
            self.computer_guard(unit);
            return;
        }
        u.order = PLAYER_GUARD;
    }

    /// Player Guard (0x03).
    pub(super) fn order_player_guard(&mut self, unit: Slot) {
        if self.retaliate(unit) {
            return;
        }
        let u = &mut self.units[unit];
        if u.order_timer.0 != 0 {
            return;
        }
        u.order_timer.0 = 15;
        let id = u.unit_id;
        if crate::collision::is_subunit_type(id) {
            let parent = u.subunit;
            self.units[unit].flingy.facing_target = self.units[parent].flingy.facing_target;
        }
        if self.acquisition_range_of(unit) == 0 {
            return;
        }
        if let Some(t) = self.pick_auto_target(unit) {
            self.attack_unit(unit, t, true);
        }
    }

    /// Nothing (0x17): activate a queued order if there is one.
    pub(crate) fn order_nothing(&mut self, unit: Slot) {
        if !self.units[unit].order_queue.is_empty() {
            self.do_next_queued_order(unit);
        }
    }

    /// Move (0x06 `order_move`, 0x33): state 1 only once the move target is set (a
    /// unit with AI may refuse it); at arrival the next order, and a unit with AI forgets its
    /// previous attacker.
    pub(super) fn order_move(&mut self, unit: Slot) {
        match self.units[unit].order_state {
            0 => {
                let t = self.units[unit].order_target;
                let set = if let Some(target) = t.unit.get() {
                    self.set_unit_move_target_unit(unit, target)
                } else {
                    self.set_unit_move_target_position(unit, t.pos)
                };
                if set {
                    self.units[unit].order_state = 1;
                }
            }
            1 if self.at_move_target(unit) => {
                self.begin_next_queued_or_idle_order(unit);
                if self.units[unit].ai != crate::ai::UnitAi::None {
                    self.units[unit].previous_attacker = Slot::NONE;
                }
            }
            _ => {}
        }
    }

    /// `set_unit_move_target_position`: the move target, then the facing target
    /// whatever the update returned. False when a unit with AI refused the move.
    pub(crate) fn set_unit_move_target_position(&mut self, unit: Slot, p: Point) -> bool {
        let set = self.update_move_target_position(unit, p);
        self.units[unit].flingy.facing_target = p;
        set
    }

    /// `set_unit_move_target_unit`: `unit_update_move_target_unit`, then the
    /// facing target is the target's position.
    pub(crate) fn set_unit_move_target_unit(&mut self, unit: Slot, target: Slot) -> bool {
        let set = self.update_move_target_unit(unit, target);
        let tpos = self.unit_pos(target);
        self.units[unit].flingy.facing_target = tpos;
        set
    }

    /// `unit_update_move_target_unit` (movement.md 7.1): the target unit and its
    /// position unless the current point is kept. False when a unit with AI, not in 0x60,
    /// refuses the move.
    pub(crate) fn update_move_target_unit(&mut self, unit: Slot, target: Slot) -> bool {
        let tpos = self.unit_pos(target);
        let f = &self.units[unit].flingy;
        let keep = f.move_target.unit == target && {
            let p = f.move_target.pos;
            let mover = units::BOUNDS[self.units[unit].unit_id.index()].map(i32::from);
            p == tpos || on_adjusted_border(p, self.unit_box(target), mover)
        };
        if keep {
            // The kept point still clears the ignore-tile-collision flag
            // (`unit_set_ignore_tile_collision_flag(unit, 0)`).
            self.units[unit].status_flags &= !crate::unit::status::IMMOVABLE;
            return true;
        }
        if self.units[unit].ai != crate::ai::UnitAi::None
            && self.units[unit].order.0 != 0x60
            && self.ai_refuses_move(unit, tpos)
        {
            return false;
        }
        if let Some(path) = self.units[unit].path {
            self.paths.get_mut(path).flags |= 1;
        }
        // `flingy_set_move_target_unit`: unchanged only when both the point and
        // the unit are, so a new unit at the same point still sets the turn flag.
        let f = &mut self.units[unit].flingy;
        if f.move_target.pos != tpos || f.move_target.unit != target {
            f.move_target.pos = tpos;
            f.move_target.unit = target;
            f.flags = (f.flags & !fl::COASTING) | fl::TURN_PENDING;
            f.next_waypoint = tpos;
            self.units.note_ref(target);
        }
        self.finish_move_target_update(unit);
        true
    }

    /// Initing Creep Growth (0x65): the idle order, then secondary Spread Creep.
    pub(super) fn order_spread_creep_init(&mut self, unit: Slot) {
        let idle = self.ai_idle_order(unit).unwrap_or(OrderId(
            units::RETURN_TO_IDLE[self.units[unit].unit_id.index()],
        ));
        self.issue_immediate_order_without_target(unit, idle);
        self.set_secondary_order(unit, SPREAD_CREEP);
    }

    /// Stop Creep Growth (0x67, `order_spread_creep_stop`): the idle order as in
    /// 0x65, and the secondary order Nothing (0x17) where it was another.
    pub(super) fn order_spread_creep_stop(&mut self, unit: Slot) {
        let idle = self.ai_idle_order(unit).unwrap_or(OrderId(
            units::RETURN_TO_IDLE[self.units[unit].unit_id.index()],
        ));
        self.issue_immediate_order_without_target(unit, idle);
        self.set_secondary_order(unit, id::NOTHING);
    }

    /// Secondary Spread Creep (0x66).
    pub(super) fn order_spread_creep(&mut self, unit: Slot) {
        let id = self.units[unit].unit_id;
        if is_hatchery_family(id) {
            self.order_spawning_larva(unit);
        }
        let b = &mut self.units[unit].building;
        if b.creep_timer != 0 {
            b.creep_timer -= 1;
            return;
        }
        b.creep_timer = 15;
        if self.advance_creep(unit) != SpreadResult::Exhausted {
            return;
        }
        let next = if is_hatchery_family(id) {
            SPAWNING_LARVA
        } else {
            id::NOTHING
        };
        self.set_secondary_order(unit, next);
    }

    /// `advance_unit_creep_spread(0x85, x, y)`: always with the Hive's type.
    fn advance_creep(&mut self, unit: Slot) -> SpreadResult {
        let pos = self.units[unit].flingy.position;
        self.with_creep(|creep, rng| {
            creep.advance_unit_creep_spread(rng, HIVE, pos.x.into(), pos.y.into())
        })
        .unwrap_or(SpreadResult::Exhausted)
    }

    /// Secondary Spawning Larva (0x4E; orders spec 1.6.6).
    pub(super) fn order_spawning_larva(&mut self, unit: Slot) {
        let u = &self.units[unit];
        if u.order_wait.0 != 0 || u.player == 11 {
            return;
        }
        if self.count_larvae(unit) >= 3 {
            return;
        }
        let b = &mut self.units[unit].building;
        if b.larva_timer != 0 {
            b.larva_timer -= 1;
            return;
        }
        b.larva_timer = 37;
        let Some(pos) = self.larva_spawn_position(unit) else {
            self.units[unit].building.larva_timer = 3;
            return;
        };
        let player = self.units[unit].player;
        let Some(larva) = self.create_unit(LARVA, pos.x, pos.y, player) else {
            return;
        };
        self.event_created_by(larva, unit);
        self.complete_unit_without_placement(larva);
        self.units[larva].connected = unit;
        self.units.note_ref(unit);
        if self.units[unit].ai != crate::ai::UnitAi::None {
            self.add_building_ai(unit, larva);
        }
        let b = self.unit_box(unit);
        let edge = larva_parent_edge(b, pos.x.into(), pos.y.into());
        self.units[larva].order_state = edge;
    }

    /// The hatchery's larvae: the border query of half-size 0x100 around it, Larva that are not
    /// hidden and whose related unit is the hatchery, stopping at 3.
    fn count_larvae(&mut self, hatchery: Slot) -> u32 {
        let p = self.unit_pos(hatchery);
        let rect = Rect::new(
            p.x.wrapping_sub(0x100),
            p.y.wrapping_sub(0x100),
            p.x.wrapping_add(0x100),
            p.y.wrapping_add(0x100),
        );
        if !self.finder.generation_window_open() {
            // With the window closed the query's result is a function of the arrays alone
            // (unit-finder spec 4.6), and a counted unit has a Larva type, so testing the
            // Larva-type slots against it finds the same larvae. Only the count is used.
            let n = self
                .units
                .kind_slots(crate::unit::TypeKind::Larva)
                .filter(|&c| {
                    let u = &self.units[c];
                    u.unit_id == LARVA
                        && u.connected == hatchery
                        && !self.unit_hidden(c)
                        && self.finder.border_query_holds(rect, c)
                })
                .take(3)
                .count() as u32;
            debug_assert_eq!(n, self.count_larvae_by_query(hatchery, rect));
            return n;
        }
        self.count_larvae_by_query(hatchery, rect)
    }

    /// [`Self::count_larvae`] through the border query itself.
    fn count_larvae_by_query(&mut self, hatchery: Slot, rect: Rect) -> u32 {
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        let mut n = 0;
        for &c in &found {
            let u = &self.units[c];
            if u.unit_id == LARVA && !self.unit_hidden(c) && u.connected == hatchery {
                n += 1;
                if n == 3 {
                    break;
                }
            }
        }
        found.clear();
        self.query.give(found);
        n
    }

    /// Whether the tile under a pixel has creep (flag 0x400000), by signed truncating `/ 32`.
    fn creep_at(&self, x: i32, y: i32) -> bool {
        self.world
            .tile_at(x, y)
            .is_some_and(|i| self.world.flags[i] & bit::CREEP != 0)
    }

    /// Larva (0x4D; orders spec 1.6.8).
    pub(crate) fn order_larva(&mut self, unit: Slot) {
        let h = self.units[unit].connected;
        if h.is_some() && box_distance(self.unit_box(unit), self.unit_box(h)) > 10 {
            self.set_unit_move_target_unit(unit, h);
        }
        let pos = self.unit_pos(unit);
        let mt = self.units[unit].flingy.move_target;
        if !self.at_move_target(unit) {
            let Some(t) = mt.unit.get() else { return };
            if mt.pos == self.unit_pos(t) || self.creep_at(mt.pos.x.into(), mt.pos.y.into()) {
                return;
            }
        }
        if (h.is_none() || mt.unit != h) && !self.creep_at(pos.x.into(), pos.y.into()) {
            self.kill_unit(unit);
            return;
        }
        let r = self.rng.draw();
        let mut x = i32::from(pos.x) + if r & 8 != 0 { 10 } else { -10 };
        let mut y = i32::from(pos.y) + if r & 0x80 != 0 { 10 } else { -10 };
        let (mw, mh) = self.map_size_i32();
        if i32::from(x as u16) >= mw || i32::from(y as u16) >= mh || !self.creep_at(x, y) {
            return;
        }
        if h.is_some() {
            let b = self.unit_box(h);
            let state = self.units[unit].order_state;
            let on_side = |px: i32, py: i32| -> Option<bool> {
                let (px, py) = (px as u16, py as u16);
                Some(match state {
                    0 => px <= b.left as u16,
                    1 => py <= b.top as u16,
                    2 => px >= b.right as u16,
                    3 => py >= b.bottom as u16,
                    _ => return None,
                })
            };
            let (Some(target_ok), Some(own_ok)) =
                (on_side(x, y), on_side(pos.x.into(), pos.y.into()))
            else {
                self.mark_inexact(Inexact::NonStock("ChkLarvaStray: a larva side above 3"));
                return;
            };
            if !target_ok {
                if own_ok {
                    return;
                }
                let hp = self.unit_pos(h);
                (x, y) = match state {
                    0 => (b.left - 10, hp.y.into()),
                    1 => (hp.x.into(), b.top - 10),
                    2 => (b.right + 10, hp.y.into()),
                    _ => (hp.x.into(), b.bottom + 10),
                };
            }
        }
        self.set_unit_move_target_position(unit, Point::new(x as i16, y as i16));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(l: i32, t: i32, r: i32, bo: i32) -> FinderBox {
        FinderBox {
            left: l,
            top: t,
            right: r,
            bottom: bo,
        }
    }

    #[test]
    fn parent_edge_by_side() {
        let h = b(100, 100, 200, 200);
        assert_eq!(larva_parent_edge(h, 90, 150), 0);
        assert_eq!(larva_parent_edge(h, 150, 90), 1);
        assert_eq!(larva_parent_edge(h, 210, 150), 2);
        assert_eq!(larva_parent_edge(h, 150, 210), 3);
        assert_eq!(larva_parent_edge(h, 200, 210), 3);
    }

    #[test]
    fn touching_boxes_are_at_distance_zero() {
        assert_eq!(box_distance(b(0, 0, 9, 9), b(10, 0, 19, 9)), 0);
        assert_eq!(box_distance(b(0, 0, 9, 9), b(11, 0, 19, 9)), 1);
        assert_eq!(box_distance(b(20, 0, 29, 9), b(0, 0, 9, 9)), 10);
    }

    #[test]
    fn worker_acquisition_ranges_are_one_tile() {
        // combat orders 1.1: SCV 1; Probe and Drone 0 raised to 1 by their 32-pixel weapons.
        assert_eq!(acquisition_range(UnitId(0x07)), 1);
        assert_eq!(acquisition_range(UnitId(0x40)), 1);
        assert_eq!(acquisition_range(UnitId(0x29)), 1);
        assert_eq!(acquisition_range(UnitId(0x00)), 4);
    }
}
