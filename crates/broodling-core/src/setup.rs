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
use crate::ruleset::{ClientBuild, GameSource};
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
    /// The `OWNR` bytes of slots 0 to 7 (the last section of at least 8 bytes), from which a
    /// replay's playback picks its local player ([`GameSetup::replay_local_player`]).
    pub owners: Option<[u8; 8]>,
    /// No `MTXM` section reaches `width * height` tiles, so the engine cannot know the game's
    /// tiles past them (`docs/spec/map-init.md` 3.4); `tiles` holds zero there.
    pub tiles_unwritten: bool,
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

/// The game template (`GameTemplate`, 32 bytes, packed), which a replay's header holds from
/// 0x81 and `restore_game_data_from_replay_header` copies back. The simulation reads
/// these fields and never the header's own game type at 0x3C (`game-start.md` 2.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GameTemplate {
    /// +0: the game type id. Top vs Bottom (0x0F) and the shared control types are told by it.
    pub game_type: u16,
    pub game_sub_type: u16,
    /// +4: the sub type's display and label words read as one u32, on which Greed's and
    /// Slaughter's triggers are keyed.
    pub sub_type_value: u32,
    /// +8: [`victory`].
    pub victory_condition: u8,
    /// +9: [`resources`].
    pub resource_type: u8,
    /// +0xA: 0 map default, 1 standard. Read by no simulation code.
    pub unit_stats: u8,
    /// +0xB: 0 off, 1 WarCraft-style, 2 on. Read by no simulation code.
    pub fog_of_war: u8,
    /// +0xC: [`starting_units`].
    pub starting_units: u8,
    /// +0xD: 0 random, 1 fixed. A replay's slots are already placed.
    pub fixed_positions: u8,
    /// +0xE: which player types the lobby allows; 1 or 3 allows computers.
    pub restrictions: u8,
    /// +0xF: 1 when allies are allowed.
    pub allies_enabled: u8,
    /// +0x10: the team count, 0 or 2 to 4. Non-zero, in multiplayer, makes a shared control
    /// game, where a team's players control one set of units (`is_team_game`, the
    /// binary's name for it; `create_team_game_starting_units`).
    pub num_teams: u8,
    /// +0x11: 1 when cheat codes are allowed.
    pub cheats_enabled: u8,
    /// +0x12.
    pub tournament_mode: u8,
    /// +0x13. Read by no simulation code.
    pub victory_value: u32,
    /// +0x17: every player's minerals when the resource type is a fixed value.
    pub mineral_value: u32,
    /// +0x1B. Read by no simulation code: gas starts at 0.
    pub gas_value: u32,
}

/// `GameVictoryCondition` values.
pub mod victory {
    pub const MAP_DEFAULT: u8 = 0;
    pub const MELEE: u8 = 1;
    pub const HIGH_SCORE: u8 = 2;
    pub const RESOURCES: u8 = 3;
    pub const CAPTURE_THE_FLAG: u8 = 4;
    pub const SUDDEN_DEATH: u8 = 5;
    pub const SLAUGHTER: u8 = 6;
    pub const ONE_ON_ONE: u8 = 7;
}

/// `GameResourceType` values. Only a fixed value gives anything: low, medium, high and income
/// start at 0 like map default (`initialize_player_starting_resources`).
pub mod resources {
    pub const MAP_DEFAULT: u8 = 0;
    pub const FIXED_VALUE: u8 = 1;
}

/// `GameStartingUnitsMode` values.
pub mod starting_units {
    pub const MAP_DEFAULT: u8 = 0;
    pub const WORKERS: u8 = 1;
    pub const WORKERS_AND_CENTER: u8 = 2;
}

impl GameTemplate {
    /// The template's size in bytes.
    pub const SIZE: usize = 32;

    /// A melee template as a lobby makes it: the game type and its team count, melee victory,
    /// 50 minerals, workers and a center, allies allowed.
    pub const fn melee(game_type: u16, num_teams: u8) -> Self {
        Self {
            game_type,
            game_sub_type: 1,
            sub_type_value: 0,
            victory_condition: victory::MELEE,
            resource_type: resources::FIXED_VALUE,
            unit_stats: 1,
            fog_of_war: 2,
            starting_units: starting_units::WORKERS_AND_CENTER,
            fixed_positions: 0,
            restrictions: 1,
            allies_enabled: 1,
            num_teams,
            cheats_enabled: 0,
            tournament_mode: 0,
            victory_value: 0,
            mineral_value: 50,
            gas_value: 0,
        }
    }

    /// Decodes the template's bytes, little-endian.
    pub fn from_bytes(b: &[u8; Self::SIZE]) -> Self {
        let word = |at: usize| u16::from_le_bytes([b[at], b[at + 1]]);
        let dword = |at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
        Self {
            game_type: word(0),
            game_sub_type: word(2),
            sub_type_value: dword(4),
            victory_condition: b[8],
            resource_type: b[9],
            unit_stats: b[0xa],
            fog_of_war: b[0xb],
            starting_units: b[0xc],
            fixed_positions: b[0xd],
            restrictions: b[0xe],
            allies_enabled: b[0xf],
            num_teams: b[0x10],
            cheats_enabled: b[0x11],
            tournament_mode: b[0x12],
            victory_value: dword(0x13),
            mineral_value: dword(0x17),
            gas_value: dword(0x1b),
        }
    }

    /// `game_uses_map_settings`: map default victory and starting units, and not a
    /// tournament. The map's own sections, triggers and forces then rule the game, whatever the
    /// game type says.
    pub const fn uses_map_settings(&self) -> bool {
        self.victory_condition == victory::MAP_DEFAULT
            && self.starting_units == starting_units::MAP_DEFAULT
            && self.tournament_mode == 0
    }

    /// Whether the Alliance command acts (`alliances_allowed`): allies allowed and
    /// not a tournament. Its matchmaker tests read the viewer's session, which a replay being
    /// played has none of.
    pub const fn alliances_allowed(&self) -> bool {
        self.allies_enabled == 1 && self.tournament_mode == 0
    }

    /// Every player's starting minerals (`initialize_player_starting_resources`).
    pub const fn starting_minerals(&self) -> u32 {
        if self.resource_type == resources::FIXED_VALUE {
            self.mineral_value
        } else {
            0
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
    /// The game template: everything the simulation knows of the game type and its settings.
    pub template: GameTemplate,
    pub players: [PlayerSetup; PLAYER_SLOTS],
    pub map: MapSetup,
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
    /// The map's own settings, for a game that uses them (`game_uses_map_settings`:
    /// victory condition, starting units and tournament mode all 0); `None` for melee.
    pub ums: Option<Box<ums::UmsSetup>>,
    /// The client build whose answers the game gives where the builds differ: the 64-bit one,
    /// unless the oracle compares the game with its captures of the 32-bit client.
    pub client: ClientBuild,
}

impl GameSetup {
    /// The slot a replay's playback makes its local player, whose bit alone is the viewer's mask
    /// while the map is placed (`sprites.md` 8.3). The playing client joins its own lobby, built
    /// from the map and the game type before the replay's players are copied in
    /// (`init_game_network`), and `recv_lobby_player_join` reserves it
    /// the first open slot (`reserve_open_player_slot`): with the map's settings, the
    /// first `OWNR` of 6; otherwise computer and fixed slots (3, 4, 5, 7) are first made open
    /// (`normalize_standard_map_lobby_slots`). In a shared control game the team with
    /// the most open slots is taken, the earlier one on a tie (`choose_team_for_open_player_slot`).
    /// `None` when not a replay, when the map has no `OWNR`, for Top vs Bottom,
    /// whose team layout is not read, or when no slot is open.
    pub fn replay_local_player(&self) -> Option<u8> {
        if !matches!(self.source, GameSource::Replay(_)) || self.template.game_type == 0x0f {
            return None;
        }
        let owners = self.map.owners?;
        let ums = self.ums.is_some();
        let open = |t: u8| if ums { t == 6 } else { matches!(t, 3..=7) };
        let teams = usize::from(self.template.num_teams);
        if self.multiplayer && teams != 0 {
            let per_team = match teams {
                2 => 4,
                3 => 3,
                4 => 2,
                _ => return None,
            };
            let open_in =
                |t: usize| (t * per_team..(t + 1) * per_team).filter(|&i| i < 8 && open(owners[i]));
            let team = (0..teams).fold(0, |best, t| {
                if open_in(t).count() > open_in(best).count() {
                    t
                } else {
                    best
                }
            });
            return open_in(team).next().map(|i| i as u8);
        }
        (0..8u8).find(|&i| open(owners[usize::from(i)]))
    }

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
    /// The game template's game type id.
    pub game_type: u16,
    /// The template allows cheat codes (`are_game_template_cheats_enabled`).
    pub cheats: bool,
    /// The template's victory condition ([`victory`]), which `eliminate_defeated_player` reads.
    pub victory: u8,
    pub dispatch: Dispatch,
    pub logic: LogicVersion,
    /// `local_player_id` in a replay's playback ([`GameSetup::replay_local_player`]), which the
    /// result cheats and the result-check timer read. `None` live, where each client has its
    /// own, and in a replay whose local player the engine cannot tell.
    pub local_player: Option<u8>,
}

impl Play {
    pub fn of(setup: &GameSetup) -> Self {
        Self {
            replay: matches!(setup.source, GameSource::Replay(_)),
            multiplayer: setup.multiplayer,
            num_teams: setup.template.num_teams,
            game_type: setup.template.game_type,
            cheats: setup.template.cheats_enabled == 1,
            victory: setup.template.victory_condition,
            dispatch: setup.dispatch,
            logic: setup.logic,
            local_player: setup.replay_local_player(),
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
    /// SC:R's `step_replay_commands`: each command runs as its own slot. A held batch past 512
    /// bytes, whose tail that reader runs from stale buffers, runs whole and marks the run
    /// (`commands.md` 1.1).
    #[default]
    Stock,
    /// ShieldBattery's replacement reader and `process_replay_commands`: a held batch runs whole,
    /// a shared control game's command runs as its team's main player, an observer's commands
    /// are dropped, and a replayed Leave Game forces the next trigger pass
    /// (`live-vs-replay.md` 3.2).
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_one_on_one_template_decodes() {
        // A one-on-one replay's header from 0x81.
        let mut b = [0u8; GameTemplate::SIZE];
        b[..0x18].copy_from_slice(&[
            4, 0, 1, 0, 0, 0, 0, 0, 7, 1, 1, 2, 2, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0x32,
        ]);
        let t = GameTemplate::from_bytes(&b);
        assert_eq!((t.game_type, t.game_sub_type), (4, 1));
        assert_eq!(t.victory_condition, victory::ONE_ON_ONE);
        assert_eq!(t.starting_units, starting_units::WORKERS_AND_CENTER);
        assert_eq!(t.starting_minerals(), 50);
        assert!(!t.uses_map_settings());
        assert!(!t.alliances_allowed());
        assert_eq!(t.cheats_enabled, 1);
    }

    #[test]
    fn an_empty_template_uses_the_map_settings_and_starts_with_nothing() {
        let t = GameTemplate::from_bytes(&[0; GameTemplate::SIZE]);
        assert!(t.uses_map_settings());
        assert_eq!(t.starting_minerals(), 0);
        let mut fixed = t;
        fixed.mineral_value = 50;
        assert_eq!(
            fixed.starting_minerals(),
            0,
            "only a fixed value gives minerals"
        );
    }
}
