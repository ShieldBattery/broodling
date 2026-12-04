//! Each unit's sprite and images, the lone sprites in list order, and pool use.
//!
//! Sprite and image slot identity is not observable (kernel spec 4), so sprites are matched
//! through their unit or their lone sprite list position, and images by list position.

use super::Comparison;
use crate::snapshot::unsynced::{DRAWFUNC_REMAP, SPRITE_FLAGS_LOCAL, is_local_image};
use crate::snapshot::{self as snap, Snapshot, SpriteSnap};
use broodling_core::Game;
use broodling_core::list::Slot;
use broodling_core::sprite::{MainRecord, NO_RETURN};
use broodling_rules::generated::iscript::{INSTR_OFFSETS, SCRIPTS};

/// A script position as the game stores it: a byte offset into `iscript.bin`, 0 for none.
fn offset(index: u16) -> u16 {
    if index == NO_RETURN {
        0
    } else {
        INSTR_OFFSETS[usize::from(index)]
    }
}

pub(super) fn compare(c: &mut Comparison, g: &Game, s: &Snapshot) {
    for real in &s.units {
        let at = format!("unit {} (type {:#x})", real.slot, real.unit_id);
        let ours = g.units[Slot::new(real.slot)].flingy.sprite;
        if let (Some(rs), true) = (real.sprite.and_then(|i| s.sprite(i)), ours.is_some()) {
            let size =
                broodling_core::sprite::unit_sprite_size(g.units[Slot::new(real.slot)].unit_id);
            sprite_sized(c, g, s, &format!("{at} sprite"), ours, rs, size);
        }
    }
    let real: Vec<&SpriteSnap> = s
        .lone_sprites
        .iter()
        .filter_map(|l| l.sprite.and_then(|i| s.sprite(i)))
        .collect();
    let ours: Vec<Slot> = g.lone_sprites().collect();
    c.check("lone.count", "lone sprites", real.len(), ours.len());
    for (i, (r, &o)) in real.iter().zip(&ours).enumerate() {
        sprite(
            c,
            g,
            s,
            &format!("lone sprite {i} (id {})", r.sprite_id),
            o,
            r,
        );
    }
    // Fog sprites, the sprites and images they own and the local images take pool slots by the
    // local player's vision (unsynced): the game's free counts are corrected for them.
    let fog_sprites = s.sprites.iter().filter(|x| x.fog).count();
    let local_images = s
        .images
        .iter()
        .filter(|x| x.fog || is_local_image(x.image_id))
        .count();
    let used = g.pool_use();
    let l = g.limits();
    let free = |cap: u32, used: u32| (cap - used) as usize;
    c.check(
        "pool.free",
        "sprites",
        s.free.sprites + fog_sprites,
        free(l.sprites, used.sprites),
    );
    c.check(
        "pool.free",
        "images",
        s.free.images + local_images,
        free(l.images, used.images),
    );
    c.check(
        "pool.free",
        "lone sprites",
        s.free.lone_sprites,
        free(l.lone_sprites, used.lone_sprites),
    );
    c.check(
        "pool.free",
        "orders",
        s.free.orders,
        free(l.orders, g.orders_used()),
    );
    c.check(
        "pool.free",
        "bullets",
        s.free.bullets,
        free(l.bullets, used.bullets),
    );
}

/// A sprite that is not a unit's: its size is its id's (`created_size`).
pub(super) fn sprite(
    c: &mut Comparison,
    g: &Game,
    s: &Snapshot,
    at: &str,
    ours: Slot,
    r: &SpriteSnap,
) {
    let size = broodling_core::sprite::created_size(g.sprite(ours).id);
    sprite_sized(c, g, s, at, ours, r, size);
}

/// A sprite, with the size the engine gives it (a unit's sprite has its type's).
fn sprite_sized(
    c: &mut Comparison,
    g: &Game,
    s: &Snapshot,
    at: &str,
    ours: Slot,
    r: &SpriteSnap,
    size: (u8, u8),
) {
    let o = g.sprite(ours);
    c.check("sprite.id", at, r.sprite_id, o.id.0);
    c.check("sprite.player", at, r.player, o.player);
    c.check("sprite.visibility", at, r.visibility_mask, o.visibility);
    c.check("sprite.elevation", at, r.elevation, o.elevation);
    // The width and height bytes, set once when the sprite is created (`sprites.md` 2): the
    // engine derives them from the id it was created with.
    c.check("sprite.size", at, r.size, size);
    // The low four bits are drawing state (selection circle and flash).
    c.check("sprite.flags", at, r.flags & !SPRITE_FLAGS_LOCAL, o.flags);
    c.check(
        "sprite.position",
        at,
        r.position,
        snap::Point {
            x: o.pos.x,
            y: o.pos.y,
        },
    );
    let mine: Vec<Slot> = g.sprite_images(ours).collect();
    let theirs: Vec<&snap::ImageSnap> = r
        .images
        .iter()
        .filter_map(|&i| s.image(i))
        .filter(|i| !is_local_image(i.image_id))
        .collect();
    c.check(
        "image.ids",
        at,
        theirs.iter().map(|i| i.image_id).collect::<Vec<_>>(),
        mine.iter().map(|&i| g.image(i).id.0).collect::<Vec<_>>(),
    );
    let real_main = r
        .main_image
        .and_then(|m| theirs.iter().position(|i| i.slot == m));
    // A main image that has ended leaves the game's pointer dangling, and a later image may
    // take its record (a dying Scourge's Death overlay; scenario `cloaked-scourge-death`). The
    // engine follows the record (`sprites.md` 3.4), so the pointer is compared unless it lost
    // track.
    let main = match g.ended_main_record(ours) {
        None => Some(o.main_image),
        Some(MainRecord::Taken(image)) => Some(image),
        Some(MainRecord::Free { .. }) => Some(Slot::NONE),
        Some(MainRecord::Unknown) => None,
    };
    if let Some(main) = main {
        let main = mine.iter().position(|&i| i == main);
        c.check("sprite.main image", at, real_main, main);
    }
    // With the viewer's mask known and a replay's engine holding it, a cloaked image's draw
    // function is compared exactly; a dump that does not record the mask, or a live engine,
    // keeps the family.
    let exact = g.replay() && s.local_visions == Some(g.local_visions);
    for (k, (&i, t)) in mine.iter().zip(&theirs).enumerate() {
        let m = g.image(i);
        let at = format!("{at} image {k} (id {})", t.image_id);
        let st = m.iscript;
        c.check("image.flags", &at, t.flags, m.flags);
        if exact {
            c.check("image.draw function", &at, t.drawfunc, m.draw_function);
        } else {
            c.check(
                "image.draw function",
                &at,
                cloak_family(t.drawfunc),
                cloak_family(m.draw_function),
            );
        }
        // A remap image's parameter is a pointer to a local color table.
        if t.drawfunc != DRAWFUNC_REMAP {
            c.check(
                "image.draw parameter",
                &at,
                t.drawfunc_param as u16,
                m.draw_param.raw(),
            );
        }
        c.check("image.direction", &at, t.direction, m.direction);
        c.check("image.offset", &at, t.offset, m.offset);
        c.check("image.frameset", &at, t.frameset, m.frameset);
        c.check("image.frame", &at, t.frame, m.frame);
        c.check(
            "image.iscript header",
            &at,
            t.iscript.header,
            SCRIPTS[usize::from(st.script)].header,
        );
        c.check("image.iscript pos", &at, t.iscript.pos, offset(st.pos));
        c.check(
            "image.iscript return",
            &at,
            t.iscript.return_pos,
            offset(st.return_pos),
        );
        c.check(
            "image.iscript animation",
            &at,
            t.iscript.animation,
            st.animation,
        );
        c.check("image.iscript wait", &at, t.iscript.wait, st.wait);
    }
}

/// A cloaked image's draw function with the local view's choice taken out: 5, 6 and 7 (drawn as
/// the local view detects it) become 2, 3 and 4. Which family a capture shows follows the
/// viewer's `local_visions` (`sprites.md` 8.3), which no simulation result reads. Used only
/// where the dump does not record that mask (`sync_local_visions`, absent from older captures),
/// or where it differs from the engine's, which `viewer.local visions` then reports.
fn cloak_family(f: u8) -> u8 {
    if (5..=7).contains(&f) { f - 3 } else { f }
}
