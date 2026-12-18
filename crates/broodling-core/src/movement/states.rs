//! The movement states that do not walk a path (`movement.md` 4.2, 4.3): classification, rest,
//! the legal-position states, turrets and the path (re)building states.

use super::{Next, TURRET_SNAP, pathing_flag, state};
use crate::finder::Rect;
use crate::flingy::flags as fl;
use crate::game::Game;
use crate::geom::xy_direction;
use crate::list::Slot;
use crate::sprite::sprite_flags;
use crate::unit::status;

impl Game {
    /// Init (`movement.md` 4.3).
    #[inline(never)]
    pub(super) fn movement_init(&mut self, unit: Slot) -> Next {
        use state::*;
        let sprite = self.units[unit].flingy.sprite;
        let elevation = if sprite.is_some() {
            self.sprites[sprite].elevation
        } else {
            broodling_rules::generated::units::ELEVATION_LEVEL[self.units[unit].unit_id.index()]
        };
        let u = &mut self.units[unit];
        u.clearance = Rect::new(0, 0, 0, 0);
        u.pathing_flags = (u8::from(elevation < 12) | (u.pathing_flags & 0xfe)) & 0xfd;
        let flags = u.status_flags;
        let subunit = crate::collision::is_subunit_type(u.unit_id);
        let dead = sprite.is_none() || (u.order.0 == 0 && u.order_state == 1);
        let ground = u.pathing_flags & pathing_flag::GROUND != 0;
        let next = if !subunit && flags & status::NO_BREAK != 0 {
            INIT_SEQ
        } else if dead {
            LUMP
        } else if flags & status::IN_BUNKER != 0 {
            BUNKER
        } else if self.sprites[sprite].flags & sprite_flags::HIDDEN != 0 {
            let moving = self.units[unit].flingy.flags & fl::MOVING != 0;
            if moving || !self.at_move_target(unit) {
                self.stop_movement_for_pathing(unit);
                let step = self.calculate_step(unit);
                self.apply_step(unit, &step);
            }
            HIDDEN
        } else if flags & status::BURROWED != 0 {
            LUMP
        } else if flags & status::CAN_MOVE != 0 {
            if ground { AT_REST } else { FLYER }
        } else if flags & status::CAN_TURN != 0 {
            if subunit { TURRET } else { BLDG_TURRET }
        } else if ground
            && (self.units[unit].flingy.flags & fl::MOVING != 0 || !self.at_move_target(unit))
        {
            LUMP_WANNABE
        } else {
            LUMP
        };
        self.units[unit].movement_state = next;
        Next::Continue
    }

    /// InitSeq: wait out the iscript no-break section.
    pub(super) fn movement_init_seq(&mut self, unit: Slot) -> Next {
        if self.units[unit].status_flags & status::NO_BREAK != 0 {
            return Next::Done;
        }
        self.units[unit].movement_state = state::INIT;
        Next::Continue
    }

    /// Turret, Bunker and BldgTurret: turn only. Only Turret sets its move target (`set_target`);
    /// only BldgTurret keeps the reveal flag (`clear_reveal` false).
    pub(super) fn movement_turret(
        &mut self,
        unit: Slot,
        set_target: bool,
        clear_reveal: bool,
    ) -> Next {
        if clear_reveal {
            self.reveal_flag = false;
        }
        if self.turret_settled(unit, set_target) {
            // Every write below would store the value already there: only the re-face is left,
            // which a snapping Turret does not reach.
            if !(set_target && self.units[unit].status_flags & TURRET_SNAP != 0) {
                self.reface(unit);
            }
            return Next::Done;
        }
        if set_target {
            let pos = self.unit_pos(unit);
            self.update_move_target_position(unit, pos);
            let f = &mut self.units[unit].flingy;
            let diff = f.target_direction.wrapping_sub(f.facing) as i8;
            if (diff as u8).wrapping_add(10) <= 20 {
                f.flags &= !fl::TURN_PENDING;
            }
            if self.units[unit].status_flags & TURRET_SNAP != 0 {
                self.units[unit].flingy.step_start_end();
                return Next::Done;
            }
        }
        let f = &mut self.units[unit].flingy;
        f.update_target_direction();
        f.step_start_end();
        f.movement_direction = f.new_direction;
        f.step_turning();
        let (sprite, facing) = (f.sprite, f.facing);
        if sprite.is_some() {
            self.sprite_set_facing_direction(sprite, facing);
        }
        Next::Done
    }

    /// A settled turret ([`Flingy::is_settled`](crate::flingy::Flingy::is_settled)), whose
    /// sprite is where its flingy is when it sets its move target to the sprite's position.
    fn turret_settled(&self, unit: Slot, set_target: bool) -> bool {
        let f = &self.units[unit].flingy;
        let settled = f.is_settled() && (!set_target || self.unit_pos(unit) == f.position);
        #[cfg(debug_assertions)]
        if settled {
            let mut g = *f;
            g.update_target_direction();
            g.step_start_end();
            g.movement_direction = g.new_direction;
            g.step_turning();
            debug_assert_eq!(&g, f, "a settled turret's turn changed it");
        }
        settled
    }

    /// AtRest.
    #[inline(never)]
    pub(super) fn movement_at_rest(&mut self, unit: Slot) -> Next {
        let at = self.at_move_target(unit);
        let pos = self.unit_pos(unit);
        let u = &mut self.units[unit];
        if !at {
            if u.pathing_collision_counter > 2 {
                u.pathing_collision_counter = 2;
            } else {
                u.pathing_collision_counter = u.pathing_collision_counter.saturating_sub(1);
            }
        } else {
            u.pathing_collision_counter = 0;
        }
        let f = &u.flingy;
        let mut step_taken = f.flags & fl::COASTING != 0;
        if !step_taken && at {
            if f.flags & fl::MOVING != 0 {
                step_taken = true;
            } else if f.facing_target != f.position {
                let ft = f.facing_target;
                let dir = xy_direction(
                    i32::from(ft.x) - i32::from(pos.x),
                    i32::from(ft.y) - i32::from(pos.y),
                );
                step_taken = f.facing != dir || f.movement_direction != dir;
            }
        }
        if step_taken {
            let step = self.calculate_step(unit);
            self.try_apply_step(unit, &step);
        }
        if self.ground_collision(unit) {
            self.units[unit].movement_state = state::CHECK_ILLEGAL;
            return Next::Done;
        }
        if !self.at_move_target(unit) && self.units[unit].flingy.flags & fl::COASTING == 0 {
            self.units[unit].movement_state = state::START_PATH;
            return Next::Continue;
        }
        if !step_taken {
            self.units[unit].flingy.set_speed(0);
            let pos = self.unit_pos(unit);
            self.set_facing_target(unit, pos);
            self.units[unit].movement_state = state::DORMANT;
        }
        Next::Done
    }

    /// Dormant: wake on collision, a new move target or a new facing target.
    pub(super) fn movement_dormant(&mut self, unit: Slot) -> Next {
        if self.dormant_wakes(unit) {
            self.units[unit].movement_state = state::AT_REST;
            return Next::Continue;
        }
        Next::Done
    }

    /// Dormant's three wake conditions: collision on a ground unit, off the move target, or a
    /// facing target that is not the position.
    #[inline(always)]
    pub(super) fn dormant_wakes(&self, unit: Slot) -> bool {
        let f = &self.units[unit].flingy;
        self.ground_collision(unit) || !self.at_move_target(unit) || f.facing_target != f.position
    }

    /// AtMoveTarget.
    pub(super) fn movement_at_move_target(&mut self, unit: Slot) -> Next {
        self.free_unit_path(unit);
        let u = &mut self.units[unit];
        u.flingy.next_waypoint = u.flingy.move_target.pos;
        u.movement_state =
            if u.status_flags & status::GROUND_UNIT == 0 || u.flingy.flags & fl::COASTING != 0 {
                state::AT_REST
            } else {
                state::CHECK_ILLEGAL
            };
        Next::Continue
    }

    /// CheckIllegal.
    #[inline(never)]
    pub(super) fn movement_check_illegal(&mut self, unit: Slot) -> Next {
        self.units[unit].status_flags &= !status::COLLISION;
        if self.move_to_legal_position(unit) {
            let u = &mut self.units[unit];
            u.pathing_flags |= pathing_flag::MOVING_TO_LEGAL;
            u.movement_state = state::MOVE_TO_LEGAL;
            return Next::Done;
        }
        self.units[unit].pathing_flags &=
            !(pathing_flag::MOVING_TO_LEGAL | pathing_flag::STOP_REQUESTED);
        let coasting = self.units[unit].flingy.flags & fl::COASTING != 0;
        self.units[unit].movement_state = if self.at_move_target(unit) || coasting {
            state::AT_REST
        } else {
            state::ANOTHER_PATH
        };
        Next::Continue
    }

    /// MoveToLegal: walk the one-step path out (`step_unit_movement`, state 0x0D).
    #[inline(never)]
    pub(super) fn movement_move_to_legal(&mut self, unit: Slot) -> Next {
        let Some(path) = self.units[unit].path else {
            self.units[unit].movement_state = state::CHECK_ILLEGAL;
            return Next::Continue;
        };
        if self.units[unit].pathing_flags & pathing_flag::STOP_REQUESTED != 0 {
            let u = &mut self.units[unit];
            u.pathing_flags &= !pathing_flag::STOP_REQUESTED;
            u.status_flags |= status::COLLISION;
            self.free_unit_path(unit);
            self.units[unit].movement_state = state::AT_REST;
            return Next::Continue;
        }
        let r = *self.paths.get(path);
        let f = &mut self.units[unit].flingy;
        if r.flags & 1 != 0 || r.next != f.next_waypoint {
            f.next_waypoint = r.next;
        }
        if self.move_to_legal_step(unit) {
            self.free_unit_path(unit);
            self.mark_overlapping_units(unit);
            let u = &mut self.units[unit];
            u.status_flags |= status::COLLISION;
            u.movement_state = state::CHECK_ILLEGAL;
        }
        Next::Done
    }

    /// MoveToLegal's step (`unit_try_apply_path_movement_step`): true when the walk
    /// is over, that is when the path's waypoint may not be kept
    /// (`unit_can_keep_current_path_waypoint`, which also ends it early once the unit is within
    /// 16 pixels and turning), or when the step would leave the map while facing the waypoint.
    fn move_to_legal_step(&mut self, unit: Slot) -> bool {
        let pos = self.unit_pos(unit);
        let Some(terrain) = self.world.terrain_arc() else {
            self.mark_inexact(crate::game::Inexact::Unsupported(
                "pathing on a game with no map",
            ));
            return true;
        };
        if !crate::path::make::can_keep_waypoint(&terrain, &self.paths, &self.path_unit(unit)) {
            return true;
        }
        let step = self.calculate_step(unit);
        let [l, t, r, b] = super::pathing::extents_of(self.units[unit].unit_id).as_array();
        let (mw, mh) = self.map_size_i32();
        let (x, y) = (i32::from(step.position.x), i32::from(step.position.y));
        let inside = x - i32::from(l) >= 0
            && x + i32::from(r) < mw
            && y - i32::from(t) >= 0
            && y + i32::from(b) < mh;
        if inside {
            self.apply_step(unit, &step);
            return false;
        }
        let w = self.units[unit].flingy.next_waypoint;
        let dir = xy_direction(
            i32::from(w.x) - i32::from(pos.x),
            i32::from(w.y) - i32::from(pos.y),
        );
        if self.units[unit].flingy.movement_direction == dir {
            return true;
        }
        // `flingy_commit_turn`: the turn, then the sprite refaced.
        let f = &mut self.units[unit].flingy;
        f.calculate_step();
        f.movement_direction = f.new_direction;
        f.step_turning();
        self.reface(unit);
        false
    }

    /// LumpWannabe.
    pub(super) fn movement_lump_wannabe(&mut self, unit: Slot) -> Next {
        if self.at_move_target(unit) && self.units[unit].flingy.flags & fl::MOVING == 0 {
            self.units[unit].movement_state = state::LUMP;
            return Next::Continue;
        }
        let step = self.calculate_step(unit);
        self.try_apply_step(unit, &step);
        Next::Done
    }

    /// FailedPath.
    pub(super) fn movement_failed_path(&mut self, unit: Slot) -> Next {
        self.units[unit].pathing_collision_counter = 10;
        self.stall_walk(unit);
        self.units[unit].movement_state = state::RETRY_PATH;
        Next::Done
    }

    /// `update_unit_pathing_collision`: a moving unit stuck for more than 2 visits stops its walk.
    /// WalkingToIdle is forced (`unit_set_iscript_animation(unit, 0xC, 1)`), so it plays even on
    /// a sprite carrying the no-break flag.
    pub(super) fn stall_walk(&mut self, unit: Slot) {
        let u = &self.units[unit];
        if u.flingy.flags & fl::MOVING == 0
            || u.pathing_collision_counter <= 2
            || u.status_flags & (status::ORDER_NOT_INTERRUPTIBLE | status::NO_BREAK) != 0
        {
            return;
        }
        self.units[unit].flingy.flags &= !fl::MOVING;
        self.unit_set_animation(
            unit,
            broodling_rules::iscript::Animation::WalkingToIdle,
            true,
        );
    }

    /// RetryPath.
    #[inline(never)]
    pub(super) fn movement_retry_path(&mut self, unit: Slot) -> Next {
        if self.path_movement_state(unit, false) {
            return Next::Continue;
        }
        let u = &mut self.units[unit];
        if u.pathing_collision_counter < 20 {
            u.pathing_collision_counter += 1;
            return Next::Done;
        }
        if self.make_path(unit, self.pathing_exempt, false) {
            self.units[unit].movement_state = state::FOLLOW_PATH;
            return Next::Continue;
        }
        self.stop_movement_for_pathing(unit);
        self.units[unit].movement_state = state::AT_MOVE_TARGET;
        Next::Done
    }

    /// StartPath, with the reaction delay for an iscript mover a player just ordered.
    #[inline(never)]
    pub(super) fn movement_start_path(&mut self, unit: Slot) -> Next {
        if !self.make_path(unit, self.pathing_exempt, false) {
            self.units[unit].movement_state = state::FAILED_PATH;
            return Next::Done;
        }
        let u = &mut self.units[unit];
        let mut next = state::FOLLOW_PATH;
        if u.order_flags & 2 != 0 {
            u.order_flags &= !2;
            if u.flingy.movement_type == 2 {
                let delay = self.rng.draw_range(0, 2) as u8;
                if let Some(p) = self.units[unit].path {
                    self.paths.get_mut(p).delay = delay;
                }
                next = state::UI_ORDER_DELAY;
            }
        }
        self.units[unit].movement_state = next;
        Next::Continue
    }

    /// UIOrderDelay.
    pub(super) fn movement_ui_order_delay(&mut self, unit: Slot) -> Next {
        if self.path_movement_state(unit, true) {
            return Next::Continue;
        }
        let Some(p) = self.units[unit].path else {
            return Next::Done;
        };
        let r = self.paths.get_mut(p);
        if r.delay == 0 {
            self.units[unit].movement_state = state::FOLLOW_PATH;
            return Next::Continue;
        }
        r.delay -= 1;
        Next::Done
    }

    /// TurnAndStart (`step_unit_movement`, state 0x13): the old path's dodge unit
    /// goes into the global exempt unit, which survives when the unit is already at its target
    /// and is cleared only once a path is made.
    #[inline(never)]
    pub(super) fn movement_turn_and_start(&mut self, unit: Slot) -> Next {
        let mut exempt = self.pathing_exempt;
        if let Some(p) = self.units[unit].path {
            exempt = self.unit_from_tag(self.paths.get(p).dodge_unit);
            self.free_unit_path(unit);
            self.pathing_exempt = exempt;
        }
        if self.at_move_target(unit) || self.units[unit].flingy.flags & fl::COASTING != 0 {
            self.units[unit].movement_state = state::AT_MOVE_TARGET;
            return Next::Continue;
        }
        self.pathing_exempt = Slot::NONE;
        if self.make_path(unit, exempt, false) {
            self.units[unit].movement_state = state::FACE_TARGET;
            Next::Done
        } else {
            self.units[unit].movement_state = state::FAILED_PATH;
            Next::Continue
        }
    }

    /// Whether the unit's movement direction points at its next waypoint.
    pub(super) fn facing_waypoint(&self, unit: Slot) -> bool {
        let pos = self.unit_pos(unit);
        let w = self.units[unit].flingy.next_waypoint;
        let dir = xy_direction(
            i32::from(w.x) - i32::from(pos.x),
            i32::from(w.y) - i32::from(pos.y),
        );
        self.units[unit].flingy.movement_direction == dir
    }

    /// Turn in place toward the waypoint without moving (`update_unit_movement_values` and the
    /// heading update).
    pub(super) fn turn_in_place(&mut self, unit: Slot) {
        let f = &mut self.units[unit].flingy;
        f.calculate_step();
        f.movement_direction = f.new_direction;
        f.step_turning();
        let (sprite, facing) = (f.sprite, f.facing);
        if sprite.is_some() {
            self.sprite_set_facing_direction(sprite, facing);
        }
    }

    /// FaceTarget.
    pub(super) fn movement_face_target(&mut self, unit: Slot) -> Next {
        if self.path_movement_state(unit, true) {
            return Next::Continue;
        }
        if self.at_move_target(unit) || self.units[unit].flingy.flags & fl::COASTING != 0 {
            self.units[unit].movement_state = state::AT_MOVE_TARGET;
            return Next::Continue;
        }
        if self.facing_waypoint(unit) {
            let changed = self.units[unit]
                .path
                .is_some_and(|p| self.paths.get(p).flags & 1 != 0);
            self.units[unit].movement_state = if changed {
                state::NEW_MOVE_TARGET
            } else {
                state::FOLLOW_PATH
            };
            return Next::Continue;
        }
        self.turn_in_place(unit);
        Next::Done
    }

    /// NewMoveTarget.
    pub(super) fn movement_new_move_target(&mut self, unit: Slot) -> Next {
        if let Some(p) = self.units[unit].path {
            self.paths.get_mut(p).flags &= !1;
        }
        if !self.path_movement_state(unit, true) {
            self.free_unit_path(unit);
            self.units[unit].movement_state = state::REPATH;
        }
        Next::Continue
    }

    /// AnotherPath.
    pub(super) fn movement_another_path(&mut self, unit: Slot) -> Next {
        let ok = self.make_path(unit, self.pathing_exempt, false);
        self.units[unit].movement_state = if ok {
            state::FOLLOW_PATH
        } else {
            state::FAILED_PATH
        };
        Next::Done
    }

    /// Repath, exempting the unit the old path was dodging.
    #[inline(never)]
    pub(super) fn movement_repath(&mut self, unit: Slot) -> Next {
        let mut exempt = self.pathing_exempt;
        if let Some(p) = self.units[unit].path {
            exempt = self.unit_from_tag(self.paths.get(p).dodge_unit);
            self.free_unit_path(unit);
        }
        self.pathing_exempt = Slot::NONE;
        let ok = self.make_path(unit, exempt, false);
        self.units[unit].movement_state = if ok {
            state::FOLLOW_PATH
        } else {
            state::FAILED_PATH
        };
        Next::Continue
    }

    /// RepathMovers: a path that counts units still moving as obstacles.
    #[inline(never)]
    pub(super) fn movement_repath_movers(&mut self, unit: Slot) -> Next {
        self.free_unit_path(unit);
        let saved = self.units[unit].flingy.move_target;
        let ok = self.make_path(unit, self.pathing_exempt, true);
        if !ok || self.units[unit].status_flags & status::IMMOVABLE != 0 {
            self.units[unit].flingy.move_target = saved;
            self.units.note_ref(saved.unit);
            self.units[unit].movement_state = state::TURN_AND_START;
            return Next::Done;
        }
        self.units[unit].movement_state = state::FACE_TARGET;
        Next::Continue
    }

    /// ScoutPath: its 30-frame prediction only chooses between two states that both lead to
    /// FollowPath (`movement.md` 8).
    pub(super) fn movement_scout_path(&mut self, unit: Slot) -> Next {
        if self.path_movement_state(unit, true) {
            return Next::Continue;
        }
        // later: the prediction runs the Walking script in test mode, which draws on a random
        // conditional jump; no stock Walking animation reaches one.
        self.units[unit].movement_state = state::FOLLOW_PATH;
        Next::Continue
    }
}
