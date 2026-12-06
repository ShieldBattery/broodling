//! The integration arithmetic on hand-computed cases, and single states on small games.

use super::integrate::stopping_distance;
use crate::flingy::{Flingy, Target, flags as fl};
use crate::geom::{Point, velocity};
use broodling_rules::FlingyId;
use broodling_rules::generated::{flingy, units};

/// A flingy of a unit type at rest at `pos`, facing `facing`, as `initialize_unit_type` leaves it.
fn at_rest(unit: u16, pos: Point, facing: u8) -> Flingy {
    let id = FlingyId(units::FLINGY[usize::from(unit)]);
    Flingy {
        flingy_id: id,
        flags: 0,
        facing,
        turn_rate: flingy::TURN_RADIUS[id.index()],
        movement_direction: facing,
        movement_type: flingy::MOVEMENT_CONTROL[id.index()],
        new_direction: facing,
        target_direction: facing,
        position: pos,
        exact_position: (i32::from(pos.x) << 8, i32::from(pos.y) << 8),
        top_speed: flingy::SPEED[id.index()],
        acceleration: flingy::ACCELERATION[id.index()],
        move_target: Target {
            pos,
            unit: crate::list::Slot::NONE,
        },
        next_waypoint: pos,
        facing_target: pos,
        ..Flingy::default()
    }
}

#[test]
fn a_kakaru_starts_its_first_leg_as_the_real_game_did() {
    // At (2240, 2048) facing 72, its critter body set the move target to (2122, 2638) with a
    // turn pending.
    let mut f = at_rest(0x5e, Point::new(2240, 2048), 72);
    f.flags = fl::TURN_PENDING;
    f.move_target.pos = Point::new(2122, 2638);
    f.next_waypoint = f.move_target.pos;
    let step = f.calculate_step();
    assert_eq!(f.target_direction, 137);
    assert_eq!(f.new_direction, 79, "half the turn rate of 14");
    assert_eq!((f.current_speed, f.velocity), (16, (14, 5)));
    assert_eq!(step.flags, fl::TURN_PENDING | fl::MOVING);
    assert!(step.start_walk);
    assert_eq!(step.exact, (573_440 + 14, 524_288 + 5));
    assert_eq!(
        f.flags,
        fl::TURN_PENDING,
        "the flingy's own flags are restored"
    );
    // The commit's turn: the facing moves by the full rate.
    f.movement_direction = f.new_direction;
    f.flags = step.flags;
    f.step_turning();
    assert_eq!(f.facing, 86);
}

#[test]
fn at_rest_and_facing_the_target_computes_nothing() {
    let mut f = at_rest(0x07, Point::new(100, 100), 40);
    let step = f.calculate_step();
    assert_eq!(
        f.target_direction, 40,
        "at both waypoint and facing target: the facing"
    );
    assert_eq!(step.position, Point::new(100, 100));
    assert!(!step.start_walk && !step.end_walk);
    assert_eq!(f.current_speed, 0);
}

#[test]
fn an_iscript_mover_turns_before_it_walks() {
    // Control 2 with a turn pending and a heading error of 32 or more takes no speed.
    let mut f = at_rest(0x23, Point::new(100, 100), 0);
    assert_eq!(f.movement_type, 2);
    f.flags = fl::TURN_PENDING | fl::MOVING;
    f.next_speed = 256;
    f.move_target.pos = Point::new(200, 100);
    f.next_waypoint = f.move_target.pos;
    f.update_target_direction();
    assert_eq!(f.target_direction, 64);
    f.step_speed();
    assert_eq!(f.current_speed, 0);
    assert_eq!(f.flags & fl::MOVING, 0);
}

#[test]
fn the_last_step_snaps_to_the_waypoint() {
    let mut f = at_rest(0x07, Point::new(100, 100), 64);
    f.flags = fl::MOVING;
    f.move_target.pos = Point::new(102, 100);
    f.next_waypoint = f.move_target.pos;
    f.current_speed = 0x400;
    f.velocity = velocity(64, 0x400);
    let (pos, exact, used) = f.step_position();
    assert_eq!(pos, Point::new(102, 100));
    assert_eq!(exact, (102 << 8, 100 << 8));
    assert_eq!(used, 512, "the remaining distance in 1/256");
}

#[test]
fn stopping_distance_uses_the_rules_value_at_rules_speed() {
    let mut f = at_rest(0x07, Point::new(0, 0), 0);
    assert_eq!(stopping_distance(&f), 0);
    f.next_speed = f.top_speed as i32;
    let id = f.flingy_id.index();
    assert_eq!(stopping_distance(&f), flingy::HALT_DISTANCE[id] as i32);
    f.next_speed = 100;
    let a = 2 * i32::from(f.acceleration);
    assert_eq!(stopping_distance(&f), 100 * 100 / a);
}

#[test]
fn the_turn_clamps_to_plus_or_minus_the_rate() {
    let mut f = at_rest(0x07, Point::new(0, 0), 0);
    f.turn_rate = 20;
    f.movement_type = 0;
    f.set_target_direction(200);
    // -56 clamped to -(20 >> 1).
    assert_eq!(f.new_direction, 246);
    f.movement_type = 2;
    f.movement_direction = 0;
    f.set_target_direction(5);
    assert_eq!(f.new_direction, 5);
}

/// A completed Marine of player 0 at (100, 100), facing and heading east toward (200, 100),
/// with a path record holding `speed` as its saved speed.
fn walking_marine(g: &mut crate::game::Game, speed: u32) -> crate::list::Slot {
    let u = g
        .create_unit(broodling_rules::UnitId(0), 100, 100, 0)
        .expect("created");
    g.complete_unit_without_placement(u);
    let p = g.paths.alloc().expect("a free path");
    let r = g.paths.get_mut(p);
    r.saved_speed = speed;
    r.flags = 0;
    r.dodge_unit = 0;
    r.start_frame = g.frame;
    let unit = &mut g.units[u];
    unit.path = Some(p);
    unit.status_flags &= !crate::unit::status::COLLISION;
    unit.pathing_collision_counter = 0;
    let f = &mut unit.flingy;
    f.facing = 64;
    f.movement_direction = 64;
    f.new_direction = 64;
    f.target_direction = 64;
    f.move_target.pos = Point::new(200, 100);
    f.next_waypoint = f.move_target.pos;
    u
}

#[test]
fn a_stall_forces_walking_to_idle_past_the_sprites_no_break_flag() {
    use broodling_rules::iscript::Animation;
    let mut g = crate::testkit::game();
    let u = walking_marine(&mut g, 0x100);
    let sprite = g.units[u].flingy.sprite;
    g.sprites[sprite].flags |= crate::sprite::sprite_flags::NO_BREAK;
    g.units[u].flingy.flags |= fl::MOVING;
    g.units[u].pathing_collision_counter = 3;
    let main = g.sprites[sprite].main_image.get().expect("a main image");
    assert_ne!(
        g.images[main].iscript.animation,
        Animation::WalkingToIdle as u8
    );
    g.stall_walk(u);
    assert_eq!(g.units[u].flingy.flags & fl::MOVING, 0);
    assert_eq!(
        g.images[main].iscript.animation,
        Animation::WalkingToIdle as u8,
        "forced, as `unit_set_iscript_animation(unit, 0xC, 1)` is"
    );
}

#[test]
fn slide_prep_recomputes_a_stale_velocity() {
    let mut g = crate::testkit::game();
    let u = walking_marine(&mut g, 0x80);
    let f = &mut g.units[u].flingy;
    f.current_speed = 0x80;
    f.next_speed = 0x80;
    f.velocity = (0, 0);
    g.movement_slide_prep(u);
    assert_eq!(g.units[u].movement_state, super::state::SLIDE_FREE);
    assert_eq!(g.units[u].flingy.velocity, velocity(64, 0x80));
}

#[test]
fn slide_free_ends_with_the_velocity_recomputed() {
    // An iscript mover with no top speed: its speed is set to 0 without touching the velocity,
    // no chunk runs, and only the closing update brings the velocity to 0.
    let mut g = crate::testkit::game();
    let u = walking_marine(&mut g, 0x80);
    let p = g.units[u].path.expect("a path");
    g.paths.get_mut(p).slide_direction = 64;
    let f = &mut g.units[u].flingy;
    assert_eq!(f.movement_type, 2);
    f.top_speed = 0;
    f.current_speed = 0x80;
    f.next_speed = 0x80;
    f.velocity = velocity(64, 0x80);
    g.movement_slide_free(u);
    let f = &g.units[u].flingy;
    assert_eq!((f.current_speed, f.next_speed), (0, 0));
    assert_eq!(f.velocity, (0, 0));
    assert_eq!(g.units[u].movement_state, super::state::FOLLOW_PATH);
}

#[test]
fn get_free_facing_a_blocker_frees_the_path_and_picks_a_slide() {
    let mut g = crate::testkit::game();
    let u = walking_marine(&mut g, 0x100);
    let b = g
        .create_unit(broodling_rules::UnitId(0), 117, 100, 0)
        .expect("created");
    g.complete_unit_without_placement(b);
    g.units[u].flingy.flags |= fl::MOVING;
    g.units[u].movement_state = super::state::GET_FREE;
    g.movement_get_free(u);
    assert_eq!(g.units[u].path, None);
    assert_eq!(g.units[u].movement_state, super::state::SLIDE_PREP);
    assert!(
        g.inexact_reasons()
            .any(|r| matches!(r, crate::game::Inexact::NullContext(_))),
        "a GetFree with the path just freed is marked"
    );
}
