//! The trigger actions that move things around locations (`map-settings.md` 6): Move Location,
//! Order and Move Unit, with the unit finder Move Location shares with the unit conditions.

use super::program::Action;
use super::unit_actions::{LOCATIONS, matches_trigger_type};
use crate::finder::Rect;
use crate::flingy::Target;
use crate::game::{Game, Inexact};
use crate::geom::Point;
use crate::list::Slot;
use crate::orders::NO_FOW;
use crate::unit::status;
use broodling_rules::OrderId;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

/// Order or Move Unit with a destination param the engine does not follow.
const DESTINATION_PAST_LOCATIONS: &str = "a trigger destination past location 255";

impl Game {
    /// Move Location (38): the location in param (1 to 255) is centered on the
    /// first unit of the source location matching the filter, or on the source's center, then
    /// pushed back inside the map. Completes, and marks the unit-count cache stale.
    pub(super) fn trigger_move_location(&mut self, a: &Action, cur: usize) {
        let Some(src) = (a.location as u8).checked_sub(1) else {
            return;
        };
        let Some(dst) = a.param.checked_sub(1).filter(|&d| d <= 0xfe) else {
            return;
        };
        let (x, y) = match self.trigger_find_unit_at(a, cur, src) {
            Some(u) => {
                let p = self.unit_pos(u);
                (i32::from(p.x), i32::from(p.y))
            }
            None => {
                let l = self.location(src);
                (
                    (l.left as i32).wrapping_add(l.right as i32) / 2,
                    (l.top as i32).wrapping_add(l.bottom as i32) / 2,
                )
            }
        };
        let (mw, mh) = self.map_size_i32();
        let Some(l) = self.triggers.locations.get_mut(dst as usize) else {
            return;
        };
        let (mut left, mut top) = (l.left as i32, l.top as i32);
        let (mut right, mut bottom) = (l.right as i32, l.bottom as i32);
        let dx = x.wrapping_sub(left.wrapping_add(right) / 2);
        let dy = y.wrapping_sub(top.wrapping_add(bottom) / 2);
        left = left.wrapping_add(dx);
        right = right.wrapping_add(dx);
        top = top.wrapping_add(dy);
        bottom = bottom.wrapping_add(dy);
        // The game's i32 arithmetic wraps; so does this, an extreme rectangle included.
        if left < 0 {
            right = right.wrapping_sub(left);
            left = 0;
        }
        if top < 0 {
            bottom = bottom.wrapping_sub(top);
            top = 0;
        }
        if right >= mw {
            left = left.wrapping_add(mw.wrapping_sub(right).wrapping_sub(1));
            right = mw - 1;
        }
        if bottom >= mh {
            top = top.wrapping_add(mh.wrapping_sub(bottom).wrapping_sub(1));
            bottom = mh - 1;
        }
        (l.left, l.top, l.right, l.bottom) = (left as u32, top as u32, right as u32, bottom as u32);
        self.triggers.cache = super::CountCache::Stale;
    }

    /// `trigger_find_unit_at_location`: the first unit of the location's query
    /// that `trigger_unit_matches_filter_recursive` takes.
    pub(super) fn trigger_find_unit_at(&mut self, a: &Action, cur: usize, loc: u8) -> Option<Slot> {
        let l = self.location(loc);
        let owners = self.trigger_members(a.player, cur);
        let rect = Rect::new(l.left as i16, l.top as i16, l.right as i16, l.bottom as i16);
        let mut found = self.query.take();
        self.finder.area_query(rect, &mut found);
        let hit = found.iter().copied().find(|&u| {
            !self.excluded_by_elevation(u, l.flags) && self.filter_matches(u, a.unit_id, &owners)
        });
        found.clear();
        self.query.give(found);
        hit
    }

    /// `trigger_unit_matches_filter_recursive` past the height test: a worker whose carried
    /// powerup matches; else the owner must be in the group, and a transport with a matching
    /// passenger, or a unit of the type, matches.
    fn filter_matches(&self, u: Slot, filter: u16, owners: &super::conditions::Members) -> bool {
        let powerup = self.units[u].worker.powerup;
        if units::SPECIAL_ABILITY_FLAGS[self.units[u].unit_id.index()] & special_ability::WORKER
            != 0
            && powerup.is_some()
            && self.filter_matches(powerup, filter, owners)
        {
            return true;
        }
        if !owners
            .iter()
            .any(|p| p < 12 && p == u32::from(self.units[u].player))
        {
            return false;
        }
        if self.can_transport_units(u)
            && (0..8).any(|i| {
                let p = self.passenger(u, i);
                p.is_some() && self.filter_matches(p, filter, owners)
            })
        {
            return true;
        }
        matches_trigger_type(filter, self.units[u].unit_id.0)
    }

    /// Order (46): every unit in the source location its height does not exclude,
    /// whose owner is in the group and whose type matches, that can move, is not a building
    /// landing or lifting off, a nuclear missile or a hangar child, and whose owner is not a
    /// rescuable or unused slot, gets Move (0), Patrol (1), Attack Move (2) or else Nothing to
    /// the destination's center: a burrowed unit unburrows and gets it queued, any other gets
    /// it at once if its requirements allow. Completes; the cache is left as it is.
    pub(super) fn trigger_order(&mut self, a: &Action, cur: usize) {
        let (Some(src), Some(dst)) = ((a.location as u8).checked_sub(1), a.param.checked_sub(1))
        else {
            return;
        };
        // The destination is the whole param, not its low byte.
        if dst >= LOCATIONS {
            return self.mark_inexact(Inexact::NonStock(DESTINATION_PAST_LOCATIONS));
        }
        let l = self.location(src);
        let d = self.location(dst as u8);
        let target = Target {
            pos: Point::new(
                ((d.left as i32).wrapping_add(d.right as i32) / 2) as i16,
                ((d.top as i32).wrapping_add(d.bottom as i32) / 2) as i16,
            ),
            unit: Slot::NONE,
        };
        let order = OrderId(match a.modifier {
            0 => 0x06,
            1 => 0x98,
            2 => 0x0e,
            _ => 0x17,
        });
        let owners = self.trigger_members(a.player, cur);
        let rect = Rect::new(l.left as i16, l.top as i16, l.right as i16, l.bottom as i16);
        let mut found = self.query.take();
        self.finder.area_query(rect, &mut found);
        for &u in &found {
            let v = &self.units[u];
            let id = v.unit_id.0;
            let flags = units::SPECIAL_ABILITY_FLAGS[usize::from(id)];
            let owner_kind = self.players.kinds.get(usize::from(v.player)).copied();
            if self.excluded_by_elevation(u, l.flags)
                || !owners.iter().any(|p| p < 12 && p == u32::from(v.player))
                || (flags & special_ability::BUILDING != 0 && matches!(v.order.0, 0x47 | 0x48))
                || v.status_flags & status::CAN_MOVE == 0
                || matches!(id, 0x0e | 0x49 | 0x55)
                || matches!(owner_kind, Some(3 | 4))
                || !matches_trigger_type(a.unit_id, id)
            {
                continue;
            }
            let player = v.player;
            if v.status_flags & status::BURROWED != 0 {
                self.begin_unburrow(u);
                self.prepare_issue_order(u, order, target, NO_FOW, false);
            } else if self.check_order_requirements(order, player, u) {
                self.issue_immediate_order(u, order, target, NO_FOW);
            } else {
                continue;
            }
            self.trigger_order_guard_home(u, order, target.pos);
        }
        found.clear();
        self.query.give(found);
    }

    /// Move Unit (39): up to `count` (0 for 999999) units in the source location,
    /// in query order, to the center of the destination location (param). A unit counts once it
    /// passes the tests, moved or not. Completes, and marks the unit-count cache stale.
    pub(super) fn trigger_move_unit(&mut self, a: &Action, cur: usize) {
        let Some(src) = (a.location as u8).checked_sub(1) else {
            return;
        };
        if a.param == 0 {
            return;
        }
        // The whole param is tested, then its low byte less 1 names the destination; a multiple
        // of 256 is marked.
        let dst = (a.param as u8).wrapping_sub(1);
        if u32::from(dst) >= LOCATIONS {
            return self.mark_inexact(Inexact::NonStock(DESTINATION_PAST_LOCATIONS));
        }
        let l = self.location(src);
        let d = self.location(dst);
        // A landed building takes the center on 32 bits, any other unit on 16.
        let (cx, cy) = (
            (d.left as i32).wrapping_add(d.right as i32) / 2,
            (d.top as i32).wrapping_add(d.bottom as i32) / 2,
        );
        let center = Point::new(cx as i16, cy as i16);
        let mut remaining: u32 = if a.modifier == 0 {
            999_999
        } else {
            u32::from(a.modifier)
        };
        let owners = self.trigger_members(a.player, cur);
        let rect = Rect::new(l.left as i16, l.top as i16, l.right as i16, l.bottom as i16);
        let mut found = self.query.take();
        self.finder.area_query(rect, &mut found);
        for &u in &found {
            let v = &self.units[u];
            let id = v.unit_id.0;
            let flags = units::SPECIAL_ABILITY_FLAGS[usize::from(id)];
            if self.excluded_by_elevation(u, l.flags)
                || self.removed_or_dying(u)
                || !owners.iter().any(|p| p < 12 && p == u32::from(v.player))
                || (flags & special_ability::BUILDING != 0 && matches!(v.order.0, 0x47 | 0x48))
                || matches!(id, 0x0e | 0xca | 0xb0..=0xb2 | 0xbc | 0xcb..=0xd5)
                || flags & special_ability::RESOURCE_CONTAINER != 0
                || !matches_trigger_type(a.unit_id, id)
            {
                continue;
            }
            if self.units[u].status_flags & status::GROUNDED_BUILDING != 0 {
                self.trigger_move_building(u, cx, cy);
            } else {
                self.trigger_move_one_unit(u, center);
            }
            remaining -= 1;
            if remaining == 0 {
                break;
            }
        }
        found.clear();
        self.query.give(found);
        self.triggers.cache = super::CountCache::Stale;
    }

    /// One unit of Move Unit: detached in place (it stays shown,
    /// `detach_unit_references_and_reset_movement(unit, 0)`), moved to the point, placed near it
    /// (or put back where it was), activated, and if complete its next order begun.
    fn trigger_move_one_unit(&mut self, unit: Slot, to: Point) {
        let from = self.unit_pos(unit);
        self.detach_unit_in_place(unit);
        self.move_unit(unit, to);
        let Some(out) = self.find_placement_near_point(unit, to, false) else {
            self.move_unit(unit, from);
            return self.unhide_and_activate(unit);
        };
        self.move_unit(unit, out);
        self.unhide_and_activate(unit);
        if self.units[unit].status_flags & status::COMPLETED != 0 {
            self.begin_next_queued_or_idle_order(unit);
        }
    }
}
