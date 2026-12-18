//! Instant casts (`spells.md` 1.7): the target, energy and approach checks a spell applied in its
//! own order body runs before it takes effect.

use crate::combat::circular_distance;
use crate::events::Refusal;
use crate::game::Game;
use crate::geom::{Point, xy_direction};
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

impl Game {
    /// `prepare_targeted_tech_cast`: true when the caster is in range of its order
    /// target and facing it, with the energy for `tech`; else it has moved toward the target or
    /// gone on to its next order.
    pub(super) fn prepare_targeted_tech_cast(
        &mut self,
        caster: Slot,
        tech: u8,
        range: u32,
    ) -> bool {
        let t = self.units[caster].order_target.unit;
        if t.is_none() || !self.check_tech_targeting(caster, tech, t, self.unit_pos(t)) {
            self.event_cast_refused(caster, Refusal::InvalidTarget);
            self.begin_next_queued_or_idle_order(caster);
            return false;
        }
        if self.lacks_energy(caster, self.tech_energy(usize::from(tech)) << 8) {
            self.event_cast_refused(caster, Refusal::Energy);
            self.begin_next_queued_or_idle_order(caster);
            return false;
        }
        self.spell_cast_target_movement(caster, t, range)
    }

    /// `check_tech_targeting` (`spells.md` 1.4) by `caster` for a target unit `t`
    /// (or none) and position `p`.
    pub(crate) fn check_tech_targeting(
        &mut self,
        caster: Slot,
        tech: u8,
        t: Slot,
        p: Point,
    ) -> bool {
        match tech {
            // The position spells: EMP, Scanner, Dark Swarm, Plague, Ensnare, Storm, Recall,
            // Stasis, Disruption Web and Maelstrom.
            0x02 | 0x04 | 0x0e | 0x0f | 0x11 | 0x13 | 0x15 | 0x16 | 0x19 | 0x1f => return true,
            // Spider Mines: the tile is walkable or has creep (`pixel_tile_matches_flag_masks`).
            0x03 => {
                let w = usize::from(self.map_size.0 / 32);
                let i = (p.y as usize / 32) * w + p.x as usize / 32;
                let flags = self.world.tile_flags().get(i).copied().unwrap_or(0);
                return flags & 0x41_0000 != 0;
            }
            _ => {}
        }
        if t.is_none() {
            return false;
        }
        let tu = &self.units[t];
        if tu.status_flags & status::INVINCIBLE != 0 || tu.effects.stasis != 0 {
            return false;
        }
        let building =
            units::SPECIAL_ABILITY_FLAGS[tu.unit_id.index()] & special_ability::BUILDING != 0;
        match tech {
            // Matrix, Irradiate, Restoration, Optical Flare: anything but a building.
            0x06 | 0x07 | 0x18 | 0x1e => !building,
            // Consume: the caster's own Zerg non-building, not a Larva.
            0x10 => {
                !building
                    && tu.player == self.units[caster].player
                    && units::STAR_EDIT_GROUP_FLAGS[tu.unit_id.index()] & 1 != 0
                    && tu.unit_id.0 != 0x23
            }
            // Hallucination: anything but an Interceptor or a building.
            0x14 => !building && tu.unit_id.0 != 0x49,
            0x0c => crate::combat::can_be_infested(self, tu),
            // Mind Control: another player's non-building, not a Spider Mine, Larva, Egg, Cocoon,
            // Interceptor, Scarab or Lurker Egg.
            0x1b => {
                tu.player != self.units[caster].player
                    && !building
                    && !matches!(tu.unit_id.0, 0x0d | 0x23 | 0x24 | 0x3b | 0x49 | 0x55 | 0x61)
            }
            // Feedback: a non-building, non-hallucinated spellcaster.
            0x1d => {
                !building
                    && units::SPECIAL_ABILITY_FLAGS[tu.unit_id.index()]
                        & special_ability::SPELLCASTER
                        != 0
                    && tu.status_flags & status::HALLUCINATION == 0
            }
            _ => false,
        }
    }

    /// `spell_cast_target_movement` with a target unit.
    fn spell_cast_target_movement(&mut self, caster: Slot, t: Slot, range: u32) -> bool {
        let p = self.unit_pos(t);
        self.units[caster].order_target.pos = p;
        self.set_facing_target(caster, p);
        if self.can_see(caster, t) && self.target_in_range(caster, range, t) {
            self.stop_moving(caster);
            let f = &self.units[caster].flingy;
            if f.facing_target == f.position {
                return true;
            }
            let dir = xy_direction(
                i32::from(f.facing_target.x) - i32::from(f.position.x),
                i32::from(f.facing_target.y) - i32::from(f.position.y),
            );
            return circular_distance(f.facing, dir) <= 5;
        }
        if self.reached(caster) == 2 {
            self.event_cast_refused(caster, Refusal::Stuck);
            self.stop_moving(caster);
            self.begin_next_queued_or_idle_order(caster);
        } else {
            self.update_move_target_unit_if_ready(caster, t);
        }
        false
    }
}
