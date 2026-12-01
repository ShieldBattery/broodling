//! The moving bullet states (`weapons.md` 2.2): fly to a point (1), follow a unit (2) and the
//! persisting bullet (4), with the flingy step a bullet takes.

use super::state;
use crate::game::{Game, Inexact};
use crate::geom::Point;
use crate::list::Slot;
use crate::movement::Step;
use broodling_rules::iscript::Animation;

impl Game {
    /// The init state's exit by behaviour (`step_initializing_bullet_frame`): the
    /// new state and its animation; the new state's step then runs in the same call.
    pub(super) fn bullet_leaves_init(&mut self, b: Slot, behaviour: u8) {
        let (s, anim) = match behaviour {
            0 | 9 => (state::MOVE, Animation::GndAttkInit),
            1 => (state::FOLLOW, Animation::GndAttkInit),
            3 => (state::PERSIST, Animation::SpecialState2),
            2 | 4 | 5 | 6 => (state::DYING, Animation::Death),
            _ => {
                // later: the bounce (7) and the near-target hit (8).
                return self.mark_inexact(Inexact::Unsupported("a bouncing or spread bullet"));
            }
        };
        self.set_bullet_state(b, s);
        self.bullet_animation(b, anim);
        self.step_bullet_frame(b);
    }

    /// "Dies": state 5, then Death forced.
    fn bullet_dies(&mut self, b: Slot) {
        self.set_bullet_state(b, state::DYING);
        self.bullet_animation(b, Animation::Death);
    }

    /// State 1 (`step_moving_bullet_frame`).
    pub(super) fn bullet_move(&mut self, b: Slot) {
        self.bullet_flingy_step(b);
        let p = self.bullets[b].flingy.position;
        let (w, h) = self.map_size_i32();
        let (x, y) = (i32::from(p.x), i32::from(p.y));
        if !(0..w).contains(&x) || !(0..h).contains(&y) {
            self.bullets[b].death_timer = 0;
            // `flingy_clamp_position_to_map`.
            let c = Point::new(x.clamp(0, w - 1) as i16, y.clamp(0, h - 1) as i16);
            let f = &mut self.bullets[b].flingy;
            f.position = c;
            f.exact_position = (i32::from(c.x) << 8, i32::from(c.y) << 8);
            let sprite = f.sprite;
            if sprite.is_some() {
                self.move_sprite(sprite, c);
            }
        }
        let r = &mut self.bullets[b];
        let t = r.death_timer;
        r.death_timer = t.wrapping_sub(1);
        if t == 0 || r.flingy.position == r.flingy.move_target.pos {
            self.bullet_dies(b);
        }
    }

    /// State 2: retarget onto the unit unless it is gone or the bullet missed, then move.
    pub(super) fn bullet_follow(&mut self, b: Slot) {
        let r = &self.bullets[b];
        let t = r.target.unit;
        if t.is_none() || r.flags & 0x1 != 0 {
            self.set_bullet_state(b, state::MOVE);
        } else {
            // `set_flingy_move_target_and_waypoints`: only what differs.
            let p = self.unit_pos(t);
            let f = &mut self.bullets[b].flingy;
            if f.move_target.pos != p {
                f.move_target.pos = p;
            }
            if f.next_waypoint != p {
                f.next_waypoint = p;
            }
            if f.facing_target != p {
                f.facing_target = p;
            }
        }
        self.bullet_move(b);
    }

    /// State 4: hits every seventh frame until the timer runs out.
    pub(super) fn bullet_persist(&mut self, b: Slot) {
        let r = &mut self.bullets[b];
        let t = r.death_timer;
        r.death_timer = t.wrapping_sub(1);
        if t == 0 {
            self.bullet_dies(b);
        } else if t.wrapping_sub(1).is_multiple_of(7) {
            self.do_missile_damage(b);
        }
    }

    /// `step_flingy_and_commit` on a bullet: the step, then the commit of
    /// `movement.md` 5.6 with the sprite re-faced and the walk animation requested.
    fn bullet_flingy_step(&mut self, b: Slot) {
        let step: Step = self.bullets[b].flingy.calculate_step();
        let f = &mut self.bullets[b].flingy;
        f.movement_direction = f.new_direction;
        f.flags = step.flags;
        f.next_speed = f.current_speed;
        f.position = step.position;
        f.exact_position = step.exact;
        let sprite = f.sprite;
        if sprite.is_some() {
            self.move_sprite(sprite, step.position);
        }
        self.bullets[b].flingy.step_turning();
        let facing = self.bullets[b].flingy.facing;
        if sprite.is_none() {
            return;
        }
        self.sprite_set_facing_direction(sprite, facing);
        if step.end_walk {
            self.sprite_set_animation(sprite, Animation::WalkingToIdle, false);
        } else if step.start_walk {
            self.sprite_set_animation(sprite, Animation::Walking, true);
        }
    }
}
