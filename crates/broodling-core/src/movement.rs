//! Unit movement (`docs/spec/movement.md`): the per-unit movement pass, the state machine and its
//! setters.
//!
//! State by state this follows the binary as read for build 13515, which matches OpenBW's
//! `execute_movement` except where noted. Field names map to OpenBW's as: `movement_direction` =
//! `next_velocity_direction`, `new_direction` = `current_velocity_direction`,
//! `target_direction` = `desired_velocity_direction`, `facing` = `heading`, `facing_target` =
//! `next_target_waypoint`.
//!
//! Submodules: [`integrate`] (one step computed and committed), [`states`] (the simple states),
//! [`follow`] (walking a path and the collision states), [`flyer`] (flyers and the repulse
//! field), [`pathing`] (the seam into `crate::path`).

mod flyer;
mod follow;
mod integrate;
mod pathing;
mod states;
#[cfg(test)]
mod tests;

pub(crate) use integrate::{Step, stopping_distance};

use crate::flingy::flags as fl;
use crate::game::Game;
use crate::geom::Point;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::iscript::Animation;

/// The movement states (`movement.md` 4.2).
pub mod state {
    pub const INIT: u8 = 0x00;
    pub const INIT_SEQ: u8 = 0x01;
    pub const LUMP: u8 = 0x02;
    pub const TURRET: u8 = 0x03;
    pub const BUNKER: u8 = 0x04;
    pub const BLDG_TURRET: u8 = 0x05;
    pub const HIDDEN: u8 = 0x06;
    pub const FLYER: u8 = 0x07;
    pub const FAKE_FLYER: u8 = 0x08;
    pub const AT_REST: u8 = 0x09;
    pub const DORMANT: u8 = 0x0a;
    pub const AT_MOVE_TARGET: u8 = 0x0b;
    pub const CHECK_ILLEGAL: u8 = 0x0c;
    pub const MOVE_TO_LEGAL: u8 = 0x0d;
    pub const LUMP_WANNABE: u8 = 0x0e;
    pub const FAILED_PATH: u8 = 0x0f;
    pub const RETRY_PATH: u8 = 0x10;
    pub const START_PATH: u8 = 0x11;
    pub const UI_ORDER_DELAY: u8 = 0x12;
    pub const TURN_AND_START: u8 = 0x13;
    pub const FACE_TARGET: u8 = 0x14;
    pub const NEW_MOVE_TARGET: u8 = 0x15;
    pub const ANOTHER_PATH: u8 = 0x16;
    pub const REPATH: u8 = 0x17;
    pub const REPATH_MOVERS: u8 = 0x18;
    pub const FOLLOW_PATH: u8 = 0x19;
    pub const SCOUT_PATH: u8 = 0x1a;
    pub const SCOUT_FREE: u8 = 0x1b;
    pub const FIX_COLLISION: u8 = 0x1c;
    pub const WAIT_FREE: u8 = 0x1d;
    pub const GET_FREE: u8 = 0x1e;
    pub const SLIDE_PREP: u8 = 0x1f;
    pub const SLIDE_FREE: u8 = 0x20;
    pub const FORCE_MOVE_FREE: u8 = 0x21;
    pub const FIX_TERRAIN: u8 = 0x22;
    pub const TERRAIN_SLIDE: u8 = 0x23;
}

/// What a state handler did: run the (possibly new) state again this frame, or stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Next {
    Continue,
    Done,
}

/// Pathing flag bits (`movement.md` 2).
pub(crate) mod pathing_flag {
    pub const GROUND: u8 = 0x1;
    pub const MOVING_TO_LEGAL: u8 = 0x2;
    pub const STOP_REQUESTED: u8 = 0x4;
}

/// Status 0x2000000: a turret snaps to its parent's facing, and its movement state steps only
/// the start and end flags.
pub(super) const TURRET_SNAP: u32 = 0x0200_0000;
/// Status 0x1000000: a turret mirrors its parent's walk.
const TURRET_WALKING: u32 = 0x0100_0000;

impl Game {
    /// `step_active_unit_frame` (spec 3): the movement pass for one active unit,
    /// its reveal, and its turret.
    ///
    /// Most units on the active list are in a state whose handler writes nothing but the reveal
    /// flag (Lump, FakeFlyer, Hidden, and Dormant while nothing wakes it) and have no turret;
    /// those are settled here without entering the state machine. Units without a subunit also
    /// skip the subunit save/reload around `step_unit_movement`.
    #[inline(always)]
    pub(crate) fn step_active_unit_frame(&mut self, unit: Slot) {
        let u = &self.units[unit];
        if u.subunit.is_none() {
            let st = u.movement_state;
            let reveal = match st {
                state::LUMP | state::FAKE_FLYER => self.vision_refresh,
                state::HIDDEN => false,
                state::DORMANT if !self.dormant_wakes(unit) => self.vision_refresh,
                state::FOLLOW_PATH => {
                    self.reveal_flag = self.vision_refresh;
                    if self.movement_follow_path(unit) == Next::Continue {
                        self.step_unit_movement_loop(unit);
                    }
                    if self.reveal_flag {
                        self.reveal_unit_area(unit);
                    }
                    debug_assert!(self.units[unit].subunit.is_none());
                    return;
                }
                _ => {
                    self.step_unit_movement_with_state(unit, st);
                    if self.reveal_flag {
                        self.reveal_unit_area(unit);
                    }
                    debug_assert!(self.units[unit].subunit.is_none());
                    return;
                }
            };
            self.reveal_flag = reveal;
            if reveal {
                self.reveal_unit_area(unit);
            }
            return;
        }
        self.step_active_unit_frame_full(unit);
    }

    /// The whole of `step_active_unit_frame`, for units that carry a subunit.
    #[cold]
    #[inline(never)]
    fn step_active_unit_frame_full(&mut self, unit: Slot) {
        let previous = self.units[unit].flingy.movement_direction;
        self.step_unit_movement(unit);
        if self.reveal_flag {
            self.reveal_unit_area(unit);
        }
        let u = &self.units[unit];
        let sub = u.subunit;
        if u.status_flags & status::COMPLETED == 0
            || sub.is_none()
            || crate::collision::is_subunit_type(u.unit_id)
        {
            return;
        }
        self.step_attached_subunit(unit, sub, previous);
    }

    /// `unit_step_attached_subunit`: turn, place and animate the turret, then run
    /// its own movement pass.
    fn step_attached_subunit(&mut self, unit: Slot, sub: Slot, previous: u8) {
        let parent = &self.units[unit].flingy;
        let (pfacing, pexact, pdir, pmoving) = (
            parent.facing,
            parent.exact_position,
            parent.movement_direction,
            parent.flags & fl::MOVING != 0,
        );
        let delta = pdir.wrapping_sub(previous);
        let s = &mut self.units[sub];
        if s.order_target.unit.is_some() {
            s.status_flags &= !TURRET_SNAP;
        } else if s.flingy.facing == pfacing {
            s.status_flags |= TURRET_SNAP;
        }
        if s.status_flags & TURRET_SNAP != 0 {
            self.set_unit_direction(sub, pfacing);
        } else {
            let f = &mut self.units[sub].flingy;
            f.movement_direction = f.movement_direction.wrapping_add(delta);
            f.facing = f.movement_direction;
        }
        if matches!(self.units[sub].unit_id.0, 0x04 | 0x12) {
            let f = &mut self.units[sub].flingy;
            let d = pfacing.wrapping_sub(f.facing) as i8;
            if d > 32 {
                f.facing = pfacing.wrapping_sub(32);
            } else if d < -32 {
                f.facing = pfacing.wrapping_add(32);
            }
        }
        let offset = self.turret_offset(unit);
        let f = &mut self.units[sub].flingy;
        f.exact_position = pexact;
        f.position = Point::new((pexact.0 >> 8) as i16, (pexact.1 >> 8) as i16);
        let (pos, sprite) = (f.position, f.sprite);
        if sprite.is_some() {
            self.move_sprite(sprite, pos);
            if let (Some(o), Some(main)) = (offset, self.sprites[sprite].main_image.get()) {
                self.images[main].offset = o;
            }
        }
        let saved = self.context.unit;
        self.context.unit = sub;
        let can_move = self.units[unit].status_flags & status::CAN_MOVE != 0;
        let s = &mut self.units[sub];
        let no_anim = s.flingy.flags & fl::NO_WALK_ANIM_OR_ATTACKING != 0;
        if !pmoving && s.status_flags & TURRET_WALKING != 0 {
            s.status_flags &= !TURRET_WALKING;
            if can_move && !no_anim {
                self.unit_set_animation(sub, Animation::WalkingToIdle, true);
            }
        } else if pmoving && s.status_flags & TURRET_WALKING == 0 {
            s.status_flags |= TURRET_WALKING;
            // The binary has no parent can-move test here, unlike WalkingToIdle (OpenBW has).
            if !no_anim {
                self.unit_set_animation(sub, Animation::Walking, true);
            }
        }
        self.step_active_unit_frame(sub);
        self.context.unit = saved;
    }

    /// The parent main image's special overlay entry 0 at its current frame.
    fn turret_offset(&mut self, unit: Slot) -> Option<(i8, i8)> {
        let sprite = self.units[unit].flingy.sprite;
        let main = self.sprites[sprite].main_image.get()?;
        self.overlay_offset(main, 2, 0)
    }

    /// `step_unit_movement`: the state machine, until a state is done.
    ///
    /// Dispatches the common single-step states directly with minimal frame size; multi-step
    /// transitions and cold recovery states run in [`Self::step_unit_movement_loop`].
    pub(crate) fn step_unit_movement(&mut self, unit: Slot) {
        let st = self.units[unit].movement_state;
        self.step_unit_movement_with_state(unit, st);
    }

    /// [`Self::step_unit_movement`] when the caller has already read `movement_state`.
    ///
    /// Uses frequency-ordered comparisons rather than a jump table over the sparse state numbers
    /// so `FollowPath`, `Flyer` and turret states avoid indirect-branch mispredictions.
    fn step_unit_movement_with_state(&mut self, unit: Slot, st: u8) {
        use state::*;
        self.reveal_flag = self.vision_refresh;
        if st == FOLLOW_PATH {
            if self.movement_follow_path(unit) == Next::Continue {
                self.step_unit_movement_loop(unit);
            }
        } else if st == FLYER {
            self.movement_flyer(unit);
        } else if st == BLDG_TURRET {
            self.movement_turret(unit, false, false);
        } else if st == TURRET {
            self.movement_turret(unit, true, true);
        } else if st == BUNKER {
            self.movement_turret(unit, false, true);
        } else if st == LUMP || st == FAKE_FLYER {
        } else if st == HIDDEN {
            self.reveal_flag = false;
        } else {
            self.step_unit_movement_loop(unit);
        }
    }

    #[inline(never)]
    fn step_unit_movement_loop(&mut self, unit: Slot) {
        use state::*;
        loop {
            let next = match self.units[unit].movement_state {
                INIT => self.movement_init(unit),
                INIT_SEQ => self.movement_init_seq(unit),
                LUMP | FAKE_FLYER => Next::Done,
                TURRET => self.movement_turret(unit, true, true),
                BUNKER => self.movement_turret(unit, false, true),
                BLDG_TURRET => self.movement_turret(unit, false, false),
                HIDDEN => {
                    self.reveal_flag = false;
                    Next::Done
                }
                FLYER => self.movement_flyer(unit),
                AT_REST => self.movement_at_rest(unit),
                DORMANT => self.movement_dormant(unit),
                AT_MOVE_TARGET => self.movement_at_move_target(unit),
                CHECK_ILLEGAL => self.movement_check_illegal(unit),
                MOVE_TO_LEGAL => self.movement_move_to_legal(unit),
                LUMP_WANNABE => self.movement_lump_wannabe(unit),
                FAILED_PATH => self.movement_failed_path(unit),
                RETRY_PATH => self.movement_retry_path(unit),
                START_PATH => self.movement_start_path(unit),
                UI_ORDER_DELAY => self.movement_ui_order_delay(unit),
                TURN_AND_START => self.movement_turn_and_start(unit),
                FACE_TARGET => self.movement_face_target(unit),
                NEW_MOVE_TARGET => self.movement_new_move_target(unit),
                ANOTHER_PATH => self.movement_another_path(unit),
                REPATH => self.movement_repath(unit),
                REPATH_MOVERS => self.movement_repath_movers(unit),
                FOLLOW_PATH => self.movement_follow_path(unit),
                SCOUT_PATH => self.movement_scout_path(unit),
                SCOUT_FREE => {
                    self.units[unit].movement_state = FOLLOW_PATH;
                    Next::Continue
                }
                FIX_COLLISION => self.movement_fix_collision(unit),
                WAIT_FREE => self.movement_wait_free(unit),
                GET_FREE => self.movement_get_free(unit),
                SLIDE_PREP => self.movement_slide_prep(unit),
                SLIDE_FREE => self.movement_slide_free(unit),
                FORCE_MOVE_FREE => self.movement_force_move_free(unit),
                FIX_TERRAIN => self.movement_fix_terrain(unit),
                TERRAIN_SLIDE => self.movement_terrain_slide(unit),
                _ => Next::Done,
            };
            if next == Next::Done {
                return;
            }
        }
    }

    /// The unit's position as the states read it: its sprite's.
    #[inline(always)]
    pub(crate) fn unit_pos(&self, unit: Slot) -> Point {
        let s = self.units[unit].flingy.sprite;
        if s.is_some() {
            self.sprites[s].pos
        } else {
            self.units[unit].flingy.position
        }
    }

    /// The unit is at its move target (sprite position).
    #[inline(always)]
    pub(crate) fn at_move_target(&self, unit: Slot) -> bool {
        self.unit_pos(unit) == self.units[unit].flingy.move_target.pos
    }

    /// Collision and ground unit both set (status 0x140000).
    #[inline(always)]
    pub(crate) fn ground_collision(&self, unit: Slot) -> bool {
        let both = status::COLLISION | status::GROUND_UNIT;
        self.units[unit].status_flags & both == both
    }

    /// `unit_update_path_movement_state`, movement's U (spec 4.1). True if it
    /// chose a new state.
    #[inline]
    pub(crate) fn path_movement_state(&mut self, unit: Slot, allow_new_path: bool) -> bool {
        use state::*;
        let u = &self.units[unit];
        let pos = {
            let s = u.flingy.sprite;
            if s.is_some() {
                self.sprites[s].pos
            } else {
                u.flingy.position
            }
        };
        if pos == u.flingy.move_target.pos || u.flingy.flags & fl::COASTING != 0 {
            self.units[unit].movement_state = AT_MOVE_TARGET;
            return true;
        }
        let both = status::COLLISION | status::GROUND_UNIT;
        if u.status_flags & both == both {
            self.free_unit_path(unit);
            self.units[unit].movement_state = CHECK_ILLEGAL;
            return true;
        }
        let path = u.path;
        let current = u.movement_state;
        let mut next = ANOTHER_PATH;
        if !allow_new_path || path.is_some() {
            match path {
                Some(p) if self.paths.get(p).flags & 1 != 0 => next = NEW_MOVE_TARGET,
                _ => return false,
            }
        }
        if current.wrapping_sub(FIX_COLLISION) <= 7 {
            next = TURN_AND_START;
        }
        self.units[unit].movement_state = next;
        true
    }

    /// `free_unit_path`: give the path record back, if any.
    pub(crate) fn free_unit_path(&mut self, unit: Slot) {
        if let Some(p) = self.units[unit].path.take() {
            self.paths.free(p);
        }
    }

    /// `set_flingy_move_target`: nothing if unchanged; else the move target and
    /// next waypoint, no target unit, coasting cleared and a turn pending.
    pub(crate) fn set_flingy_move_target(&mut self, unit: Slot, p: Point) {
        self.units[unit].flingy.set_move_target(p);
    }

    /// `flingy_set_facing_target`: write only if changed.
    pub(crate) fn set_facing_target(&mut self, unit: Slot, p: Point) {
        self.units[unit].flingy.facing_target = p;
    }

    /// The move-target clamp (`movement.md` 7.1): x to `left..=W - right - 1`, y to
    /// `top..=H - bottom - 33`.
    pub(crate) fn clamp_move_target(&self, unit: Slot, p: Point) -> Point {
        let [l, t, r, b] = units::BOUNDS[self.units[unit].unit_id.index()].map(i32::from);
        let (mw, mh) = self.map_size_i32();
        let x = i32::from(p.x).max(l).min(mw - r - 1);
        let y = i32::from(p.y).max(t).min(mh - b - 33);
        Point::new(x as i16, y as i16)
    }

    /// `stop_moving` (`movement.md` 7.1): the pathing flag
    /// (`unit_mark_pathing_stopped`), then `stop_flingy`, whose early
    /// return for a coasting unit skips only its own part; the clamp and timer always run.
    pub(crate) fn stop_moving(&mut self, unit: Slot) {
        self.wake_unit(unit);
        let u = &mut self.units[unit];
        if u.pathing_flags & pathing_flag::MOVING_TO_LEGAL != 0 {
            u.pathing_flags |= pathing_flag::STOP_REQUESTED;
        }
        let halt = integrate::stopping_distance(&u.flingy);
        let f = &mut u.flingy;
        if f.flags & fl::COASTING == 0 {
            f.flags &= !(fl::PATH_END_A | fl::QUEUED_ORDER_FOLLOWS | fl::PATH_END_B);
            f.move_target.pos = f.position;
            f.move_target.unit = Slot::NONE;
            f.next_waypoint = f.position;
            if f.flags & fl::MOVING != 0 && f.movement_type == 0 {
                let (vx, vy) = crate::geom::DIRECTION_VECTORS[usize::from(f.movement_direction)];
                let x = (f.exact_position.0 + (vx.wrapping_mul(halt) >> 8)) >> 8;
                let y = (f.exact_position.1 + (vy.wrapping_mul(halt) >> 8)) >> 8;
                f.move_target.pos = Point::new(x as i16, y as i16);
                f.next_waypoint = f.move_target.pos;
                if f.move_target.pos != f.position {
                    f.flags |= fl::COASTING;
                }
            }
        }
        let target = self.units[unit].flingy.move_target.pos;
        let clamped = self.clamp_move_target(unit, target);
        let u = &mut self.units[unit];
        if clamped != target {
            u.flingy.move_target.pos = clamped;
            u.flingy.next_waypoint = clamped;
        }
        u.move_target_update_timer.0 = 15;
    }

    /// `stop_moving_and_reset_target_waypoint`: pathing stopped, stop, store the
    /// result as move target and waypoint, facing target = move target.
    pub(crate) fn stop_moving_and_reset_target_waypoint(&mut self, unit: Slot) {
        self.stop_moving(unit);
        let f = &mut self.units[unit].flingy;
        f.facing_target = f.move_target.pos;
    }

    /// `unit_stop_movement_for_pathing`: speed 0, stop, move target = position,
    /// immovable, and the "player just ordered this" bit cleared.
    pub(crate) fn stop_movement_for_pathing(&mut self, unit: Slot) {
        self.units[unit].flingy.set_speed(0);
        self.stop_moving(unit);
        let pos = self.unit_pos(unit);
        self.update_move_target_position(unit, pos);
        let u = &mut self.units[unit];
        u.status_flags |= status::IMMOVABLE;
        u.order_flags &= !2;
    }
}
