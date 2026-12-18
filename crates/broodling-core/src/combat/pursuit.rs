//! Predictive pursuit (`combat-orders.md` 1.6): how a melee attacker or a Scourge chases a
//! moving target.

use crate::flingy::flags as fl;
use crate::game::Game;
use crate::geom::{DIRECTION_VECTORS, Point};
use crate::list::Slot;

impl Game {
    /// `unit_update_pursuit_target_with_prediction`: a visible target that is
    /// moving is led by three times the pursuer's stopping distance along its movement
    /// direction (kept only if the point is inside the map), and the move target goes there
    /// once the update timer allows. Otherwise the plain chase of the target unit.
    pub(crate) fn pursue_with_prediction(&mut self, unit: Slot, t: Slot) -> bool {
        if !self.can_see(unit, t) || self.units[t].flingy.flags & fl::MOVING == 0 {
            return self.update_move_target_unit_if_ready(unit, t);
        }
        let tpos = self.unit_pos(t);
        let lead = 3 * crate::movement::stopping_distance(&self.units[unit].flingy);
        let (vx, vy) = DIRECTION_VECTORS[usize::from(self.units[t].flingy.movement_direction)];
        // `flingy_direction_speed_components`, then pixels.
        let (dx, dy) = (((vx * lead) >> 8) >> 8, ((vy * lead) >> 8) >> 8);
        let (x, y) = (dx + i32::from(tpos.x), i32::from(tpos.y) + dy);
        let (mw, mh) = self.map_size_i32();
        let to = if (x as u32) < mw as u32 && (y as u32) < mh as u32 {
            Point::new(x as i16, y as i16)
        } else {
            tpos
        };
        // `unit_update_move_target_position_if_ready`'s result, as the game returns it;
        // both callers drop it.
        self.units[unit].move_target_update_timer.0 != 0
            || self.update_move_target_position(unit, to)
    }
}
