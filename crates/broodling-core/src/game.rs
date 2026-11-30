//! The game state: one struct owning every piece of simulation state.
//!
//! Subsystems are `impl Game` blocks in their own modules. Everything is addressed by slot, never
//! by reference, so nested operations (an instruction creating an image whose Init runs inline,
//! which creates another image, ...) all work through `&mut self`.
//!
//! The engine keeps a record of the first time it left the exact contract ([`Inexact`]). That
//! happens on purpose in a few places the specs call out (pool exhaustion, which the real game
//! reaches with unsynced fog sprites taken into account; dangling main images; freed-image
//! walks) and wherever a subsystem that does not exist yet would have acted (`hooks`).

use crate::arena::Arena;
use crate::bullet::Bullets;
use crate::limits::PoolLimits;
use crate::list::{Link, List, Slot};
use crate::rng::Rng;
use crate::sprite::{Image, Sprite};
use crate::unit::Units;
use broodling_rules::generated::{iscript, weapons};
use broodling_rules::iscript::{Instr, Script};

/// A pool whose exhaustion the engine reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pool {
    Sprites,
    Images,
    LoneSprites,
}

/// Why a run stopped being exact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inexact {
    /// A subsystem that does not exist yet would have acted here.
    Unsupported(&'static str),
    /// A sprite, image or lone sprite allocation failed. The game's own pool use includes fog
    /// sprites, which depend on the local player's vision, so failing here is not proof the
    /// game failed too (sprites spec 8.4).
    PoolExhausted(Pool),
    /// A simulation read of a sprite's main image after that image ended (sprites spec 3.4).
    DanglingMainImage,
    /// A walk reached an image freed under it, which the game follows into the image free list
    /// (sprites spec 3.6).
    FreedImageWalk,
    /// A context object the game reads here is missing, so the engine cannot know the outcome.
    NullContext(&'static str),
    /// Data the stock rules never produce (a script ending in Init, a missing animation entry, an
    /// offset its table has no entry for, ...).
    NonStock(&'static str),
}

/// The first departure from the exact contract, with the frame it happened on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InexactEvent {
    pub frame: u32,
    pub reason: Inexact,
}

/// The flingy currently being stepped (iscript spec 4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FlingyRef {
    #[default]
    None,
    Unit(Slot),
    Bullet(Slot),
}

/// The three iscript context references. Callers set them; nothing clears them, so they go
/// stale exactly as the game's do (iscript spec 4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IscriptContext {
    pub unit: Slot,
    pub flingy: FlingyRef,
    pub bullet: Slot,
}

/// The decoded iscript a game runs: the instructions and the scripts' entry points.
///
/// Always the rules crate's tables in a real game; tests substitute hand-written scripts to
/// reach rules the stock data never exercises (a `Wait(0)`, an image ending in Init).
#[derive(Clone, Copy, Debug)]
pub struct Program {
    pub instrs: &'static [Instr],
    /// Sorted by script id.
    pub scripts: &'static [Script],
}

impl Program {
    /// The stock `iscript.bin`.
    pub const STOCK: Self = Self {
        instrs: &iscript::INSTRS,
        scripts: &iscript::SCRIPTS,
    };

    /// For each iscript id, its index into `scripts`, or `u16::MAX`. The scripts are not in id
    /// order, so this is built once per game.
    fn script_table(&self) -> Box<[u16]> {
        let len = self
            .scripts
            .iter()
            .map(|s| usize::from(s.id) + 1)
            .max()
            .unwrap_or(0);
        let mut table = vec![u16::MAX; len].into_boxed_slice();
        for (i, s) in self.scripts.iter().enumerate() {
            table[usize::from(s.id)] = i as u16;
        }
        table
    }
}

/// What a game is constructed from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameConfig {
    pub limits: PoolLimits,
    /// Map size in tiles.
    pub map_tiles: (u16, u16),
    /// The tileset index (`PlayFrameTile`).
    pub tileset: u8,
    pub seed: u32,
    /// The game's Brood War flag (`SpriteOverlay`'s hero rule).
    pub brood_war: bool,
}

/// All simulation state.
#[derive(Clone, Debug)]
pub struct Game {
    /// Map size in pixels.
    pub(crate) map_size: (u16, u16),
    pub(crate) tileset: u8,
    pub(crate) brood_war: bool,
    /// The frame counter, used only to stamp inexactness reports so far.
    pub frame: u32,
    pub rng: Rng,
    pub units: Units,
    pub bullets: Bullets,
    pub(crate) sprites: Arena<Sprite>,
    pub(crate) images: Arena<Image>,
    /// One link per image slot: the image's place in its sprite's list.
    pub(crate) image_links: Box<[Link]>,
    /// Each lone sprite record holds its sprite.
    pub(crate) lone: Arena<Slot>,
    pub(crate) lone_links: Box<[Link]>,
    /// Active lone sprites in step order.
    pub(crate) lone_active: List,
    /// Each weapon's forward offset: rules data that `AttackShiftProjectiles` overwrites for
    /// the rest of the game (iscript spec 2).
    pub weapon_forward_offset: [u8; weapons::COUNT],
    pub context: IscriptContext,
    pub(crate) program: Program,
    /// `program.script_table()`.
    script_by_id: Box<[u16]>,
    inexact: Option<InexactEvent>,
    inexact_count: u32,
}

impl Game {
    /// An empty game: no units, sprites or images. Memory for every pool is taken here, once.
    pub fn new(config: GameConfig) -> Self {
        let l = config.limits;
        Self {
            map_size: (
                config.map_tiles.0.wrapping_mul(32),
                config.map_tiles.1.wrapping_mul(32),
            ),
            tileset: config.tileset,
            brood_war: config.brood_war,
            frame: 0,
            rng: Rng::new(config.seed),
            units: Units::new(l.units),
            bullets: Bullets::new(l.bullets),
            sprites: Arena::new(l.sprites),
            images: Arena::new(l.images),
            image_links: vec![Link::UNLINKED; l.images as usize].into_boxed_slice(),
            lone: Arena::new(l.lone_sprites),
            lone_links: vec![Link::UNLINKED; l.lone_sprites as usize].into_boxed_slice(),
            lone_active: List::EMPTY,
            weapon_forward_offset: weapons::FORWARD_OFFSET,
            context: IscriptContext::default(),
            program: Program::STOCK,
            script_by_id: Program::STOCK.script_table(),
            inexact: None,
            inexact_count: 0,
        }
    }

    /// Run `program` instead of the stock scripts. Only meaningful before any image exists.
    pub fn with_program(mut self, program: Program) -> Self {
        self.program = program;
        self.script_by_id = program.script_table();
        self
    }

    /// The index into the program's scripts of an iscript id, if it has that script.
    pub(crate) fn script_index(&self, iscript_id: u32) -> Option<u16> {
        let index = *self.script_by_id.get(iscript_id as usize)?;
        (index != u16::MAX).then_some(index)
    }

    /// Record that the run left the exact contract. The first reason is kept; later ones are
    /// only counted.
    pub fn mark_inexact(&mut self, reason: Inexact) {
        self.inexact_count = self.inexact_count.saturating_add(1);
        if self.inexact.is_none() {
            self.inexact = Some(InexactEvent {
                frame: self.frame,
                reason,
            });
        }
    }

    /// The first departure from the exact contract, if any.
    pub const fn inexact(&self) -> Option<InexactEvent> {
        self.inexact
    }

    /// How many departures were recorded in all.
    pub const fn inexact_count(&self) -> u32 {
        self.inexact_count
    }

    /// Map size in pixels.
    pub const fn map_size(&self) -> (u16, u16) {
        self.map_size
    }

    /// A sprite record. The slot must be live (or a leaked, emptied sprite).
    pub fn sprite(&self, slot: Slot) -> &Sprite {
        &self.sprites[slot]
    }

    /// An image record.
    pub fn image(&self, slot: Slot) -> &Image {
        &self.images[slot]
    }

    /// A sprite's images in list order (first is drawn on top and steps first).
    pub fn sprite_images(&self, sprite: Slot) -> impl Iterator<Item = Slot> + '_ {
        self.sprites[sprite].images.iter(&self.image_links)
    }

    /// The active lone sprites' sprites, in step order.
    pub fn lone_sprites(&self) -> impl Iterator<Item = Slot> + '_ {
        self.lone_active
            .iter(&self.lone_links)
            .map(|record| self.lone[record])
    }

    /// Use counts of the pools whose slot identity is free.
    pub fn pool_use(&self) -> PoolUse {
        PoolUse {
            sprites: self.sprites.count().used(),
            images: self.images.count().used(),
            lone_sprites: self.lone.count().used(),
            bullets: self.bullets.arena.count().used(),
        }
    }

    /// The context unit, if one was ever set.
    pub(crate) fn context_unit(&self) -> Option<Slot> {
        self.context.unit.get()
    }
}

/// Slots in use per pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolUse {
    pub sprites: u32,
    pub images: u32,
    pub lone_sprites: u32,
    pub bullets: u32,
}
