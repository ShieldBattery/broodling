//! Walking a path and the states that recover from a blocked step (`movement.md` 4.3:
//! FollowPath, FixCollision, WaitFree, SlidePrep, SlideFree, ForceMoveFree, FixTerrain,
//! TerrainSlide, GetFree).
//!
//! FollowPath, FixCollision and SlideFree are functions of their own in the binary; the other
//! states are cases of `step_unit_movement`.

use super::{Next, Step, state};
use crate::flingy::flags as fl;
use crate::game::{Game, Inexact};
use crate::geom::{Point, xy_direction};
use crate::list::Slot;
use crate::path::collision::{Dodge, Mover, Response, held_back, rank, within_zero};
use crate::path::slide::{BlockerSlide, blocker_slide, terrain_slide};
use crate::path::step::Blocked;
use crate::unit::status;

impl Game {
    /// The unit tag of a slot (`kernel.md` 5.3), as paths store their dodge unit.
    pub(crate) fn unit_tag(&self, unit: Slot) -> u32 {
        let shift = crate::command::tag_shift(self.units.pool.capacity());
        (u32::from(self.units.pool.counter(unit)) << shift) | (unit.index() as u32 + 1)
    }

    /// The live unit a tag names, or [`Slot::NONE`].
    pub(crate) fn unit_from_tag(&self, tag: u32) -> Slot {
        let shift = crate::command::tag_shift(self.units.pool.capacity());
        let index = (tag & ((1 << shift) - 1)) as usize;
        if index == 0 || index > self.units.records.len() {
            return Slot::NONE;
        }
        let slot = Slot::new(index - 1);
        // `unit_from_unique_id`: not removed, and not in Die with order state 1.
        let u = &self.units[slot];
        let live = u.flingy.sprite.is_some() && !(u.order.0 == 0 && u.order_state == 1);
        if live && u32::from(self.units.pool.counter(slot)) == tag >> shift {
            slot
        } else {
            Slot::NONE
        }
    }

    /// The path's dodge unit and saved speed.
    fn store_dodge(&mut self, unit: Slot, dodge: Option<Slot>, speed: i32) {
        let tag = dodge.map(|d| self.unit_tag(d));
        if let Some(p) = self.units[unit].path {
            let r = self.paths.get_mut(p);
            if let Some(t) = tag {
                r.dodge_unit = t;
            }
            r.saved_speed = speed as u32;
        }
    }

    fn saved_speed(&self, unit: Slot) -> i32 {
        self.units[unit]
            .path
            .map_or(0, |p| self.paths.get(p).saved_speed as i32)
    }

    fn path_start_frame(&self, unit: Slot) -> u32 {
        self.units[unit]
            .path
            .map_or(0, |p| self.paths.get(p).start_frame)
    }

    /// A step with the given exact position instead of the computed one.
    fn with_exact(step: &Step, exact: (i32, i32)) -> Step {
        Step {
            exact,
            position: Point::new((exact.0 >> 8) as i16, (exact.1 >> 8) as i16),
            ..*step
        }
    }

    /// FollowPath (`step_unit_movement_follow_path`).
    #[inline(never)]
    pub(super) fn movement_follow_path(&mut self, unit: Slot) -> Next {
        // Inline the common path-movement-state + keeps-waypoint check so cruising units read
        // `units[unit]`, `sprites[s].pos` and `paths[p]` once instead of three times.
        let (pos, mut target, mut path_id, mut clearance, ground, has_terrain, keep_fast) = {
            let u = &self.units[unit];
            let s = u.flingy.sprite;
            let pos = if s.is_some() {
                self.sprites[s].pos
            } else {
                u.flingy.position
            };
            let target = u.flingy.move_target.pos;
            if pos == target || u.flingy.flags & fl::COASTING != 0 {
                self.units[unit].movement_state = state::AT_MOVE_TARGET;
                return Next::Continue;
            }
            let both = status::COLLISION | status::GROUND_UNIT;
            if u.status_flags & both == both {
                self.free_unit_path(unit);
                self.units[unit].movement_state = state::CHECK_ILLEGAL;
                return Next::Continue;
            }
            let Some(p) = u.path else {
                self.units[unit].movement_state = state::ANOTHER_PATH;
                return Next::Continue;
            };
            let r = self.paths.get(p);
            if r.flags & 1 != 0 {
                self.units[unit].movement_state = state::NEW_MOVE_TARGET;
                return Next::Continue;
            }
            let ground = u.status_flags & status::GROUND_UNIT != 0;
            let has_terrain = self.world.terrain().is_some();
            let n = r.next;
            let keep = has_terrain
                && (!ground || self.searcher.is_some())
                && pos != n
                && (n == target
                    || u.flingy.movement_type != 0
                    || (i32::from(pos.x) - i32::from(n.x) + 16) as u32 > 32
                    || (i32::from(pos.y) - i32::from(n.y) + 16) as u32 > 32);
            (pos, target, Some(p), u.clearance, ground, has_terrain, keep)
        };
        if keep_fast {
            #[cfg(debug_assertions)]
            {
                let terrain = self.world.terrain().expect("checked above");
                debug_assert!(crate::path::make::can_keep_waypoint(
                    terrain,
                    &self.paths,
                    &self.path_unit(unit),
                ));
            }
        } else {
            if !self.make_path(unit, self.pathing_exempt, false) {
                self.units[unit].movement_state = state::ANOTHER_PATH;
                return Next::Continue;
            }
            let u = &self.units[unit];
            target = u.flingy.move_target.pos;
            path_id = u.path;
            clearance = u.clearance;
        }
        let f = &mut self.units[unit].flingy;
        #[cfg(debug_assertions)]
        let snap_before = f.next_speed;
        let mut step = f.calculate_step();
        #[cfg(debug_assertions)]
        debug_assert_eq!(self.units[unit].flingy.next_speed, snap_before);
        let blocker = if !ground || step.position == pos {
            debug_assert!(self.blocking_unit(unit, &step).is_none());
            None
        } else {
            self.blocking_unit(unit, &step)
        };
        debug_assert_eq!(clearance, self.units[unit].clearance);
        let terrain = if ground
            && has_terrain
            && crate::path::step::rect_contains(clearance, step.position)
        {
            debug_assert!(!self.step_hits_terrain(unit, &step));
            false
        } else {
            self.step_hits_terrain(unit, &step)
        };
        if (blocker.is_some() || terrain)
            && let Some(next) = self.follow_path_blocked(unit, blocker, terrain, &mut step)
        {
            return next;
        }
        if pos != step.position {
            let u = &mut self.units[unit];
            let c = u.pathing_collision_counter;
            if c != 0 {
                u.pathing_collision_counter = if c > 2 { 2 } else { c - 1 };
            }
            self.apply_step(unit, &step);
        } else if self.units[unit].flingy.position == pos {
            // Stationary step (e.g. non-Move frame of an iscript mover): sprite position is
            // already `pos`, finder does not shift, and `step.position != target` unless
            // `make_path` moved `target` onto `pos`.
            #[cfg(debug_assertions)]
            let before_flingy = self.units[unit].flingy;
            let f = &mut self.units[unit].flingy;
            f.movement_direction = f.new_direction;
            f.flags = step.flags;
            f.next_speed = f.current_speed;
            f.exact_position = step.exact;
            if f.flags & (fl::MOVING | fl::TURN_PENDING) != fl::MOVING {
                f.step_turning();
            }
            #[cfg(debug_assertions)]
            {
                let mut check = before_flingy;
                check.movement_direction = check.new_direction;
                check.flags = step.flags;
                check.next_speed = check.current_speed;
                check.position = step.position;
                check.exact_position = step.exact;
                check.step_turning();
                debug_assert_eq!(
                    *f, check,
                    "stationary FollowPath commit differs from apply_step"
                );
            }
            let (sprite, facing) = (f.sprite, f.facing);
            if sprite.is_some() {
                debug_assert_eq!(self.sprites[sprite].pos, pos);
                self.sprite_set_facing_direction(sprite, facing);
            }
            if step.end_walk | step.start_walk {
                self.walk_animation(unit, &step);
            }
        } else {
            self.apply_step(unit, &step);
        }
        if step.start_walk | step.end_walk {
            let u = &self.units[unit];
            target = u.flingy.move_target.pos;
            path_id = u.path;
        }
        debug_assert_eq!(target, self.units[unit].flingy.move_target.pos);
        debug_assert_eq!(path_id, self.units[unit].path);
        let at_target = step.position == target;
        debug_assert_eq!(at_target, self.at_move_target(unit));
        if at_target {
            self.units[unit].movement_state = state::AT_MOVE_TARGET;
        } else if let Some(p) = path_id {
            let r = self.paths.get_mut(p);
            if r.delay == 0 {
                r.delay = 30;
                self.units[unit].movement_state = state::SCOUT_PATH;
            } else {
                r.delay -= 1;
            }
        }
        Next::Done
    }

    /// Cold recovery when a `FollowPath` step hits a unit or terrain: tries half and quarter
    /// steps around a unit blocker, or transitions to `FixCollision` / `FixTerrain`.
    #[cold]
    #[inline(never)]
    fn follow_path_blocked(
        &mut self,
        unit: Slot,
        blocker: Option<Slot>,
        terrain: bool,
        step: &mut Step,
    ) -> Option<Next> {
        let f = &self.units[unit].flingy;
        let snap = if f.movement_type == 0 {
            f.current_speed
        } else {
            f.next_speed
        };
        if let Some(b) = blocker {
            let mut fix = terrain
                || (f.velocity.0 < 0x20 && f.velocity.1 < 0x20)
                || step.speed_used != f.current_speed;
            if !fix {
                let (e, v) = (f.exact_position, f.velocity);
                let half = Self::with_exact(step, (e.0 + v.0 / 2, e.1 + v.1 / 2));
                if self.blocking_unit(unit, &half).is_some() {
                    let quarter = Self::with_exact(step, (e.0 + v.0 / 4, e.1 + v.1 / 4));
                    if self.blocking_unit(unit, &quarter).is_some() {
                        fix = true;
                    } else {
                        *step = quarter;
                    }
                } else {
                    *step = half;
                }
            }
            if fix {
                self.store_dodge(unit, Some(b), snap);
                self.units[unit].movement_state = state::FIX_COLLISION;
                return Some(Next::Continue);
            }
        } else if terrain {
            self.store_dodge(unit, None, snap);
            self.units[unit].movement_state = state::FIX_TERRAIN;
            return Some(Next::Continue);
        }
        None
    }

    fn bump_collision_counter(&mut self, unit: Slot) {
        let u = &mut self.units[unit];
        u.pathing_collision_counter = u.pathing_collision_counter.saturating_add(1);
    }

    /// FixCollision (`step_unit_movement_fix_collision`; pathfinding.md 1.11).
    #[inline(never)]
    pub(super) fn movement_fix_collision(&mut self, unit: Slot) -> Next {
        if self.path_movement_state(unit, false) {
            return Next::Continue;
        }
        self.bump_collision_counter(unit);
        let b = self.units[unit].path.map_or(Slot::NONE, |p| {
            self.unit_from_tag(self.paths.get(p).dodge_unit)
        });
        let usable = b.is_some()
            && !self.sprite_hidden(b)
            && self.units[b].pathing_flags & 1 != 0
            && self.units[b].status_flags & status::NO_COLLIDE == 0
            && b != unit
            && self.blocks_movement(b, unit);
        if !usable {
            self.units[unit].movement_state = state::FOLLOW_PATH;
            return Next::Done;
        }
        let ext = super::pathing::extents_of(self.units[unit].unit_id);
        let pos = self.unit_pos(unit);
        let mbox = ext.box_at(pos);
        let target = self.units[unit].flingy.move_target.unit;
        let touches = target.is_some() && {
            let parent = if crate::collision::is_subunit_type(self.units[unit].unit_id) {
                self.units[unit].subunit
            } else {
                unit
            };
            within_zero(self.unit_box(parent), self.unit_box(target))
        };
        let f = &self.units[unit].flingy;
        let m = Mover {
            position: pos,
            collision_box: mbox,
            extents: ext,
            move_target: f.move_target.pos,
            next_waypoint: f.next_waypoint,
            has_target_unit: target.is_some(),
            touches_target_unit: touches,
        };
        let bu = &self.units[b];
        let d = Dodge {
            collision_box: self.unit_box(b),
            position: self.unit_pos(b),
            extents: super::pathing::extents_of(bu.unit_id),
            move_target: bu.flingy.move_target.pos,
            collision_counter: bu.pathing_collision_counter,
            moving: bu.flingy.flags & fl::MOVING != 0,
            movement_direction: bu.flingy.movement_direction,
            movement_state: bu.movement_state,
            at_move_target: self.at_move_target(b),
        };
        let response = rank(&m, &d, || self.slide_around(unit, b));
        if held_back(response, self.frame, self.path_start_frame(unit)) {
            self.stall_walk(unit);
            return Next::Done;
        }
        let u = &mut self.units[unit];
        match response {
            Response::Stop => {
                self.stop_movement_for_pathing(unit);
                self.units[unit].status_flags &= !status::IMMOVABLE;
                self.units[unit].movement_state = state::AT_MOVE_TARGET;
            }
            Response::StopImmovable => {
                self.stop_movement_for_pathing(unit);
                self.units[unit].movement_state = state::AT_MOVE_TARGET;
            }
            Response::Repath => u.movement_state = state::REPATH,
            Response::RepathMovers => u.movement_state = state::REPATH_MOVERS,
            Response::TurnAndStart => {
                u.movement_state = state::TURN_AND_START;
                u.flingy.set_speed(0);
            }
            Response::WaitFree => u.movement_state = state::WAIT_FREE,
            Response::SlidePrep(dir) => {
                if let Some(p) = u.path {
                    self.paths.get_mut(p).slide_direction = dir;
                }
                self.units[unit].movement_state = state::SLIDE_PREP;
            }
        }
        Next::Done
    }

    /// WaitFree.
    #[inline(never)]
    pub(super) fn movement_wait_free(&mut self, unit: Slot) -> Next {
        self.bump_collision_counter(unit);
        if self.path_movement_state(unit, true) {
            return Next::Continue;
        }
        let speed = self.saved_speed(unit);
        self.units[unit].flingy.set_speed(speed);
        let step = self.calculate_step(unit);
        if self.colliding_unit(unit, &step).is_some() {
            self.stall_walk(unit);
            self.units[unit].flingy.set_speed(0);
            if !self.facing_waypoint(unit) {
                self.turn_after_step(unit);
            }
            if self.units[unit].pathing_collision_counter >= 25 {
                let r = self.rng.draw();
                self.units[unit].movement_state = if r < 0x3fff {
                    state::FORCE_MOVE_FREE
                } else {
                    state::REPATH_MOVERS
                };
            }
        } else if self.step_hits_terrain(unit, &step) {
            self.units[unit].movement_state = state::REPATH;
        } else {
            self.apply_step(unit, &step);
            self.units[unit].movement_state = state::FOLLOW_PATH;
        }
        Next::Done
    }

    /// The heading update after a computed but uncommitted step.
    fn turn_after_step(&mut self, unit: Slot) {
        let f = &mut self.units[unit].flingy;
        f.movement_direction = f.new_direction;
        f.step_turning();
        let (sprite, facing) = (f.sprite, f.facing);
        if sprite.is_some() {
            self.sprite_set_facing_direction(sprite, facing);
        }
    }

    /// `slide_free_direction_for_blocking_unit`: the direction to slide around
    /// `b`, `None` for -1.
    fn slide_around(&mut self, unit: Slot, b: Slot) -> Option<u8> {
        let ext = super::pathing::extents_of(self.units[unit].unit_id);
        let pos = self.unit_pos(unit);
        let f = &self.units[unit].flingy;
        let slide = BlockerSlide {
            blocker_hidden: self.sprite_hidden(b),
            movement_direction: f.new_direction,
            position: pos,
            next_waypoint: f.next_waypoint,
            blocker: self.unit_box(b),
            mover: ext.box_at(pos),
            extents: ext,
        };
        blocker_slide(&slide, |p| self.point_blocked(unit, p) == Blocked::Free)
    }

    /// GetFree (state 0x1E), unreachable in the game (`movement.md` 4.2). Blocked, it stalls and
    /// turns toward the waypoint; once facing it, the path is freed and a slide direction around
    /// the blocker chosen: none goes to RepathMovers, one to SlidePrep.
    pub(super) fn movement_get_free(&mut self, unit: Slot) -> Next {
        self.bump_collision_counter(unit);
        if self.path_movement_state(unit, true) {
            return Next::Continue;
        }
        let speed = self.saved_speed(unit);
        self.units[unit].flingy.set_speed(speed);
        let step = self.calculate_step(unit);
        let Some(b) = self.colliding_unit(unit, &step) else {
            if self.step_hits_terrain(unit, &step) {
                self.units[unit].movement_state = state::REPATH;
            } else {
                self.apply_step(unit, &step);
                self.units[unit].movement_state = state::FOLLOW_PATH;
            }
            return Next::Done;
        };
        self.stall_walk(unit);
        if !self.facing_waypoint(unit) {
            self.turn_after_step(unit);
            return Next::Done;
        }
        self.free_unit_path(unit);
        if self.slide_around(unit, b).is_none() {
            self.units[unit].movement_state = state::REPATH_MOVERS;
            return Next::Done;
        }
        // The game then stores the dodge unit and the direction through the unit's path, which
        // freeing the path has just cleared, so the engine cannot know the outcome.
        self.mark_inexact(Inexact::NullContext("GetFree with the path just freed"));
        self.units[unit].movement_state = state::SLIDE_PREP;
        Next::Done
    }

    /// SlidePrep (state 0x1F): halve a fast slide speed, cap a medium one at 0x100, then set the
    /// speed and the movement direction as the velocity direction with the velocity always
    /// recomputed.
    pub(super) fn movement_slide_prep(&mut self, unit: Slot) -> Next {
        if self.path_movement_state(unit, true) {
            return Next::Continue;
        }
        let mut speed = self.saved_speed(unit);
        if self.units[unit].flingy.movement_type == 0 {
            if speed >= 0x200 {
                speed /= 2;
            } else if speed > 0x100 {
                speed = 0x100;
            }
            if let Some(p) = self.units[unit].path {
                self.paths.get_mut(p).saved_speed = speed as u32;
            }
        }
        let f = &mut self.units[unit].flingy;
        let d = f.movement_direction;
        f.set_speed_and_direction(speed, d);
        self.units[unit].movement_state = state::SLIDE_FREE;
        Next::Continue
    }

    /// SlideFree: slide one pixel at a time until the blocker changes.
    #[inline(never)]
    pub(super) fn movement_slide_free(&mut self, unit: Slot) -> Next {
        self.bump_collision_counter(unit);
        if self.path_movement_state(unit, true) {
            return Next::Continue;
        }
        let slide = self.units[unit]
            .path
            .map_or(0, |p| self.paths.get(p).slide_direction);
        let f = &mut self.units[unit].flingy;
        f.flags |= fl::TURN_PENDING;
        f.set_target_direction(slide);
        f.movement_direction = f.new_direction;
        f.step_turning();
        // The turn re-faces the sprite at once, and each applied chunk again.
        let (sprite, facing) = (f.sprite, f.facing);
        if sprite.is_some() {
            self.sprite_set_facing_direction(sprite, facing);
        }
        let f = &mut self.units[unit].flingy;
        if f.movement_type == 2 {
            f.current_speed = f.top_speed as i32;
        } else {
            f.step_speed();
        }
        let original_speed = f.current_speed;
        let original_direction = f.movement_direction;
        let dodge = self.units[unit].path.map_or(Slot::NONE, |p| {
            self.unit_from_tag(self.paths.get(p).dodge_unit)
        });
        let mut next_blocker = None;
        let mut force = false;
        let mut speed = original_speed;
        while speed > 0 {
            let f = &mut self.units[unit].flingy;
            f.flags &= !fl::TURN_PENDING;
            f.set_new_direction(slide);
            f.set_speed(speed.min(0x100));
            let step = self.move_only(unit);
            if self.colliding_unit(unit, &step).is_some() || self.step_hits_terrain(unit, &step) {
                force = true;
                break;
            }
            self.apply_step(unit, &step);
            let f = &mut self.units[unit].flingy;
            f.movement_direction = original_direction;
            f.update_target_direction();
            f.set_speed(original_speed);
            let step = self.move_only(unit);
            next_blocker = self.colliding_unit(unit, &step);
            if next_blocker != dodge.get() {
                break;
            }
            speed -= 0x100;
        }
        // The velocity is always recomputed here: it may still be stale from the iscript mover's
        // speed write above.
        let f = &mut self.units[unit].flingy;
        f.set_speed_and_direction(original_speed, original_direction);
        f.movement_direction = original_direction;
        if force {
            self.units[unit].movement_state = state::FORCE_MOVE_FREE;
            return Next::Done;
        }
        if next_blocker.is_none() {
            self.units[unit].flingy.flags |= fl::TURN_PENDING;
            let young = self.frame.wrapping_sub(self.path_start_frame(unit)) < 150;
            self.units[unit].movement_state = if young {
                state::FOLLOW_PATH
            } else {
                state::TURN_AND_START
            };
        }
        Next::Done
    }

    /// The start/end and position parts of a step with the direction and speed as they are.
    fn move_only(&mut self, unit: Slot) -> Step {
        let f = &mut self.units[unit].flingy;
        let saved = f.flags;
        let (start_walk, end_walk) = f.step_start_end();
        let (position, exact, speed_used) = f.step_position();
        let flags = f.flags;
        f.flags = saved;
        Step {
            flags,
            start_walk,
            end_walk,
            speed_used,
            position,
            exact,
        }
    }

    /// ForceMoveFree.
    pub(super) fn movement_force_move_free(&mut self, unit: Slot) -> Next {
        self.bump_collision_counter(unit);
        if self.at_move_target(unit) || self.units[unit].flingy.flags & fl::COASTING != 0 {
            self.units[unit].movement_state = state::AT_MOVE_TARGET;
            return Next::Done;
        }
        self.units[unit].flingy.set_speed(0);
        self.free_unit_path(unit);
        self.units[unit].movement_state = state::TURN_AND_START;
        Next::Continue
    }

    /// FixTerrain: retest, else pick a slide direction along the terrain.
    #[inline(never)]
    pub(super) fn movement_fix_terrain(&mut self, unit: Slot) -> Next {
        self.bump_collision_counter(unit);
        if self.path_movement_state(unit, true) {
            return Next::Continue;
        }
        let speed = self.saved_speed(unit);
        self.units[unit].flingy.set_speed(speed);
        let step = self.calculate_step(unit);
        let blocked =
            self.step_hits_terrain(unit, &step) || self.colliding_unit(unit, &step).is_some();
        if !blocked {
            self.apply_step(unit, &step);
            self.units[unit].flingy.flags |= fl::TURN_PENDING;
            self.units[unit].movement_state = state::FOLLOW_PATH;
            return Next::Done;
        }
        self.stall_walk(unit);
        if !self.facing_waypoint(unit) {
            self.turn_after_step(unit);
            return Next::Done;
        }
        let pos = self.unit_pos(unit);
        let d = (
            step.position.x.wrapping_sub(pos.x),
            step.position.y.wrapping_sub(pos.y),
        );
        let dir = self.units[unit].flingy.new_direction;
        let slide = terrain_slide(dir, d, || self.step_blocked_by_terrain(unit, (d.0, 0)));
        if let Some(p) = self.units[unit].path {
            self.paths.get_mut(p).slide_direction = slide.unwrap_or(0xff);
        }
        self.units[unit].movement_state = state::TERRAIN_SLIDE;
        Next::Done
    }

    /// TerrainSlide.
    #[inline(never)]
    pub(super) fn movement_terrain_slide(&mut self, unit: Slot) -> Next {
        self.bump_collision_counter(unit);
        if self.path_movement_state(unit, true) {
            return Next::Continue;
        }
        let slide = self.units[unit]
            .path
            .map_or(0xff, |p| self.paths.get(p).slide_direction);
        let f = &mut self.units[unit].flingy;
        f.flags &= !fl::TURN_PENDING;
        let original = f.movement_direction;
        f.set_new_direction(slide);
        f.step_speed();
        let step = self.move_only(unit);
        let f = &mut self.units[unit].flingy;
        f.flags |= fl::TURN_PENDING;
        f.movement_direction = original;
        f.set_target_direction(slide);
        if self.colliding_unit(unit, &step).is_some() || self.step_hits_terrain(unit, &step) {
            self.units[unit].movement_state = state::FORCE_MOVE_FREE;
            return Next::Done;
        }
        self.apply_step(unit, &step);
        let saved_next = self.units[unit].flingy.next_speed;
        let speed = self.saved_speed(unit);
        let pos = self.unit_pos(unit);
        let w = self.units[unit].flingy.next_waypoint;
        let toward = xy_direction(
            i32::from(w.x) - i32::from(pos.x),
            i32::from(w.y) - i32::from(pos.y),
        );
        let f = &mut self.units[unit].flingy;
        f.set_speed(speed);
        f.set_new_direction(toward);
        f.step_speed();
        let step = self.move_only(unit);
        self.units[unit].flingy.set_speed(saved_next);
        if !self.step_hits_terrain(unit, &step) {
            self.units[unit].flingy.flags |= fl::TURN_PENDING;
            self.units[unit].movement_state = state::FOLLOW_PATH;
        }
        Next::Done
    }
}
