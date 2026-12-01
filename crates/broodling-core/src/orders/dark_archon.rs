//! The Dark Archon's targeted casts (`spells-protoss.md` 1.6, 1.7): Feedback (0xB8) and Mind
//! Control (0xB6), both gated, and `give_unit`, the trigger path Mind Control hands its target
//! over with.

use crate::game::Game;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::generated::techdata;
use broodling_rules::{ImageId, SpriteId};

const MIND_CONTROL: u8 = 0x1b;
const FEEDBACK: u8 = 0x1d;
const DARK_ARCHON: u16 = 0x3f;
/// The overlays left on the target, small to large.
const MIND_CONTROL_OVERLAY: u16 = 0x3cd;
const FEEDBACK_OVERLAY: u16 = 0x3d3;
/// The lone sprite over a unit Feedback killed, small to large.
const FEEDBACK_SPRITE: u16 = 0x1f4;
/// units.dat special ability flag: a spellcaster.
const SPELLCASTER: u32 = 0x20_0000;

impl Game {
    /// 0xB8 Feedback (`order_feedback`): a non-hallucinated spellcaster in range takes
    /// its energy as damage and loses it, and the caster pays; a target with no energy costs
    /// nothing.
    pub(super) fn order_feedback(&mut self, unit: Slot) {
        let t = self.units[unit].order_target.unit;
        let caster_ok = t.is_some() && {
            let tu = &self.units[t];
            broodling_rules::generated::units::SPECIAL_ABILITY_FLAGS[tu.unit_id.index()]
                & SPELLCASTER
                != 0
                && tu.status_flags & status::HALLUCINATION == 0
        };
        if !caster_ok {
            return self.begin_next_queued_or_idle_order(unit);
        }
        let range = u32::from(self.get_sight_range(unit, true)) << 5;
        if !self.prepare_targeted_tech_cast(unit, FEEDBACK, range) {
            return;
        }
        // The hallucination branch (lone sprite, energy, `kill_unit`) is unreachable: the test
        // above refuses a hallucination.
        let energy = self.units[t].energy;
        if energy != 0 {
            self.feedback_damage(t, energy, unit);
            self.units[t].energy = 0;
            self.units[unit].energy -= techdata::ENERGY_COST[usize::from(FEEDBACK)] << 8;
            // The sound is local.
            let s = self.overlay_size_index(t);
            if self.removed_or_dying(t) {
                self.lone_sprite_above_unit(SpriteId(FEEDBACK_SPRITE + s), t);
            } else {
                self.add_top_overlay_to_subunit_or_self(t, ImageId(FEEDBACK_OVERLAY + s));
            }
        }
        self.begin_next_queued_or_idle_order(unit);
    }

    /// 0xB6 Mind Control (`order_mind_control`): another player's unit in range is
    /// given to the caster (a hallucination dies), and the caster loses its shields and pays.
    pub(super) fn order_mind_control(&mut self, unit: Slot) {
        let t = self.units[unit].order_target.unit;
        if t.is_none() || self.units[unit].player == self.units[t].player {
            return self.begin_next_queued_or_idle_order(unit);
        }
        let range = u32::from(self.get_sight_range(unit, true)) << 5;
        if !self.prepare_targeted_tech_cast(unit, MIND_CONTROL, range) {
            return;
        }
        if self.units[t].status_flags & status::HALLUCINATION != 0 {
            self.kill_unit(t);
        } else {
            let s = self.overlay_size_index(t);
            self.add_top_overlay_to_subunit_or_self(t, ImageId(MIND_CONTROL_OVERLAY + s));
            let player = self.units[unit].player;
            self.give_unit(t, player);
            if self.units[t].unit_id.0 == DARK_ARCHON {
                self.units[t].energy = 0;
            }
            self.begin_next_queued_or_idle_order(t);
        }
        self.units[unit].shields = 0;
        self.units[unit].energy -= techdata::ENERGY_COST[usize::from(MIND_CONTROL)] << 8;
        // The sound is local.
        self.begin_next_queued_or_idle_order(unit);
    }

    /// `give_unit(unit, player)` for a target Mind Control accepts (not a
    /// building, a hallucination or a hangar child): `set_unit_player` on the unit, then on every
    /// passenger and every linked hangar child, inside list then outside (the predicate
    /// is `set_unit_player` returning 0). The building branches (a gas building's
    /// worker, add-ons, the nydus partner) are not reachable.
    fn give_unit(&mut self, unit: Slot, player: u8) {
        if self.units[unit].player == player {
            return;
        }
        self.set_unit_player(unit, player);
        if self.can_transport_units(unit) {
            // `unit_has_loaded_unit_matching` with a predicate that always returns 0.
            for i in 0..8 {
                let p = self.passenger(unit, i);
                if p.is_some() {
                    self.set_unit_player(p, player);
                }
            }
        }
        if crate::orders::uses_hangar(self.units[unit].unit_id.0) {
            // `any_linked_child_matches_predicate`: the inside list, then the
            // outside one, each child's next link read after the predicate.
            for outside in [false, true] {
                let u = &self.units[unit];
                let mut cur = if outside {
                    u.hangar_outside.head()
                } else {
                    u.hangar_inside.head()
                };
                while let Some(c) = cur.get() {
                    self.set_unit_player(c, player);
                    cur = self.units.hangar_links[c.index()].next;
                }
            }
        }
    }

    /// `create_lone_sprite_above_unit(id, unit)`: at the unit's position, one
    /// elevation above it, with its visibility point.
    fn lone_sprite_above_unit(&mut self, id: SpriteId, unit: Slot) {
        let p = self.unit_pos(unit);
        let sprite = self.units[unit].flingy.sprite;
        let elevation = if sprite.is_some() {
            self.sprites[sprite].elevation
        } else {
            0
        };
        if let Some(s) = self.create_lone_sprite(id, i32::from(p.x), i32::from(p.y), 0) {
            self.sprites[s].elevation = elevation.wrapping_add(1);
            self.update_visibility_point(s);
        }
    }
}
