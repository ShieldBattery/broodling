//! Test mode, unit instructions, directions and iscript-made lone sprites.

use crate::game::{Game, Inexact};
use crate::geom::Point;
use crate::list::Slot;
use crate::rng::Rng;
use crate::sprite::{image_flags, sprite_flags};
use crate::testkit::{Actor, actors, game, images_of, program};
use crate::unit::status;
use broodling_rules::iscript::{Animation as A, Instr as I};

const UNIT: Slot = Slot::new(0);

/// An actor whose sprite belongs to unit 0, the context unit, with `instrs` as Init (from 0).
fn unit_game(instrs: Vec<I>, entries: &[(A, u16)]) -> (Game, Slot, Actor) {
    let [a] = actors(1, &[])[..] else {
        unreachable!()
    };
    let mut all = vec![(A::Init, 0)];
    all.extend_from_slice(entries);
    let mut g = game().with_program(program(instrs, &[(a.script, &all)]));
    g.context.unit = UNIT;
    let s = g.create_sprite(a.sprite, 500, 500, 0).unwrap();
    let u = &mut g.units[UNIT];
    u.flingy.sprite = s;
    u.flingy.movement_type = 2;
    u.flingy.exact_position = (500 << 8, 500 << 8);
    (g, s, a)
}

/// Walking speed: 32 test steps of Walking, each `Move` reported and summed, divided by 32.
#[test]
fn walking_speed_averages_the_moves_over_32_steps() {
    let (mut g, _, _) = unit_game(
        vec![
            I::Wait(1),
            I::Goto(0),
            // 2: Walking.
            I::Move(4),
            I::Wait(1),
            I::Move(2),
            I::Wait(1),
            I::Goto(2),
        ],
        &[(A::Walking, 2)],
    );
    g.update_unit_speed_iscript(UNIT);
    assert_eq!(g.units[UNIT].flingy.top_speed, (16 * 1024 + 16 * 512) / 32);
    assert_eq!(g.inexact(), None);
}

/// Test mode: sounds and `WaitRandom` make no draw and `WaitRandom` and `End` do not stop;
/// `RandomConditionalJump` still draws.
#[test]
fn test_mode_skips_but_random_jump_still_draws() {
    let (mut g, s, _) = unit_game(
        vec![
            I::Wait(1),
            I::Goto(0),
            // 2: Walking.
            I::PlaySoundRandom(3),
            I::WaitRandom { min: 1, max: 9 },
            I::End,
            I::RandomConditionalJump {
                chance: 0,
                target: 7,
            },
            I::Move(3),
            I::Wait(1),
            I::Goto(2),
        ],
        &[(A::Walking, 2)],
    );
    let image = images_of(&g, s)[0];
    let before = g.image(image).iscript;
    let mut rng = g.rng;
    g.update_unit_speed_iscript(UNIT);
    // One draw per run of Walking: every one of the 32 runs, since `Wait(1)` leaves no wait.
    for _ in 0..32 {
        rng.draw();
    }
    assert_eq!(g.rng, rng);
    // The image itself is untouched, and so is the unit's speed except top speed.
    assert_eq!(g.image(image).iscript, before);
    assert!(g.sprites.is_live(s));
}

#[test]
fn modified_speed_rules() {
    let (mut g, _, _) = unit_game(vec![I::Wait(1), I::Goto(0)], &[]);
    assert_eq!(g.modified_top_speed(UNIT, 0x400), 0x400);
    g.units[UNIT].stim_timer = 5;
    assert_eq!(g.modified_top_speed(UNIT, 0x400), 0x600);
    assert_eq!(g.modified_top_speed(UNIT, 0x100), 0x355);
    g.units[UNIT].unit_id = broodling_rules::UnitId(0x46);
    assert_eq!(g.modified_top_speed(UNIT, 0x400), 0x6ab);
    g.units[UNIT].stim_timer = 0;
    g.units[UNIT].ensnare_timer = 5;
    assert_eq!(g.modified_top_speed(UNIT, 0x400), 0x200);
    g.units[UNIT].status_flags |= status::SPEED_UPGRADE;
    assert_eq!(g.modified_top_speed(UNIT, 0x400), 0x400);
}

/// `Move` sets the speed at once; `SetFlingyDirection` sets all three directions and re-faces
/// the images; turns go through the same path.
#[test]
fn move_and_direction_instructions() {
    let (mut g, s, _) = unit_game(
        vec![
            I::Wait(1),
            I::Goto(0),
            I::Move(2),
            I::SetFlingyDirection(9),
            I::TurnClockwise(1),
            I::Wait(1),
            I::Goto(5),
        ],
        &[(A::Walking, 2)],
    );
    g.image_set_animation(images_of(&g, s)[0], A::Walking);
    let f = g.units[UNIT].flingy;
    assert_eq!((f.next_speed, f.current_speed), (512, 512));
    assert_eq!(
        (f.facing, f.movement_direction, f.new_direction),
        (80, 80, 80)
    );
    assert_eq!(f.facing_target, Point::new(500, 500));
    assert_eq!(f.velocity, crate::geom::velocity(80, 512));
    let body = g.image(images_of(&g, s)[0]);
    assert_eq!((body.direction, body.flipped()), (10, false));
}

#[test]
fn facings_252_to_255_fold_to_direction_zero_flipped() {
    let (mut g, s, _) = unit_game(vec![I::Wait(1), I::Goto(0)], &[]);
    let image = images_of(&g, s)[0];
    g.images[image].frameset = 17;
    for facing in 252..=255u8 {
        g.image_set_facing_direction(image, 128);
        g.image_set_facing_direction(image, facing);
        let i = g.image(image);
        assert_eq!((i.direction, i.flipped(), i.frame), (0, true, 17));
    }
}

#[test]
fn turn_random_draws_once_and_turns_counter_clockwise_on_one() {
    let (mut g, s, _) = unit_game(
        vec![
            I::Wait(1),
            I::Goto(0),
            I::TurnRandom(2),
            I::Wait(1),
            I::Goto(3),
        ],
        &[(A::Walking, 2)],
    );
    g.image_set_animation(images_of(&g, s)[0], A::Walking);
    let r = Rng::new(0).draw();
    let expected = if r & 3 == 1 { 0u8.wrapping_sub(16) } else { 16 };
    assert_eq!(g.units[UNIT].flingy.facing, expected);
}

#[test]
fn set_spawn_frame_targets_16_pixels_away() {
    let (mut g, s, _) = unit_game(
        vec![
            I::Wait(1),
            I::Goto(0),
            I::SetSpawnFrame(8),
            I::Wait(1),
            I::Goto(3),
        ],
        &[(A::Walking, 2)],
    );
    g.image_set_animation(images_of(&g, s)[0], A::Walking);
    // Direction 64 is due east.
    assert_eq!(g.units[UNIT].flingy.facing_target, Point::new(516, 500));
}

#[test]
fn signals_act_on_the_context_flingy() {
    let (mut g, _, _) = unit_game(vec![I::Wait(1), I::Goto(0)], &[]);
    g.context.flingy = crate::game::FlingyRef::Unit(Slot::new(1));
    g.or_context_signal(0b101);
    g.clear_context_signal(0b001);
    assert_eq!(g.units[Slot::new(1)].flingy.order_signal, 0b100);
    assert_eq!(g.units[UNIT].flingy.order_signal, 0);
}

#[test]
fn no_break_marks_unit_and_sprite_and_end_clears_them() {
    let (mut g, s, _) = unit_game(
        vec![
            I::Wait(1),
            I::Goto(0),
            I::NoBreakCodeStart,
            I::Wait(1),
            I::NoBreakCodeEnd,
            I::Wait(1),
            I::Goto(5),
        ],
        &[(A::Walking, 2)],
    );
    g.image_set_animation(images_of(&g, s)[0], A::Walking);
    assert_ne!(g.units[UNIT].status_flags & status::NO_BREAK, 0);
    assert_ne!(g.sprite(s).flags & sprite_flags::NO_BREAK, 0);
    g.step_sprite(s);
    assert_eq!(g.units[UNIT].status_flags & status::NO_BREAK, 0);
    assert_eq!(g.sprite(s).flags & sprite_flags::NO_BREAK, 0);
    // No queued order: nothing is activated, so nothing is reported.
    assert_eq!(g.inexact(), None);
}

/// Cloak issued as a main order inside a no-break section (orders spec 1.3 step 5): the queue
/// becomes Cloak then the old order and nothing activates; `NoBreakCodeEnd` then activates
/// Cloak alone, which has no body, so the unit stays on it with the old order queued.
#[test]
fn cloak_issued_inside_no_break_sticks_at_its_end() {
    use crate::orders::{NO_FOW, id};
    let (mut g, s, _) = unit_game(
        vec![
            I::Wait(1),
            I::Goto(0),
            I::NoBreakCodeStart,
            I::Wait(1),
            I::NoBreakCodeEnd,
            I::Wait(1),
            I::Goto(5),
        ],
        &[(A::Walking, 2)],
    );
    g.image_set_animation(images_of(&g, s)[0], A::Walking);
    let walk = broodling_rules::OrderId(0x06);
    g.units[UNIT].order = walk;
    g.issue_immediate_order(UNIT, id::CLOAK, Default::default(), NO_FOW);
    assert_eq!(g.units[UNIT].order, walk);
    assert_eq!(g.first_queued(UNIT), Some(id::CLOAK));
    g.step_sprite(s);
    assert_eq!(g.units[UNIT].order, id::CLOAK);
    assert_eq!(g.first_queued(UNIT), Some(walk));
    g.step_order(UNIT);
    assert_eq!(g.units[UNIT].order, id::CLOAK);
    assert_eq!(g.first_queued(UNIT), Some(walk));
    assert_eq!(g.inexact(), None);
}

#[test]
fn conditions_on_the_unit() {
    let (mut g, s, _) = unit_game(
        vec![
            I::Wait(1),
            I::Goto(0),
            // 2: jumps to 5 if flying, else waits 2.
            I::LiftOffConditionalJump(5),
            I::Wait(2),
            I::Goto(3),
            I::Wait(9),
            I::Goto(5),
            // 7: jumps to 5 if facing within 8 of 64.
            I::CurrentDirectionConditionalJump {
                angle: 64,
                tolerance: 8,
                target: 5,
            },
            I::Wait(2),
            I::Goto(8),
        ],
        &[(A::Walking, 2), (A::IsWorking, 7)],
    );
    let image = images_of(&g, s)[0];
    g.image_set_animation(image, A::Walking);
    assert_eq!(g.image(image).iscript.wait, 1);
    g.units[UNIT].status_flags |= status::FLYING;
    g.images[image].iscript.animation = 0;
    g.image_set_animation(image, A::Walking);
    assert_eq!(g.image(image).iscript.wait, 8);
    g.units[UNIT].flingy.facing = 70;
    g.image_set_animation(image, A::IsWorking);
    assert_eq!(g.image(image).iscript.wait, 8);
    g.units[UNIT].flingy.facing = 72;
    g.images[image].iscript.animation = 0;
    g.image_set_animation(image, A::IsWorking);
    assert_eq!(
        g.image(image).iscript.wait,
        1,
        "72 is not strictly within 8 of 64"
    );
}

/// Iscript lone sprites sit at the creator's position plus offsets, player 0, with the
/// instruction's elevation; underlays copy the direction and are skipped while cloaked.
#[test]
fn iscript_lone_sprites() {
    let [a, b] = actors(2, &[])[..] else {
        unreachable!()
    };
    let p = program(
        vec![
            I::SetPosition { x: 3, y: 4 },
            I::SpriteOverlay {
                sprite: b.sprite,
                x: 10,
                y: -20,
            },
            I::SpriteUnderlay {
                sprite: b.sprite,
                x: 0,
                y: 0,
            },
            I::Wait(1),
            I::Goto(3),
        ],
        &[(a.script, &[(A::Init, 0)]), (b.script, &[(A::Init, 3)])],
    );
    let mut g = game().with_program(p);
    g.context.unit = UNIT;
    let s = g.create_sprite(a.sprite, 500, 500, 1).unwrap();
    let made: Vec<Slot> = g.lone_sprites().collect();
    assert_eq!(made.len(), 2);
    // Second-position insertion: the first one made is the head.
    let (over, under) = (g.sprite(made[0]), g.sprite(made[1]));
    assert_eq!(
        (over.pos, over.player, over.elevation),
        (Point::new(513, 484), 0, 5)
    );
    assert_eq!((under.pos, under.elevation), (Point::new(503, 504), 3));
    let _ = s;

    // With the context unit cloaked, the underlay is skipped if its image is not drawn cloaked.
    let hidden = broodling_rules::generated::images::ALWAYS_VISIBLE[usize::from(b.image.0)] == 0;
    let mut g = game().with_program(p);
    g.context.unit = UNIT;
    g.units[UNIT].status_flags |= status::CLOAKED;
    g.create_sprite(a.sprite, 500, 500, 1).unwrap();
    assert_eq!(g.lone_sprites().count(), if hidden { 1 } else { 2 });
}

#[test]
fn set_vertical_position_is_skipped_for_an_invisible_context_unit() {
    let (mut g, s, _) = unit_game(
        vec![
            I::Wait(1),
            I::Goto(0),
            I::SetVerticalPosition(9),
            I::Wait(1),
            I::Goto(3),
        ],
        &[(A::Walking, 2)],
    );
    let image = images_of(&g, s)[0];
    g.units[UNIT].status_flags |= status::REQUIRES_DETECTOR;
    g.image_set_animation(image, A::Walking);
    assert_eq!(g.image(image).offset.1, 0);
    g.units[UNIT].status_flags = 0;
    g.images[image].iscript.animation = 0;
    g.image_set_animation(image, A::Walking);
    assert_eq!(g.image(image).offset.1, 9);
}

/// An overlay made while the context unit is cloaked is hidden if its image is not drawn
/// cloaked; a hallucination's overlay draws as one.
#[test]
fn overlay_fixups_use_the_context_unit() {
    let [a] = actors(1, &[])[..] else {
        unreachable!()
    };
    let [(img, script)] = crate::testkit::plain_images(1, &[a.script])[..] else {
        unreachable!()
    };
    let p = program(
        vec![
            I::ImageOverlay {
                image: img,
                x: 0,
                y: 0,
            },
            I::Wait(1),
            I::Goto(1),
        ],
        &[(a.script, &[(A::Init, 0)]), (script, &[(A::Init, 1)])],
    );
    let mut g = game().with_program(p);
    g.context.unit = UNIT;
    g.units[UNIT].status_flags = status::HALLUCINATION;
    let s = g.create_sprite(a.sprite, 500, 500, 1).unwrap();
    assert_eq!(
        g.image(images_of(&g, s)[0]).draw_function,
        crate::sprite::draw::HALLUCINATION
    );

    let mut g = game().with_program(p);
    g.context.unit = UNIT;
    g.units[UNIT].status_flags = status::CLOAKED;
    let s = g.create_sprite(a.sprite, 500, 500, 1).unwrap();
    let hidden = broodling_rules::generated::images::ALWAYS_VISIBLE[img.index()] == 0;
    let flags = g.image(images_of(&g, s)[0]).flags;
    assert_eq!(flags & image_flags::HIDDEN != 0, hidden);
}

#[test]
fn missing_context_unit_is_marked() {
    let [a] = actors(1, &[])[..] else {
        unreachable!()
    };
    let p = program(
        vec![I::Move(1), I::Wait(1), I::Goto(1)],
        &[(a.script, &[(A::Init, 0)])],
    );
    let mut g = game().with_program(p);
    g.create_sprite(a.sprite, 500, 500, 1).unwrap();
    assert_eq!(g.inexact().unwrap().reason, Inexact::NullContext("Move"));
}
