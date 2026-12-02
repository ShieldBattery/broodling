//! Everything a game is started from, as plain data.
//!
//! A [`GameSetup`] is the resolved input of `docs/spec/game-start.md`: the seed, the pool limits,
//! where the commands come from, the players as the game's own records hold them, and the map's
//! sections that a melee game reads. Nothing here knows a file format and nothing is filtered:
//! the engine applies the melee rules (`docs/spec/map-init.md` 3.5 and 3.6) itself, because they
//! are game rules. Producing a setup from a replay or a lobby is another crate's job.

pub mod ums;

use crate::limits::PoolLimits;
use crate::rules_overrides::RulesOverrides;
use crate::ruleset::GameSource;
use crate::terrain::MapTiles;

/// Number of player records in a game: slots 0 to 7 play, 8 to 11 are neutral or unused.
pub const PLAYER_SLOTS: usize = 12;

/// The game's player type ids, as stored in a player record.
pub mod player_kind {
    pub const INACTIVE: u8 = 0;
    pub const COMPUTER: u8 = 1;
    pub const HUMAN: u8 = 2;
    pub const RESCUE_PASSIVE: u8 = 3;
    pub const UNUSED: u8 = 4;
    pub const COMPUTER_CONTROLLED: u8 = 5;
    pub const OPEN: u8 = 6;
    pub const NEUTRAL: u8 = 7;
    pub const CLOSED: u8 = 8;
}

/// The game's race ids, as stored in a player record.
pub mod race {
    pub const ZERG: u8 = 0;
    pub const TERRAN: u8 = 1;
    pub const PROTOSS: u8 = 2;
}

/// One player record, with the game's raw values.
///
/// Slot `i` of [`GameSetup::players`] is player `i`, and also the start location index
/// (`docs/spec/map-init.md` 2.7). Slot 11 is the neutral player in every game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlayerSetup {
    /// A [`player_kind`] id.
    pub kind: u8,
    /// A [`race`] id for an occupied slot. Other values are passed through as found.
    pub race: u8,
    /// The force (team) byte of the record.
    pub force: u8,
    /// The record's Storm id (`network_id`): the net player the slot was in the game.
    pub storm_id: u8,
}

/// One `THG2` entry (`docs/spec/map-init.md` 3.5), every field raw.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MapDoodad {
    /// A sprite id when `flags & 0x1000` is set, a unit id otherwise.
    pub id: u16,
    pub x: u16,
    pub y: u16,
    pub owner: u8,
    /// The byte after the owner, which the game does not read.
    pub unread: u8,
    pub flags: u16,
}

/// One `UNIT` entry (`docs/spec/map-init.md` 3.6), every field raw.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MapUnit {
    pub instance_id: u32,
    pub x: u16,
    pub y: u16,
    pub unit_id: u16,
    /// Never read by the game.
    pub link_flags: u16,
    pub valid_state_flags: u16,
    pub valid_elements: u16,
    pub owner: u8,
    pub hp_percent: u8,
    pub shield_percent: u8,
    pub energy_percent: u8,
    pub resources: u32,
    pub hangar: u16,
    pub state_flags: u16,
    /// Never read by the game.
    pub unused: u32,
    pub related_instance_id: u32,
}

/// The map sections a melee game reads, in the game's terms.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MapSetup {
    /// Width in tiles, from `DIM`.
    pub width: u16,
    /// Height in tiles, from `DIM`.
    pub height: u16,
    /// The tileset, `ERA & 7`.
    pub tileset: u8,
    /// The `MTXM` tile ids, row-major, raw: `width * height` of them.
    pub tiles: Vec<u16>,
    /// The `THG2` entries of every section, in file order.
    pub doodads: Vec<MapDoodad>,
    /// The `UNIT` entries of every section, in file order.
    pub units: Vec<MapUnit>,
    /// How many of `units` came from each `UNIT` section, in file order; they sum to
    /// `units.len()`. The game replaces its start location table and pairs nydus canals and
    /// add-ons once per section, so the boundaries matter (`docs/spec/map-init.md` 3.6).
    pub unit_section_lengths: Vec<u32>,
}

impl<'a> From<&'a MapSetup> for MapTiles<'a> {
    fn from(map: &'a MapSetup) -> Self {
        Self {
            width: map.width,
            height: map.height,
            tileset: map.tileset,
            tiles: &map.tiles,
        }
    }
}

/// Everything a game starts from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameSetup {
    /// The RNG seed.
    pub seed: u32,
    pub limits: PoolLimits,
    pub source: GameSource,
    /// The raw game type id.
    pub game_type: u16,
    pub game_sub_type: u16,
    pub players: [PlayerSetup; PLAYER_SLOTS],
    pub map: MapSetup,
    /// The game template's team count (`num_teams`). Non-zero, in multiplayer, makes a shared
    /// control game, where a team's players control one set of units (`is_team_game`,
    /// the binary's name for it; `create_team_game_starting_units`); zero for melee
    /// and Top vs Bottom.
    pub num_teams: u8,
    /// Whether the Alliance command acts (`alliances_allowed`): the game template
    /// allows allies (`allies_enabled`, template +0xF) and is not in tournament mode (+0x12).
    /// Its matchmaker tests read the viewer's session, which a replay being played has none of.
    pub alliances_allowed: bool,
    /// The game's `is_multiplayer` (`docs/spec/live-vs-replay.md`): clear for stock playback of
    /// a replay, set for a live game and for ShieldBattery's playback. Whether the game is a
    /// replay being played (`is_replay`) is [`GameSource`]'s.
    pub multiplayer: bool,
    /// A shared control game's main players and starting races, which a replay's header does
    /// not hold (from ShieldBattery's `Sbat` section, or a live lobby).
    pub shared_control: Option<SharedControl>,
    /// How a replay's commands are handed to the game: as the stock client does, or as
    /// ShieldBattery does (`live-vs-replay.md` 3.2).
    pub dispatch: Dispatch,
    /// The ShieldBattery game logic version and disabled fixes the game was played with.
    pub logic: LogicVersion,
    /// The rules fields the map overwrites for this game; `None` plays the baked tables.
    pub rules_overrides: Option<Box<RulesOverrides>>,
    /// Every player's starting minerals: the template's value when its resource type is 1
    /// (`initialize_player_starting_resources`), else 0; gas always starts at 0.
    pub starting_minerals: u32,
    /// The map's own settings, for a game that uses them (`game_uses_map_settings`:
    /// victory condition, starting units and tournament mode all 0); `None` for melee.
    pub ums: Option<Box<ums::UmsSetup>>,
}

impl GameSetup {
    /// This replay as the stock client plays it, whatever ShieldBattery recorded in it: the
    /// multiplayer flag clear, stock dispatch, no main-player restore and no ShieldBattery
    /// logic.
    pub fn into_stock_playback(mut self) -> Self {
        self.multiplayer = false;
        self.shared_control = None;
        self.dispatch = Dispatch::Stock;
        self.logic = LogicVersion::default();
        self
    }
}

/// How a game is being played, as the game's own flags say (`docs/spec/live-vs-replay.md` 1):
/// simulation code tests these, never a mode by name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Play {
    /// `is_replay`: the commands come from a replay.
    pub replay: bool,
    /// `is_multiplayer`.
    pub multiplayer: bool,
    /// The game template's team count.
    pub num_teams: u8,
    /// The game type id.
    pub game_type: u16,
    pub dispatch: Dispatch,
    pub logic: LogicVersion,
}

impl Play {
    pub fn of(setup: &GameSetup) -> Self {
        Self {
            replay: matches!(setup.source, GameSource::Replay(_)),
            multiplayer: setup.multiplayer,
            num_teams: setup.num_teams,
            game_type: setup.game_type,
            dispatch: setup.dispatch,
            logic: setup.logic,
        }
    }

    /// `is_team_game` (the binary's name for a shared control game): multiplayer,
    /// and the template has teams.
    pub const fn shared_control(&self) -> bool {
        self.multiplayer && self.num_teams != 0
    }
}

/// A shared control game's state the replay header does not hold (`live-vs-replay.md` 2.2,
/// 3.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SharedControl {
    /// Each team's main player (game +0xDC), 0xFF for an absent team.
    pub main_players: [u8; 4],
    /// The races of the lobby slots before the main players are placed (game +0xD0).
    pub starting_races: [u8; 12],
}

/// How a replay's commands reach the game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dispatch {
    /// `step_replay_commands`: each command runs as its own slot.
    #[default]
    Stock,
    /// ShieldBattery's `process_replay_commands`: a shared control game's command runs as its
    /// team's main player, and a replayed Leave Game forces the next trigger pass.
    ShieldBattery,
}

/// ShieldBattery's game logic version and the fixes the game turned off (`live-vs-replay.md`
/// 3.4). Version 0, the default, is a game without ShieldBattery's logic changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LogicVersion {
    pub version: u16,
    /// Bits of the fixes turned off (`LogicFix::disable_bit` in ShieldBattery).
    pub disabled: u32,
}
