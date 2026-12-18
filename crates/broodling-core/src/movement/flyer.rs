//! The Flyer state (`step_unit_movement_flyer`) and the repulse field that pushes
//! flyers apart (`apply_unit_repulsion`, `adjust_unit_repulse_direction_for_edges`,
//! `update_unit_repulse_state_after_move`), as read from the binary.

use super::{Next, Step};
use crate::collision::REPULSE_CHUNK;
use crate::game::Game;
use crate::geom::{DIRECTION_VECTORS, Point, xy_direction};
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

/// `repulse_bias_vectors`, by the high nibble of `repulse_misc`.
const BIAS: [(i32, i32); 16] = [
    (-5, -5),
    (-5, 5),
    (5, -5),
    (5, 5),
    (5, -5),
    (5, 5),
    (-5, -5),
    (-5, 5),
    (-5, 5),
    (5, -5),
    (-5, -5),
    (5, 5),
    (-5, 5),
    (5, -5),
    (5, 5),
    (-5, -5),
];

const INTERCEPTOR: u16 = 0x49;

/// The runtime table the game fills: the repulse direction relative to
/// the direction to the target, folded to `32..64` ahead or `-64..-32` behind.
const fn fold(k: u8) -> u8 {
    if k < 128 {
        k % 32 + 32
    } else {
        (k % 32).wrapping_sub(64)
    }
}

/// One axis of the bias adjustment: away from zero when small, toward it when large.
const fn bias_axis(r: i32, a: i32) -> i32 {
    // The game's four-way chain, merged by result: `r > 4a` or `-4a <= r < 0` subtract;
    // `0 < r <= 4a` or `r < -4a` add.
    if r > a * 4 || (r < 0 && r >= -a * 4) {
        r - a
    } else if r > 0 || r < -a * 4 {
        r + a
    } else {
        r
    }
}

/// The repulse push for a unit with repulse direction `dir`, bias index `misc >> 4` and a chunk
/// of `strength` units, `at_target` if it is at its move target.
pub(crate) fn repulse_push(dir: u8, misc: u8, strength: u8, at_target: bool) -> (i32, i32) {
    let (vx, vy) = DIRECTION_VECTORS[usize::from(dir)];
    let (mut rx, mut ry) = (vx / 2, vy / 2);
    if at_target {
        let k = i32::from(strength >> 2) + 1;
        rx = rx * k / 2;
        ry = ry * k / 2;
    }
    let (ax, ay) = BIAS[usize::from(misc >> 4)];
    (bias_axis(rx, ax), bias_axis(ry, ay))
}

impl Game {
    /// Whether the unit takes part in the repulse field.
    fn repulse_participant(&self, unit: Slot) -> bool {
        let u = &self.units[unit];
        u.status_flags & status::CAN_MOVE != 0
            && units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()] & special_ability::BUILDING == 0
            && u.unit_id.0 != INTERCEPTOR
    }

    /// The Flyer state.
    #[inline(never)]
    pub(super) fn movement_flyer(&mut self, unit: Slot) -> Next {
        let pos = self.unit_pos(unit);
        let u = &self.units[unit];
        let [l, t, r, b] = units::BOUNDS[u.unit_id.index()].map(i32::from);
        let (mw, mh) = self.map_size_i32();
        let participant = self.repulse_participant(unit);
        if self.parked_flyer_frame(unit, pos, [l, t, r, b], (mw, mh), participant) {
            return Next::Done;
        }
        let target = self.units[unit].flingy.move_target.pos;
        if pos != target {
            let x = i32::from(target.x).max(l).min(mw - r - 1);
            let y = i32::from(target.y).max(t).min(mh - b - 1);
            let clamped = Point::new(x as i16, y as i16);
            if clamped != target {
                self.set_flingy_move_target(unit, clamped);
                self.units[unit].status_flags |= status::IMMOVABLE;
            }
        }
        let mut step = self.calculate_step(unit);
        let repulsed = participant && self.apply_repulsion(unit, &mut step);
        let mut x = i32::from(step.position.x);
        let mut y = i32::from(step.position.y);
        if x < l {
            x = l;
        }
        if x + r >= mw {
            x = mw - r - 1;
        }
        if y < t {
            y = t;
        }
        if y + b >= mh {
            y = mh - b - 1;
        }
        step.position = Point::new(x as i16, y as i16);
        self.apply_step(unit, &step);
        if !participant {
            return Next::Done;
        }
        let pos = if step.start_walk | step.end_walk {
            self.unit_pos(unit)
        } else {
            debug_assert_eq!(self.unit_pos(unit), step.position);
            step.position
        };
        self.refresh_repulse_chunk(unit, pos);
        let target = self.units[unit].flingy.move_target.pos;
        if repulsed
            && (i32::from(target.x) - i32::from(pos.x)).abs() < 24
            && (i32::from(target.y) - i32::from(pos.y)).abs() < 24
        {
            let f = &mut self.units[unit].flingy;
            f.move_target.pos = pos;
            f.next_waypoint = pos;
        }
        Next::Done
    }

    /// Leave the old repulse chunk and join the new one if the unit's position has changed chunk.
    #[inline]
    fn refresh_repulse_chunk(&mut self, unit: Slot, pos: Point) {
        let chunk = (
            (i32::from(pos.x) / REPULSE_CHUNK) as u8,
            (i32::from(pos.y) / REPULSE_CHUNK) as u8,
        );
        if chunk != self.units[unit].repulse_chunk {
            self.unregister_repulse(unit);
            self.register_repulse(unit);
        }
    }

    /// The Flyer state for a parked flyer ([`Flingy::is_parked`](crate::flingy::Flingy::is_parked))
    /// whose sprite is where its flingy is, inside the position clamp, and that no repulse push
    /// moves: its step and commit write back what they read, so what is left is the repulse
    /// marker's reset, the re-face and the chunk test. False, having changed nothing, for any
    /// other flyer.
    #[inline]
    fn parked_flyer_frame(
        &mut self,
        unit: Slot,
        pos: Point,
        bounds: [i32; 4],
        map_size: (i32, i32),
        participant: bool,
    ) -> bool {
        let u = &self.units[unit];
        let f = &u.flingy;
        if !f.is_parked() || pos != f.position {
            return false;
        }
        let [l, t, r, b] = bounds;
        let (mw, mh) = map_size;
        let (x, y) = (i32::from(f.position.x), i32::from(f.position.y));
        if x < l || x + r >= mw || y < t || y + b >= mh {
            return false;
        }
        let repulsed = participant
            && u.status_flags & (status::ORDER_NOT_INTERRUPTIBLE | status::NO_BREAK) == 0;
        if repulsed {
            let (cx, cy) = u.repulse_chunk;
            if self.repulse.count(cx, cy) > 1 {
                return false;
            }
        }
        #[cfg(debug_assertions)]
        {
            let mut g = *f;
            let step = g.calculate_step();
            g.movement_direction = g.new_direction;
            g.flags = step.flags;
            g.next_speed = g.current_speed;
            g.position = step.position;
            g.exact_position = step.exact;
            g.step_turning();
            debug_assert_eq!(&g, f, "a parked flyer's step changed it");
            debug_assert!(!step.start_walk && !step.end_walk);
        }
        if repulsed && self.units[unit].repulse.0 & 7 != 0 {
            self.units[unit].repulse.0 &= 0xf8;
        }
        self.reface(unit);
        if participant {
            self.refresh_repulse_chunk(unit, pos);
        }
        true
    }

    /// `apply_unit_repulsion`: push the step's exact position. True if it did.
    fn apply_repulsion(&mut self, unit: Slot, step: &mut Step) -> bool {
        let flags = self.units[unit].status_flags;
        if flags & (status::ORDER_NOT_INTERRUPTIBLE | status::NO_BREAK) != 0 {
            return false;
        }
        let (cx, cy) = self.units[unit].repulse_chunk;
        let strength = self.repulse.count(cx, cy);
        if strength <= 1 {
            let r = &mut self.units[unit].repulse.0;
            if *r & 7 != 0 {
                *r &= 0xf8;
            }
            return false;
        }
        if self.units[unit].repulse.0 & 7 == 0 {
            self.units[unit].repulse.0 |= 7;
            self.adjust_repulse_direction(unit);
        } else {
            self.units[unit].repulse.0 -= 1;
        }
        let at = self.at_move_target(unit);
        let (misc, dir) = self.units[unit].repulse;
        let (rx, ry) = repulse_push(dir, misc, strength, at);
        step.exact = (step.exact.0.wrapping_add(rx), step.exact.1.wrapping_add(ry));
        step.position = Point::new((step.exact.0 >> 8) as i16, (step.exact.1 >> 8) as i16);
        true
    }

    /// `adjust_unit_repulse_direction_for_edges`.
    fn adjust_repulse_direction(&mut self, unit: Slot) {
        let pos = self.unit_pos(unit);
        let target = self.units[unit].flingy.move_target.pos;
        let [l, t, r, b] = units::BOUNDS[self.units[unit].unit_id.index()].map(i32::from);
        let (mw, mh) = self.map_size_i32();
        let u = &mut self.units[unit];
        let mut dir = u.repulse.1;
        if pos != target {
            let to = xy_direction(
                i32::from(target.x) - i32::from(pos.x),
                i32::from(target.y) - i32::from(pos.y),
            );
            dir = fold(dir.wrapping_sub(to)).wrapping_add(to);
        }
        let (x, y) = (i32::from(pos.x), i32::from(pos.y));
        if x < l + 32 {
            if (dir as i8) < 0 {
                dir = dir.wrapping_neg();
            }
            u.repulse.0 &= 0x0f;
        } else if x > mw - r - 33 {
            if (dir as i8) >= 0 {
                dir = dir.wrapping_neg();
            }
            u.repulse.0 &= 0x0f;
        }
        if y < t + 32 {
            if (dir.wrapping_add(64) as i8) >= 0 {
                dir = dir.wrapping_neg().wrapping_sub(128);
            }
            u.repulse.0 &= 0x0f;
        } else if y > mh - b - 33 {
            if (dir.wrapping_add(64) as i8) < 0 {
                dir = dir.wrapping_neg().wrapping_sub(128);
            }
            u.repulse.0 &= 0x0f;
        }
        u.repulse.1 = dir;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fold_keeps_the_push_ahead_or_behind() {
        assert_eq!(fold(0), 32);
        assert_eq!(fold(31), 63);
        assert_eq!(fold(127), 63);
        assert_eq!(fold(128), 0u8.wrapping_sub(64));
        assert_eq!(fold(255), 31u8.wrapping_sub(64));
    }

    #[test]
    fn push_away_from_target_with_bias() {
        // Direction 64 is (256, 0): half is (128, 0); bias index 0 is (-5, -5), and with a
        // negative bias even a zero component is above `4 * a`, so it moves to 5.
        assert_eq!(repulse_push(64, 0, 2, false), (133, 5));
        // At the target with 8 units: (128 * 3) / 2 = 192, then bias index 3 (5, 5).
        assert_eq!(repulse_push(64, 0x30, 8, true), (187, 0));
        // Small components move away from zero.
        assert_eq!(bias_axis(3, 5), 8);
        assert_eq!(bias_axis(-3, 5), -8);
        assert_eq!(bias_axis(-30, 5), -25);
    }
}
