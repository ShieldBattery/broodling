//! A neutral snapshot of the game's objects decoded from a state dump: units, sprites, images,
//! lone and fog sprites, bullets and orders as plain values, with every pointer turned into a
//! slot index and every list captured in its order.
//!
//! The snapshot is the ground truth the engine's state is compared with, so it holds only what
//! the game state says, not how the game stores it: positions are decoded (see [`position`]),
//! records are identified by slot, and lists are `Vec`s of slots. Field offsets and how far the
//! real dumps confirm each one are in [`layout`].

mod finder;
mod globals;
pub mod layout;
mod position;
mod read;
mod report;
#[cfg(test)]
mod tests;

use crate::dump::Dump;
use crate::error::DumpError;
use crate::pool::Pool;
use crate::view::{Links, PLAYER_LISTS, StateView, UNIT_SIZE};
pub use finder::FinderArrays;
pub use globals::Globals;
use layout as l;
pub use position::PositionDecoder;
use std::collections::BTreeSet;

/// A map position in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Point {
    pub x: i16,
    pub y: i16,
}

/// A point and an optional unit, the shape of every order and movement target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Target {
    pub pos: Point,
    pub unit: Option<usize>,
}

/// The flingy part shared by units and bullets: movement state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Flingy {
    pub flingy_id: u16,
    pub flags: u8,
    pub facing: u8,
    pub turn_rate: u8,
    pub movement_direction: u8,
    pub movement_type: u8,
    pub new_direction: u8,
    pub target_direction: u8,
    pub position: Point,
    /// In 1/256 pixels.
    pub exact_position: (i32, i32),
    pub top_speed: u32,
    pub current_speed: i32,
    pub next_speed: i32,
    pub velocity: (i32, i32),
    pub acceleration: u16,
    pub move_target: Target,
    pub next_waypoint: Point,
    /// OpenBW's `next_target_waypoint`.
    pub final_waypoint: Point,
}

/// The worker half of the unit unions (units with the `units.dat` worker flag).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WorkerSnap {
    /// Unverified.
    pub powerup: Option<usize>,
    pub harvest_target_pos: Point,
    pub current_harvest_target: Option<usize>,
    /// Unverified.
    pub repair_timer: u16,
    pub is_harvesting: u8,
    /// Unverified.
    pub carried_resources: u8,
    pub harvest_target: Option<usize>,
    /// Unverified.
    pub prev_awaiting: Option<usize>,
    /// Unverified.
    pub next_awaiting: Option<usize>,
}

/// The resource half of the unit unions (units with the resource container flag).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ResourceSnap {
    pub amount: u16,
    pub iscript_anim: u8,
    /// Unverified.
    pub has_awaiting_workers: u8,
    /// Unverified.
    pub first_awaiting_worker: Option<usize>,
    pub resource_area: u8,
}

/// The building half of the unit unions (units with the building flag).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BuildingSnap {
    pub tech: u8,
    pub upgrade: u8,
    /// Unverified.
    pub addon: Option<usize>,
    /// Unverified.
    pub addon_type: u16,
    /// Unverified.
    pub research_time: u16,
    /// Unverified.
    pub larva_timer: u8,
    /// Unverified.
    pub creep_timer: u8,
    /// Unverified.
    pub upgrade_level: u8,
}

/// One unit. Fields marked unverified have offsets from `bw_dat` that the dumps could not check.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct UnitSnap {
    pub slot: usize,
    pub unit_id: u16,
    pub player: u8,
    /// Hit points in 1/256.
    pub hp: i32,
    /// Shields in 1/256.
    pub shields: i32,
    /// Energy in 1/256.
    pub energy: u16,
    pub flags: u32,
    pub sprite: Option<usize>,
    pub use_counter: u8,
    pub subunit: Option<usize>,
    pub flingy: Flingy,
    pub movement_state: u8,
    pub order: u8,
    pub order_state: u8,
    /// Unverified.
    pub order_signal: u8,
    pub order_fow_unit: u16,
    pub order_timer: u8,
    pub order_wait: u8,
    pub order_target: Target,
    /// Order slots, front first.
    pub order_queue: Vec<usize>,
    pub secondary_order: u8,
    /// Unverified.
    pub secondary_order_state: u8,
    /// Unverified.
    pub secondary_order_wait: u8,
    /// The invisibility effects counted this frame (vision.md 1.9).
    pub invisibility_effects: u8,
    /// Bit n: player n detects the unit (vision.md 1.8).
    pub detection_status: u32,
    /// Unverified.
    pub secondary_order_target: Target,
    /// Ground, air and spell cooldowns. Unverified.
    pub cooldowns: [u8; 3],
    pub build_queue: [u16; 5],
    /// Unverified.
    pub current_build_slot: u8,
    /// Unverified.
    pub remaining_build_time: u16,
    /// Hit point and shield gain per frame while building, in 1/256.
    pub build_gain: (u16, u16),
    /// Unverified.
    pub previous_unit_id: u16,
    pub wireframe_seed: u8,
    /// Unverified.
    pub move_target_update_timer: u8,
    pub death_timer: u16,
    /// Indices of the left, right, top and bottom entries in the position search arrays; `None`
    /// for a unit not in them (a unit still in training stores `u32::MAX` in all four).
    pub position_search: Option<[u32; 4]>,
    /// `repulse_misc` and `repulse_direction`: plausible only.
    pub repulse: (u8, u8),
    pub repulse_chunk: (u8, u8),
    pub worker: Option<WorkerSnap>,
    pub resource: Option<ResourceSnap>,
    pub building: Option<BuildingSnap>,
    /// The rally point and unit, for the types that can rally (`unit_can_rally`).
    pub rally: Option<Target>,
}

/// One sprite.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SpriteSnap {
    pub slot: usize,
    pub sprite_id: u16,
    pub player: u8,
    /// Unverified.
    pub selection_index: u8,
    pub visibility_mask: u8,
    pub elevation: u8,
    pub flags: u8,
    /// The game's own index, which equals the slot.
    pub index: u16,
    /// Rendering bounds.
    pub size: (u8, u8),
    /// Decoded from the obfuscated words.
    pub position: Point,
    pub main_image: Option<usize>,
    /// Image slots in list order (`first_image` to `last_image`).
    pub images: Vec<usize>,
}

/// The iscript state of an image.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IscriptState {
    /// Byte offset of the script's header in iscript.bin.
    pub header: u16,
    /// Byte offset of the next instruction.
    pub pos: u16,
    /// Unverified.
    pub return_pos: u16,
    pub animation: u8,
    pub wait: u8,
}

/// One image.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ImageSnap {
    pub slot: usize,
    pub image_id: u16,
    pub parent: Option<usize>,
    /// With the rendering bits ([`layout::IMAGE_FLAGS_RENDER`]) cleared.
    pub flags: u16,
    pub drawfunc: u8,
    pub direction: u8,
    pub offset: (i8, i8),
    pub frameset: u16,
    pub frame: u16,
    pub iscript: IscriptState,
}

/// A lone sprite or a fog sprite.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LoneSpriteSnap {
    pub slot: usize,
    /// `bw_dat` `hitpoints`, OpenBW `value` (a fog sprite's unit type).
    pub value: i32,
    pub sprite: Option<usize>,
}

/// One bullet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BulletSnap {
    pub slot: usize,
    pub hp: i32,
    pub sprite: Option<usize>,
    pub flingy: Flingy,
    pub player: u8,
    pub state: u8,
    pub target: Target,
    pub weapon_id: u8,
    pub parent: Option<usize>,
    /// Unverified.
    pub death_timer: u8,
    /// Unverified.
    pub flags: u8,
    /// Unverified.
    pub bounces_remaining: u8,
    /// Unverified.
    pub previous_bounce_target: Option<usize>,
    /// Unverified.
    pub spread_seed: u8,
}

/// One queued order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OrderSnap {
    pub slot: usize,
    pub order_id: u8,
    pub fow_unit: u16,
    /// Unverified.
    pub target: Target,
}

/// The unit lists, each in list order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct UnitLists {
    pub active: Vec<usize>,
    pub hidden: Vec<usize>,
    pub dying: Vec<usize>,
    pub revealers: Vec<usize>,
    pub free: Vec<usize>,
    pub players: [Vec<usize>; PLAYER_LISTS],
}

/// One non-empty horizontal sprite line, `row` being the 32-pixel row of the map.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SpriteLine {
    pub row: u16,
    pub sprites: Vec<usize>,
}

/// Lengths of the free lists of the pools other than units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FreeCounts {
    pub sprites: usize,
    pub images: usize,
    pub orders: usize,
    pub bullets: usize,
    pub lone_sprites: usize,
    pub fow_sprites: usize,
}

/// Everything decoded from one state dump.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Snapshot {
    pub frame: u32,
    pub rng_seed: u32,
    pub unit_count: u32,
    /// Number of unit slots in the pool.
    pub unit_capacity: usize,
    pub order_timer_reset: u32,
    pub secondary_order_timer_reset: u32,
    pub vision_update_counter: u32,
    pub allocated_order_count: u32,
    pub active_bullet_count: u32,
    pub map_tiles: (u16, u16),
    pub unit_lists: UnitLists,
    /// The unit finder's sorted arrays, in order.
    pub finder: FinderArrays,
    /// Every unit on a list other than the free one, by slot.
    pub units: Vec<UnitSnap>,
    pub sprite_lines: Vec<SpriteLine>,
    /// Every sprite on a line or referenced by a unit, bullet or lone sprite, by slot.
    pub sprites: Vec<SpriteSnap>,
    /// Every image on a sprite's list, by slot.
    pub images: Vec<ImageSnap>,
    /// In list order.
    pub lone_sprites: Vec<LoneSpriteSnap>,
    /// In list order.
    pub fow_sprites: Vec<LoneSpriteSnap>,
    /// In active list order.
    pub bullets: Vec<BulletSnap>,
    /// Every order in a unit's queue, by slot.
    pub orders: Vec<OrderSnap>,
    pub free: FreeCounts,
    /// The bullet free list in order: a bullet slot keeps its previous occupant's move target,
    /// which creation reads, so which slot a bullet takes is observable.
    pub bullet_free_list: Vec<usize>,
    /// Selections, resources, counters and trigger timers; None for a dump that lacks one of
    /// their ranges.
    pub globals: Option<Globals>,
}

/// The pools of a dump, located once.
pub(crate) struct Pools<'a> {
    pub dump: &'a Dump,
    pub units: Pool<'a>,
    pub sprites: Pool<'a>,
    pub images: Pool<'a>,
    pub orders: Pool<'a>,
    pub bullets: Pool<'a>,
    pub lone: Pool<'a>,
    pub fow: Pool<'a>,
    pub positions: PositionDecoder,
}

impl<'a> Pools<'a> {
    pub fn locate(dump: &'a Dump) -> Result<Self, DumpError> {
        Ok(Self {
            dump,
            units: Pool::locate(dump, "units", UNIT_SIZE)?,
            sprites: Pool::locate(dump, "sprites", l::SPRITE_SIZE)?,
            images: Pool::locate(dump, "images", l::IMAGE_SIZE)?,
            orders: Pool::locate(dump, "orders", l::ORDER_SIZE)?,
            bullets: Pool::locate(dump, "bullets", l::BULLET_SIZE)?,
            lone: Pool::locate(dump, "lone_sprites", l::LONE_SIZE)?,
            fow: Pool::locate(dump, "fow_sprites", l::LONE_SIZE)?,
            positions: PositionDecoder::from_dump(dump)?,
        })
    }
}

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
    for row in 0..heads.len() / 4 {
        let head = p.dump.u32_at(heads, row * 4)?;
        let sprites = p
            .sprites
            .walk(head, l::SPRITE_NEXT, &format!("sprite line {row}"))?;
        if !sprites.is_empty() {
            lines.push(SpriteLine {
                row: row as u16,
                sprites,
            });
        }
    }
    Ok(lines)
}

impl Snapshot {
    /// Decode every object of a state dump.
    pub fn read(dump: &Dump) -> Result<Self, DumpError> {
        let view = StateView::new(dump)?;
        let p = Pools::locate(dump)?;
        let unit_lists = unit_lists(&view)?;

        let in_use: BTreeSet<usize> = [
            &unit_lists.active,
            &unit_lists.hidden,
            &unit_lists.dying,
            &unit_lists.revealers,
        ]
        .into_iter()
        .flatten()
        .copied()
        .collect();
        let units = in_use
            .iter()
            .map(|&s| read::unit(&p, s))
            .collect::<Result<Vec<_>, _>>()?;

        let bullets = p
            .bullets
            .walk_from("first_active_bullet", l::FLINGY_NEXT)?
            .into_iter()
            .map(|s| read::bullet(&p, s))
            .collect::<Result<Vec<_>, _>>()?;
        let lone_list = |pool: &Pool<'_>, head| -> Result<Vec<LoneSpriteSnap>, DumpError> {
            pool.walk_from(head, l::LONE_NEXT)?
                .into_iter()
                .map(|s| read::lone(&p, pool, s))
                .collect()
        };
        let lone_sprites = lone_list(&p.lone, "first_lone_sprite")?;
        let fow_sprites = lone_list(&p.fow, "first_fow_sprite")?;

        let sprite_lines = sprite_lines(&p)?;
        let mut sprite_slots: BTreeSet<usize> = sprite_lines
            .iter()
            .flat_map(|line| line.sprites.iter().copied())
            .collect();
        sprite_slots.extend(units.iter().filter_map(|u| u.sprite));
        sprite_slots.extend(bullets.iter().filter_map(|b| b.sprite));
        sprite_slots.extend(lone_sprites.iter().filter_map(|s| s.sprite));
        sprite_slots.extend(fow_sprites.iter().filter_map(|s| s.sprite));
        let sprites = sprite_slots
            .iter()
            .map(|&s| read::sprite(&p, s))
            .collect::<Result<Vec<_>, _>>()?;
        let image_slots: BTreeSet<usize> = sprites
            .iter()
            .flat_map(|s| s.images.iter().copied())
            .collect();
        let images = image_slots
            .iter()
            .map(|&s| read::image(&p, s))
            .collect::<Result<Vec<_>, _>>()?;
        let order_slots: BTreeSet<usize> = units
            .iter()
            .flat_map(|u| u.order_queue.iter().copied())
            .collect();
        let orders = order_slots
            .iter()
            .map(|&s| read::order(&p, s))
            .collect::<Result<Vec<_>, _>>()?;

        let count = |pool: &Pool<'_>, head: &str, next| pool.walk_from(head, next).map(|v| v.len());
        let free = FreeCounts {
            sprites: count(&p.sprites, "first_free_sprite", l::SPRITE_NEXT)?,
            images: count(&p.images, "first_free_image", l::IMAGE_NEXT)?,
            orders: count(&p.orders, "first_free_order", l::ORDER_NEXT)?,
            bullets: count(&p.bullets, "first_free_bullet", l::FLINGY_NEXT)?,
            lone_sprites: count(&p.lone, "first_free_lone_sprite", l::LONE_NEXT)?,
            fow_sprites: count(&p.fow, "first_free_fow_sprite", l::LONE_NEXT)?,
        };
        let word = |name: &str| dump.only(name).and_then(|r| dump.u32_at(r, 0));
        let tiles = dump.read_named("game", l::GAME_MAP_TILES, 4)?;

        Ok(Self {
            frame: view.frame_counter()?,
            rng_seed: view.rng_seed()?,
            unit_count: view.unit_count()?,
            unit_capacity: view.capacity(),
            order_timer_reset: view.order_timer_reset()?,
            secondary_order_timer_reset: view.secondary_order_timer_reset()?,
            vision_update_counter: view.vision_update_counter()?,
            allocated_order_count: word("allocated_order_count")?,
            active_bullet_count: word("active_bullet_count")?,
            map_tiles: (
                u16::from_le_bytes([tiles[0], tiles[1]]),
                u16::from_le_bytes([tiles[2], tiles[3]]),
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
            bullet_free_list: p.bullets.walk_from("first_free_bullet", l::FLINGY_NEXT)?,
            globals: globals::read(&p).ok(),
        })
    }

    /// The unit in `slot`, if it is in use.
    pub fn unit(&self, slot: usize) -> Option<&UnitSnap> {
        self.units
            .binary_search_by_key(&slot, |u| u.slot)
            .ok()
            .map(|i| &self.units[i])
    }

    /// The sprite in `slot`, if the snapshot holds it.
    pub fn sprite(&self, slot: usize) -> Option<&SpriteSnap> {
        self.sprites
            .binary_search_by_key(&slot, |s| s.slot)
            .ok()
            .map(|i| &self.sprites[i])
    }

    /// The image in `slot`, if the snapshot holds it.
    pub fn image(&self, slot: usize) -> Option<&ImageSnap> {
        self.images
            .binary_search_by_key(&slot, |s| s.slot)
            .ok()
            .map(|i| &self.images[i])
    }
}
