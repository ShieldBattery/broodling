//! Interpreter flow, animation requests and run-to-idle.

use crate::game::{FlingyRef, Game};
use crate::list::Slot;
use crate::rng::Rng;
use crate::sprite::{NO_RETURN, image_flags, sprite_flags};
use crate::testkit::{Actor, actors, game, images_of, program};
use broodling_rules::SpriteId;
use broodling_rules::iscript::{Animation as A, Instr as I};

/// One actor running `instrs` from index 0 as Init, with extra entries.
fn one(instrs: Vec<I>, entries: &[(A, u16)]) -> (Game, Slot, Actor) {
    let [a] = actors(1, &[])[..] else {
        unreachable!()
    };
    let mut all = vec![(A::Init, 0)];
    all.extend_from_slice(entries);
    let mut g = game().with_program(program(instrs, &[(a.script, &all)]));
    let s = g.create_sprite(a.sprite, 50, 50, 0).unwrap();
    (g, s, a)
}

#[test]
fn wait_random_draws_once_and_stores_low_byte_arithmetic() {
    let mut rng = Rng::new(0);
    let r = rng.draw();
    let (g, s, _) = one(vec![I::WaitRandom { min: 3, max: 7 }, I::Goto(0)], &[]);
    let image = images_of(&g, s)[0];
    assert_eq!(
        u16::from(g.image(image).iscript.wait),
        (r & 0xff) % 5 + 3 - 1
    );
    assert_eq!(g.rng, rng);
}

#[test]
fn call_saves_one_return_and_return_jumps_to_it() {
    let (g, s, _) = one(
        vec![
            I::Call(3),
            I::Wait(1),
            I::Goto(1),
            I::SetPosition { x: 1, y: 2 },
            I::Return,
        ],
        &[],
    );
    let i = g.image(images_of(&g, s)[0]);
    assert_eq!(i.offset, (1, 2));
    assert_eq!((i.iscript.pos, i.iscript.return_pos), (2, 1));
}

#[test]
fn goto_keeps_the_animation_and_start_resets_wait_and_return() {
    let (mut g, s, _) = one(
        vec![I::Call(2), I::Wait(5), I::Wait(9), I::Goto(0)],
        &[(A::Walking, 1)],
    );
    let image = images_of(&g, s)[0];
    assert_eq!(g.image(image).iscript.return_pos, 1);
    g.image_set_animation(image, A::Walking);
    let st = g.image(image).iscript;
    assert_eq!(
        (st.animation, st.wait, st.return_pos),
        (A::Walking as u8, 4, NO_RETURN)
    );
}

#[test]
fn refusal_rules() {
    let (mut g, s, _) = one(
        vec![I::Wait(7), I::Goto(0), I::Wait(3), I::Goto(2)],
        &[
            (A::Death, 2),
            (A::Walking, 2),
            (A::IsWorking, 2),
            (A::GndAttkInit, 2),
        ],
    );
    let image = images_of(&g, s)[0];
    let state = |g: &Game| g.image(image).iscript;

    // Walking while walking is refused: the wait keeps counting.
    g.image_set_animation(image, A::Walking);
    g.step_iscript(image);
    let before = state(&g);
    g.image_set_animation(image, A::Walking);
    assert_eq!(state(&g), before);
    // IsWorking likewise.
    g.image_set_animation(image, A::IsWorking);
    g.step_iscript(image);
    let before = state(&g);
    g.image_set_animation(image, A::IsWorking);
    assert_eq!(state(&g), before);
    // Without a full script, nothing above Death is accepted, but Death is.
    g.images[image].flags &= !image_flags::FULL_ISCRIPT;
    g.image_set_animation(image, A::GndAttkInit);
    assert_eq!(state(&g).animation, A::IsWorking as u8);
    g.image_set_animation(image, A::Death);
    assert_eq!(state(&g).animation, A::Death as u8);
    // Death while in Death is refused.
    g.step_iscript(image);
    let before = state(&g);
    g.image_set_animation(image, A::Death);
    assert_eq!(state(&g), before);
}

#[test]
fn repeat_attack_redirects_to_init_unless_already_attacking() {
    let (mut g, s, _) = one(
        vec![I::Wait(7), I::Goto(0)],
        &[
            (A::GndAttkInit, 0),
            (A::GndAttkRpt, 0),
            (A::AirAttkInit, 0),
            (A::AirAttkRpt, 0),
        ],
    );
    let image = images_of(&g, s)[0];
    let anim = |g: &Game| g.image(image).iscript.animation;
    g.image_set_animation(image, A::GndAttkRpt);
    assert_eq!(anim(&g), A::GndAttkInit as u8);
    g.image_set_animation(image, A::GndAttkRpt);
    assert_eq!(anim(&g), A::GndAttkRpt as u8);
    g.image_set_animation(image, A::GndAttkRpt);
    assert_eq!(anim(&g), A::GndAttkRpt as u8);
    // Ground and air are separate.
    g.image_set_animation(image, A::AirAttkRpt);
    assert_eq!(anim(&g), A::AirAttkInit as u8);
    g.image_set_animation(image, A::AirAttkRpt);
    assert_eq!(anim(&g), A::AirAttkRpt as u8);
}

#[test]
fn sprite_requests_skip_a_not_interruptible_sprite_unless_forced() {
    let (mut g, s, _) = one(vec![I::Wait(7), I::Goto(0)], &[(A::Walking, 0)]);
    let image = images_of(&g, s)[0];
    g.sprites[s].flags |= sprite_flags::NO_BREAK;
    g.sprite_set_animation(s, A::Walking, false);
    assert_eq!(g.image(image).iscript.animation, A::Init as u8);
    g.sprite_set_animation(s, A::Walking, true);
    assert_eq!(g.image(image).iscript.animation, A::Walking as u8);
}

/// Run-to-idle's table (orders spec 1.4 step 9), on a sprite of `sprite` whose main image is in
/// `from`.
fn run_to_idle_result(sprite: Option<SpriteId>, from: A) -> u8 {
    let [a] = actors(1, &[])[..] else {
        unreachable!()
    };
    let sprite = sprite.unwrap_or(a.sprite);
    let script = broodling_rules::generated::images::ISCRIPT
        [usize::from(broodling_rules::generated::sprites::IMAGE[sprite.index()])];
    let entries: Vec<(A, u16)> = (0..28u8).map(|n| (anim_of(n), 0)).collect();
    let p = program(vec![I::Wait(7), I::Goto(0)], &[(script, &entries)]);
    let mut g = game().with_program(p);
    let s = g.create_sprite(sprite, 50, 50, 0).unwrap();
    for i in images_of(&g, s) {
        g.images[i].flags |= image_flags::FULL_ISCRIPT;
        g.images[i].iscript.animation = from as u8;
    }
    g.units[Slot::new(0)].flingy.sprite = s;
    g.reset_unbreakable_iscript(Slot::new(0));
    g.image(images_of(&g, s)[0]).iscript.animation
}

/// Every animation slot, by number.
fn anim_of(n: u8) -> A {
    const ALL: [A; 28] = [
        A::Init,
        A::Death,
        A::GndAttkInit,
        A::AirAttkInit,
        A::Unused1,
        A::GndAttkRpt,
        A::AirAttkRpt,
        A::CastSpell,
        A::GndAttkToIdle,
        A::AirAttkToIdle,
        A::Unused2,
        A::Walking,
        A::WalkingToIdle,
        A::SpecialState1,
        A::SpecialState2,
        A::AlmostBuilt,
        A::Built,
        A::Landing,
        A::LiftOff,
        A::IsWorking,
        A::WorkingToIdle,
        A::WarpIn,
        A::Unused3,
        A::StarEditInit,
        A::Disable,
        A::Burrow,
        A::UnBurrow,
        A::Enable,
    ];
    ALL[usize::from(n)]
}

#[test]
fn run_to_idle_table() {
    let cases = [
        (None, A::GndAttkInit, A::GndAttkToIdle),
        (None, A::GndAttkRpt, A::GndAttkToIdle),
        (None, A::AirAttkInit, A::AirAttkToIdle),
        (None, A::AirAttkRpt, A::AirAttkToIdle),
        (None, A::CastSpell, A::WalkingToIdle),
        (None, A::SpecialState1, A::SpecialState1),
        (Some(SpriteId(0x1e9)), A::SpecialState1, A::WalkingToIdle),
        (None, A::AlmostBuilt, A::AlmostBuilt),
        (Some(SpriteId(0xef)), A::AlmostBuilt, A::GndAttkToIdle),
        (Some(SpriteId(0x8c)), A::AlmostBuilt, A::GndAttkToIdle),
        (Some(SpriteId(0xc2)), A::AlmostBuilt, A::GndAttkToIdle),
        (None, A::Walking, A::Walking),
    ];
    for (sprite, from, to) in cases {
        assert_eq!(
            run_to_idle_result(sprite, from),
            to as u8,
            "{sprite:?} {from:?}"
        );
    }
}

/// `IgnoreRest` with no target runs to idle, restarting this same image inline. The new
/// animation id sticks, but the outer call's stop overwrites the position and wait (iscript
/// spec 3).
#[test]
fn reentrant_restart_keeps_the_animation_but_not_the_position() {
    let [a] = actors(1, &[])[..] else {
        unreachable!()
    };
    let p = program(
        vec![
            I::Wait(9),
            I::Goto(0),
            // 2: GndAttkInit.
            I::IgnoreRest,
            I::Wait(7),
            I::Goto(0),
            // 5: GndAttkToIdle.
            I::SetPosition { x: 5, y: 5 },
            I::Wait(3),
            I::Goto(0),
        ],
        &[(
            a.script,
            &[(A::Init, 0), (A::GndAttkInit, 2), (A::GndAttkToIdle, 5)],
        )],
    );
    let mut g = game().with_program(p);
    let s = g.create_sprite(a.sprite, 50, 50, 0).unwrap();
    let unit = Slot::new(0);
    g.units[unit].flingy.sprite = s;
    g.context.unit = unit;
    g.context.flingy = FlingyRef::None;
    let image = images_of(&g, s)[0];
    g.image_set_animation(image, A::GndAttkInit);
    let i = g.image(image);
    assert_eq!(i.iscript.animation, A::GndAttkToIdle as u8);
    assert_eq!((i.iscript.pos, i.iscript.wait), (4, 6));
    assert_eq!(i.offset, (5, 5));
    // Run-to-idle switched the contexts to the unit and back.
    assert_eq!(g.context.flingy, FlingyRef::None);
}

/// `IgnoreRest` with an order target waits 10 and repeats itself.
#[test]
fn ignore_rest_with_a_target_repeats_every_11_frames() {
    let [a] = actors(1, &[])[..] else {
        unreachable!()
    };
    let p = program(vec![I::IgnoreRest, I::End], &[(a.script, &[(A::Init, 0)])]);
    let mut g = game().with_program(p);
    g.context.unit = Slot::new(0);
    g.units[Slot::new(0)].order_target.unit = Slot::new(1);
    let s = g.create_sprite(a.sprite, 50, 50, 0).unwrap();
    let image = images_of(&g, s)[0];
    assert_eq!(
        (g.image(image).iscript.pos, g.image(image).iscript.wait),
        (0, 10)
    );
}
