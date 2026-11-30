//! The integration arithmetic on hand-computed cases, the first one witnessed by a real capture.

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
    // runA, unit 3205 between early steps 1 and 2: at (2240, 2048) facing 72, its critter body
    // set the move target to (2122, 2638) with a turn pending.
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
