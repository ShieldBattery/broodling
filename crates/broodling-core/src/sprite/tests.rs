//! Creation, placement and pool behavior, pinned to real values where a dump gives them.

use super::*;
use crate::game::{Inexact, Pool};
use crate::limits::PoolLimits;
use crate::testkit::{actors, game, game_with, image_ids, images_of, plain_images, program};
use broodling_rules::iscript::{Animation as A, Instr as I};

/// As the real game holds it at frame 0: an SCV's sprite.
#[test]
fn scv_sprite_has_body_then_shadow() {
    let mut g = game();
    let s = g.create_sprite(SpriteId(239), 3832, 328, 0).unwrap();
    assert_eq!(image_ids(&g, s), [247, 248]);
    let [body, shadow] = images_of(&g, s)[..] else {
        unreachable!()
    };
    assert_eq!(g.sprite(s).main_image, body);
    let b = g.image(body);
    assert_eq!((b.flags, b.draw_function), (0x38, 0));
    assert_eq!((b.iscript.animation, b.iscript.wait), (A::Init as u8, 124));
    let sh = g.image(shadow);
    assert_eq!((sh.flags, sh.draw_function, sh.offset), (0x08, 10, (0, 7)));
    assert_eq!(sh.iscript.wait, 0);
    assert_eq!(g.inexact(), None);

    // Unit creation steps every image once more: the body is at 123.
    g.step_sprite(s);
    assert_eq!(g.image(body).iscript.wait, 123);
    assert_eq!(g.image(shadow).iscript.wait, 0);
}

/// A map doodad lone sprite.
#[test]
fn doodad_lone_sprite_57() {
    let mut g = game();
    let s = g.create_lone_sprite(SpriteId(57), 100, 100, 11).unwrap();
    assert_eq!(image_ids(&g, s), [667, 668]);
    let [a, b] = images_of(&g, s)[..] else {
        unreachable!()
    };
    assert_eq!((g.image(a).flags, g.image(a).iscript.wait), (0, 124));
    assert_eq!(
        (
            g.image(b).flags,
            g.image(b).draw_function,
            g.image(b).offset
        ),
        (0, 10, (0, 0))
    );
    assert_eq!(g.lone_sprites().collect::<Vec<_>>(), [s]);
}

/// Sprite 142's images both play frameset 20. The body plays it in Init;
/// the shadow follows it on its next step (unit creation's extra step, `unit-creation.md` 3.2).
#[test]
fn sprite_142_plays_frameset_20() {
    let mut g = game();
    let s = g.create_sprite(SpriteId(142), 100, 100, 0).unwrap();
    assert_eq!(image_ids(&g, s), [21, 22]);
    let [a, b] = images_of(&g, s)[..] else {
        unreachable!()
    };
    assert_eq!(g.image(a).frameset, 20);
    g.step_sprite(s);
    let (ia, ib) = (g.image(a), g.image(b));
    assert_eq!((ia.flags, ia.frameset, ia.frame), (0x30, 20, 20));
    assert_eq!((ib.draw_function, ib.frameset, ib.frame), (10, 20, 20));
}

/// The cursor marker, lone sprite 318, with one image 445. At game start its sprite is hidden
/// (0x20, visibility 0), but sprites.dat marks 318 visible: whatever creates the marker hides it
/// afterwards.
#[test]
fn cursor_marker_has_one_image() {
    let mut g = game();
    let s = g.create_lone_sprite(SpriteId(318), 0, 0, 0).unwrap();
    assert_eq!((g.sprite(s).flags, g.sprite(s).visibility), (0, 0xff));
    assert_eq!(image_ids(&g, s), [445]);
    assert_eq!(g.image(images_of(&g, s)[0]).flags, 0x10);
}

#[test]
fn creation_off_the_map_fails_exactly() {
    let mut g = game();
    assert_eq!(g.create_sprite(SpriteId(239), 4096, 0, 0), None);
    assert_eq!(g.create_sprite(SpriteId(239), 0, -1, 0), None);
    assert_eq!(g.pool_use().sprites, 0);
    assert_eq!(g.pool_use().images, 0);
    assert_eq!(g.inexact(), None);
}

/// Overlays go directly before their creator and underlays directly after (sprites spec 2.4).
#[test]
fn iscript_overlays_and_underlays_flank_their_creator() {
    let [a] = actors(1, &[])[..] else {
        unreachable!()
    };
    let imgs = plain_images(3, &[a.script]);
    let (over, under, under2) = (imgs[0], imgs[1], imgs[2]);
    let p = program(
        vec![
            I::ImageUnderlay {
                image: under2.0,
                x: 0,
                y: 0,
            },
            I::ImageOverlay {
                image: over.0,
                x: 1,
                y: 2,
            },
            I::ImageUnderlay {
                image: under.0,
                x: 0,
                y: 0,
            },
            I::Wait(1),
            I::Goto(3),
        ],
        &[
            (a.script, &[(A::Init, 0)]),
            (over.1, &[(A::Init, 3)]),
            (under.1, &[(A::Init, 3)]),
            (under2.1, &[(A::Init, 3)]),
        ],
    );
    let mut g = game().with_program(p);
    let s = g.create_sprite(a.sprite, 50, 50, 0).unwrap();
    // The second underlay goes directly after the creator, so before the first.
    assert_eq!(
        image_ids(&g, s),
        [over.0.0, a.image.0, under.0.0, under2.0.0]
    );
    assert_eq!(g.image(images_of(&g, s)[0]).offset, (1, 2));
}

#[test]
fn relative_insertion_goes_before_the_anchor_or_after_the_main_image() {
    let [a] = actors(1, &[])[..] else {
        unreachable!()
    };
    let imgs = plain_images(2, &[a.script]);
    let p = program(
        vec![I::Wait(1), I::Goto(0)],
        &[
            (a.script, &[(A::Init, 0)]),
            (imgs[0].1, &[(A::Init, 0)]),
            (imgs[1].1, &[(A::Init, 0)]),
        ],
    );
    let mut g = game().with_program(p);
    let s = g.create_sprite(a.sprite, 50, 50, 0).unwrap();
    let main = g.sprite(s).main_image;
    g.add_image_relative(s, imgs[0].0, (0, 0), Placement::AfterMain, 0);
    g.add_image_relative(s, imgs[1].0, (0, 0), Placement::Before(main), 0);
    assert_eq!(image_ids(&g, s), [imgs[1].0.0, a.image.0, imgs[0].0.0]);
}

/// `CreateGasOverlays(n)` puts smoke 0x1ae + n before its creator at the creator's offset plus
/// its special LO entry, and 0x1b3 + n once the context unit's resources are gone.
#[test]
fn gas_overlay_goes_before_its_creator() {
    // A geyser image with special LO entries.
    let geyser = (0..images::COUNT)
        .find(|&i| {
            broodling_rules::lo::overlay_offset(
                ImageId(i as u16),
                broodling_rules::lo::LoKind::Special,
                0,
                1,
            )
            .is_some()
                && images::USE_FULL_ISCRIPT[i] != 0
        })
        .map(|i| ImageId(i as u16))
        .unwrap();
    let sprite = (0..sprites::COUNT)
        .find(|&s| sprites::IMAGE[s] == geyser.0 && sprites::VISIBLE[s] != 0)
        .map(|s| SpriteId(s as u16));
    let Some(sprite) = sprite else { return };
    let scripts: Vec<u32> = [geyser.0, 0x1ae + 1, 0x1b3 + 1]
        .iter()
        .map(|&i| images::ISCRIPT[usize::from(i)])
        .collect();
    let entries: &[(A, u16)] = &[(A::Init, 0)];
    let mut table: Vec<(u32, &[(A, u16)])> = vec![(scripts[0], &[(A::Init, 2)])];
    for &s in &scripts[1..] {
        if table.iter().all(|t| t.0 != s) {
            table.push((s, entries));
        }
    }
    let p = program(
        vec![
            I::Wait(1),
            I::Goto(0),
            I::CreateGasOverlays(1),
            I::Wait(1),
            I::Goto(3),
        ],
        &table,
    );
    for (amount, smoke) in [(100, 0x1ae + 1), (0, 0x1b3 + 1)] {
        let mut g = game().with_program(p);
        g.context.unit = Slot::new(0);
        g.units[Slot::new(0)].resource.amount = amount;
        let s = g.create_sprite(sprite, 300, 300, 11).unwrap();
        assert_eq!(image_ids(&g, s), [smoke, geyser.0]);
        let lo =
            broodling_rules::lo::overlay_offset(geyser, broodling_rules::lo::LoKind::Special, 0, 1);
        assert_eq!(Some(g.image(images_of(&g, s)[0]).offset), lo);
    }
}

#[test]
fn image_pool_exhaustion_fails_the_image_and_is_reported() {
    let limits = PoolLimits {
        images: 1,
        ..PoolLimits::EXTENDED
    };
    let mut g = game_with(limits);
    // The SCV's body takes the only image; its shadow underlay fails.
    let s = g.create_sprite(SpriteId(239), 100, 100, 0).unwrap();
    assert_eq!(image_ids(&g, s), [247]);
    assert_eq!(
        g.inexact().unwrap().reason,
        Inexact::PoolExhausted(Pool::Images)
    );
    // No image at all: the sprite fails and its slot is returned.
    assert_eq!(g.create_sprite(SpriteId(239), 100, 100, 0), None);
    assert_eq!(g.pool_use().sprites, 1);
}

/// The unit types that can leave a fog sprite (a building, a trap or a door) and whose sprite's
/// Init, which a fog sprite runs, draws from the synced random number generator.
#[test]
fn fog_eligible_types_whose_sprite_init_draws() {
    use broodling_rules::generated::{flingy, units};
    let mut drawing = Vec::new();
    for t in 0..units::FLINGY.len() {
        let building =
            units::SPECIAL_ABILITY_FLAGS[t] & broodling_rules::special_ability::BUILDING != 0;
        if !building && !(0xcb..=0xd5).contains(&t) {
            continue;
        }
        let sprite = flingy::SPRITE[usize::from(units::FLINGY[t])];
        let mut g = game();
        let before = g.rng.draws();
        let _ = g.create_sprite(SpriteId(sprite), 100, 100, 11);
        if g.rng.draws() != before {
            drawing.push((t, sprite));
        }
    }
    // The 17 unused or marker types ShieldBattery names, every one the Scout placeholder.
    let types: Vec<usize> = drawing.iter().map(|d| d.0).collect();
    assert_eq!(
        types,
        [
            119, 121, 145, 153, 158, 161, 179, 180, 181, 182, 183, 185, 186, 187, 191, 192, 193
        ]
    );
    assert!(
        drawing
            .iter()
            .all(|d| SpriteId(d.1) == crate::visibility::SCOUT_PLACEHOLDER)
    );
}

/// The fog reserve is ShieldBattery's to waive: none under `ClientOnlySpritePool` (logic
/// version 7), unchanged below it.
#[test]
fn the_fog_reserve_is_zero_under_the_client_only_sprite_pool() {
    let mut g = game();
    let s = g.create_sprite(SpriteId(239), 100, 100, 0).unwrap();
    g.fog_reserve.landed(Some(s.index()));
    g.fog_reserve.landed(None);
    let v = |version| crate::setup::LogicVersion {
        version,
        disabled: 0,
    };
    g.play.logic = v(6);
    assert_eq!(g.fog_reserve(), (2, 2));
    g.play.logic = v(7);
    assert_eq!(g.fog_reserve(), (0, 0));
}

#[test]
fn a_fog_copy_can_reserve_more_than_255_images() {
    let mut g = game_with(PoolLimits {
        images: 512,
        ..PoolLimits::EXTENDED
    });
    let depot = g
        .create_unit(broodling_rules::UnitId(0x6d), 320, 320, 11)
        .unwrap();
    let sprite = g.unit(depot).flingy.sprite.get().unwrap();
    let add = |g: &mut crate::game::Game| {
        g.add_image_relative(sprite, ImageId(248), (0, 0), Placement::AfterMain, 0)
            .unwrap();
    };
    for _ in g.sprite_images(sprite).count()..256 {
        add(&mut g);
    }
    assert_eq!(g.sprite_images(sprite).count(), 256);
    assert_eq!(g.inexact(), None);
    assert_eq!(g.fog_reserve(), (1, 256));
    // The next allocation leaves only 255 slots for the copy.
    add(&mut g);
    assert_eq!(
        g.inexact().unwrap().reason,
        Inexact::PoolExhausted(Pool::Images)
    );
}

#[test]
fn sprite_pool_exhaustion_is_reported() {
    let mut g = game_with(PoolLimits {
        sprites: 0,
        ..PoolLimits::EXTENDED
    });
    assert_eq!(g.create_sprite(SpriteId(239), 100, 100, 0), None);
    assert_eq!(
        g.inexact().unwrap().reason,
        Inexact::PoolExhausted(Pool::Sprites)
    );
}

/// The lone sprite pool is synced: running out of records is exact behavior.
#[test]
fn lone_sprite_pool_exhaustion_is_silent() {
    let mut g = game_with(PoolLimits {
        lone_sprites: 1,
        ..PoolLimits::EXTENDED
    });
    assert!(g.create_lone_sprite(SpriteId(57), 10, 10, 0).is_some());
    assert_eq!(g.create_lone_sprite(SpriteId(57), 10, 10, 0), None);
    assert_eq!(g.inexact(), None);
    assert_eq!(g.pool_use().sprites, 1);
}

/// Lone sprites are linked after the head of the active list: 1, N, N-1, ..., 2.
#[test]
fn lone_sprites_list_in_second_position_order() {
    let mut g = game();
    let made: Vec<Slot> = (0..4)
        .map(|i| g.create_lone_sprite(SpriteId(57), 10 + i, 10, 0).unwrap())
        .collect();
    let listed: Vec<Slot> = g.lone_sprites().collect();
    assert_eq!(listed, [made[0], made[3], made[2], made[1]]);
}

use broodling_rules::generated::{images, sprites};
use broodling_rules::{ImageId, SpriteId};
