//! Move Unit of a landed building (`clamp_trigger_moved_unit_position`), and the
//! map clamp and tile snap it shares with Create Unit (`map-settings.md` 6).

use crate::command::race_of;
use crate::creep::{requires_creep, spreads_creep};
use crate::game::Game;
use crate::geom::Point;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::OrderId;
use broodling_rules::UnitId;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

/// `unit_race` of the Terran.
const TERRAN: u8 = 1;
/// The secondary order of a creep spreader.
const SPREAD_CREEP: OrderId = OrderId(0x66);

impl Game {
    /// `x, y` with the type's collision box pulled inside the map: a box past the left (top)
    /// edge starts at 0, one past the right (bottom) edge ends at the last pixel. The box's
    /// edges are found on 16 bits and the shift applied to the whole 32-bit point, so a point
    /// outside the 16-bit range keeps its high bits (40000 is pulled to 65536 plus the left
    /// extent).
    pub(super) fn clamp_box_into_map(&self, id: UnitId, x: i32, y: i32) -> (i32, i32) {
        let (mw, mh) = self.map_size_i32();
        let [l, t, r, b] = units::BOUNDS[id.index()].map(i32::from);
        let clamp = |v: i32, lo: i32, hi: i32, size: i32| {
            let low = i32::from(v.wrapping_sub(lo) as i16);
            let high = i32::from(v.wrapping_add(hi) as i16);
            if low < 0 {
                v.wrapping_sub(low)
            } else if high >= size {
                v.wrapping_sub(1).wrapping_add(size - high)
            } else {
                v
            }
        };
        (clamp(x, l, r, mw), clamp(y, t, b, mh))
    }

    /// A building's centre snapped to the tile grid: the placement box's top-left corner,
    /// clamped into the map on 32 bits, rounded down to its tile. With the corner's tile.
    pub(super) fn snap_building(&self, id: UnitId, x: i32, y: i32) -> (i32, i32, i16, i16) {
        let (mw, mh) = self.map_size_i32();
        let [pw, ph] = units::PLACEBOX_SIZE[id.index()].map(i32::from);
        let snap = |v: i32, half: i32, size: i32| {
            let v = v.wrapping_sub(half).clamp(0, size - 1);
            (v & !31) + half
        };
        let (x, y) = (snap(x, pw / 2, mw), snap(y, ph / 2, mh));
        let tx = (x / 32 - (pw / 2) / 32) as i16;
        let ty = (y / 32 - (ph / 2) / 32) as i16;
        (x, y, tx, ty)
    }

    /// Move Unit of one landed building to `(x, y)`. An unfinished one stays. Otherwise the
    /// point is clamped and snapped as Create Unit's, and the building stays unless
    /// `check_unit_type_building_placement`, with no builder, takes the tiles (so its own
    /// footprint and add-on block it) and its box is inside the map. A Terran building drops
    /// its add-on and cancels one under construction, and an add-on leaves its parent; then it
    /// is detached in place, moved, activated, and a Terran building takes a neutral add-on that
    /// fits the new site. The creep of the old site recedes where nothing else sustains it, as a
    /// completed building's (a full pool of receding tiles stops that scan, never retried); a
    /// spreader puts down its creep and spreads again, a building that needs creep gets its
    /// footprint's; and pylon power is refreshed. The building keeps its orders, larvae and
    /// passengers (which keep their own positions).
    pub(super) fn trigger_move_building(&mut self, unit: Slot, x: i32, y: i32) {
        if self.units[unit].status_flags & status::COMPLETED == 0 {
            return;
        }
        let id = self.units[unit].unit_id;
        let (x, y) = self.clamp_box_into_map(id, x, y);
        let (x, y, tx, ty) = self.snap_building(id, x, y);
        let player = self.units[unit].player;
        if self.trigger_placement_state(player, tx, ty, id) != 0 || !self.box_in_map(id, x, y) {
            return;
        }
        let from = self.unit_pos(unit);
        let terran = race_of(id) == TERRAN;
        if terran {
            if self.units[unit].building.addon.is_some() {
                self.detach_addon(unit);
            }
            if self.constructing_addon(unit) {
                self.cancel_addon_construction(unit);
            }
            if units::SPECIAL_ABILITY_FLAGS[id.index()] & special_ability::ADDON != 0
                && let Some(parent) = self.find_addon_parent(unit)
            {
                self.detach_addon(parent);
            }
        }
        self.detach_unit_in_place(unit);
        self.move_unit(unit, Point::new(x as i16, y as i16));
        self.unhide_and_activate(unit);
        if terran
            && self.units[unit].status_flags & status::GROUNDED_BUILDING != 0
            && let Some(addon) = self.find_matching_addon(unit)
        {
            self.link_building_to_addon(unit, addon);
        }
        // `add_creep_tiles_in_region(id, old x, old y, true)`; its result is not looked at.
        self.start_recession(id, from.x.into(), from.y.into(), true);
        if spreads_creep(id, true) {
            let p = self.unit_pos(unit);
            self.with_creep(|creep, _| {
                creep.place_creep_spreading_unit(id, p.x.into(), p.y.into());
            });
            self.stop_recession(unit);
            self.set_secondary_order(unit, SPREAD_CREEP);
        } else if requires_creep(id) {
            self.initialize_unit_creep(unit);
            self.stop_recession(unit);
        }
        self.pylon_refresh = true;
    }

    /// `unit_position_within_map_bounds`: the type's collision box at `(x, y)`
    /// lies inside the map.
    fn box_in_map(&self, id: UnitId, x: i32, y: i32) -> bool {
        let (mw, mh) = self.map_size_i32();
        let [l, t, r, b] = units::BOUNDS[id.index()].map(i32::from);
        x - l >= 0 && r + x < mw && y - t >= 0 && b + y < mh
    }

    /// `find_addon_parent`: the first active unit whose add-on is `addon`.
    fn find_addon_parent(&self, addon: Slot) -> Option<Slot> {
        let mut cur = self.units.active.head();
        while let Some(u) = cur.get() {
            if self.units[u].building.addon == addon {
                return Some(u);
            }
            cur = self.units.links[u.index()].next;
        }
        None
    }
}
