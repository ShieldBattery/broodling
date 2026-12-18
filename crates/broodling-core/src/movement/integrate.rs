//! One movement step (`movement.md` 5): computed without touching the position
//! (`flingy_calculate_movement_step`) and committed separately
//! (`flingy_commit_movement_step`, `unit_apply_movement_step`).
//!
//! The arithmetic is free of game state and lives on [`Flingy`] so it can be tested on
//! hand-computed cases; the commit, which moves sprites, starts animations and updates the finder,
//! is on `Game`.

use crate::flingy::{Flingy, flags as fl};
use crate::game::Game;
use crate::geom::{Point, approximate_distance, velocity, xy_direction};
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::generated::flingy as dat;
use broodling_rules::iscript::Animation;

/// A computed step (OpenBW `execute_movement_struct`): the flags it would leave, the walk
/// animations it would start, the speed it used and where it would put the unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Step {
    pub flags: u8,
    pub start_walk: bool,
    pub end_walk: bool,
    pub speed_used: i32,
    pub position: Point,
    pub exact: (i32, i32),
}

/// Flingy ids whose stored turn rate grows by 1 on every turn that runs (`movement.md` 5.6).
const fn turn_rate_grows(id: u8) -> bool {
    matches!(id, 0x8d..=0xab | 0xc9..=0xce)
}

/// `|(a - b) as i8|` with -128 as 128 (`movement.md` 5.3).
const fn byte_abs(d: u8) -> i32 {
    (d as i8 as i32).abs()
}

/// `flingy_stopping_distance`: 0 if the next speed is 0 or the control is not 0;
/// the rules' value at the rules' speed and acceleration; else `next^2 / (2 * accel)`.
#[inline]
pub(crate) fn stopping_distance(f: &Flingy) -> i32 {
    if f.next_speed == 0 || f.movement_type != 0 {
        return 0;
    }
    let id = f.flingy_id.index();
    if f.next_speed as u32 == dat::SPEED[id] && f.acceleration == dat::ACCELERATION[id] {
        return dat::HALT_DISTANCE[id] as i32;
    }
    let a = 2 * i32::from(f.acceleration);
    if a == 0 {
        return 0;
    }
    f.next_speed.wrapping_mul(f.next_speed).wrapping_div(a)
}

/// Whether `stopping_distance(f) as u32 >= exact as u32`, avoiding integer division in the
/// non-default speed/acceleration case by comparing `next_speed^2 >= exact * (2 * accel)`.
#[inline]
fn stopping_reaches(f: &Flingy, exact: i32) -> bool {
    if f.next_speed == 0 || f.movement_type != 0 {
        return exact == 0;
    }
    let id = f.flingy_id.index();
    if f.next_speed as u32 == dat::SPEED[id] && f.acceleration == dat::ACCELERATION[id] {
        return dat::HALT_DISTANCE[id] >= exact as u32;
    }
    let a = 2 * i32::from(f.acceleration);
    if a == 0 {
        return exact == 0;
    }
    let s = f.next_speed;
    if (s as u32) < 0x8000 && (exact as u32) < 0x0080_0000 {
        let lhs = (s as u64) * (s as u64);
        let rhs = (exact as u64) * (a as u64);
        debug_assert_eq!(lhs >= rhs, stopping_distance(f) as u32 >= exact as u32);
        return lhs >= rhs;
    }
    stopping_reaches_slow(f, exact)
}

#[cold]
#[inline(never)]
fn stopping_reaches_slow(f: &Flingy, exact: i32) -> bool {
    stopping_distance(f) as u32 >= exact as u32
}

impl Flingy {
    /// Set the current speed, recomputing velocity only on a change (`flingy_set_current_speed`).
    #[inline]
    pub(crate) fn set_current_speed(&mut self, speed: i32) {
        if self.current_speed != speed {
            self.current_speed = speed;
            self.velocity = velocity(self.new_direction, speed);
        }
    }

    /// Current and next speed and the velocity direction written outright, then
    /// `flingy_update_speed_components`, which recomputes the velocity whether or
    /// not anything changed, as SlidePrep and the end of SlideFree do.
    #[inline]
    pub(crate) fn set_speed_and_direction(&mut self, speed: i32, d: u8) {
        self.current_speed = speed;
        self.next_speed = speed;
        self.new_direction = d;
        self.velocity = velocity(d, speed);
    }

    /// Set the velocity direction, recomputing velocity only on a change.
    #[inline]
    pub(crate) fn set_new_direction(&mut self, d: u8) {
        if self.new_direction != d {
            self.new_direction = d;
            self.velocity = velocity(d, self.current_speed);
        }
    }

    #[inline]
    fn at_move_target(&self) -> bool {
        self.position == self.move_target.pos
    }

    /// Turn the velocity direction toward `target` at the movement turn rate: the full rate for
    /// iscript movers, half for the others (`set_desired_velocity_direction`).
    #[inline]
    pub(crate) fn set_target_direction(&mut self, target: u8) {
        self.target_direction = target;
        let new = if target != self.movement_direction {
            let d = i32::from(target.wrapping_sub(self.movement_direction) as i8);
            let mut rate = i32::from(self.turn_rate);
            if self.movement_type != 2 {
                rate >>= 1;
            }
            let d = if d >= rate {
                rate
            } else if d <= -rate {
                -rate
            } else {
                d
            };
            self.movement_direction.wrapping_add(d as u8)
        } else {
            target
        };
        self.set_new_direction(new);
    }

    /// `flingy_update_target_dir`: toward the waypoint, else the facing target,
    /// else the current facing. The target direction is always written.
    pub(crate) fn update_target_direction(&mut self) {
        let p = self.position;
        let q = if p != self.next_waypoint {
            self.next_waypoint
        } else if p != self.facing_target {
            self.facing_target
        } else {
            self.set_target_direction(self.facing);
            return;
        };
        let target = xy_direction(
            i32::from(q.x) - i32::from(p.x),
            i32::from(q.y) - i32::from(p.y),
        );
        self.set_target_direction(target);
    }

    /// `step_flingy_speed` (`movement.md` 5.3).
    pub(crate) fn step_speed(&mut self) {
        self.step_speed_with_exact();
    }

    /// `step_flingy_speed`, returning the exact distance to `next_waypoint` when computed so
    /// [`Self::calculate_step`] can pass it straight to [`Self::step_position_with_exact`].
    fn step_speed_with_exact(&mut self) -> Option<i32> {
        #[cfg(debug_assertions)]
        let before = *self;
        let out = self.step_speed_with_exact_inner();
        #[cfg(debug_assertions)]
        {
            let mut ref_f = before;
            ref_f.step_speed_reference();
            debug_assert_eq!(*self, ref_f, "step_speed_with_exact diverged");
        }
        out
    }

    #[cfg(debug_assertions)]
    fn step_speed_reference(&mut self) {
        let at = self.at_move_target();
        match self.movement_type {
            0 if at
                && self.next_speed < 0xc0
                && self.flags & (fl::PATH_END_A | fl::QUEUED_ORDER_FOLLOWS) == 0 =>
            {
                self.flags &= !fl::COASTING;
                self.set_current_speed(0);
                return;
            }
            1 | 2 if at => {
                self.flags &= !fl::COASTING;
                if self.current_speed != 0 {
                    self.current_speed = 0;
                    self.velocity = (0, 0);
                }
                return;
            }
            2 => {
                let err = byte_abs(self.facing.wrapping_sub(self.target_direction));
                if self.flags & fl::TURN_PENDING == 0 || err < 32 {
                    self.set_current_speed(self.next_speed);
                } else if self.flags & fl::MOVING != 0 {
                    self.flags &= !(fl::MOVING | fl::COASTING);
                    self.set_current_speed(0);
                }
                return;
            }
            _ => {}
        }
        self.set_current_speed(self.next_speed);
        let w = self.next_waypoint;
        let mut decelerate = false;
        if self.new_direction != self.target_direction {
            let d = approximate_distance(
                i32::from(w.x) - i32::from(self.position.x),
                i32::from(w.y) - i32::from(self.position.y),
            );
            let rate = i32::from(self.turn_rate);
            if (d as u32) < 32 && rate != 0 {
                let diff = byte_abs(self.target_direction.wrapping_sub(self.new_direction));
                let e = ((rate - 1 + 2 * diff) / rate).wrapping_mul(self.next_speed) as u32 >> 8;
                decelerate = (e.wrapping_mul(3) >> 1) > d as u32;
            }
        }
        if !decelerate && self.movement_type == 0 {
            let f = self.flags;
            let hint = f & fl::PATH_END_A == 0 || f & fl::PATH_END_B != 0;
            let queued = f & fl::QUEUED_ORDER_FOLLOWS == 0 || w != self.move_target.pos;
            if hint && queued {
                let exact = approximate_distance(
                    (i32::from(w.x) << 8).wrapping_sub(self.exact_position.0),
                    (i32::from(w.y) << 8).wrapping_sub(self.exact_position.1),
                );
                decelerate = stopping_distance(self) as u32 >= exact as u32;
            }
        }
        let a = i32::from(self.acceleration);
        let mut speed = if decelerate {
            self.next_speed - a
        } else {
            self.next_speed + a
        };
        if speed > self.top_speed as i32 {
            speed = self.top_speed as i32;
        }
        if speed < 0 {
            speed = 0;
        }
        self.set_current_speed(speed);
    }

    #[inline(always)]
    fn step_speed_with_exact_inner(&mut self) -> Option<i32> {
        let at = self.at_move_target();
        match self.movement_type {
            0 if at
                && self.next_speed < 0xc0
                && self.flags & (fl::PATH_END_A | fl::QUEUED_ORDER_FOLLOWS) == 0 =>
            {
                self.flags &= !fl::COASTING;
                self.set_current_speed(0);
                return None;
            }
            0 => {}
            1 | 2 if at => {
                self.flags &= !fl::COASTING;
                if self.current_speed != 0 {
                    self.current_speed = 0;
                    self.velocity = (0, 0);
                }
                return None;
            }
            2 => {
                let error = byte_abs(self.facing.wrapping_sub(self.target_direction));
                if self.flags & fl::TURN_PENDING == 0 || error < 32 {
                    self.set_current_speed(self.next_speed);
                } else if self.flags & fl::MOVING != 0 {
                    self.flags &= !(fl::MOVING | fl::COASTING);
                    self.set_current_speed(0);
                }
                return None;
            }
            _ => {}
        }
        let w = self.next_waypoint;
        let mut decelerate = false;
        if self.new_direction != self.target_direction {
            let dx = i32::from(w.x) - i32::from(self.position.x);
            let dy = i32::from(w.y) - i32::from(self.position.y);
            if (dx.unsigned_abs() | dy.unsigned_abs()) < 32 {
                let d = approximate_distance(dx, dy);
                if (d as u32) < 32 {
                    let diff = byte_abs(self.target_direction.wrapping_sub(self.new_direction));
                    let rate = i32::from(self.turn_rate);
                    if rate != 0 {
                        let e = ((rate - 1 + 2 * diff) / rate).wrapping_mul(self.next_speed) as u32
                            >> 8;
                        decelerate = (e.wrapping_mul(3) >> 1) > d as u32;
                    }
                }
            }
        }
        let mut exact_dist = None;
        if !decelerate && self.movement_type == 0 {
            let f = self.flags;
            let hint = f & (fl::PATH_END_A | fl::PATH_END_B) != fl::PATH_END_A;
            if hint && (f & fl::QUEUED_ORDER_FOLLOWS == 0 || w != self.move_target.pos) {
                let exact = approximate_distance(
                    (i32::from(w.x) << 8).wrapping_sub(self.exact_position.0),
                    (i32::from(w.y) << 8).wrapping_sub(self.exact_position.1),
                );
                exact_dist = Some(exact);
                decelerate = stopping_reaches(self, exact);
            }
        }
        let a = i32::from(self.acceleration);
        let mut speed = if decelerate {
            self.next_speed - a
        } else {
            self.next_speed + a
        };
        if speed > self.top_speed as i32 {
            speed = self.top_speed as i32;
        }
        if speed < 0 {
            speed = 0;
        }
        if self.current_speed != speed {
            self.current_speed = speed;
            self.velocity = velocity(self.new_direction, speed);
        } else if self.current_speed != self.next_speed {
            // Preserve velocity refresh if a caller entered with stale velocity.
            self.velocity = velocity(self.new_direction, speed);
        }
        exact_dist
    }

    /// `step_flingy_movement_start_end`: returns (start walk, end walk).
    #[inline]
    pub(crate) fn step_start_end(&mut self) -> (bool, bool) {
        let at = self.at_move_target();
        let no_anim = self.flags & fl::NO_WALK_ANIM_OR_ATTACKING != 0;
        if self.flags & fl::MOVING != 0 {
            if at {
                self.flags &= !fl::MOVING;
                return (false, !no_anim);
            }
        } else if !at {
            if !(self.movement_type == 2 && no_anim) {
                self.flags |= fl::MOVING;
            }
            return (!no_anim, false);
        }
        (false, false)
    }

    /// `step_flingy_position`: where the step ends and the speed it used.
    #[inline]
    pub(crate) fn step_position(&mut self) -> (Point, (i32, i32), i32) {
        self.step_position_with_exact(None)
    }

    /// [`Self::step_position`], reusing a precomputed exact distance to `next_waypoint` when
    /// available.
    #[inline]
    fn step_position_with_exact(&mut self, precomputed: Option<i32>) -> (Point, (i32, i32), i32) {
        let speed = self.current_speed;
        if self.flags & fl::MOVING == 0 || speed == 0 {
            return (self.position, self.exact_position, speed);
        }
        let w = self.next_waypoint;
        let snap_dist = match precomputed {
            Some(rem) => {
                debug_assert_eq!(
                    rem,
                    approximate_distance(
                        (i32::from(w.x) << 8).wrapping_sub(self.exact_position.0),
                        (i32::from(w.y) << 8).wrapping_sub(self.exact_position.1),
                    ),
                    "precomputed exact_dist differs from step_position"
                );
                (speed >= rem).then_some(rem)
            }
            None => {
                let dx = (i32::from(w.x) << 8).wrapping_sub(self.exact_position.0);
                let dy = (i32::from(w.y) << 8).wrapping_sub(self.exact_position.1);
                let (adx, ady) = (dx.unsigned_abs(), dy.unsigned_abs());
                // `approximate_distance(dx, dy) >= max(|dx|, |dy|)` below `2^29`, so when either
                // axis already exceeds `speed` the step cannot snap to the waypoint.
                if speed > 0
                    && (adx | ady) < (1 << 29)
                    && (adx > speed as u32 || ady > speed as u32)
                {
                    debug_assert!(speed < approximate_distance(dx, dy));
                    None
                } else {
                    let rem = approximate_distance(dx, dy);
                    (speed >= rem).then_some(rem)
                }
            }
        };
        let out = match snap_dist {
            None => {
                let e = (
                    self.exact_position.0.wrapping_add(self.velocity.0),
                    self.exact_position.1.wrapping_add(self.velocity.1),
                );
                (Point::new((e.0 >> 8) as i16, (e.1 >> 8) as i16), e, speed)
            }
            Some(rem) => (w, (i32::from(w.x) << 8, i32::from(w.y) << 8), rem),
        };
        if self.movement_type == 2 {
            self.current_speed = 0;
            self.velocity = (0, 0);
        }
        out
    }

    /// `flingy_calculate_movement_step`: direction, speed, start/end, position. The flags the
    /// step would leave are returned and the flingy's own are restored.
    pub(crate) fn calculate_step(&mut self) -> Step {
        let saved = self.flags;
        self.update_target_direction();
        let exact_dist = self.step_speed_with_exact();
        let (start_walk, end_walk) = self.step_start_end();
        let (position, exact, speed_used) = self.step_position_with_exact(exact_dist);
        let flags = self.flags;
        self.flags = saved;
        Step {
            flags,
            start_walk,
            end_walk,
            speed_used,
            position,
            exact,
        }
    }

    /// Settled in place: at its move target, next waypoint and facing target, neither moving,
    /// coasting nor turning, with the movement, velocity and target directions all at the
    /// facing. The target direction is then the facing, so updating it, the start and end
    /// flags and a turn all write back what they read. The two exceptions are excluded: a turn
    /// rate that grows on each turn, and one that reads as negative, which turns the facing by
    /// the rate even when the difference is zero.
    pub(crate) fn is_settled(&self) -> bool {
        if self.flags & (fl::MOVING | fl::COASTING | fl::TURN_PENDING) != 0 {
            return false;
        }
        let facing = self.facing;
        if self.target_direction != facing
            || self.movement_direction != facing
            || self.new_direction != facing
            || self.turn_rate >= 0x80
            || turn_rate_grows(self.flingy_id.0)
        {
            return false;
        }
        let p = self.position;
        p == self.move_target.pos && p == self.next_waypoint && p == self.facing_target
    }

    /// Settled with no speed, in a control kind whose speed step at the target leaves a zero
    /// speed at zero: a computed step then stays where it is and its commit writes back what it
    /// read.
    #[inline]
    pub(crate) fn is_parked(&self) -> bool {
        if self.current_speed != 0
            || self.next_speed != 0
            || self.flags & (fl::MOVING | fl::COASTING | fl::TURN_PENDING) != 0
        {
            return false;
        }
        let still = match self.movement_type {
            0 => self.flags & (fl::PATH_END_A | fl::QUEUED_ORDER_FOLLOWS) == 0,
            1 | 2 => true,
            _ => false,
        };
        still && self.is_settled()
    }

    /// `step_flingy_turning`: the facing turns toward the target direction.
    #[inline]
    pub(crate) fn step_turning(&mut self) {
        if self.flags & fl::MOVING != 0 && self.flags & fl::TURN_PENDING == 0 {
            return;
        }
        let diff = self.target_direction.wrapping_sub(self.facing) as i8;
        let rate = self.turn_rate as i8;
        let by = if diff > rate {
            rate
        } else if diff >= rate.wrapping_neg() {
            diff
        } else {
            rate.wrapping_neg()
        };
        self.facing = self.facing.wrapping_add(by as u8);
        if turn_rate_grows(self.flingy_id.0) {
            // A permanent +1 on every executed turn, wrapping as a byte.
            self.turn_rate = self.turn_rate.wrapping_add(1);
        }
        if self.movement_direction == self.target_direction && self.facing == self.target_direction
        {
            self.flags &= !fl::TURN_PENDING;
        }
    }
}

impl Game {
    /// Compute the unit's step.
    pub(crate) fn calculate_step(&mut self, unit: Slot) -> Step {
        self.units[unit].flingy.calculate_step()
    }

    /// Re-face every image of the unit's sprite.
    pub(super) fn reface(&mut self, unit: Slot) {
        let f = &self.units[unit].flingy;
        let (sprite, facing) = (f.sprite, f.facing);
        if sprite.is_some() {
            self.sprite_set_facing_direction(sprite, facing);
        }
    }

    /// The walk animation a step asked for: WalkingToIdle (refused under no-break) or Walking.
    pub(super) fn walk_animation(&mut self, unit: Slot, step: &Step) {
        if step.end_walk {
            self.unit_set_animation(unit, Animation::WalkingToIdle, false);
        } else if step.start_walk {
            self.unit_set_animation(unit, Animation::Walking, true);
        }
    }

    /// `unit_apply_movement_step` (`flingy_commit_movement_step` plus finder shift and tile reveal):
    /// commit, then on a pixel move update the finder and set the reveal flag on a tile change.
    /// True if the unit moved.
    pub(crate) fn apply_step(&mut self, unit: Slot, step: &Step) -> bool {
        let f = &mut self.units[unit].flingy;
        let old = f.position;
        f.movement_direction = f.new_direction;
        f.flags = step.flags;
        f.next_speed = f.current_speed;
        f.position = step.position;
        f.exact_position = step.exact;
        f.step_turning();
        let (sprite, facing) = (f.sprite, f.facing);
        if sprite.is_some() {
            self.move_sprite(sprite, step.position);
            self.sprite_set_facing_direction(sprite, facing);
        }
        if step.end_walk || step.start_walk {
            self.walk_animation(unit, step);
        }
        if old == step.position {
            return false;
        }
        let new = step.position;
        let (dx, dy) = (
            i32::from(new.x) - i32::from(old.x),
            i32::from(new.y) - i32::from(old.y),
        );
        self.finder.shift(unit, dx, dy);
        let tile_changed = if (old.x | new.x | old.y | new.y) >= 0 {
            ((old.x ^ new.x) | (old.y ^ new.y)) >> 5 != 0
        } else {
            i32::from(old.x) / 32 != i32::from(new.x) / 32
                || i32::from(old.y) / 32 != i32::from(new.y) / 32
        };
        if tile_changed {
            self.reveal_flag = true;
        }
        true
    }

    /// `unit_try_apply_movement_step`, AtRest's and LumpWannabe's step: applied if
    /// clear, else only its direction and animation, then the unit stops where it is.
    pub(crate) fn try_apply_step(&mut self, unit: Slot, step: &Step) {
        let blocked =
            self.blocking_unit(unit, step).is_some() || self.step_hits_terrain(unit, step);
        if !blocked {
            self.apply_step(unit, step);
            return;
        }
        let f = &mut self.units[unit].flingy;
        f.movement_direction = f.new_direction;
        f.flags = step.flags;
        f.next_speed = 0;
        f.step_turning();
        self.reface(unit);
        self.walk_animation(unit, step);
        self.units[unit].flingy.set_speed(0);
        let pos = self.unit_pos(unit);
        self.set_flingy_move_target(unit, pos);
        self.stop_moving(unit);
    }

    /// `find_blocking_unit_for_movement` (`movement.md` 6): for a ground unit, the
    /// first unit of the movement sweep that is a ground unit and blocks it.
    pub(crate) fn blocking_unit(&mut self, unit: Slot, step: &Step) -> Option<Slot> {
        let u = &self.units[unit];
        if u.status_flags & status::GROUND_UNIT == 0 || self.unit_hidden(unit) {
            return None;
        }
        self.colliding_unit(unit, step)
    }

    /// `find_colliding_unit_for_movement` (`movement.md` 6): the same sweep without
    /// the mover's own ground-unit test, as WaitFree, GetFree, SlideFree, FixTerrain and
    /// TerrainSlide test their steps.
    pub(crate) fn colliding_unit(&mut self, unit: Slot, step: &Step) -> Option<Slot> {
        const LARVA: u16 = 0x23;
        const PASSABLE_BY_ENEMIES: u32 = 0x40_0000;
        const HARVEST_GAS_INSIDE: u8 = 0x52;
        const RETURN_GAS: u8 = 0x54;

        let p = self.unit_pos(unit);
        let (dx, dy) = (
            i32::from(step.position.x) - i32::from(p.x),
            i32::from(step.position.y) - i32::from(p.y),
        );
        // Each axis of the sweep covers only the span its delta crosses: a step that does not
        // move finds nothing.
        if dx == 0 && dy == 0 {
            return None;
        }
        let m = &self.units[unit];
        let m_larva = m.unit_id.0 == LARVA;
        let m_gathering = m.status_flags & status::GATHERING != 0;
        let m_not_return_gas = m.order.0 != RETURN_GAS;
        let alliances = &self.players.alliances[usize::from(m.player)];
        let game: &Game = self;
        // Test candidate cache-line-1 fields (`status_flags`, `unit_id`, `order`) before reading
        // `pathing_flags` (cache line 2) or `players.alliances`.
        game.finder.sweep_find(unit, dx, dy, move |c| {
            let cu = &game.units[c];
            let cf = cu.status_flags;
            let blocks = if cf & (status::GROUND_UNIT | status::NO_COLLIDE) != status::GROUND_UNIT {
                false
            } else {
                let kind_ok = if m_larva {
                    cf & status::GROUNDED_BUILDING != 0
                } else if m_gathering {
                    (cf & status::GROUNDED_BUILDING != 0
                        || (m_not_return_gas
                            && cf & status::GATHERING != 0
                            && cu.order.0 == HARVEST_GAS_INSIDE))
                        && cu.unit_id.0 != LARVA
                } else {
                    cu.unit_id.0 != LARVA
                };
                kind_ok
                    && !(cf & PASSABLE_BY_ENEMIES != 0 && alliances[usize::from(cu.player)] == 0)
                    && cu.pathing_flags & 1 != 0
            };
            debug_assert_eq!(
                blocks,
                game.units[c].status_flags & status::GROUND_UNIT != 0
                    && game.blocks_movement(c, unit)
            );
            blocks
        })
    }

    /// `unit_movement_is_blocked_by_terrain`: the step test for a ground unit
    /// (pathfinding.md 1.8.3), the map bounds for any other.
    pub(crate) fn step_hits_terrain(&mut self, unit: Slot, step: &Step) -> bool {
        let p = self.unit_pos(unit);
        let d = (
            step.position.x.wrapping_sub(p.x),
            step.position.y.wrapping_sub(p.y),
        );
        self.step_blocked_by_terrain(unit, d)
    }
}
