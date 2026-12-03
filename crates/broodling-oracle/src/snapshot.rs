//! A neutral snapshot of the game's objects decoded from a state dump: units, sprites, images,
//! lone and fog sprites, bullets and orders as plain values, with every pointer turned into a
//! slot index and every list captured in its order.
//!
//! The snapshot is the ground truth the engine's state is compared with, so it holds only what
//! the game state says, not how the game stores it: positions are decoded (see [`position`]),
//! records are identified by slot, and lists are `Vec`s of slots. Field offsets and how far the
//! real dumps confirm each one are in [`layout`].

mod ai;
mod decode;
mod finder;
mod game;
mod globals;
pub mod layout;
mod misc;
mod paths;
mod position;
mod read;
mod report;
mod report_more;
#[cfg(test)]
mod tests;
mod tiles;
mod triggers;
mod unit;
pub mod unsynced;
#[cfg(test)]
mod validate;

use crate::dump::Dump;
use crate::error::DumpError;
use crate::pool::Pool;
use crate::view::PLAYER_LISTS;
pub use ai::{AiSnap, area_table, unit_ai};
pub use finder::FinderArrays;
pub use game::{GameTables, Location, PlayerSnap};
pub use globals::Globals;
use layout::{Layout, PATH_COUNT, PATH_SIZE};
pub use misc::{FlingyContext, IscriptContext, LurkerHit, MiscState, ResourceArea, ResourceAreas};
pub use paths::PathPool;
pub use position::PositionDecoder;
pub use tiles::{DcreepEntry, DcreepState, TileState};
pub use triggers::{TriggerAction, TriggerCondition, TriggerNode, TriggerState};
pub use unit::{
    HangarChildSnap, HangarSnap, PowerupSnap, PylonSnap, SiloSnap, StatusSnap, UnitLocal, tag_slot,
};
pub use unsynced::Local;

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
    /// `unk_26`, the byte before `movement_type`: zero everywhere.
    pub unk26: u8,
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
    /// Unverified (no computer players).
    pub ai_used_resource: u8,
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
    /// Unverified.
    pub is_landing: u8,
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
    // --- The rest of the record. Offsets and evidence: [`Layout`]. ---
    /// The last order of the queue.
    pub order_queue_end: Option<usize>,
    pub previous_attacker: Option<usize>,
    /// Core `connected`: an addon's building, a larva's hatchery, a nuke's ghost.
    pub related: Option<usize>,
    /// Queued orders whose `orders.dat` highlight is not 0xffff.
    pub highlight_order_count: u8,
    pub unk86: u8,
    /// Unverified.
    pub attack_notify_timer: u8,
    /// Unverified.
    pub rank: u8,
    pub kills: u8,
    /// 8 when no one has attacked the unit.
    pub last_attacking_player: u8,
    /// Unverified.
    pub ai_spell_flags: u8,
    pub order_flags: u8,
    /// The button set: the unit's type, or a cancel set.
    pub buttons: u16,
    pub invisibility_effects: u8,
    pub building_overlay_state: u8,
    /// Whole hit points of what the unit morphed or transformed from, truncated to u16; 1 if it
    /// never changed type.
    pub previous_hp: u16,
    /// Unit tags `(slot + 1) | use_counter << 13`, 0 when empty (see [`tag_slot`]).
    pub loaded_units: [u16; 8],
    /// Core `cargo_flags`: 1 gas, 2 minerals.
    pub carried_powerup_flags: u8,
    /// Bit n: player n detects the unit.
    pub detection_status: u32,
    /// `(prev, next)` on the invisible list.
    pub invisible_links: (Option<usize>, Option<usize>),
    /// The rally point and unit, for the types that can rally (`unit_can_rally`); a pylon uses
    /// those bytes for [`PylonSnap`].
    pub rally: Option<Target>,
    /// Slot in the path pool ([`PathPool`]).
    pub path: Option<usize>,
    /// The movement collision counter.
    pub path_frame: u8,
    pub pathing_flags: u8,
    pub unk106: u8,
    /// Unverified.
    pub is_being_healed: u8,
    /// Terrain clearance rect: left, top, right, bottom.
    pub clearance: [i16; 4],
    pub status: StatusSnap,
    /// Unverified.
    pub bullet_spread_seed: u16,
    /// `scr_carried_unit_high_bits`. Unverified.
    pub carried_unit_high_bits: u16,
    /// What the unit's AI pointer names.
    pub ai: broodling_core::ai::UnitAi,
    pub air_strength: u16,
    pub ground_strength: u16,
    /// `unused52`, `unused66`, `unused8c`: zero everywhere, kept so a non-zero one shows.
    pub unused: [u16; 3],
    /// Carriers and reavers (and their heroes).
    pub hangar: Option<HangarSnap>,
    /// Interceptors and scarabs.
    pub hangar_child: Option<HangarChildSnap>,
    /// Vultures: spider mines left.
    pub vulture_mines: Option<u8>,
    /// Nydus canals: the linked exit.
    pub nydus_exit: Option<Option<usize>>,
    /// Powerups.
    pub powerup: Option<PowerupSnap>,
    pub nuke_silo: Option<SiloSnap>,
    /// Ghosts: the nuke target dot's sprite while tracking a missile.
    pub nuke_dot: Option<usize>,
    pub pylon: Option<PylonSnap>,
    /// Hatcheries, lairs and hives: larva side weights left, top, right, bottom.
    pub larva_weights: Option<[i16; 4]>,
    pub local: Local<UnitLocal>,
}

impl UnitSnap {
    /// Whether the slot has held a unit. The use counter alone does not say: `initialize_unit`
    /// stores `(counter + 1) & 0x1f`, so a slot's 32nd unit leaves it 0, as in a slot
    /// never used. `init_units` zeroes the pool, and `initialize_unit` writes the build queue's
    /// five words to 0xE4 and the position search indices to `u32::MAX`; freeing a unit resets the
    /// indices to `u32::MAX` again (`end_collision_tracking`). So a slot has held a
    /// unit when its counter is not 0, its build queue is not all zero (a queue of Marines, id 0,
    /// is all zero, but only in a live Barracks), or its indices are `u32::MAX`
    /// (`position_search` is `None`).
    pub fn held_a_unit(&self) -> bool {
        self.use_counter != 0 || self.build_queue != [0; 5] || self.position_search.is_none()
    }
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
    /// The `last_image` pointer, which iscript reads (`sprites.md` 5.2).
    pub last_image: Option<usize>,
    /// Owned by a fog sprite: created and removed by the viewer's vision ([`unsynced`]).
    pub fog: bool,
    pub local: Local<SpriteLocal>,
}

/// Selection and stored-position state of a sprite. `selection_index` stays in [`SpriteSnap`]
/// for compatibility but is local too, as are the flag bits [`unsynced::SPRITE_FLAGS_LOCAL`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SpriteLocal {
    pub flash_timer: u8,
    /// The obfuscated position words as stored (they depend on a per-process key).
    pub position_words: (u64, u64),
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
    /// The draw function's parameter: a cloak or warp transition's `level | timer << 8`. Reads 0
    /// for a remap image (draw function 9), whose parameter is a pointer ([`ImageLocal`]).
    pub drawfunc_param: u64,
    /// Whether the GRP pointer is set (null once freed).
    pub has_grp: bool,
    /// `draw` and `step_frame`. Unverified: zero everywhere.
    pub draw: u32,
    pub step_frame: u32,
    /// Its sprite is a fog sprite's.
    pub fog: bool,
    pub local: Local<ImageLocal>,
}

/// Rendering state of an image.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ImageLocal {
    /// Flag 0x1.
    pub redraw: bool,
    pub map_position: Point,
    pub screen_position: Point,
    pub grp_bounds: [i16; 4],
    /// A remap image's parameter: the address of its remap table.
    pub remap_table: u64,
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
    /// The unit-shaped head: unverified, always 0, 0, 228, 0 and no cooldowns.
    pub order_state: u8,
    pub order_signal: u8,
    pub order_fow_unit: u16,
    pub order_timer: u8,
    pub cooldowns: [u8; 3],
    /// `unused52` and the three bytes of padding at the end: zero everywhere.
    pub unused: (u16, [u8; 3]),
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

/// A sprite's main image record found on the image free list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FreeMainImage {
    pub slot: usize,
    /// Its place on the free list, 1 being the head.
    pub position: u32,
    pub drawfunc: u8,
    /// The raw parameter (a remap image's is a pointer).
    pub drawfunc_param: u64,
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
    /// The whole `rng_seed` range ([`crate::view::StateView::rng_words`]).
    pub rng_words: [u32; 6],
    pub unit_count: u32,
    /// The viewer's `local_visions` (`sprites.md` 8.3) when the dump records it
    /// (`sync_local_visions`): not simulation state, but what a cloaked unit's draw functions
    /// follow, so an import takes it.
    pub local_visions: Option<u8>,
    /// Number of unit slots the pool has storage for.
    pub unit_capacity: usize,
    /// The unit pool vector's length: the unit limit in force.
    pub unit_limit: usize,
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
    /// The stale records of the free unit slots that have held a unit ([`UnitSnap::held_a_unit`]),
    /// by slot: a new occupant observes some of their bytes (`unit-creation.md` 7). Decoded
    /// leniently: pointers that do not resolve are `None`, and the order queue is not walked.
    pub free_units: Vec<UnitSnap>,
    /// The stale record of every bullet on the free list, in free-list order (`kernel.md` 4).
    pub free_bullets: Vec<BulletSnap>,
    /// Each sprite main image that is on the image free list: the record an ended main image
    /// left, which a later read of the dangling pointer sees (`sprites.md` 3.4).
    pub free_main_images: Vec<FreeMainImage>,
    pub paths: PathPool,
    pub tiles: TileState,
    pub game: GameTables,
    pub triggers: TriggerState,
    pub misc: MiscState,
    /// The computer AI's state (`computer-ai.md` 2).
    pub ai: AiSnap,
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
    /// The record layouts of the dump's word size.
    pub layout: &'static Layout,
    /// `path_array`, which is a plain array rather than a pool vector.
    pub paths: &'a crate::dump::Range,
}

impl<'a> Pools<'a> {
    /// The pools of `dump`, read with the offsets of `l`.
    pub fn locate(dump: &'a Dump, l: &'static Layout) -> Result<Self, DumpError> {
        Ok(Self {
            dump,
            units: Pool::locate(dump, "units", l.unit_size)?,
            sprites: Pool::locate(dump, "sprites", l.sprite_size)?,
            images: Pool::locate(dump, "images", l.image_size)?,
            orders: Pool::locate(dump, "orders", l.order_size)?,
            bullets: Pool::locate(dump, "bullets", l.bullet_size)?,
            lone: Pool::locate(dump, "lone_sprites", l.lone_size)?,
            fow: Pool::locate(dump, "fow_sprites", l.lone_size)?,
            positions: PositionDecoder::from_dump(dump)?,
            paths: dump.only("path_array")?,
            layout: l,
        })
    }

    /// The path slot a unit's path pointer names; leniently `None` for one that names no slot.
    pub fn paths_slot(
        &self,
        ptr: u64,
        what: &str,
        lenient: bool,
    ) -> Result<Option<usize>, DumpError> {
        if ptr == 0 {
            return Ok(None);
        }
        let delta = ptr.wrapping_sub(self.paths.start());
        let size = u64::from(PATH_SIZE);
        let slot = usize::try_from(delta / size).unwrap_or(usize::MAX);
        if delta.is_multiple_of(size) && slot < PATH_COUNT {
            Ok(Some(slot))
        } else if lenient {
            Ok(None)
        } else {
            Err(DumpError::NotInPool {
                pool: "path_array",
                what: format!("{what} path"),
                ptr,
            })
        }
    }
}

impl Snapshot {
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
