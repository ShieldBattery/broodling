//! Starting a game from a description of the full state at some frame, rather than from the
//! beginning of the replay (`subsystems.md`, validation ladder rung 4).
//!
//! The description ([`StateImage`]) is engine-side and plain: core records with references
//! given as slots, lists as slot sequences in order. Whoever fills it (the oracle, from a dump of
//! the real game) translates its own formats; nothing here knows about dumps.
//!
//! What is restored by identity: unit slots, their lists in order, the unit free list and use
//! counters, bullet slots with their active and free lists and stale records, path records byte
//! for byte, the finder arrays entry for entry, the tile arrays, the per-player tables, the
//! selections, the countdowns and the RNG. What is restored by structure: sprites, images, lone
//! sprites and orders, whose slot identity is not observable (`kernel.md` 4). Those are
//! described as trees and given fresh slots here.

mod build;
mod export;
#[cfg(test)]
mod tests;

use crate::bullet::Bullet;
use crate::game::{Countdowns, IscriptContext};
use crate::geom::Point;
use crate::held::Held;
use crate::list::Slot;
use crate::orders::QueuedOrder;
use crate::path::PathPool;
use crate::players::Players;
use crate::select::Selections;
use crate::sprite::{Image, Sprite};
use crate::triggers::Triggers;
use crate::unit::Unit;

/// A unit slot's record: a live unit or the stale leftovers of a freed one.
#[derive(Clone, Debug, PartialEq)]
pub struct UnitImage {
    pub slot: Slot,
    pub use_counter: u8,
    /// The record. `flingy.sprite` and `nuke_dot` are indices into [`StateImage::sprites`] (as
    /// slots) or [`Slot::NONE`]; `order_queue`, `hangar_inside` and `hangar_outside` are ignored.
    pub unit: Unit,
    /// A pylon's aura sprite, as an index into [`StateImage::sprites`], or [`Slot::NONE`].
    pub pylon_aura: Slot,
    /// The queued orders, front first.
    pub queue: Vec<QueuedOrder>,
    /// A Carrier's or Reaver's children in the hangar and in flight, each from the head.
    pub hangar: (Vec<Slot>, Vec<Slot>),
}

/// A sprite and its images, first to last.
#[derive(Clone, Debug, PartialEq)]
pub struct SpriteImage {
    /// The record; `images` and `main_image` are ignored.
    pub sprite: Sprite,
    /// `parent` is ignored.
    pub images: Vec<Image>,
    /// Index into `images` of the main image; `None` when it ended while the sprite lives.
    pub main: Option<usize>,
    /// With `main` `None`: where the ended main image's record is (sprites spec 3.4).
    pub ended: EndedMain,
}

/// Where a sprite's ended main image's record is, for [`SpriteImage::ended`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EndedMain {
    /// Not known: a read of it leaves the contract.
    #[default]
    Unknown,
    /// On the image free list at `position` (1 is the head), with these leftovers.
    Free {
        position: u32,
        draw_function: u8,
        draw_param: crate::sprite::DrawParam,
    },
    /// Taken by image `image` of sprite `sprite`, both indices into the description.
    Taken { sprite: usize, image: usize },
}

/// The bullet pool.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BulletsImage {
    /// Every record worth restoring: the active bullets and the free slots' stale contents.
    /// `flingy.sprite` is an index into [`StateImage::sprites`].
    pub records: Vec<(Slot, Bullet)>,
    /// Active bullets in step order.
    pub active: Vec<Slot>,
    /// The free list in order.
    pub free: Vec<Slot>,
    /// The last bullet spawner and its spin side (`weapons.md` 1.3).
    pub last_spawner: Slot,
    pub last_side: u8,
}

/// The unit lists, each in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UnitListsImage {
    pub active: Vec<Slot>,
    pub hidden: Vec<Slot>,
    pub dying: Vec<Slot>,
    pub revealers: Vec<Slot>,
    pub free: Vec<Slot>,
    pub players: [Vec<Slot>; 12],
    pub invisible: Vec<Slot>,
    pub pylons: Vec<Slot>,
}

/// The finder arrays (`Finder::from_arrays`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FinderImage {
    pub x: Vec<(Slot, i32)>,
    pub y: Vec<(Slot, i32)>,
    pub indices: Vec<(Slot, [u32; 4])>,
}

/// The per-tile arrays, row-major.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TilesImage {
    pub flags: Vec<u32>,
    pub tile_ids: Vec<u16>,
    pub creep_originals: Vec<u16>,
}

/// The whole state of a game at one point.
#[derive(Clone, Debug, PartialEq)]
pub struct StateImage {
    /// The frame counter.
    pub frame: u32,
    pub rng_seed: u32,
    /// The draws counted since the start: in all, and from sources 0 and 1 (`crate::rng`).
    pub rng_draws: (u32, [u32; 2]),
    /// The game's random seed ([`crate::game::Game::game_seed`]).
    pub game_seed: u32,
    pub countdowns: Countdowns,
    /// Unit slots with a non-zero use counter; every other slot is fresh.
    pub units: Vec<UnitImage>,
    pub lists: UnitListsImage,
    /// Every synced sprite.
    pub sprites: Vec<SpriteImage>,
    /// The active lone sprites in step order, as indices into `sprites`.
    pub lone_sprites: Vec<usize>,
    pub bullets: BulletsImage,
    pub paths: PathPool,
    pub finder: FinderImage,
    pub tiles: TilesImage,
    pub players: Players,
    pub selections: Selections,
    pub triggers: Triggers,
    /// The AI script pool, and the rest of the AI in a game with a computer.
    pub scripts: crate::ai::Scripts,
    pub ai: Option<crate::ai::AiState>,
    /// The repulse field, 171 by 171, row-major.
    pub repulse: Vec<u8>,
    /// The receding-creep lists by neighbor count, each from the head, and the recede and retry
    /// timers (`creep.md` 2.2).
    pub receding: ([Vec<(u8, u8)>; 9], i32, i32),
    /// The lurker hit ring: rows, current row, fill.
    pub lurker_ring: ([[(Slot, Slot); 16]; 32], u8, u8),
    pub start_locations: [Point; 8],
    pub pylon_refresh: bool,
    /// Whether fog sprites may take image slots from here on: any exist, or one may be made
    /// (`Game::fog_sprites_possible`).
    pub fog_sprites_possible: bool,
    /// `pathing_ignored_unit`.
    pub pathing_exempt: Slot,
    /// The iscript context as the last steps left it (iscript spec 4): the unit and, outside the
    /// bullet walk, the flingy stay set to the last ones stepped; the bullet walk clears the
    /// bullet and the flingy.
    pub context: IscriptContext,
    /// A shared control game's main players and starting races.
    pub shared_control: crate::game::SharedControlState,
    /// The live game's pause state and net player count.
    pub live: crate::live::LiveState,
    pub held: Held,
}

/// Why a description cannot be imported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportError {
    /// A pool has fewer slots than the description uses.
    PoolFull(&'static str),
    /// A slot is beyond its pool.
    BadSlot(&'static str, usize),
    /// A reference to a sprite the description does not have.
    BadSprite(usize),
    /// The tile arrays do not match the map.
    TileCount,
    /// The repulse field is not 171 by 171.
    Repulse,
    /// More receding creep tiles than the pool holds.
    RecedingCreep,
    /// A trigger on a player's list is none of the game's trigger records.
    UnknownTrigger,
    /// The finder arrays are inconsistent.
    Finder(crate::finder::ImportError),
    /// The setup's map has no terrain to build.
    Terrain(crate::terrain::TerrainError),
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for ImportError {}
