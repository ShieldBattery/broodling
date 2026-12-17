//! The game state: one struct owning every piece of simulation state.
//!
//! Subsystems are `impl Game` blocks in their own modules. Everything is addressed by slot, never
//! by reference, so nested operations (an instruction creating an image whose Init runs inline,
//! which creates another image, ...) all work through `&mut self`.
//!
//! The engine keeps a record of the first time it left the exact contract ([`Inexact`]): the
//! game reached a state whose outcome the engine cannot reproduce. Either the outcome depends on
//! something outside the simulation (pool exhaustion, which the real game reaches with unsynced
//! fog sprites taken into account; reads of freed memory), or the data is something the stock
//! rules never produce, or the engine does not implement that case.

use crate::arena::Arena;
use crate::bullet::Bullets;
use crate::cadence::{VisionCountdown, WalkCountdown};
use crate::collision::RepulseField;
use crate::finder::{Finder, max_extents};
use crate::geom::Point;
use crate::limits::PoolLimits;
use crate::list::{Link, List, Slot};
use crate::orders::Orders;
use crate::players::Players;
use crate::rng::Rng;
use crate::ruleset::Ruleset;
use crate::sprite::{DanglingMains, Image, Sprite};
use crate::unit::Units;
use crate::world::World;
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
    /// A case the engine does not implement, by name.
    Unsupported(&'static str),
    /// An order the engine has no body for was stepped: where (every frame, hidden) and the
    /// order id.
    Order { site: &'static str, order: u8 },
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

/// How many distinct inexactness reasons a game remembers.
pub const INEXACT_REASONS: usize = 16;

/// A game's whole inexact record: first event, count and reasons (`Game::save_inexact`).
#[cfg(debug_assertions)]
pub(crate) type SavedInexact = (
    Option<InexactEvent>,
    u32,
    [Option<Inexact>; INEXACT_REASONS],
);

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

/// The three iscript context references. Callers set them; the unit step and the bullet step
/// clear theirs when done, and anything else leaves them stale exactly as the game's go
/// (iscript spec 2, 4).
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

/// The three step-counted countdowns (kernel spec 3.6, 3.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Countdowns {
    pub vision: VisionCountdown,
    pub main_order: WalkCountdown,
    pub secondary_order: WalkCountdown,
}

impl Default for Countdowns {
    fn default() -> Self {
        Self {
            vision: VisionCountdown::new(),
            main_order: WalkCountdown::main_order(),
            secondary_order: WalkCountdown::secondary_order(),
        }
    }
}

/// A shared control game's state (`docs/spec/live-vs-replay.md` 2.2): read only under
/// `is_team_game`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SharedControlState {
    /// Each team's main player (game +0xDC), 0xFF for an absent team; zero outside shared
    /// control games.
    pub main_players: [u8; 4],
    /// The lobby slots' races before the team remap (game +0xD0).
    pub starting_races: [u8; 12],
}

// A game can be shared across threads to be read, and moved to one to be stepped: checked when
// this crate compiles, so a field that is not `Send` or `Sync` cannot slip in unnoticed.
const _: () = {
    const fn send_and_sync<T: Send + Sync>() {}
    send_and_sync::<Game>();
};

/// All simulation state.
#[derive(Clone, Debug)]
pub struct Game {
    /// The map: shared terrain and the per-game tile arrays.
    pub(crate) world: World,
    /// The unit finder (unit-finder spec).
    pub(crate) finder: Finder,
    pub players: Players,
    /// Selections, hotkey groups and the selection history (`commands.md` 3).
    pub selections: crate::select::Selections,
    /// The trigger step's state.
    pub triggers: crate::triggers::Triggers,
    /// The AI script pool, which a trigger may use for any player (`computer-ai.md` 3).
    pub scripts: crate::ai::Scripts,
    /// The rest of the computer AI's state, in a game with a computer player.
    pub ai: Option<Box<crate::ai::AiState>>,
    pub(crate) orders: Orders,
    /// Start locations of player slots 0 to 7 in pixels; (0, 0) where the map has none.
    pub start_locations: [Point; 8],
    pub countdowns: Countdowns,
    pub(crate) repulse: RepulseField,
    pub(crate) ruleset: Ruleset,
    /// Buffers for finder query results, reserved once so queries do not allocate.
    pub(crate) query: crate::scratch::QueryScratch,
    /// Lurker spine hits of the last 32 frames (`weapons.md` 5.4).
    pub(crate) lurker_ring: crate::combat::LurkerRing,
    /// `local_visions`: the players whose view the local client draws. It only chooses a cloaked
    /// unit's draw-function family (`sprites.md` 8.3), which the dumps record. In a replay it is
    /// the local player's bit alone while the map is placed, then every player's (the replay UI
    /// turns them on before the first step), less each eliminated player's. A live game holds
    /// every bit: each client's own is its own player's, so these draw functions are the
    /// viewer's there.
    pub local_visions: u8,
    /// Set while a replay's map is placed with its local player unknown (Top vs Bottom, or no
    /// `OWNR`): a cloaked unit drawn then takes a mask the engine cannot tell.
    pub(crate) viewer_start_unknown: bool,
    limits: PoolLimits,
    /// Map size in pixels.
    pub(crate) map_size: (u16, u16),
    pub(crate) tileset: u8,
    pub(crate) brood_war: bool,
    /// Whether the Alliance command acts (`GameTemplate::alliances_allowed`).
    pub(crate) alliances_allowed: bool,
    /// How the game is played: the game's `is_replay` and `is_multiplayer` and what goes with
    /// them (`docs/spec/live-vs-replay.md`).
    pub(crate) play: crate::setup::Play,
    /// The rules fields the map overwrites, read through the accessors in
    /// `crate::rules_overrides`; `None` reads the baked tables. Map data, not state.
    pub(crate) rules_overrides: Option<Box<crate::rules_overrides::RulesOverrides>>,
    /// Set while the frame's commands run: ShieldBattery's order queue limit tells an order a
    /// command issued from one the game inserts (`LogicFix::OrderQueueLimits`).
    pub(crate) processing_commands: bool,
    /// The game player the running command acts as (`command_user`).
    pub(crate) command_user: u8,
    /// The slot whose command is running (`unique_command_user`): its selection
    /// and hotkeys are the command's.
    pub(crate) unique_command_user: u8,
    /// A shared control game's main players (game +0xDC) and the lobby's starting races (game
    /// +0xD0).
    pub shared_control: SharedControlState,
    /// The frame counter, advanced before each object step except the two early ones.
    pub frame: u32,
    pub rng: Rng,
    /// The game's random seed (`game_random_seed`): the seed the game started from,
    /// not the generator's state. Only `set_randomseed` changes it in play; no step reads it,
    /// but ShieldBattery's state hash does.
    pub game_seed: u32,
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
    /// Where each ended main image's record went (sprites spec 3.4).
    pub(crate) dangling: DanglingMains,
    /// One per sprite slot: the drawing walks to come and the walks skipped (`sprite/sleep.rs`).
    pub(crate) sleep: Box<[crate::sprite::Sleep]>,
    /// Set once a landed building or a map trap or door lost a player's vision bit: from then
    /// on some viewer may hold fog sprites, which use image slots unsynced (sprites spec 8.2).
    pub(crate) fog_sprites_possible: bool,
    /// Set once some unit may carry the disruption web flag: when pass 4 finds a completed web,
    /// or by an import that holds a flagged unit. Never cleared. Only pass 4 sets the flag, so
    /// while this is false no unit has it and pass 3 has nothing to clear (`kernel.md` 7).
    pub(crate) web_flags_possible: bool,
    /// Set at the start of a game without the map's settings whose map holds a neutral landed
    /// building: ShieldBattery's `startingFog` setting gives each a fog sprite from frame 0, freed
    /// when it is first seen, so image frees from fog sprites are possible from the start.
    pub(crate) fog_frees_from_start: bool,
    /// The sprite and image slots a viewer's fog sprites could hold (sprites spec 8.2).
    pub(crate) fog_reserve: crate::sprite::FogReserve,
    /// Each weapon's forward offset: rules data that `AttackShiftProjectiles` overwrites for
    /// the rest of the game (iscript spec 2).
    pub weapon_forward_offset: [u8; weapons::COUNT],
    pub context: IscriptContext,
    /// Script runs in progress, nested through animations started inline. While any is, the
    /// images' script positions are not where their coming walks start (`sprite/frame.rs`).
    pub(crate) script_runs: u32,
    pub(crate) program: Program,
    /// `program.script_table()`.
    script_by_id: Box<[u16]>,
    /// The program's drawing runs (`sprite/defer.rs`).
    pub(crate) draw_runs: crate::sprite::DrawRuns,
    inexact: Option<InexactEvent>,
    inexact_count: u32,
    /// The first distinct reasons, in order (fixed size: stepping does not allocate).
    inexact_reasons: [Option<Inexact>; INEXACT_REASONS],
    /// The path pool (pathfinding spec 1.2).
    pub(crate) paths: crate::path::PathPool,
    /// Pathfinding scratch, built once per map; `None` for a game with no map.
    pub(crate) searcher: Option<Box<crate::path::Searcher>>,
    /// This object step is a vision refresh step (`vision_updated`).
    pub(crate) vision_refresh: bool,
    /// `unit_should_reveal_area`: the unit being moved reveals its area after its step.
    pub(crate) reveal_flag: bool,
    /// Ground reveal reach sets of this map (`crate::vision::SightMemo`); not state.
    pub(crate) sight_memo: crate::vision::SightMemo,
    /// Numbered changes to the tile vision bits; every writer of them reports here.
    pub(crate) vision_stamps: crate::vision::VisionStamps,
    /// Each sprite slot's last sampled tile mask, exact while `vision_stamps` shows its tiles
    /// unchanged; not state.
    pub(crate) tile_samples: crate::vision::TileSamples,
    /// The unit a repath exempts, carried between calls as the game's global is (OpenBW
    /// `consider_collision_with_unit_bug`).
    pub(crate) pathing_exempt: Slot,
    /// Pylon power needs recomputing (kernel spec 3.2 pass 12); set at map load.
    pub(crate) pylon_refresh: bool,
    /// The live game's pause state and net player count (`crate::live`).
    pub live: crate::live::LiveState,
    /// Game-wide fields the real game keeps that nothing in the step reads (`crate::held`).
    pub held: crate::held::Held,
    /// The pylons whose power has started (`construction.md` 1.1.4).
    pub(crate) pylons: crate::power::Pylons,
    /// The last unit requirement check's error code (`dat_requirement_error`),
    /// which the computer AI reads to decide whether a failed request is dropped.
    pub(crate) requirement_error: u8,
    /// The event log, when events are recorded (`crate::events`); output, not state.
    pub(crate) events: Option<Box<crate::events::EventLog>>,
}

impl Game {
    /// An empty game: no units, sprites or images. Memory for every pool is taken here, once.
    pub fn new(config: GameConfig) -> Self {
        let l = config.limits;
        let (max_w, max_h) = max_extents();
        Self {
            world: World::blank(config.map_tiles.0, config.map_tiles.1),
            finder: Finder::new(l.units as usize, max_w, max_h),
            players: Players::new(),
            selections: crate::select::Selections::default(),
            triggers: crate::triggers::Triggers::default(),
            scripts: crate::ai::Scripts::default(),
            ai: None,
            orders: Orders::new(l.orders),
            start_locations: [Point::default(); 8],
            countdowns: Countdowns::default(),
            repulse: RepulseField::new(),
            ruleset: Ruleset::CURRENT,
            query: crate::scratch::QueryScratch::new(l.units as usize + 1),
            lurker_ring: crate::combat::LurkerRing::default(),
            local_visions: 0xff,
            viewer_start_unknown: false,
            limits: l,
            map_size: (
                config.map_tiles.0.wrapping_mul(32),
                config.map_tiles.1.wrapping_mul(32),
            ),
            tileset: config.tileset,
            brood_war: config.brood_war,
            alliances_allowed: false,
            play: crate::setup::Play::default(),
            rules_overrides: None,
            processing_commands: false,
            command_user: 0,
            unique_command_user: 0,
            shared_control: SharedControlState::default(),
            frame: 0,
            rng: Rng::new(config.seed),
            game_seed: config.seed,
            units: Units::new(l.units),
            bullets: Bullets::new(l.bullets),
            sprites: Arena::new(l.sprites),
            images: Arena::new(l.images),
            image_links: vec![Link::UNLINKED; l.images as usize].into_boxed_slice(),
            lone: Arena::new(l.lone_sprites),
            lone_links: vec![Link::UNLINKED; l.lone_sprites as usize].into_boxed_slice(),
            lone_active: List::EMPTY,
            dangling: DanglingMains::default(),
            sleep: vec![crate::sprite::Sleep::default(); l.sprites as usize].into_boxed_slice(),
            fog_sprites_possible: false,
            web_flags_possible: false,
            fog_frees_from_start: false,
            fog_reserve: crate::sprite::FogReserve::new(l.fog_sprites, l.sprites),
            weapon_forward_offset: weapons::FORWARD_OFFSET,
            context: IscriptContext::default(),
            script_runs: 0,
            program: Program::STOCK,
            script_by_id: Program::STOCK.script_table(),
            draw_runs: crate::sprite::DrawRuns::for_program(Program::STOCK.instrs),
            inexact: None,
            inexact_count: 0,
            inexact_reasons: [None; INEXACT_REASONS],
            paths: crate::path::PathPool::new(),
            searcher: None,
            vision_refresh: false,
            reveal_flag: false,
            sight_memo: crate::vision::SightMemo::for_tiles(
                usize::from(config.map_tiles.0) * usize::from(config.map_tiles.1),
            ),
            vision_stamps: crate::vision::VisionStamps::new(),
            tile_samples: crate::vision::TileSamples::new(l.sprites as usize),
            pathing_exempt: Slot::NONE,
            pylon_refresh: false,
            live: crate::live::LiveState::default(),
            held: crate::held::Held::default(),
            pylons: crate::power::Pylons::new(l.units as usize),
            requirement_error: 0,
            events: None,
        }
    }

    /// Run `program` instead of the stock scripts. Only meaningful before any image exists.
    pub fn with_program(mut self, program: Program) -> Self {
        self.program = program;
        self.script_by_id = program.script_table();
        self.draw_runs = crate::sprite::DrawRuns::for_program(program.instrs);
        self
    }

    /// The index into the program's scripts of an iscript id, if it has that script.
    pub(crate) fn script_index(&self, iscript_id: u32) -> Option<u16> {
        let index = *self.script_by_id.get(iscript_id as usize)?;
        (index != u16::MAX).then_some(index)
    }

    /// Record that the run left the exact contract. The first reason is kept; later ones are
    /// only counted.
    #[cold]
    #[inline(never)]
    pub fn mark_inexact(&mut self, reason: Inexact) {
        self.inexact_count = self.inexact_count.saturating_add(1);
        if !self.inexact_reasons.contains(&Some(reason))
            && let Some(free) = self.inexact_reasons.iter_mut().find(|r| r.is_none())
        {
            *free = Some(reason);
            self.event_inexact(reason);
        }
        if self.inexact.is_none() {
            self.inexact = Some(InexactEvent {
                frame: self.frame,
                reason,
            });
        }
    }

    /// Whether this is a shared control game (`is_team_game`): ShieldBattery playback of a
    /// template with teams.
    pub const fn shared_control(&self) -> bool {
        self.play.shared_control()
    }

    /// Whether the game plays a replay (`is_replay`): then `local_visions` is the replay
    /// viewer's, which the engine models (`sprites.md` 8.3); live, it is each client's own.
    pub const fn replay(&self) -> bool {
        self.play.replay
    }

    /// The inexact record, so a debug cross-check can rerun a step from the state before it.
    #[cfg(debug_assertions)]
    pub(crate) fn save_inexact(&self) -> SavedInexact {
        (self.inexact, self.inexact_count, self.inexact_reasons)
    }

    /// Put back an inexact record taken by [`Self::save_inexact`].
    #[cfg(debug_assertions)]
    pub(crate) fn restore_inexact(&mut self, saved: SavedInexact) {
        (self.inexact, self.inexact_count, self.inexact_reasons) = saved;
    }

    /// The first departure from the exact contract, if any.
    pub const fn inexact(&self) -> Option<InexactEvent> {
        self.inexact
    }

    /// The distinct reasons recorded, first first (up to [`INEXACT_REASONS`]).
    pub fn inexact_reasons(&self) -> impl Iterator<Item = Inexact> + '_ {
        self.inexact_reasons.iter().map_while(|r| *r)
    }

    /// How many departures were recorded in all.
    pub const fn inexact_count(&self) -> u32 {
        self.inexact_count
    }

    /// The shared terrain, to import another game on the same map without building it again.
    pub fn terrain(&self) -> Option<std::sync::Arc<crate::terrain::Terrain>> {
        self.world.terrain_arc()
    }

    /// Map size in pixels.
    pub const fn map_size(&self) -> (u16, u16) {
        self.map_size
    }

    /// A sprite record. The slot must be live (or a leaked, emptied sprite).
    pub fn sprite(&self, slot: Slot) -> &Sprite {
        &self.sprites[slot]
    }

    /// An image record as the game holds it: with what the walks its sprite skipped leave it
    /// (`sprite/defer.rs`).
    pub fn image(&self, slot: Slot) -> Image {
        self.materialized(slot)
    }

    /// Where a sprite's ended main image's record is, if its main image ended: unknown when it
    /// is not followed.
    pub fn ended_main_record(&self, sprite: Slot) -> Option<crate::sprite::MainRecord> {
        if !self.sprites[sprite].main_image_ended {
            return None;
        }
        Some(
            self.dangling
                .get(sprite)
                .unwrap_or(crate::sprite::MainRecord::Unknown),
        )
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
            bullets: self.bullets.count,
        }
    }

    /// The sprite and image slots held in reserve for a viewer's fog sprites (sprites spec 8.2):
    /// a creation leaving fewer free is reported. It is read only here, and ShieldBattery's
    /// `ClientOnlySpritePool`, which keeps fog sprites out of the shared pools, makes it zero, so
    /// that the engine then fails exactly at its own limit.
    pub fn fog_reserve(&self) -> (u32, u32) {
        if self.fog_sprites_private() {
            return (0, 0);
        }
        (self.fog_reserve.sprites(), self.fog_reserve.images())
    }

    /// Whether fog sprites keep to a pool of their own and leave the synced generator alone
    /// (ShieldBattery's `ClientOnlySpritePool`): then no fog sprite touches the simulation.
    pub(crate) const fn fog_sprites_private(&self) -> bool {
        self.logic_fix(crate::ruleset::LogicFix::ClientOnlySpritePool)
    }

    /// The context unit, if one was ever set.
    pub(crate) fn context_unit(&self) -> Option<Slot> {
        self.context.unit.get()
    }

    /// The pool capacities the game was made with.
    pub const fn limits(&self) -> PoolLimits {
        self.limits
    }

    /// The map and its per-game tile arrays.
    pub const fn world(&self) -> &World {
        &self.world
    }

    /// The unit finder.
    pub const fn finder(&self) -> &Finder {
        &self.finder
    }

    /// The flyers' repulse field.
    pub const fn repulse_field(&self) -> &RepulseField {
        &self.repulse
    }

    /// Whether pylon power is due for a recompute.
    pub const fn pylon_refresh(&self) -> bool {
        self.pylon_refresh
    }

    /// The unit a repath exempts (`pathing_ignored_unit`).
    pub const fn pathing_exempt(&self) -> Slot {
        self.pathing_exempt
    }

    /// A pylon's aura sprite, or [`Slot::NONE`].
    pub fn pylon_aura(&self, unit: Slot) -> Slot {
        self.pylons.auras[unit.index()]
    }

    /// The lurker hit ring (`weapons.md` 5.4): its 32 rows of (lurker, unit) pairs, the current
    /// row and its fill.
    pub fn lurker_ring(&self) -> (&[[(Slot, Slot); 16]; 32], u8, u8) {
        self.lurker_ring.parts()
    }

    /// The pylon list, in order.
    pub fn pylon_list(&self) -> impl Iterator<Item = Slot> + '_ {
        self.pylons.list.iter(&self.pylons.links)
    }

    /// The path pool.
    pub const fn path_pool(&self) -> &crate::path::PathPool {
        &self.paths
    }

    /// Orders allocated from the order pool.
    pub fn orders_used(&self) -> u32 {
        self.orders.used()
    }

    /// A unit's queued orders, front first.
    pub fn order_queue(&self, unit: Slot) -> impl Iterator<Item = crate::orders::QueuedOrder> + '_ {
        self.orders.queue(self.units[unit].order_queue)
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

impl crate::recopy::Recopy for Game {
    fn recopy(&mut self, src: &Self) {
        let Self {
            world,
            finder,
            players,
            selections,
            triggers,
            scripts,
            ai,
            orders,
            start_locations,
            countdowns,
            repulse,
            ruleset,
            query: _,
            lurker_ring,
            local_visions,
            viewer_start_unknown,
            limits,
            map_size,
            tileset,
            brood_war,
            alliances_allowed,
            play,
            processing_commands,
            command_user,
            unique_command_user,
            shared_control,
            frame,
            rng,
            game_seed,
            units,
            bullets,
            sprites,
            images,
            image_links,
            lone,
            lone_links,
            lone_active,
            dangling,
            sleep,
            fog_sprites_possible,
            web_flags_possible,
            fog_frees_from_start,
            fog_reserve,
            weapon_forward_offset,
            context,
            script_runs,
            program,
            script_by_id,
            draw_runs,
            inexact,
            inexact_count,
            inexact_reasons,
            paths,
            searcher: _,
            rules_overrides: _,
            vision_refresh,
            reveal_flag,
            sight_memo,
            vision_stamps,
            tile_samples: _,
            pathing_exempt,
            pylon_refresh,
            live,
            held,
            pylons,
            requirement_error,
            events: _,
        } = self;
        // The rules overrides are the map's, the same in every copy of one set-up. The query
        // buffers and the path searcher are scratch, emptied after every use, so a
        // game stepped on from a copy computes the same with its own.
        world.recopy(&src.world);
        finder.recopy(&src.finder);
        players.recopy(&src.players);
        selections.clone_from(&src.selections);
        triggers.recopy(&src.triggers);
        scripts.recopy(&src.scripts);
        match (ai.as_deref_mut(), src.ai.as_deref()) {
            (Some(a), Some(b)) => a.recopy(b),
            _ => ai.clone_from(&src.ai),
        }
        orders.recopy(&src.orders);
        start_locations.clone_from(&src.start_locations);
        countdowns.clone_from(&src.countdowns);
        repulse.recopy(&src.repulse);
        ruleset.clone_from(&src.ruleset);
        lurker_ring.clone_from(&src.lurker_ring);
        local_visions.clone_from(&src.local_visions);
        viewer_start_unknown.clone_from(&src.viewer_start_unknown);
        limits.clone_from(&src.limits);
        map_size.clone_from(&src.map_size);
        tileset.clone_from(&src.tileset);
        brood_war.clone_from(&src.brood_war);
        alliances_allowed.clone_from(&src.alliances_allowed);
        play.clone_from(&src.play);
        processing_commands.clone_from(&src.processing_commands);
        command_user.clone_from(&src.command_user);
        unique_command_user.clone_from(&src.unique_command_user);
        shared_control.clone_from(&src.shared_control);
        frame.clone_from(&src.frame);
        rng.clone_from(&src.rng);
        game_seed.clone_from(&src.game_seed);
        units.recopy(&src.units);
        bullets.recopy(&src.bullets);
        sprites.recopy(&src.sprites);
        images.recopy(&src.images);
        image_links.recopy(&src.image_links);
        lone.recopy(&src.lone);
        lone_links.recopy(&src.lone_links);
        lone_active.clone_from(&src.lone_active);
        dangling.recopy(&src.dangling);
        sleep.recopy(&src.sleep);
        fog_sprites_possible.clone_from(&src.fog_sprites_possible);
        web_flags_possible.clone_from(&src.web_flags_possible);
        fog_frees_from_start.clone_from(&src.fog_frees_from_start);
        fog_reserve.recopy(&src.fog_reserve);
        weapon_forward_offset.clone_from(&src.weapon_forward_offset);
        context.clone_from(&src.context);
        script_runs.clone_from(&src.script_runs);
        program.clone_from(&src.program);
        script_by_id.recopy(&src.script_by_id);
        draw_runs.recopy(&src.draw_runs);
        inexact.clone_from(&src.inexact);
        inexact_count.clone_from(&src.inexact_count);
        inexact_reasons.clone_from(&src.inexact_reasons);
        paths.recopy(&src.paths);
        vision_refresh.clone_from(&src.vision_refresh);
        reveal_flag.clone_from(&src.reveal_flag);
        // The source may be on another map.
        sight_memo.clear();
        // The tiles change wholesale, which leaves no sample exact.
        vision_stamps.touch_all();
        pathing_exempt.clone_from(&src.pathing_exempt);
        pylon_refresh.clone_from(&src.pylon_refresh);
        live.clone_from(&src.live);
        held.recopy(&src.held);
        pylons.recopy(&src.pylons);
        *requirement_error = src.requirement_error;
    }

    fn reserve_like(&mut self, src: &Self) {
        self.finder.reserve_like(&src.finder);
        self.orders.reserve_like(&src.orders);
        self.sprites.reserve_like(&src.sprites);
        self.images.reserve_like(&src.images);
        self.lone.reserve_like(&src.lone);
        self.held.reserve_like(&src.held);
        self.triggers.reserve_like(&src.triggers);
        if let (Some(a), Some(b)) = (self.ai.as_deref_mut(), src.ai.as_deref()) {
            a.reserve_like(b);
        }
    }
}

impl Game {
    /// A copy of this game to keep as a snapshot or a fork, with room to take later copies of
    /// it ([`Self::copy_from`]) without allocating. It allocates, so it belongs in set-up.
    pub fn copy_buffer(&self) -> Self {
        let mut copy = self.clone();
        crate::recopy::Recopy::reserve_like(&mut copy, self);
        copy
    }

    /// Copy `src`'s whole state over this game's: a snapshot, a restore or a fork. With one of
    /// the two made from the other by [`Self::copy_buffer`], nothing is allocated.
    pub fn copy_from(&mut self, src: &Self) {
        crate::recopy::Recopy::recopy(self, src);
    }
}
