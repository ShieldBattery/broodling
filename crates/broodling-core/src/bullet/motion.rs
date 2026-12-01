//! The moving bullet states (`weapons.md` 2.2): fly to a point (1), follow a unit (2), bounce
//! (3), persist (4) and hit near the target (6), with the flingy step a bullet takes.

use super::state;
use crate::finder::Rect;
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
            7 => (state::BOUNCE, Animation::GndAttkInit),
            8 => (state::NEAR_TARGET, Animation::GndAttkInit),
            2 | 4 | 5 | 6 => (state::DYING, Animation::Death),
            _ => {
                return self.mark_inexact(Inexact::NonStock("a bullet behaviour above 9"));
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

    /// The flingy step of states 1 and 3: out of the map sets the death timer to 0, then the
    /// position is clamped (`flingy_clamp_position_to_map`).
    fn bullet_step_in_map(&mut self, b: Slot) {
        self.bullet_flingy_step(b);
        let p = self.bullets[b].flingy.position;
        let (w, h) = self.map_size_i32();
        let (x, y) = (i32::from(p.x), i32::from(p.y));
        if !(0..w).contains(&x) || !(0..h).contains(&y) {
            self.bullets[b].death_timer = 0;
            let c = Point::new(x.clamp(0, w - 1) as i16, y.clamp(0, h - 1) as i16);
            let f = &mut self.bullets[b].flingy;
            f.position = c;
            f.exact_position = (i32::from(c.x) << 8, i32::from(c.y) << 8);
            let sprite = f.sprite;
            if sprite.is_some() {
                self.move_sprite(sprite, c);
            }
        }
    }

    /// State 1 (`step_moving_bullet_frame`).
    pub(super) fn bullet_move(&mut self, b: Slot) {
        self.bullet_step_in_map(b);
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
            let p = self.unit_pos(t);
            self.bullet_move_target_and_waypoints(b, p);
        }
        self.bullet_move(b);
    }

    /// State 6, behaviour 8: as Follow, toward the target's position less the
    /// bullet's spread offset, clamped to the map.
    pub(super) fn bullet_near_target(&mut self, b: Slot) {
        let r = &self.bullets[b];
        let t = r.target.unit;
        if t.is_none() || r.flags & 0x1 != 0 {
            self.set_bullet_state(b, state::MOVE);
        } else {
            let (dx, dy) = super::spread_offset(r.spread_seed);
            let q = self.unit_pos(t);
            let (w, h) = self.map_size_i32();
            let clamp = |v: i32, size: i32| v.clamp(0, size - 1) as i16;
            let p = Point::new(clamp(i32::from(q.x) - dx, w), clamp(i32::from(q.y) - dy, h));
            self.bullet_move_target_and_waypoints(b, p);
        }
        self.bullet_move(b);
    }

    /// State 3, behaviour 7: fly at the target; at it, bounce to an enemy near
    /// the bullet until three hits are spent.
    pub(super) fn bullet_bounce(&mut self, b: Slot) {
        let r = &self.bullets[b];
        let t = r.target.unit;
        if t.is_some() && r.flags & 0x1 == 0 {
            let p = self.unit_pos(t);
            self.bullet_move_target_and_waypoints(b, p);
        }
        self.bullet_step_in_map(b);
        let r = &mut self.bullets[b];
        if r.flingy.position != r.flingy.move_target.pos {
            return;
        }
        r.bounces_remaining = r.bounces_remaining.wrapping_sub(1);
        if r.bounces_remaining == 0 {
            return self.bullet_dies(b);
        }
        let (parent, current, previous) = (r.parent, r.target.unit, r.previous_bounce_target);
        let found = if parent.is_some() {
            self.find_bounce_target(b, parent, current, previous)
        } else {
            None
        };
        self.bullets[b].previous_bounce_target = current;
        let Some(next) = found else {
            return self.bullet_dies(b);
        };
        self.bullet_animation(b, Animation::SpecialState1);
        self.bullets[b].target.unit = next;
    }

    /// `find_unit_in_square_with_callback(bullet, 0x60, is_valid_bullet_bounce_target)`:
    ///the first unit of the border query around the bullet's
    /// sprite that the parent can attack and sees, an enemy, neither the current nor the
    /// previous target.
    fn find_bounce_target(
        &mut self,
        b: Slot,
        parent: Slot,
        current: Slot,
        previous: Slot,
    ) -> Option<Slot> {
        let sprite = self.bullets[b].flingy.sprite;
        let p = if sprite.is_some() {
            self.sprites[sprite].pos
        } else {
            self.bullets[b].flingy.position
        };
        let rect = Rect::new(
            p.x.wrapping_sub(0x60),
            p.y.wrapping_sub(0x60),
            p.x.wrapping_add(0x60),
            p.y.wrapping_add(0x60),
        );
        let mut found = core::mem::take(&mut self.query);
        self.finder.border_query(rect, &mut found);
        let player = self.units[parent].player;
        let mut hit = None;
        for &u in &found {
            if self.can_attack_unit(parent, u, true)
                && !self.invisible_to(u, player)
                && self.units_are_enemies(parent, u)
                && u != current
                && u != previous
            {
                hit = Some(u);
                break;
            }
        }
        found.clear();
        self.query = found;
        hit
    }

    /// `set_flingy_move_target_and_waypoints` on a bullet: a changed move target
    /// goes through `set_flingy_move_target` (next waypoint, turn pending, coasting cleared),
    /// then the facing target, each only if it changes.
    fn bullet_move_target_and_waypoints(&mut self, b: Slot, p: Point) {
        let f = &mut self.bullets[b].flingy;
        f.set_move_target(p);
        if f.facing_target != p {
            f.facing_target = p;
        }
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
