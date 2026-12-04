//! Terran add-ons (`construction.md` 1.6): Place Add-On, the builder's secondary Build Add-On,
//! and linking a building to an add-on beside it.

use crate::finder::Rect;
use crate::flingy::Target;
use crate::game::{Game, Inexact};
use crate::geom::Point;
use crate::list::Slot;
use crate::orders::NO_FOW;
use crate::timers::is_disabled;
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::iscript::Animation;
use broodling_rules::special_ability;
use broodling_rules::{OrderId, UnitId};

const PLACE_ADDON: OrderId = OrderId(0x24);
const BUILD_ADDON: OrderId = OrderId(0x25);
const LAND: OrderId = OrderId(0x47);
const LIFTOFF: OrderId = OrderId(0x48);
const TERRAN_BUILD_SELF: OrderId = OrderId(0x2c);
const NOTHING: OrderId = OrderId(0x17);
const NO_UNIT: u16 = 0xe4;

/// `find_matching_unit_for_addon`: the building type an add-on attaches to.
pub(crate) const fn addon_parent(addon: u16) -> u16 {
    match addon {
        0x6b | 0x6c => 0x6a,
        0x73 => 0x72,
        0x75 | 0x76 => 0x74,
        0x78 => 0x71,
        _ => NO_UNIT,
    }
}

/// units.dat's add-on position of `a` (pixels from the parent's placement top-left).
fn addon_position(a: UnitId) -> (i32, i32) {
    let i = a.index().wrapping_sub(units::ADDON_SIZE_FIRST);
    units::ADDON_SIZE
        .get(i)
        .map_or((0, 0), |p| (i32::from(p[0]), i32::from(p[1])))
}

impl Game {
    /// The type `order_place_addon` reads (`unit_get_build_addon_unit_id`: the u16 at +0x110)
    /// through the view the unit's type uses: a building's add-on type, a worker's harvest target
    /// x, the low half of a hangar unit's first child in flight, else 0. `None` where the engine
    /// cannot know the value.
    fn place_addon_type(&self, b: Slot) -> Option<u16> {
        let u = &self.units[b];
        let flags = units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()];
        let id = u.unit_id.0;
        if flags & special_ability::BUILDING != 0 {
            Some(u.building.addon_type)
        } else if flags & special_ability::WORKER != 0 {
            Some(u.worker.harvest_target_pos.x as u16)
        } else if super::hangar::is_carrier_family(id) || super::hangar::is_reaver_family(id) {
            u.hangar_outside.is_empty().then_some(0)
        } else {
            Some(0)
        }
    }

    /// Whether `order_place_addon` takes `a` for an add-on: the low byte of units.dat's flags
    /// has 2. For an id with no entry in the table, the game's value where the engine can know it
    /// (`construction.md`); `None` where it cannot.
    fn reads_as_addon(a: u16) -> Option<bool> {
        let i = usize::from(a);
        let low = match i.checked_sub(units::COUNT) {
            None => units::SPECIAL_ABILITY_FLAGS[i] as u8,
            Some(k) => *units::TARGET_ACQUISITION_RANGE.get(4 * k)?,
        };
        Some(u32::from(low) & special_ability::ADDON != 0)
    }

    /// 0x24 Place Add-On (`order_place_addon`), gated. State 0 returns without a
    /// change while the type it reads is no add-on, so a unit given 0x24 for anything else
    /// stays in it.
    pub(super) fn order_place_addon(&mut self, b: Slot) {
        let target = self.units[b].order_target;
        if self.units[b].order_state == 0 {
            let Some(a) = self.place_addon_type(b) else {
                return self.mark_inexact(Inexact::Unsupported("Place Add-On of an unknown type"));
            };
            let building = units::SPECIAL_ABILITY_FLAGS[self.units[b].unit_id.index()]
                & special_ability::BUILDING;
            match Self::reads_as_addon(a) {
                Some(true) if building != 0 => {}
                // A worker whose harvest target x is an add-on's id: it would land and queue 0x24.
                Some(true) => {
                    return self.mark_inexact(Inexact::Unsupported("Place Add-On off a building"));
                }
                Some(false) => return,
                None => {
                    return self.mark_inexact(Inexact::Unsupported("Place Add-On past units.dat"));
                }
            }
            let at = Target {
                pos: target.pos,
                unit: Slot::NONE,
            };
            if self.units[b].status_flags & status::GROUNDED_BUILDING == 0 {
                self.issue_immediate_order(b, LAND, at, NO_FOW);
                return self.prepare_issue_order(b, PLACE_ADDON, at, NO_FOW, false);
            }
            if !super::build::position_in_range(self.units[b].flingy.exact_position, target.pos, 0)
            {
                self.issue_immediate_order(b, LIFTOFF, at, NO_FOW);
                return self.prepare_issue_order(b, PLACE_ADDON, at, NO_FOW, false);
            }
            // The game waits on the move target, but a landed building at its
            // point is never refused (`ai_prepare_moving_to` passes a unit at its target).
            if !self.set_unit_move_target_position(b, target.pos) {
                return;
            }
            // State 1 follows in the same call (witnessed: the add-on appears the frame after
            // the command).
            self.units[b].order_state = 1;
        }
        if self.units[b].order_state != 1 || !self.at_move_target(b) {
            return;
        }
        let a = UnitId(self.units[b].building.addon_type);
        let ty = self.units[b].unit_id;
        let [pwb, phb] = units::PLACEBOX_SIZE[ty.index()].map(i32::from);
        let [pwa, pha] = units::PLACEBOX_SIZE[a.index()].map(i32::from);
        let (ax, ay) = addon_position(a);
        let x = i32::from(target.pos.x) - pwb / 2 + pwa / 2 + ax;
        let y = i32::from(target.pos.y) + pha / 2 + ay - phb / 2;
        let centre = Point::new(x as i16, y as i16);
        self.units[b].order_target.pos = centre;
        let player = self.units[b].player;
        if !self.can_afford(player, a) {
            return self.begin_next_queued_or_idle_order(b);
        }
        let (tx, ty_tile) = ((x / 32 - pwa / 64) as i16, (y / 32 - pha / 64) as i16);
        if self.placement_state(b, player, tx, ty_tile, a, true) != 0 {
            return self.begin_next_queued_or_idle_order(b);
        }
        let Some(addon) = self.create_unit(a, centre.x, centre.y, player) else {
            return;
        };
        self.spend_unit_cost(player, a);
        let idle = OrderId(units::RETURN_TO_IDLE[ty.index()]);
        self.issue_immediate_order_without_target(b, idle);
        self.set_secondary_order(b, BUILD_ADDON);
        self.units[b].secondary_order_target.unit = addon;
        self.issue_immediate_order_without_target(addon, TERRAN_BUILD_SELF);
        // A computer's add-on joins its parent's town.
        self.add_building_ai(b, addon);
        self.units[addon].connected = b;
    }

    /// Secondary 0x25 Build Add-On (`order_build_addon`), every frame.
    pub(crate) fn order_build_addon(&mut self, b: Slot) {
        if is_disabled(&self.units[b]) {
            return;
        }
        let a = self.units[b].secondary_order_target.unit;
        if a.is_some() {
            if self.units[b].status_flags & status::GROUNDED_BUILDING != 0 {
                let max = self.unit_hit_points(self.units[a].unit_id.index());
                let gain = i32::from(self.effective_build_gain(self.units[a].build_gain.0));
                let step = self.build_time_step();
                let u = &mut self.units[a];
                u.flingy.hp = u.flingy.hp.wrapping_add(gain).min(max);
                if u.remaining_build_time != 0 {
                    u.remaining_build_time = u.remaining_build_time.saturating_sub(step);
                    return;
                }
                self.complete_unit_without_placement(a);
                if self.units[a].status_flags & status::COMPLETED == 0 {
                    return;
                }
                self.link_building_to_addon(b, a);
            } else if self.units[a].status_flags & status::COMPLETED == 0 {
                self.cancel_unit(a);
            } else {
                return;
            }
        }
        self.units[b].building.addon_type = NO_UNIT;
        // A builder with AI goes back to the computer idle order.
        if self.units[b].held.ai != crate::ai::UnitAi::None {
            let idle = OrderId(units::COMPUTER_AI_IDLE[self.units[b].unit_id.index()]);
            self.issue_immediate_order_without_target(b, idle);
        }
        self.set_secondary_order(b, NOTHING);
    }

    /// `link_building_to_addon(b, a)`.
    pub(crate) fn link_building_to_addon(&mut self, b: Slot, a: Slot) {
        self.units[b].building.addon = a;
        let player = self.units[b].player;
        // Unscored.
        self.unit_changing_player(a, player, false);
        self.unit_set_animation(a, Animation::Landing, true);
        // The game then hands a silo's missile to the player too, but it tests `b` for the silo,
        //which is never one: the missile keeps its owner.
    }

    /// `find_matching_addon(b)`: a neutral add-on of the right type whose
    /// placement, less its add-on position, starts in `b`'s top-left tile.
    pub(crate) fn find_matching_addon(&mut self, b: Slot) -> Option<Slot> {
        let ty = self.units[b].unit_id;
        let [pw, ph] = units::PLACEBOX_SIZE[ty.index()];
        let p = self.unit_pos(b);
        let left = p.x.wrapping_sub(pw / 2).wrapping_sub(32);
        let top = p.y.wrapping_sub(ph / 2).wrapping_sub(32);
        let rect = Rect::new(
            left,
            top,
            left.wrapping_add(pw + 64),
            top.wrapping_add(ph + 64),
        );
        let tile = |x: i32| x.div_euclid(32);
        let (bx, by) = (
            i32::from(p.x) - i32::from(pw / 2),
            i32::from(p.y) - i32::from(ph / 2),
        );
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        let hit = found.iter().copied().find(|&a| {
            let u = &self.units[a];
            if units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()] & special_ability::ADDON == 0
                || u.player != 11
                || addon_parent(u.unit_id.0) != ty.0
            {
                return false;
            }
            let [pwa, pha] = units::PLACEBOX_SIZE[u.unit_id.index()].map(i32::from);
            let (ax, ay) = addon_position(u.unit_id);
            let q = self.unit_pos(a);
            let (x, y) = (i32::from(q.x) - pwa / 2 - ax, i32::from(q.y) - pha / 2 - ay);
            tile(x) == tile(bx) && tile(y) == tile(by)
        });
        found.clear();
        self.query.give(found);
        hit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn place_addon_type_past_the_flags() {
        assert_eq!(Game::reads_as_addon(0x6b), Some(true));
        assert_eq!(Game::reads_as_addon(0x6d), Some(false));
        // 0xE4, a building's add-on type once its add-on is done.
        assert_eq!(Game::reads_as_addon(NO_UNIT), Some(false));
        assert!(Game::reads_as_addon(284).is_some());
        assert_eq!(Game::reads_as_addon(285), None);
    }
}
