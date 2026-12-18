//! The per-frame walk, image and sprite ending, and the draw-function transitions.

use super::*;
use crate::game::{FlingyRef, Inexact};
use crate::limits::PoolLimits;
use crate::testkit::{actors, game, game_with, image_ids, images_of, plain_images, program};
use crate::unit::status;
use broodling_rules::iscript::{Animation as A, Instr as I};

/// Images made by the image being stepped are not stepped in that walk; images further down
/// the list are.
#[test]
fn created_images_are_not_stepped_in_the_same_walk() {
    let [a] = actors(1, &[])[..] else {
        unreachable!()
    };
    let imgs = plain_images(3, &[a.script]);
    let (over, under, tail) = (imgs[0], imgs[1], imgs[2]);
    let p = program(
        vec![
            // 0: the actor's Init: make a tail underlay, then wait a frame.
            I::ImageUnderlay {
                image: tail.0,
                x: 0,
                y: 0,
            },
            I::Wait(1),
            // 2: next frame: an overlay and an underlay, then idle.
            I::ImageOverlay {
                image: over.0,
                x: 0,
                y: 0,
            },
            I::ImageUnderlay {
                image: under.0,
                x: 0,
                y: 0,
            },
            I::Wait(50),
            I::Goto(4),
            // 6: everyone else: wait 10 frames, forever.
            I::Wait(10),
            I::Goto(6),
        ],
        &[
            (a.script, &[(A::Init, 0)]),
            (over.1, &[(A::Init, 6)]),
            (under.1, &[(A::Init, 6)]),
            (tail.1, &[(A::Init, 6)]),
        ],
    );
    let mut g = game().with_program(p);
    let s = g.create_sprite(a.sprite, 50, 50, 0).unwrap();
    assert_eq!(g.step_sprite(s), SpriteStep::Alive);
    assert_eq!(image_ids(&g, s), [over.0.0, a.image.0, under.0.0, tail.0.0]);
    let waits: Vec<u8> = images_of(&g, s)
        .iter()
        .map(|&i| g.image(i).iscript.wait)
        .collect();
    // The new overlay and underlay ran only Init (wait 9); the tail was stepped (9 - 1).
    assert_eq!(waits, [9, 49, 9, 8]);
}

/// A sprite whose last image ends during its walk is freed there; a lone sprite's record
/// follows it.
#[test]
fn last_image_ending_frees_the_sprite_and_the_lone_record() {
    let [a] = actors(1, &[])[..] else {
        unreachable!()
    };
    let p = program(vec![I::Wait(2), I::End], &[(a.script, &[(A::Init, 0)])]);
    let mut g = game().with_program(p);
    let s = g.create_lone_sprite(a.sprite, 50, 50, 0).unwrap();
    g.step_lone_sprites();
    assert_eq!(g.pool_use().sprites, 1);
    g.step_lone_sprites();
    let u = g.pool_use();
    assert_eq!((u.sprites, u.images, u.lone_sprites), (0, 0, 0));
    assert_eq!(g.lone_sprites().count(), 0);
    assert!(!g.sprites.is_live(s));
    assert_eq!(g.inexact(), None);
}

/// `Wait(0)` wraps to 256 frames.
#[test]
fn wait_zero_is_256_frames() {
    let [a] = actors(1, &[])[..] else {
        unreachable!()
    };
    let p = program(vec![I::Wait(0), I::End], &[(a.script, &[(A::Init, 0)])]);
    let mut g = game().with_program(p);
    let s = g.create_sprite(a.sprite, 50, 50, 0).unwrap();
    for _ in 0..255 {
        assert_eq!(g.step_sprite(s), SpriteStep::Alive);
    }
    assert_eq!(g.step_sprite(s), SpriteStep::Freed);
}

/// A main image that ends while others live leaves the reference dangling into the image free
/// list (sprites spec 3.4). The record is followed, so the underlay's main image test reads it
/// exactly; once fog sprites may have moved it, the read is reported.
#[test]
fn main_image_ending_first_dangles() {
    let [a] = actors(1, &[])[..] else {
        unreachable!()
    };
    let [b] = plain_images(1, &[a.script])[..] else {
        unreachable!()
    };
    let p = program(
        vec![
            I::ImageUnderlay {
                image: b.0,
                x: 0,
                y: 0,
            },
            I::Wait(1),
            I::End,
            // 3: the underlay asks whether it is the main image, every frame.
            I::Wait(1),
            I::PowerupConditionalJump(3),
            I::Goto(3),
        ],
        &[(a.script, &[(A::Init, 0)]), (b.1, &[(A::Init, 3)])],
    );
    let mut g = game().with_program(p);
    let s = g.create_sprite(a.sprite, 50, 50, 0).unwrap();
    g.step_sprite(s);
    assert!(g.sprite(s).main_image_ended);
    assert_eq!(image_ids(&g, s), [b.0.0]);
    assert!(matches!(
        g.ended_main_record(s),
        Some(MainRecord::Free { position: 2, .. })
    ));
    g.step_sprite(s);
    assert_eq!(g.inexact(), None);
    // A fog sprite's image could have taken the record.
    g.dangling.forget_free(1);
    g.step_sprite(s);
    assert_eq!(g.inexact().unwrap().reason, Inexact::DanglingMainImage);
}

/// An End reached through an inline request empties the sprite without freeing it: the next
/// step returns `Empty` and the slot stays used (sprites spec 3.2). With at most one other free
/// image the request's walk stops at the ended image, exactly, and later images never get it.
#[test]
fn ending_inline_leaks_the_sprite_and_stops_the_request() {
    let [a] = actors(1, &[])[..] else {
        unreachable!()
    };
    let [b] = plain_images(1, &[a.script])[..] else {
        unreachable!()
    };
    let p = program(
        vec![
            I::ImageUnderlay {
                image: b.0,
                x: 0,
                y: 0,
            },
            I::Wait(1),
            I::Goto(1),
            I::End,
        ],
        &[
            (a.script, &[(A::Init, 0), (A::Death, 3)]),
            (b.1, &[(A::Init, 1), (A::Death, 1)]),
        ],
    );
    let mut g = game_with(PoolLimits {
        images: 2,
        ..PoolLimits::EXTENDED
    })
    .with_program(p);
    let s = g.create_sprite(a.sprite, 50, 50, 0).unwrap();
    let under = images_of(&g, s)[1];
    g.sprite_set_animation(s, A::Death, true);
    assert_eq!(g.inexact(), None);
    assert_eq!(g.image(under).iscript.animation, A::Init as u8);

    // With the underlay gone too, the sprite is empty but never freed.
    g.end_image(under);
    assert_eq!(g.step_sprite(s), SpriteStep::Empty);
    assert_eq!(g.pool_use().sprites, 1);
}

/// The same with free images to walk into is the freed-image hazard (sprites spec 3.6).
#[test]
fn death_request_ending_an_image_with_free_images_is_reported() {
    let [a] = actors(1, &[])[..] else {
        unreachable!()
    };
    let p = program(
        vec![I::Wait(1), I::Goto(0), I::End],
        &[(a.script, &[(A::Init, 0), (A::Death, 2)])],
    );
    let mut g = game().with_program(p);
    let s = g.create_sprite(a.sprite, 50, 50, 0).unwrap();
    g.sprite_set_animation(s, A::Death, true);
    assert_eq!(g.inexact().unwrap().reason, Inexact::FreedImageWalk);
    assert_eq!(g.step_sprite(s), SpriteStep::Empty);
}
fn cloaking_game(draw_function: u8, level: u8) -> (crate::game::Game, Slot) {
    let [a] = actors(1, &[])[..] else {
        unreachable!()
    };
    let p = program(vec![I::Wait(1), I::Goto(0)], &[(a.script, &[(A::Init, 0)])]);
    let mut g = game().with_program(p);
    let s = g.create_sprite(a.sprite, 50, 50, 0).unwrap();
    let image = images_of(&g, s)[0];
    g.images[image].draw_function = draw_function;
    g.images[image].draw_param = DrawParam { level, timer: 0 };
    g.context.unit = Slot::new(0);
    g.context.flingy = FlingyRef::Unit(Slot::new(0));
    (g, s)
}

/// A cloak from level 0 finishes on its 29th update and sets the unit's invisibility flags.
#[test]
fn cloak_finishes_on_the_29th_update() {
    let (mut g, s) = cloaking_game(draw::CLOAKING, 0);
    for _ in 0..28 {
        g.step_sprite(s);
    }
    let image = images_of(&g, s)[0];
    assert_eq!(g.image(image).draw_function, draw::CLOAKING);
    assert_eq!(g.units[Slot::new(0)].status_flags & status::INVISIBILITY, 0);
    g.step_sprite(s);
    assert_eq!(g.image(image).draw_function, draw::CLOAKED);
    assert_eq!(g.units[Slot::new(0)].invisibility(), 3);
}

/// A decloak at level 0 finishes on its first update and clears the flags.
#[test]
fn decloak_from_level_zero_finishes_at_once() {
    let (mut g, s) = cloaking_game(draw::DECLOAKING, 0);
    g.units[Slot::new(0)].status_flags |= status::INVISIBILITY;
    g.step_sprite(s);
    let image = images_of(&g, s)[0];
    assert_eq!(g.image(image).draw_function, draw::NORMAL);
    assert_eq!(g.units[Slot::new(0)].invisibility(), 0);
}

/// The warp flash signals on its 48th update, starting Death, and on every third after.
#[test]
fn warp_flash_signals_on_the_48th_update() {
    let [a] = actors(1, &[])[..] else {
        unreachable!()
    };
    let p = program(
        vec![I::Wait(1), I::Goto(0), I::Wait(100), I::Goto(2)],
        &[(a.script, &[(A::Init, 0), (A::Death, 2)])],
    );
    let mut g = game().with_program(p);
    let s = g.create_sprite(a.sprite, 50, 50, 0).unwrap();
    let image = images_of(&g, s)[0];
    g.set_draw_function(image, draw::WARP_FLASH);
    g.context.flingy = FlingyRef::Unit(Slot::new(0));
    let signal = |g: &crate::game::Game| g.units[Slot::new(0)].flingy.order_signal;
    for _ in 0..47 {
        g.step_sprite(s);
    }
    assert_eq!(signal(&g), 0);
    g.step_sprite(s);
    assert_eq!(signal(&g), 1);
    assert_eq!(g.image(image).iscript.animation, A::Death as u8);
    g.units[Slot::new(0)].flingy.order_signal = 0;
    for _ in 0..2 {
        g.step_sprite(s);
    }
    assert_eq!(signal(&g), 0);
    g.step_sprite(s);
    assert_eq!(signal(&g), 1);
}

/// A direction change re-applies the warp flash's parameter.
#[test]
fn direction_change_restarts_a_warp_flash() {
    let (mut g, s) = cloaking_game(draw::NORMAL, 0);
    let image = images_of(&g, s)[0];
    g.set_draw_function(image, draw::WARP_FLASH);
    g.images[image].draw_param = DrawParam {
        level: 0x3e,
        timer: 0,
    };
    g.image_set_direction_index(image, 5);
    assert_eq!(g.image(image).draw_param, draw::WARP_FLASH_PARAM);
    assert_eq!(g.image(image).direction, 5);
}

/// A sleeping sprite reports at every step the waits an eager walk would hold, and a new facing
/// catches it up without waking it.
#[test]
fn a_sleeping_sprite_reports_the_waits_it_would_hold() {
    let mut g = game();
    // An SCV: the body waits 124 in Init; the shadow follows it in a loop.
    let s = g.create_sprite(SpriteId(239), 3832, 328, 0).unwrap();
    let [body, shadow] = images_of(&g, s)[..] else {
        unreachable!()
    };
    for want in (100..124).rev() {
        g.step_sprite(s);
        assert_eq!(g.image(body).iscript.wait, want);
        assert_eq!(g.image(shadow).iscript.wait, 0);
    }
    assert_eq!(g.sleep_slept(s), 23);
    let exported = g.export();
    assert_eq!(exported.sprites[0].images[0].iscript.wait, 100);

    // A new facing catches the sprite up without waking it, so the next walk sleeps again.
    g.sprite_set_facing_direction(s, 0x40);
    assert_eq!(g.sleep_slept(s), 0);
    g.step_sprite(s);
    assert_eq!(g.sleep_slept(s), 1);
    assert_eq!(g.image(body).iscript.wait, 99);
    assert_eq!(g.image(body).direction, 8);
    assert_eq!(g.image(shadow).frame, g.image(body).frame);
    assert_eq!(g.image(shadow).direction, 8);
}

/// Facing changes on a sleeping sprite (both a directional body+shadow sprite and interleaved
/// turns) read identically to an eager walk at every step.
#[test]
fn facing_changes_on_sleeping_sprite_match_eager() {
    let mut g = game();
    let s = g.create_sprite(SpriteId(239), 3832, 328, 0).unwrap();
    let mut eager = g.clone();
    let [body, shadow] = images_of(&g, s)[..] else {
        unreachable!()
    };
    g.sprite_set_animation(s, A::Walking, false);
    eager.sprite_set_animation(s, A::Walking, false);
    let mut longest = 0;
    for step in 0..300u32 {
        if step % 7 == 2 {
            let facing = (step * 19) as u8;
            g.sprite_set_facing_direction(s, facing);
            eager.sprite_set_facing_direction(s, facing);
        }
        g.step_sprite(s);
        eager.wake_sprite(s);
        eager.step_sprite(s);
        longest = longest.max(g.sleep_slept(s));
        assert_eq!(g.image(body), eager.image(body), "body at step {step}");
        assert_eq!(
            g.image(shadow),
            eager.image(shadow),
            "shadow at step {step}"
        );
    }
    // Each new facing catches the sprite up; it sleeps through the walks between them.
    assert!(longest >= 7, "slept at most {longest} walks");
    assert_eq!(g.inexact(), None);
}

/// A carrying Drone (cycling framesets with a `SPECIAL_OFFSET` cargo overlay before its main
/// image) handles straight-line and turning facing updates across slept walks identically to an
/// eager twin.
#[test]
fn facing_with_special_offset_cargo_matches_eager() {
    let mut g = game();
    // Drone sprite (140): body img 17 (cycles framesets 0..68 while walking) + shadow img 18.
    let s = g.create_sprite(SpriteId(140), 500, 500, 0).unwrap();
    let main = g.sprite(s).main_image;
    let cargo = g
        .add_image_relative(s, ImageId(0x18d), (0, 0), Placement::Before(main), 0)
        .unwrap();
    g.images[cargo].flags |= image_flags::SPECIAL_OFFSET;
    g.update_special_offset(cargo);
    g.sprite_set_animation(s, A::Walking, false);
    let mut eager = g.clone();
    let imgs = images_of(&g, s);
    assert_eq!(imgs.len(), 3);
    let mut longest = 0;
    for step in 0..300u32 {
        // Alternate straight runs (same facing for several frames) and turns.
        let facing = ((step / 5) * 19) as u8;
        g.sprite_set_facing_direction(s, facing);
        eager.sprite_set_facing_direction(s, facing);
        g.step_sprite(s);
        eager.wake_sprite(s);
        eager.step_sprite(s);
        longest = longest.max(g.sleep_slept(s));
        for &i in &imgs {
            assert_eq!(g.image(i), eager.image(i), "image {i:?} at step {step}");
        }
    }
    // A facing it already holds leaves it asleep through each straight run.
    assert!(longest >= 5, "slept at most {longest} walks");
    assert_eq!(g.inexact(), None);
}

/// Walks that only play frames are slept and replayed when read: every image reads at every step
/// as it does in a twin walked in full each frame, through frame cycles, followers before and
/// after the main image and facings set in between.
#[test]
fn slept_drawing_walks_read_as_full_walks() {
    let [a] = actors(1, &[])[..] else {
        unreachable!()
    };
    let imgs = plain_images(2, &[a.script]);
    let (over, under) = (imgs[0], imgs[1]);
    let p = program(
        vec![
            // 0: the actor's Init: an engine overlay and a follower underlay.
            I::ImageOverlay {
                image: over.0,
                x: 0,
                y: 0,
            },
            I::ImageUnderlay {
                image: under.0,
                x: 0,
                y: 0,
            },
            // 2: a frame cycle, with a long rest the overlay cycles through.
            I::PlayFrame(17),
            I::Wait(2),
            I::PlayFrame(34),
            I::Wait(90),
            I::Goto(2),
            // 7: the overlay: alternate engine framesets every frame.
            I::EngineSet(0),
            I::Wait(1),
            I::EngineSet(1),
            I::Wait(1),
            I::Goto(7),
            // 12: the underlay: a follow loop.
            I::Wait(1),
            I::FollowMainGraphic,
            I::Goto(12),
        ],
        &[
            (a.script, &[(A::Init, 0)]),
            (over.1, &[(A::Init, 7)]),
            (under.1, &[(A::Init, 12)]),
        ],
    );
    let mut g = game().with_program(p);
    let s = g.create_sprite(a.sprite, 50, 50, 0).unwrap();
    let mut eager = g.clone();
    let images = images_of(&g, s);
    assert_eq!(images.len(), 3);
    for step in 0..400u32 {
        if step % 137 == 5 {
            let facing = (step * 29) as u8;
            g.sprite_set_facing_direction(s, facing);
            eager.sprite_set_facing_direction(s, facing);
        }
        g.step_sprite(s);
        eager.wake_sprite(s);
        eager.step_sprite(s);
        for &i in &images {
            assert_eq!(g.image(i), eager.image(i), "image {i:?} at step {step}");
        }
    }
    assert!(g.sleep_slept(s) > 0);
    assert_eq!(g.inexact(), None);
}

/// An ended main image's record taken by an image of another sprite is read as that image
/// holds it, the walks its own sprite slept included.
#[test]
fn a_taken_main_record_in_a_sleeping_sprite_is_read_caught_up() {
    let [a] = actors(1, &[])[..] else {
        unreachable!()
    };
    let p = program(
        vec![
            I::PlayFrame(17),
            I::Wait(2),
            I::PlayFrame(34),
            I::Wait(3),
            I::Goto(0),
        ],
        &[(a.script, &[(A::Init, 0)])],
    );
    let mut g = game().with_program(p);
    let other = g.create_sprite(a.sprite, 50, 50, 0).unwrap();
    let s = g.create_sprite(a.sprite, 90, 90, 0).unwrap();
    let [occupant] = images_of(&g, other)[..] else {
        unreachable!()
    };
    g.sprites[s].main_image_ended = true;
    g.dangling.insert(s, MainRecord::Taken(occupant));
    let mut eager = g.clone();
    for _ in 0..2 {
        g.step_sprite(other);
        eager.wake_sprite(other);
        eager.step_sprite(other);
    }
    assert!(g.sleep_slept(other) > 0);
    assert_ne!(g.images[occupant].frameset, eager.images[occupant].frameset);
    assert_eq!(g.main_image_for_read(s), Some(occupant));
    assert_eq!(g.images[occupant], eager.images[occupant]);
}

/// A long sleep under a main image that runs often replays through whole cycles of both
/// images' states: every image reads at every step as it does in a twin walked in full.
#[test]
fn long_sleeps_replay_through_cycles_of_the_main_image() {
    let [a] = actors(1, &[])[..] else {
        unreachable!()
    };
    let imgs = plain_images(2, &[a.script]);
    let (over, under) = (imgs[0], imgs[1]);
    let p = program(
        vec![
            I::ImageOverlay {
                image: over.0,
                x: 0,
                y: 0,
            },
            I::ImageUnderlay {
                image: under.0,
                x: 0,
                y: 0,
            },
            // 2: the main image's frame cycle, five walks long.
            I::PlayFrame(17),
            I::Wait(2),
            I::PlayFrame(34),
            I::Wait(3),
            I::Goto(2),
            // 7: the overlay: an engine frameset every third walk.
            I::EngineSet(0),
            I::Wait(3),
            I::EngineSet(1),
            I::Wait(3),
            I::Goto(7),
            // 12: the underlay: a follow loop.
            I::Wait(1),
            I::FollowMainGraphic,
            I::Goto(12),
        ],
        &[
            (a.script, &[(A::Init, 0)]),
            (over.1, &[(A::Init, 7)]),
            (under.1, &[(A::Init, 12)]),
        ],
    );
    let mut g = game().with_program(p);
    let s = g.create_sprite(a.sprite, 50, 50, 0).unwrap();
    let mut eager = g.clone();
    let images = images_of(&g, s);
    let mut longest = 0;
    for step in 0..900u32 {
        g.step_sprite(s);
        eager.wake_sprite(s);
        eager.step_sprite(s);
        for &i in &images {
            assert_eq!(g.image(i), eager.image(i), "image {i:?} at step {step}");
        }
        longest = longest.max(g.sleep_slept(s));
    }
    assert!(longest > 200);
    assert_eq!(g.inexact(), None);
}

/// A main image whose frame is not `frameset + direction` when its sprite falls asleep (an
/// imported record can hold one) replays as a twin walked in full reads it.
#[test]
fn a_main_image_with_a_frame_off_its_frameset_replays_exactly() {
    let [a] = actors(1, &[])[..] else {
        unreachable!()
    };
    let p = program(
        vec![
            I::PlayFrame(17),
            I::Wait(2),
            I::PlayFrame(34),
            I::Wait(3),
            I::Goto(0),
        ],
        &[(a.script, &[(A::Init, 0)])],
    );
    let mut g = game().with_program(p);
    let s = g.create_sprite(a.sprite, 50, 50, 0).unwrap();
    let [main] = images_of(&g, s)[..] else {
        unreachable!()
    };
    g.images[main].frame = 99;
    let mut eager = g.clone();
    let mut longest = 0;
    for step in 0..40u32 {
        g.step_sprite(s);
        eager.wake_sprite(s);
        eager.step_sprite(s);
        if step % 13 == 12 {
            // Catch up while the frame is still off its frameset.
            g.catch_up(s);
        }
        assert_eq!(g.image(main), eager.image(main), "at step {step}");
        longest = longest.max(g.sleep_slept(s));
    }
    assert!(longest >= 12);
    assert_eq!(g.inexact(), None);
}

/// A game running `instrs`, whose script for the sprite `sprite` starts at 0 as Init, plus
/// `entries`, and whose script for a second image starts at `second_init` as Init. The sprite
/// belongs to unit 0, the context unit, which faces 0. The second image is added after the main
/// image. Returns the game, the sprite, its main image and the second image.
fn turning_game(
    sprite: SpriteId,
    instrs: Vec<I>,
    entries: &[(A, u16)],
    second_init: u16,
) -> (crate::game::Game, Slot, Slot, Slot) {
    use broodling_rules::generated::{images, sprites};
    let script = images::ISCRIPT[usize::from(sprites::IMAGE[sprite.index()])];
    let [(second_id, second_script)] = plain_images(1, &[script])[..] else {
        unreachable!()
    };
    let mut all = vec![(A::Init, 0)];
    all.extend_from_slice(entries);
    let p = program(
        instrs,
        &[(script, &all), (second_script, &[(A::Init, second_init)])],
    );
    let mut g = game().with_program(p);
    let s = g.create_sprite(sprite, 500, 500, 0).unwrap();
    let main = g.sprite(s).main_image;
    let second = g
        .add_image_relative(s, second_id, (0, 0), Placement::AfterMain, 0)
        .unwrap();
    g.images[second].flags &= !(image_flags::DIRECTIONAL | image_flags::SPECIAL_OFFSET);
    let unit = Slot::new(0);
    g.units[unit].flingy.sprite = s;
    g.context.unit = unit;
    assert_eq!(images_of(&g, s), [main, second]);
    (g, s, main, second)
}

/// A re-facing made by a script during a full walk, then one made between walks while the
/// sprite sleeps in a follow loop. The expected values are the eager ones: each re-facing
/// applies at once to the directional images, and every walk's `FollowMainGraphic` then copies
/// the main image's direction to the second image, which has no directional frames.
#[test]
fn a_facing_after_a_turn_in_a_walk_reaches_a_follower() {
    let [a] = actors(1, &[])[..] else {
        unreachable!()
    };
    let (mut g, s, main, second) = turning_game(
        a.sprite,
        vec![
            // 0: the main image turns in its first walk, then only waits.
            I::Wait(1),
            I::TurnClockwise(1),
            I::Wait(1),
            I::Wait(1),
            I::Goto(3),
            // 5: the second image: a run that does not draw, then a follow loop.
            I::Wait(1),
            I::SetHorizontalPosition(0),
            I::Wait(1),
            I::FollowMainGraphic,
            I::Wait(1),
            I::Goto(8),
        ],
        &[],
        5,
    );
    g.step_sprite(s);
    assert_eq!(g.image(main).direction, 1);
    // Facing 0x60 is direction index 12.
    g.sprite_set_facing_direction(s, 0x60);
    for _ in 0..3 {
        g.step_sprite(s);
    }
    assert_eq!(g.sleep_slept(s), 3);
    let (m, i) = (g.image(main), g.image(second));
    assert_eq!(m.direction, 12);
    assert_eq!((i.direction, i.frame), (12, m.frame));
    assert_eq!(g.inexact(), None);
}

/// The Drone, whose special overlay table differs between frames 1 and 2, turns to direction
/// index 1 and then plays frameset 1 in the same run, either in a walk or in an animation
/// started outside one. A re-facing to the same index afterwards re-reads the overlay's special
/// offset from the main image's frame, 2, as an eager re-facing does.
#[test]
fn a_turn_then_a_frame_in_one_run_keeps_special_offsets_exact() {
    use broodling_rules::lo::{self, LoKind};
    let drone = SpriteId(140);
    for in_walk in [true, false] {
        let (mut g, s, main, overlay) = turning_game(
            drone,
            vec![
                // 0: Init; 1: Walking.
                I::Wait(1),
                I::TurnClockwise(1),
                I::PlayFrame(1),
                I::Wait(1),
                I::Wait(1),
                I::Goto(4),
                // 6: the overlay waits.
                I::Wait(1),
                I::Goto(6),
            ],
            &[(A::Walking, 1)],
            6,
        );
        g.images[overlay].flags |= image_flags::SPECIAL_OFFSET;
        let id = g.image(main).id;
        let special = |frame| lo::overlay_offset(id, LoKind::Special, frame, 0);
        assert_ne!(special(1), special(2));
        if in_walk {
            g.step_sprite(s);
        } else {
            g.image_set_animation(main, A::Walking);
        }
        let m = g.image(main);
        assert_eq!((m.direction, m.frame, m.flipped()), (1, 2, false));
        g.sprite_set_facing_direction(s, 8);
        assert_eq!(
            Some(g.image(overlay).offset),
            special(2),
            "in a walk: {in_walk}"
        );
        assert_eq!(g.inexact(), None);
    }
}
