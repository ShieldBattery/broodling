//! [`Snapshot::read`]: which records are decoded, in what order.

use super::layout::{Layout, game as g};
use super::{
    FreeCounts, FreeMainImage, LoneSpriteSnap, Pools, Snapshot, SpriteLine, SpriteSnap, UnitLists,
    UnitSnap, finder, game, globals, misc, paths, read, tiles, triggers, unit,
};
use crate::dump::Dump;
use crate::error::DumpError;
use crate::pool::Pool;
use crate::view::{Links, PLAYER_LISTS, StateView};
use std::collections::BTreeSet;

fn unit_lists(view: &StateView<'_>) -> Result<UnitLists, DumpError> {
    let h = view.heads()?;
    let mut players: [Vec<usize>; PLAYER_LISTS] = Default::default();
    for (i, list) in players.iter_mut().enumerate() {
        *list = view.walk(h.player[i], Links::Player, &format!("player {i} units"))?;
    }
    Ok(UnitLists {
        active: view.walk(h.active, Links::Main, "active units")?,
        hidden: view.walk(h.hidden, Links::Main, "hidden units")?,
        dying: view.walk(h.dying, Links::Main, "dying units")?,
        revealers: view.walk(h.revealer, Links::Main, "revealers")?,
        free: view.walk(h.free, Links::Main, "free units")?,
        players,
    })
}

/// The non-empty sprite lines. `sprite_hlines` holds one head pointer per 32-pixel row.
fn sprite_lines(p: &Pools<'_>) -> Result<Vec<SpriteLine>, DumpError> {
    let heads = p.dump.only("sprite_hlines")?;
    let mut lines = Vec::new();
    let word = p.layout.word;
    for row in 0..heads.len() / word {
        let head = p.dump.word_at(heads, row * word)?;
        let sprites = p
            .sprites
            .walk(head, p.layout.sprite_next, &format!("sprite line {row}"))?;
        if !sprites.is_empty() {
            lines.push(SpriteLine {
                row: row as u16,
                sprites,
            });
        }
    }
    Ok(lines)
}

fn all<I, T>(
    slots: impl IntoIterator<Item = I>,
    f: impl Fn(I) -> Result<T, DumpError>,
) -> Result<Vec<T>, DumpError> {
    slots.into_iter().map(f).collect()
}

impl Snapshot {
    /// Decode every object of a state dump.
    pub fn read(dump: &Dump) -> Result<Self, DumpError> {
        Self::read_with(dump, Layout::of(dump.arch()))
    }

    /// Decode with the offsets of `layout` rather than the dump's own: a layout under test.
    pub fn read_with(dump: &Dump, layout: &'static Layout) -> Result<Self, DumpError> {
        let view = StateView::with_layout(dump, layout)?;
        let p = Pools::locate(dump, layout)?;
        let l = p.layout;
        let unit_lists = unit_lists(&view)?;

        // Subunits (turrets) are on no main list, only on their player's list and their
        // parent's subunit link.
        let mut in_use: BTreeSet<usize> = [
            &unit_lists.active,
            &unit_lists.hidden,
            &unit_lists.dying,
            &unit_lists.revealers,
        ]
        .into_iter()
        .chain(&unit_lists.players)
        .flatten()
        .copied()
        .collect();
        let mut units = all(in_use.iter().copied(), |s| unit::unit(&p, s, false))?;
        let subunits: Vec<usize> = units
            .iter()
            .filter_map(|u| u.subunit)
            .filter(|s| !in_use.contains(s))
            .collect();
        if !subunits.is_empty() {
            in_use.extend(subunits);
            units = all(in_use.iter().copied(), |s| unit::unit(&p, s, false))?;
        }
        let mut free_slots = unit_lists.free.clone();
        free_slots.sort_unstable();
        let free_units = all(free_slots, |s| unit::unit(&p, s, true))?
            .into_iter()
            .filter(UnitSnap::held_a_unit)
            .collect();

        let bullets = all(
            p.bullets.walk_from("first_active_bullet", l.flingy_next)?,
            |s| read::bullet(&p, s, false),
        )?;
        let bullet_free_list = p.bullets.walk_from("first_free_bullet", l.flingy_next)?;
        let free_bullets = all(bullet_free_list.iter().copied(), |s| {
            read::bullet(&p, s, true)
        })?;
        let lone_list = |pool: &Pool<'_>, head| -> Result<Vec<LoneSpriteSnap>, DumpError> {
            all(pool.walk_from(head, l.lone_next)?, |s| {
                read::lone(&p, pool, s)
            })
        };
        let lone_sprites = lone_list(&p.lone, "first_lone_sprite")?;
        let fow_sprites = lone_list(&p.fow, "first_fow_sprite")?;

        let sprite_lines = sprite_lines(&p)?;
        let mut sprite_slots: BTreeSet<usize> = sprite_lines
            .iter()
            .flat_map(|line| line.sprites.iter().copied())
            .collect();
        sprite_slots.extend(units.iter().filter_map(|u| u.sprite));
        sprite_slots.extend(units.iter().filter_map(|u| u.pylon.and_then(|py| py.aura)));
        sprite_slots.extend(bullets.iter().filter_map(|b| b.sprite));
        sprite_slots.extend(lone_sprites.iter().filter_map(|s| s.sprite));
        let fog: BTreeSet<usize> = fow_sprites.iter().filter_map(|s| s.sprite).collect();
        sprite_slots.extend(fog.iter().copied());
        let sprites = all(sprite_slots, |s| read::sprite(&p, s, fog.contains(&s)))?;
        let mut image_slots: Vec<(usize, bool)> = sprites
            .iter()
            .flat_map(|s| s.images.iter().map(|&i| (i, s.fog)))
            .collect();
        image_slots.sort_unstable();
        image_slots.dedup_by_key(|(i, _)| *i);
        let images = all(image_slots, |(s, fog)| read::image(&p, s, fog))?;
        let image_free_list = p.images.walk_from("first_free_image", l.image_next)?;
        let free_main_images = free_main_images(&p, &sprites, &image_free_list)?;
        let order_slots: BTreeSet<usize> = units
            .iter()
            .flat_map(|u| u.order_queue.iter().copied())
            .collect();
        let orders = all(order_slots, |s| read::order(&p, s))?;

        let count = |pool: &Pool<'_>, head: &str, next| pool.walk_from(head, next).map(|v| v.len());
        let free = FreeCounts {
            sprites: count(&p.sprites, "first_free_sprite", l.sprite_next)?,
            images: image_free_list.len(),
            orders: count(&p.orders, "first_free_order", l.order_next)?,
            bullets: bullet_free_list.len(),
            lone_sprites: count(&p.lone, "first_free_lone_sprite", l.lone_next)?,
            fow_sprites: count(&p.fow, "first_free_fow_sprite", l.lone_next)?,
        };
        let word = |name: &str| dump.only(name).and_then(|r| dump.u32_at(r, 0));
        let map = dump.read_named("game", g::MAP_TILES, 4)?;
        let misc = misc::read(&p, &units)?;
        let game = game::read(&p)?;
        let ai = super::ai::read(
            &p,
            &game.players,
            &game.starting_player_types,
            &misc.resource_areas,
        )?;

        Ok(Self {
            frame: view.frame_counter()?,
            rng_seed: view.rng_seed()?,
            rng_words: view.rng_words()?,
            unit_count: view.unit_count()?,
            local_visions: dump
                .meta_value("sync_local_visions")
                .and_then(|v| u32::from_str_radix(v, 16).ok())
                .map(|v| v as u8),
            unit_capacity: view.capacity(),
            unit_limit: view.length(),
            order_timer_reset: view.order_timer_reset()?,
            secondary_order_timer_reset: view.secondary_order_timer_reset()?,
            vision_update_counter: view.vision_update_counter()?,
            allocated_order_count: word("allocated_order_count")?,
            active_bullet_count: word("active_bullet_count")?,
            map_tiles: (
                u16::from_le_bytes([map[0], map[1]]),
                u16::from_le_bytes([map[2], map[3]]),
            ),
            unit_lists,
            finder: finder::read(&p)?,
            units,
            sprite_lines,
            sprites,
            images,
            lone_sprites,
            fow_sprites,
            bullets,
            orders,
            free,
            bullet_free_list,
            globals: globals::read(&p).ok(),
            free_units,
            free_bullets,
            free_main_images,
            paths: paths::read(&p)?,
            tiles: tiles::read(&p)?,
            game,
            triggers: triggers::read(&p)?,
            misc,
            ai,
        })
    }
}

/// The main image records of `sprites` that are on the image free list, with their position and
/// leftover draw state.
fn free_main_images(
    p: &Pools<'_>,
    sprites: &[SpriteSnap],
    free_list: &[usize],
) -> Result<Vec<FreeMainImage>, DumpError> {
    let l = p.layout;
    let mains: BTreeSet<usize> = sprites.iter().filter_map(|s| s.main_image).collect();
    let mut out = Vec::new();
    for (i, &slot) in free_list.iter().enumerate() {
        if !mains.contains(&slot) {
            continue;
        }
        let r = p.images.record(slot)?;
        out.push(FreeMainImage {
            slot,
            position: u32::try_from(i + 1).unwrap_or(u32::MAX),
            drawfunc: r.u8(l.image_drawfunc),
            drawfunc_param: r.word(l.image_drawfunc_param),
        });
    }
    Ok(out)
}
