//! Instant casts (`spells.md` 1.7): the target, energy and approach checks a spell applied in its
//! own order body runs before it takes effect.

use crate::combat::circular_distance;
use crate::game::{Game, Inexact};
use crate::geom::xy_direction;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::generated::{techdata, units};

/// units.dat special ability flag: a building.
const BUILDING: u32 = 0x1;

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
        if t.is_none() || !self.check_tech_targeting(tech, t) {
            self.begin_next_queued_or_idle_order(caster);
            return false;
        }
        if self.units[caster].energy < techdata::ENERGY_COST[usize::from(tech)] << 8 {
            self.begin_next_queued_or_idle_order(caster);
            return false;
        }
        self.spell_cast_target_movement(caster, t, range)
    }

    /// `check_tech_targeting` against a target unit.
    fn check_tech_targeting(&mut self, tech: u8, t: Slot) -> bool {
        let tu = &self.units[t];
        match tech {
            // Defensive Matrix: anything not invincible, in stasis or a building.
            6 => {
                tu.status_flags & status::INVINCIBLE == 0
                    && tu.effects.stasis == 0
                    && units::SPECIAL_ABILITY_FLAGS[tu.unit_id.index()] & BUILDING == 0
            }
            _ => {
                // later: the other instant casts' target rules.
                self.mark_inexact(Inexact::Unsupported("an instant cast's target rules"));
                true
            }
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
            self.stop_moving(caster);
            self.begin_next_queued_or_idle_order(caster);
        } else {
            self.update_move_target_unit_if_ready(caster, t);
        }
        false
    }
}
