//! The opcodes of the trigger utility scripts (`computer-ai-scripts.md` 5.4): the scripts the
//! map editor offers for Run AI Script and Run AI Script at Location, each one opcode and `stop`
//! (`Enmy`, `Ally`, `Rscu`, `MvTe`, `VluA`, `StTg`, `StPt`, `NuHe`, `DWHe`, `ReHe`), and
//! `nuke_pos`, the point form of `nuke_location`.

use super::UnitAi;
use crate::finder::Rect;
use crate::flingy::Target;
use crate::game::Game;
use crate::geom::Point;
use crate::list::Slot;
use crate::orders::{NO_FOW, id as order};
use crate::setup::player_kind;
use crate::unit::status;
use broodling_rules::OrderId;

const GHOST: u16 = 0x01;
const DARK_TEMPLAR: u16 = 0x3d;
const ZERATUL: u16 = 0x4a;
const CORSAIR: u16 = 0x3c;
const ARBITER: u16 = 0x47;
/// Recall's and Disruption Web's tech.
const RECALL: usize = 21;
const DISRUPTION_WEB: usize = 25;
/// The orders an idle unit sits in for `find_idle_unit_with_energy`: Guard, Computer AI, AI
/// Guard.
const IDLE_ORDERS: [u8; 3] = [0x02, 0x9c, 0xa0];
const PATROL: OrderId = OrderId(0x98);
const NUKE_PAINT: OrderId = OrderId(0x7e);
const CAST_RECALL: OrderId = OrderId(0x89);
const CAST_DISRUPTION_WEB: OrderId = OrderId(0xb5);

/// A script area's center as the opcodes that recompute it take it: `l + (r - l) / 2`, signed
/// and truncating, cut to 16 bits.
fn center([l, t, r, b]: [i32; 4]) -> Point {
    Point {
        x: l.wrapping_add(r.wrapping_sub(l) / 2) as i16,
        y: t.wrapping_add(b.wrapping_sub(t) / 2) as i16,
    }
}

impl Game {
    /// `set_relation_to_units_in_rect(p, area, relation)` for `player_enemy` (0)
    /// and `player_ally` (2): each unit the border query over the area finds (its corners cut
    /// to 16 bits), of any other player, neutral included, sets `p`'s alliance towards its
    /// owner. Nothing else changes with it.
    pub(super) fn ai_set_relation_in_area(&mut self, s: u16, relation: u8) {
        let rec = self.scripts.pool.rec[usize::from(s)];
        let p = rec.player as usize;
        let [l, t, r, b] = rec.area.map(|v| v as i16);
        let mut found = self.query.take();
        self.finder.border_query(Rect::new(l, t, r, b), &mut found);
        for &u in &found {
            let owner = usize::from(self.units[u].player);
            if owner != p {
                self.players.alliances[p][owner] = relation;
            }
        }
        found.clear();
        self.query.give(found);
    }

    /// `switch_rescue`: `remove_player_units_from_ai_lists(p)`. The player
    /// becomes rescuable (type 3) and allied (1) both ways with every player, itself included;
    /// then each of its units not removed or dying loses its AI as at a change of owner and
    /// takes Rescuable Idle (0xA1) at once. The type is written first, so the AI's removal no
    /// longer counts the player a computer.
    pub(super) fn ai_switch_rescue(&mut self, p: usize) {
        self.players.kinds[p] = player_kind::RESCUE_PASSIVE;
        for i in 0..self.players.alliances.len() {
            self.players.alliances[p][i] = 1;
            self.players.alliances[i][p] = 1;
        }
        let mut u = self.units.players[p].head();
        while let Some(x) = u.get() {
            if !self.removed_or_dying(x) {
                self.ai_remove_unit(x, false);
                self.issue_immediate_order_without_target(x, order::RESCUABLE);
                self.units[x].ai = UnitAi::None;
            }
            u = crate::list::next_of(&self.units.player_links, x);
        }
    }

    /// `move_dt`: `assign_player_units_to_ai_region_at_position(p, center)`.
    /// Each Dark Templar and Zeratul of the player not removed or dying loses any AI it has
    /// and joins, forced, the military of the player's region at the script's center
    /// (`assign_unit_to_ai_region_for_position`).
    /// The game looks the center up for each such unit; here it is looked up at the first, so
    /// with none it is not.
    pub(super) fn ai_move_dark_templars(&mut self, p: usize, (x, y): (i32, i32)) {
        let mut region = None;
        let mut u = self.units.players[p].head();
        while let Some(t) = u.get() {
            let id = self.units[t].unit_id.0;
            if !self.removed_or_dying(t) && matches!(id, DARK_TEMPLAR | ZERATUL) {
                let r = match region {
                    Some(r) => r,
                    None => *region.insert(self.ai_region_at(x, y)),
                };
                if self.units[t].ai != UnitAi::None {
                    self.ai_remove_unit(t, false);
                }
                self.add_military_ai((p as u8, r), t, true);
            }
            u = crate::list::next_of(&self.units.player_links, t);
        }
    }

    /// `value_area`: `activate_ai_region_at_position(p, center)`. The player's
    /// region at the script's center, in a state below 5, goes to state 5 and then needs at
    /// least 200 ground and air strength.
    pub(super) fn ai_value_area(&mut self, p: usize, (x, y): (i32, i32)) {
        let p8 = p as u8;
        let r = self.ai_region_at(x, y);
        if self.ai().region(p8, r).state >= 5 {
            return;
        }
        self.change_ai_region_state(p8, r, 5);
        let reg = self.ai_mut().region_mut(p8, r);
        reg.needed_ground_strength = reg.needed_ground_strength.max(200);
        reg.needed_air_strength = reg.needed_air_strength.max(200);
    }

    /// `make_patrol`: `ai_patrol_units_in_area(p, area)`. The owner's units that
    /// can move among those the border query over the script's area finds patrol at once to
    /// the center of the area `set_gencmd` last stored (zero until then).
    pub(super) fn ai_make_patrol(&mut self, s: u16) {
        let rec = self.scripts.pool.rec[usize::from(s)];
        let to = center(self.ai().players[rec.player as usize].gencmd_area);
        let [l, t, r, b] = rec.area.map(|v| v as i16);
        let mut found = self.query.take();
        self.finder.border_query(Rect::new(l, t, r, b), &mut found);
        for &u in &found {
            let x = &self.units[u];
            if u32::from(x.player) == rec.player && x.status_flags & status::CAN_MOVE != 0 {
                let target = Target {
                    pos: to,
                    unit: Slot::NONE,
                };
                self.issue_immediate_order(u, PATROL, target, NO_FOW);
            }
        }
        found.clear();
        self.query.give(found);
    }

    /// `find_idle_unit_with_energy(p, type, energy)`: the first of the player's
    /// units, in list order, of the type with the energy shown and in Guard, Computer AI or AI
    /// Guard.
    fn find_idle_unit_with_energy(&self, p: u8, id: u16, energy: u16) -> Option<Slot> {
        self.units.player_units(p).find(|&u| {
            let x = &self.units[u];
            x.unit_id.0 == id && (x.energy >> 8) >= energy && IDLE_ORDERS.contains(&x.order.0)
        })
    }

    /// `nuke_location` (`at` none) and `nuke_pos`: the player's first idle Ghost and a silo
    /// with a missile it may launch (`find_player_nuclear_silo_with_nuke(ghost, 1, ghost)`).
    /// `nuke_pos` paints its point. `nuke_location` searches the map from the Ghost
    /// (`find_nearest_unit_with_search_state`) for the nearest enemy whose position
    /// is in the area (inclusive) and whose 0xC0 square scores 800; failing one, it takes the
    /// last in-area enemy the search tested, and failing that the area's center, `(l + r) /
    /// 2`. The Ghost takes Nuke Paint (0x7E) at once and the silo's missile is related to it.
    pub(super) fn ai_script_nuke(&mut self, s: u16, at: Option<Point>) {
        let rec = self.scripts.pool.rec[usize::from(s)];
        let Some(ghost) = self.find_idle_unit_with_energy(rec.player as u8, GHOST, 0) else {
            return;
        };
        let Some(silo) = self.ai_nuke_silo(ghost) else {
            return;
        };
        let [l, t, r, b] = rec.area;
        let target = match at {
            Some(pos) => Target {
                pos,
                unit: Slot::NONE,
            },
            None => {
                let [l16, t16, r16, b16] = rec.area.map(|v| v as i16);
                let mut last = Slot::NONE;
                let found = self.ai_spell_search(ghost, None, |c| {
                    let p = self.unit_pos(c);
                    if p.x < l16 || p.x > r16 || p.y < t16 || p.y > b16 {
                        return false;
                    }
                    if !self.units_are_enemies(ghost, c) {
                        return false;
                    }
                    last = c;
                    self.ai_nuke_score(ghost, c)
                });
                let unit = if found.is_some() { found } else { last };
                if unit.is_some() {
                    Target {
                        pos: self.unit_pos(unit),
                        unit,
                    }
                } else {
                    Target {
                        pos: Point {
                            x: (l.wrapping_add(r) / 2) as i16,
                            y: (t.wrapping_add(b) / 2) as i16,
                        },
                        unit: Slot::NONE,
                    }
                }
            }
        };
        self.issue_immediate_order(ghost, NUKE_PAINT, target, NO_FOW);
        let nuke = self.units[silo].building.silo_nuke;
        if nuke.is_some() {
            self.units[nuke].connected = ghost;
            self.units.note_ref(ghost);
        }
    }

    /// `disruption_web` and `recall_location`: the player's first idle Corsair with Disruption
    /// Web's energy, or Arbiter with Recall's, casts at once at the script area's center.
    pub(super) fn ai_script_cast(&mut self, s: u16, recall: bool) {
        let rec = self.scripts.pool.rec[usize::from(s)];
        let (id, tech, cast) = if recall {
            (ARBITER, RECALL, CAST_RECALL)
        } else {
            (CORSAIR, DISRUPTION_WEB, CAST_DISRUPTION_WEB)
        };
        let energy = self.tech_energy(tech);
        let Some(u) = self.find_idle_unit_with_energy(rec.player as u8, id, energy) else {
            return;
        };
        let target = Target {
            pos: center(rec.area),
            unit: Slot::NONE,
        };
        self.issue_immediate_order(u, cast, target, NO_FOW);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn center_truncates_towards_the_left_edge_as_the_game_does() {
        assert_eq!(center([760, 140, 860, 260]), Point { x: 810, y: 200 });
        assert_eq!(center([1, 1, 4, 2]), Point { x: 2, y: 1 });
        // Signed and truncating: (-3 + 0) / 2 is -1, but -3 + (0 + 3) / 2 is -2.
        assert_eq!(center([-3, -3, 0, 0]), Point { x: -2, y: -2 });
    }
}
