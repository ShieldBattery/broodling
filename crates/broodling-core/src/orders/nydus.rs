//! The Nydus Canal (`unit-modes.md` 1.8, `construction.md` 1.5.7): Build Nydus Exit (0x2E), which
//! places the canal's partner, and Enter Nydus Canal (0x2F), which carries a unit through to it.
//! Both are gated. The link between the two canals is `BuildingFields::nydus_partner` (+0x128).

use crate::events::{Action, Phase, Refusal, point};
use crate::game::Game;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::{OrderId, UnitId};

const NYDUS_CANAL: UnitId = UnitId(0x86);
const ZERG_BUILD_SELF: OrderId = OrderId(0x2d);
/// The button set a new exit gets (`unit_set_buttons_if_allowed(exit, 0xE4)`).
const EXIT_CARD: u16 = 0xe4;

impl Game {
    /// 0x2E Build Nydus Exit (`order_build_nydus_exit`): the exit is placed at the
    /// order point if the placement test passes (`update_building_placement_state` with the
    /// canal as builder, invisible units blocking), created as a Zerg building under construction
    /// and linked both ways. The canal then takes its next order either way.
    pub(super) fn order_build_nydus_exit(&mut self, canal: Slot) {
        let at = self.units[canal].order_target.pos;
        let [pw, ph] = units::PLACEBOX_SIZE[NYDUS_CANAL.index()].map(i32::from);
        // Signed division, truncating toward zero, as the game's.
        let tx = ((i32::from(at.x) - pw / 2) / 32) as i16;
        let ty = ((i32::from(at.y) - ph / 2) / 32) as i16;
        let player = self.units[canal].player;
        let code = self.placement_state(canal, player, tx, ty, NYDUS_CANAL, true);
        if code != 0 {
            let (action, reason) = (Action::Build(NYDUS_CANAL.0), Refusal::Placement(code));
            self.event_refused(canal, action, point(at), Phase::Arrival, reason);
            return self.begin_next_queued_or_idle_order(canal);
        }
        let Some(exit) = self.create_unit(NYDUS_CANAL, at.x, at.y, player) else {
            return self.begin_next_queued_or_idle_order(canal);
        };
        self.event_construction(canal, exit, NYDUS_CANAL);
        self.switch_construction_image(exit, true);
        let max = self.unit_hit_points(NYDUS_CANAL.index()) as u32;
        self.units[exit].flingy.hp = (max / 10) as i32;
        self.issue_immediate_order_without_target(exit, ZERG_BUILD_SELF);
        self.set_buttons(exit, EXIT_CARD);
        self.stop_recession(exit);
        self.units[canal].building.nydus_partner = exit;
        self.units[exit].building.nydus_partner = canal;
        self.begin_next_queued_or_idle_order(canal);
    }

    /// 0x2F Enter Nydus Canal (`order_enter_nydus_canal`): walk to the canal, then
    /// teleport through it, retrying at every gate until a spot by the partner is found.
    pub(super) fn order_enter_nydus_canal(&mut self, unit: Slot) {
        let canal = self.units[unit].order_target.unit;
        if canal.is_none() || !self.can_use_canal(unit, canal) {
            return self.begin_next_queued_or_idle_order(unit);
        }
        match self.units[unit].order_state {
            // A refused move (a unit with AI) has Pick Up current, left in state 0.
            0 => {
                if self.set_unit_move_target_unit(unit, canal) {
                    self.units[unit].order_state = 1;
                }
            }
            1 => match self.reached(unit) {
                0 => {}
                1 => {
                    self.units[unit].order_state = 2;
                    self.teleport_through_canal(unit, canal);
                }
                _ => self.begin_next_queued_or_idle_order(unit),
            },
            2 => self.teleport_through_canal(unit, canal),
            _ => {}
        }
    }

    /// The order's own test: a completed canal with a completed partner, the same owner, and a
    /// Zerg ground unit. The canal's type is not tested.
    fn can_use_canal(&self, unit: Slot, canal: Slot) -> bool {
        let (u, c) = (&self.units[unit], &self.units[canal]);
        let partner = c.building.nydus_partner;
        c.status_flags & status::COMPLETED != 0
            && partner.is_some()
            && self.units[partner].status_flags & status::COMPLETED != 0
            && u.player == c.player
            && u.status_flags & status::FLYING == 0
            && crate::command::race_of(u.unit_id) == 0
    }

    /// `detach_unit_references_and_reset_movement(unit, 0)`: a shown unit loses every reference
    /// to it, its bullets' and its collision tracking, and its movement is reset, but it stays
    /// shown and in the active list (Move Unit). A hidden unit is left as it is.
    pub(crate) fn detach_unit_in_place(&mut self, unit: Slot) {
        if !self.detach_references(unit) {
            self.reset_unit_movement(unit);
        }
    }

    /// The common head of both forms: nothing for a hidden unit (true), else the references,
    /// the bullets' and the collision tracking.
    fn detach_references(&mut self, unit: Slot) -> bool {
        if self.sprite_hidden(unit) {
            return true;
        }
        self.remove_references(unit, false);
        self.clear_bullet_references(unit);
        self.end_collision_tracking(unit);
        false
    }

    /// `teleport_unit_through_nydus_canal`: the unit leaves the world (but not
    /// the selections), is moved onto the partner and placed near it; on failure it goes back
    /// where it was. Both ways it is shown again, at the second position of the active list.
    fn teleport_through_canal(&mut self, unit: Slot, canal: Slot) {
        let partner = self.units[canal].building.nydus_partner;
        let from = self.unit_pos(unit);
        let to = self.unit_pos(partner);
        self.detach_unit(unit);
        self.move_unit(unit, to);
        let Some(out) = self.find_placement_near_point(unit, to, false) else {
            self.move_unit(unit, from);
            return self.show_unit(unit);
        };
        // The two sounds, at the canal and at the partner, are local.
        self.move_unit(unit, out);
        self.show_unit(unit);
        self.begin_next_queued_or_idle_order(unit);
    }

    /// `detach_unit_references_and_reset_movement(unit, 1)`: `hide_unit` without
    /// the selections.
    fn detach_unit(&mut self, unit: Slot) {
        if self.detach_references(unit) {
            return;
        }
        self.units.active.unlink(&mut self.units.links, unit);
        self.units.hidden.insert_second(&mut self.units.links, unit);
        let sprite = self.units[unit].flingy.sprite;
        self.hide_sprite(sprite);
        let sub = self.units[unit].subunit;
        if sub.is_some() && self.units[sub].flingy.sprite.is_some() {
            let s = self.units[sub].flingy.sprite;
            self.hide_sprite(s);
        }
        self.reset_unit_movement(unit);
    }
}

#[cfg(test)]
mod tests {
    use crate::testkit::{ACROSS, ai_unit, island_game};

    /// A refused walk to the canal leaves Pick Up current in state 0.
    #[test]
    fn a_refused_canal_entry_leaves_pick_up_in_state_0() {
        let mut g = island_game();
        let u = ai_unit(&mut g, 0x25, 600, 600);
        let canal = ai_unit(&mut g, 0x86, ACROSS.x, ACROSS.y);
        let exit = ai_unit(&mut g, 0x86, ACROSS.x, ACROSS.y + 400);
        g.units[canal].building.nydus_partner = exit;
        g.units[exit].building.nydus_partner = canal;
        g.issue_immediate_order_targeting(u, broodling_rules::OrderId(0x2f), canal);
        g.order_enter_nydus_canal(u);
        let x = &g.units[u];
        assert_eq!((x.order.0, x.order_state), (0x60, 0));
    }
}
