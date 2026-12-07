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

    // A new facing changes both frames and keeps the sleep.
    g.sprite_set_facing_direction(s, 0x40);
    assert_eq!(g.sleep_slept(s), 0);
    g.step_sprite(s);
    assert_eq!(g.sleep_slept(s), 1);
    assert_eq!(g.image(body).iscript.wait, 99);
    assert_eq!(g.image(shadow).frame, g.image(body).frame);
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
