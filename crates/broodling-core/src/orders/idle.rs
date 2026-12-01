//! The idle order bodies every game runs from its first frame (orders spec 1.6.2 to 1.6.8):
//! Stop, Guard, Player Guard, Nothing, Move, the Hatchery's creep and larva orders, Larva and
//! Pick Up idle.

use crate::creep::{CreepMap, SpreadResult};
use crate::finder::{FinderBox, Rect};
use crate::game::{Game, Inexact};
use crate::geom::{Point, approximate_distance};
use crate::list::Slot;
use crate::orders::id;
use crate::setup::player_kind;
use crate::terrain::flags::bit;
use crate::unit::status;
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
            let idle = OrderId(units::RETURN_TO_IDLE[self.units[unit].unit_id.index()]);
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
        u.order_timer = t;
        if self.players.kinds[usize::from(u.player)] == player_kind::COMPUTER {
            self.mark_inexact(Inexact::Unsupported("computer guard orders"));
            return;
        }
        u.order = PLAYER_GUARD;
    }

    /// Player Guard (0x03).
    pub(super) fn order_player_guard(&mut self, unit: Slot) {
        if self.units[unit].previous_attacker.is_some() {
            // later: retaliation (`attack_unit`), combat orders 1.3.
            self.mark_inexact(Inexact::Unsupported("retaliating against an attacker"));
            self.units[unit].previous_attacker = Slot::NONE;
        }
        let u = &mut self.units[unit];
        if u.order_timer != 0 {
            return;
        }
        u.order_timer = 15;
        let id = u.unit_id;
        if crate::collision::is_subunit_type(id) {
            let parent = u.subunit;
            self.units[unit].flingy.facing_target = self.units[parent].flingy.facing_target;
        }
        let mut range = u32::from(self.target_acquisition_range(unit));
        if range == 0 {
            return;
        }
        if self.units[unit].status_flags & status::IN_BUNKER != 0 {
            range += 2;
        }
        if self.auto_target_candidate(unit, range << 5) {
            // later: `pick_auto_target`'s ranking and `attack_unit` (combat orders 1.2, 1.4).
            self.mark_inexact(Inexact::Unsupported("acquiring an attack target"));
        }
    }

    /// `get_target_acquisition_range` with no upgrades.
    fn target_acquisition_range(&self, unit: Slot) -> u8 {
        let u = &self.units[unit];
        if matches!(u.unit_id.0, 0x01 | 0x10 | 0x63 | 0x64 | 0x68)
            && u.status_flags & status::INVISIBILITY != 0
            && u.order.0 != 0x6b
        {
            return 0;
        }
        acquisition_range(u.unit_id)
    }

    /// Whether `pick_auto_target`'s border query finds any candidate that passes the visibility,
    /// enemy and range filters (combat orders 1.2). With none, the game writes only scratch.
    fn auto_target_candidate(&mut self, unit: Slot, max: u32) -> bool {
        let pos = self.unit_pos(unit);
        let half = (max + 0x40) as i16;
        let rect = Rect::new(
            pos.x.wrapping_sub(half),
            pos.y.wrapping_sub(half),
            pos.x.wrapping_add(half),
            pos.y.wrapping_add(half),
        );
        let owner = self.units[unit].player;
        let mine = self.unit_box(unit);
        let mut found = core::mem::take(&mut self.query);
        self.finder.border_query(rect, &mut found);
        let any = found.iter().any(|&c| {
            if c == unit || self.sprite_hidden(c) {
                return false;
            }
            let cu = &self.units[c];
            let sprite = &self.sprites[cu.flingy.sprite];
            let player = if cu.player == 11 {
                sprite.player
            } else {
                cu.player
            };
            sprite.visibility & (1 << owner.min(7)) != 0
                && self.players.alliances[usize::from(owner)][usize::from(player)] == 0
                && box_distance(mine, self.unit_box(c)) <= max
        });
        found.clear();
        self.query = found;
        any
    }

    /// Nothing (0x17): activate a queued order if there is one.
    pub(crate) fn order_nothing(&mut self, unit: Slot) {
        if !self.units[unit].order_queue.is_empty() {
            self.do_next_queued_order(unit);
        }
    }

    /// Move (0x06, 0x33).
    pub(super) fn order_move(&mut self, unit: Slot) {
        if self.units[unit].order_state == 0 {
            let t = self.units[unit].order_target;
            if let Some(target) = t.unit.get() {
                self.set_unit_move_target_unit(unit, target);
            } else {
                self.set_unit_move_target_position(unit, t.pos);
            }
            self.units[unit].order_state = 1;
        } else if self.at_move_target(unit) {
            self.begin_next_queued_or_idle_order(unit);
        }
    }

    /// `set_unit_move_target_position`: the move target, then the facing target.
    pub(crate) fn set_unit_move_target_position(&mut self, unit: Slot, p: Point) {
        self.update_move_target_position(unit, p);
        self.units[unit].flingy.facing_target = p;
    }

    /// `set_unit_move_target_unit`: `unit_update_move_target_unit`, then the
    /// facing target is the target's position.
    pub(crate) fn set_unit_move_target_unit(&mut self, unit: Slot, target: Slot) {
        self.update_move_target_unit(unit, target);
        let tpos = self.unit_pos(target);
        self.units[unit].flingy.facing_target = tpos;
    }

    /// `unit_update_move_target_unit` (movement.md 7.1): the target unit and its
    /// position unless the current point is kept.
    pub(crate) fn update_move_target_unit(&mut self, unit: Slot, target: Slot) {
        let tpos = self.unit_pos(target);
        let f = &self.units[unit].flingy;
        let keep = f.move_target.unit == target && {
            let p = f.move_target.pos;
            let mover = units::BOUNDS[self.units[unit].unit_id.index()].map(i32::from);
            p == tpos || on_adjusted_border(p, self.unit_box(target), mover)
        };
        if !keep {
            if let Some(path) = self.units[unit].path {
                self.paths.get_mut(path).flags |= 1;
            }
            self.set_flingy_move_target(unit, tpos);
            self.units[unit].flingy.move_target.unit = target;
            self.finish_move_target_update(unit);
        }
    }

    /// Pick Up idle (0x5D): a human-owned transport with no unit to pick up does nothing.
    pub(super) fn order_transport_idle(&mut self, unit: Slot) {
        if self.units[unit].order_target.unit.is_some() {
            self.mark_inexact(Inexact::Unsupported("picking up a unit"));
        }
    }

    /// Initing Creep Growth (0x65): the idle order, then secondary Spread Creep.
    pub(super) fn order_spread_creep_init(&mut self, unit: Slot) {
        let idle = OrderId(units::RETURN_TO_IDLE[self.units[unit].unit_id.index()]);
        self.issue_immediate_order_without_target(unit, idle);
        self.set_secondary_order(unit, SPREAD_CREEP);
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
        let Some(tileset) = self.world.terrain().map(crate::terrain::Terrain::tileset) else {
            self.mark_inexact(Inexact::Unsupported("creep on a game with no map"));
            return SpreadResult::Exhausted;
        };
        let (w, h) = (self.world.width(), self.world.height());
        let pos = self.units[unit].flingy.position;
        let world = &mut self.world;
        let mut creep = CreepMap::new(
            &mut world.flags,
            &mut world.tile_ids,
            &mut world.creep_originals,
            w,
            h,
            tileset,
        );
        creep.advance_unit_creep_spread(&mut self.rng, HIVE, pos.x.into(), pos.y.into())
    }

    /// Secondary Spawning Larva (0x4E; orders spec 1.6.6).
    pub(super) fn order_spawning_larva(&mut self, unit: Slot) {
        let u = &self.units[unit];
        if u.order_wait != 0 || u.player == 11 {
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
        self.complete_unit_without_placement(larva);
        self.units[larva].connected = unit;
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
        let mut found = core::mem::take(&mut self.query);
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
        self.query = found;
        n
    }

    /// Whether the tile under a pixel has creep (flag 0x400000), by signed truncating `/ 32`.
    fn creep_at(&self, x: i32, y: i32) -> bool {
        self.world
            .tile_at(x, y)
            .is_some_and(|i| self.world.flags[i] & bit::CREEP != 0)
    }

    /// Larva (0x4D; orders spec 1.6.8).
    pub(super) fn order_larva(&mut self, unit: Slot) {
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
