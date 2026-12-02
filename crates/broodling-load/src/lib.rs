//! Turns files into the plain-data inputs of a game (`broodling_core::setup`).
//!
//! Only replays so far. The rules for each mapping are in `docs/spec/game-start.md` and
//! `docs/spec/map-init.md`; this crate decodes and never interprets: the engine applies the melee
//! filters to the map entries.

mod commands;
mod map;
mod ums;

use std::io::Cursor;

use broodling_core::command::FrameCommands;
use broodling_core::limits::PoolLimits;
use broodling_core::ruleset::{GameSource, ReplayVersion};
use broodling_core::setup::{
    Dispatch, GameSetup, LogicVersion, PLAYER_SLOTS, PlayerSetup, SharedControl,
};
use broodrep::{BroodrepError, GameType, Replay, ReplaySection};

pub use commands::{CommandError, UserMap, command_length, decode_command, decode_commands};
pub use map::{decode_doodad, decode_unit, read_map};

/// Where the header's twelve player records start, and their size; the race is byte 9.
const HEADER_SLOTS: usize = 0xa1;
const HEADER_SLOT_SIZE: usize = 0x24;

/// Why a file could not be turned into a game.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("replay: {0}")]
    Replay(#[from] BroodrepError),
    #[error("map: {0}")]
    Map(#[from] broodmap::chk::ChkError),
    #[error("the replay has no embedded map")]
    NoMap,
    #[error("the map has no usable {0} section")]
    MissingSection(String),
    #[error("{tag} section of {size} bytes is refused: {rule}")]
    BadSectionSize {
        tag: &'static str,
        size: usize,
        rule: &'static str,
    },
    #[error("map dimensions {width}x{height} are above 256")]
    BadDimensions { width: u16, height: u16 },
    #[error("replay header has {0} player records, not 12")]
    PlayerCount(usize),
    #[error("the {0} replay section is malformed")]
    BadReplaySection(&'static str),
    #[error("refused: {0}")]
    Refused(&'static str),
    #[error("commands: {0}")]
    Commands(#[from] CommandError),
}

/// A replay turned into a game's input, with the replay kept for its commands.
pub struct LoadedReplay {
    pub setup: GameSetup,
    /// The number of frames the replay holds commands for.
    pub frames: u32,
    /// The parsed replay, which still owns its bytes. Commands are read from it on demand.
    pub replay: Replay<Cursor<Vec<u8>>>,
}

impl LoadedReplay {
    /// Decodes the replay's command stream from its raw section, on demand: the commands are
    /// not needed to set up the game, and a replay can hold hundreds of thousands. A replay with
    /// no command section has no batches. `broodrep`'s own parsed commands are not used; they
    /// misread the extended-limit tags (`docs/spec/commands.md` 9).
    ///
    /// Legacy (pre-1.21) replays use the same record framing and the same commands, only
    /// without the extended ids; their tags are 11 bits wide because their limits are legacy.
    ///
    /// A section can end in a fragment shorter than a record header (a recorded game cut off
    /// mid-write). The game peeks it as the next frame tag and reads it as a batch only on a step
    /// whose frame is past the last full batch's (`read_replay_command_data`;
    /// `docs/spec/commands.md` 1.1). When the last batch is at or past the frame before the
    /// replay's end, no such step exists and the fragment is inert, so it is dropped; otherwise
    /// the engine cannot know what runs, and the fragment is refused.
    pub fn commands(&mut self) -> Result<Vec<FrameCommands>, LoadError> {
        let Some(raw) = self.replay.read_raw_section(ReplaySection::Commands)? else {
            return Ok(Vec::new());
        };
        let users = UserMap::from_slots(self.replay.slots());
        Ok(decode_replay_commands(&raw, &users, self.frames)?)
    }
}

/// [`decode_commands`] with the replay's end frame, which decides whether a trailing fragment
/// shorter than a record header is inert ([`LoadedReplay::commands`]).
pub fn decode_replay_commands(
    raw: &[u8],
    users: &UserMap,
    end_frame: u32,
) -> Result<Vec<FrameCommands>, CommandError> {
    match decode_commands(raw, users) {
        Err(e @ CommandError::TrailingBytes { offset, .. }) => {
            let batches = decode_commands(&raw[..offset], users)?;
            let last = batches.last().map_or(0, |b| b.frame);
            if last.saturating_add(1) >= end_frame {
                Ok(batches)
            } else {
                Err(e)
            }
        }
        r => r,
    }
}

/// Reads a replay's header, version sections and embedded map.
pub fn game_setup_from_replay(bytes: &[u8]) -> Result<LoadedReplay, LoadError> {
    let mut replay = Replay::new(Cursor::new(bytes.to_vec()))?;

    // The header's record index is the player slot and the start location index
    // (`docs/spec/map-init.md` 2.7).
    let slots = replay.slots();
    if slots.len() != PLAYER_SLOTS {
        return Err(LoadError::PlayerCount(slots.len()));
    }
    let mut players = [PlayerSetup::default(); PLAYER_SLOTS];
    for (player, slot) in players.iter_mut().zip(slots) {
        *player = PlayerSetup {
            kind: slot.player_type as u8,
            race: slot.race as u8,
            force: slot.team,
            storm_id: slot.network_id,
        };
    }
    // `broodrep` reads every race above 2 as Random (6); the game copies the header's byte as it
    // is (`copy_replay_players`), and empty slots can hold 7.
    if let Some(header) = replay.read_raw_section(ReplaySection::Header)? {
        for (i, player) in players.iter_mut().enumerate() {
            if let Some(&race) = header.get(HEADER_SLOTS + i * HEADER_SLOT_SIZE + 9) {
                player.race = race;
            }
        }
    }
    let seed = replay.header.start_time;
    let game_type = raw_game_type(replay.game_type());
    let game_sub_type = replay.game_sub_type();
    let frames = replay.frames();
    let header = replay
        .read_raw_section(ReplaySection::Header)?
        .unwrap_or_default();
    let num_teams = *header
        .get(HEADER_NUM_TEAMS)
        .ok_or(LoadError::BadReplaySection("header"))?;
    let byte = |at: usize| {
        header
            .get(at)
            .copied()
            .ok_or(LoadError::BadReplaySection("header"))
    };
    let alliances_allowed = byte(HEADER_ALLIES_ENABLED)? == 1 && byte(HEADER_TOURNAMENT_MODE)? == 0;

    // `broodrep`'s own fallback for a missing `LMTS` disagrees with the game's legacy table.
    let limits = match unwrapped_section(&mut replay, ReplaySection::Limits, "LMTS")? {
        None => PoolLimits::LEGACY,
        Some(payload) => {
            let count = |i: usize| word(&payload, i * 4).ok_or(LoadError::BadReplaySection("LMTS"));
            // Out-of-range counts fall back to the extended table, as in the game.
            PoolLimits::from_replay(PoolLimits {
                images: count(0)?,
                sprites: count(1)?,
                lone_sprites: count(2)?,
                units: count(3)?,
                bullets: count(4)?,
                orders: count(5)?,
                fog_sprites: count(6)?,
            })
        }
    };

    // A missing section reads as zeros (`docs/subsystems.md`, Version gates).
    let bfix = unwrapped_section(&mut replay, ReplaySection::Bfix, "BFIX")?;
    let gcfg = unwrapped_section(&mut replay, ReplaySection::Gcfg, "GCFG")?;
    let version = ReplayVersion {
        bfix_flags: match &bfix {
            Some(payload) => word(payload, 0).ok_or(LoadError::BadReplaySection("BFIX"))?,
            None => 0,
        },
        build: match &gcfg {
            Some(payload) => word(payload, 4).ok_or(LoadError::BadReplaySection("GCFG"))?,
            None => 0,
        },
        build_variant: match &gcfg {
            Some(payload) => *payload
                .get(0x10)
                .ok_or(LoadError::BadReplaySection("GCFG"))?,
            None => 0,
        },
    };

    let chk = replay
        .read_raw_section(ReplaySection::MapData)?
        .ok_or(LoadError::NoMap)?;
    let map = read_map(&chk)?;
    // `game_uses_map_settings`: victory condition, starting units and tournament
    // mode all 0 in the template.
    let uses_map_settings = byte(HEADER_VICTORY_CONDITION)? == 0
        && byte(HEADER_STARTING_UNITS)? == 0
        && byte(HEADER_TOURNAMENT_MODE)? == 0;
    let (ums, rules_overrides) = if uses_map_settings {
        let parsed = broodmap::Chk::from_bytes(chk.to_vec(), None)?;
        let (mut ums, overrides) = ums::read_ums(&parsed, &chk)?;
        // A replay's user-select slots are the ones its lobby recorded, not the map's `SIDE`:
        // a replay whose header has none creates no starting units (`notemplate-sb-zero`).
        let slots = header
            .get(HEADER_USER_SELECT..HEADER_USER_SELECT + 8)
            .ok_or(LoadError::BadReplaySection("header"))?;
        ums.user_select = core::array::from_fn(|p| slots[p] != 0);
        (Some(ums), overrides)
    } else {
        (None, None)
    };
    let shieldbattery = shieldbattery_playback(&mut replay)?;

    Ok(LoadedReplay {
        setup: GameSetup {
            seed,
            limits,
            source: GameSource::Replay(version),
            game_type,
            game_sub_type,
            players,
            map,
            num_teams,
            alliances_allowed,
            multiplayer: shieldbattery.is_some(),
            shared_control: shieldbattery.and_then(|s| s.shared_control),
            dispatch: if shieldbattery.is_some() {
                Dispatch::ShieldBattery
            } else {
                Dispatch::Stock
            },
            logic: shieldbattery.map(|s| s.logic).unwrap_or_default(),
            rules_overrides,
            starting_minerals: if byte(HEADER_RESOURCE_TYPE)? == 1 {
                word(&header, HEADER_RESOURCE_VALUE).ok_or(LoadError::BadReplaySection("header"))?
            } else {
                0
            },
            ums,
        },
        frames,
        replay,
    })
}

/// What a replay's `Sbat` section sets up for ShieldBattery playback.
#[derive(Clone, Copy, Debug)]
struct ShieldBatteryPlayback {
    shared_control: Option<SharedControl>,
    logic: LogicVersion,
}

/// `Sbat`'s starting races (ShieldBattery's `replay.rs`, `add_shieldbattery_data`), raw: the
/// parsed form keeps only Zerg, Terran, Protoss and Random.
const SBAT_STARTING_RACES: usize = 0x1a;

/// A replay with a ShieldBattery `Sbat` section loads as ShieldBattery playback
/// (`docs/spec/live-vs-replay.md` 5): the multiplayer flag, its dispatch, its logic version, and
/// a shared control game's main players and starting races.
fn shieldbattery_playback(
    replay: &mut Replay<Cursor<Vec<u8>>>,
) -> Result<Option<ShieldBatteryPlayback>, LoadError> {
    let Some(data) = replay.get_shieldbattery_section()? else {
        return Ok(None);
    };
    let raw = replay
        .read_raw_section(ReplaySection::ShieldBattery)?
        .unwrap_or_default();
    let mut main_players = data.team_game_main_players;
    // As ShieldBattery reads it: any main player past 7 other than "no team" means no shared control.
    if main_players.iter().any(|&p| p >= 8 && p != 0xff) {
        main_players = [0; 4];
    }
    let mut starting_races = [0u8; 12];
    match raw.get(SBAT_STARTING_RACES..SBAT_STARTING_RACES + 12) {
        Some(races) => starting_races.copy_from_slice(races),
        None => {
            for (dst, race) in starting_races.iter_mut().zip(data.starting_races) {
                *dst = race as u8;
            }
        }
    }
    Ok(Some(ShieldBatteryPlayback {
        shared_control: (main_players != [0; 4]).then_some(SharedControl {
            main_players,
            starting_races,
        }),
        logic: LogicVersion {
            version: data.game_logic_version.unwrap_or(0),
            disabled: data.disabled_logic_fixes.unwrap_or(0),
        },
    }))
}

/// The header holds the game template from 0x81 (`restore_game_data_from_replay_header`
/// copies it back): game type u16 at +0, sub type u16 at +2,..., team count u8 at
/// +0x10. The game type at 0x81 equals the one at 0x3C in every capture.
const HEADER_NUM_TEAMS: usize = 0x91;
/// The template's victory condition (+8) and starting units (+0xC).
const HEADER_VICTORY_CONDITION: usize = 0x89;
const HEADER_STARTING_UNITS: usize = 0x8d;
/// The template's resource type (+9: 1 sets every player's minerals to the resource value) and
/// resource value (+0x17, u32).
const HEADER_RESOURCE_TYPE: usize = 0x8a;
const HEADER_RESOURCE_VALUE: usize = 0x98;
/// The template's `allies_enabled` (+0xF, 1 = allowed) and `tournament_mode` (+0x12).
const HEADER_ALLIES_ENABLED: usize = 0x90;
const HEADER_TOURNAMENT_MODE: usize = 0x93;
/// `replay_ums_user_select_slots` (header +0x271, 8 bytes), which the lobby's
/// `load_ums_user_select_slots` records for the replay.
const HEADER_USER_SELECT: usize = 0x271;

/// The little-endian u32 at `at`, if the payload reaches that far.
fn word(payload: &[u8], at: usize) -> Option<u32> {
    let bytes = payload.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

/// The payload of one of Blizzard's modern sections, or `None` if the replay has no such
/// section. `broodrep` returns these with their inner framing (checksum, chunk count, then
/// size-prefixed chunks), which this strips.
fn unwrapped_section(
    replay: &mut Replay<Cursor<Vec<u8>>>,
    section: ReplaySection,
    name: &'static str,
) -> Result<Option<Vec<u8>>, LoadError> {
    let Some(raw) = replay.read_raw_section(section)? else {
        return Ok(None);
    };
    let bad = || LoadError::BadReplaySection(name);
    let chunk_count = word(&raw, 4).ok_or_else(bad)?;
    let mut at = 8usize;
    let mut payload = Vec::new();
    for _ in 0..chunk_count {
        let size = word(&raw, at).ok_or_else(bad)? as usize;
        at += 4;
        let end = at.checked_add(size).ok_or_else(bad)?;
        payload.extend_from_slice(raw.get(at..end).ok_or_else(bad)?);
        at = end;
    }
    Ok(Some(payload))
}

/// The game type id as stored in the header.
fn raw_game_type(game_type: GameType) -> u16 {
    match game_type {
        GameType::None => 0,
        GameType::Melee => 2,
        GameType::FreeForAll => 3,
        GameType::OneOnOne => 4,
        GameType::CaptureTheFlag => 5,
        GameType::Greed => 6,
        GameType::Slaughter => 7,
        GameType::SuddenDeath => 8,
        GameType::Ladder => 9,
        GameType::UseMapSettings => 10,
        GameType::TeamMelee => 11,
        GameType::TeamFreeForAll => 12,
        GameType::TeamCaptureTheFlag => 13,
        GameType::TopVsBottom => 15,
        GameType::Unknown(value) => value,
    }
}

#[cfg(test)]
mod tests;
