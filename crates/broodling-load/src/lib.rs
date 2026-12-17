//! Turns files into the plain-data inputs of a game (`broodling_core::setup`).
//!
//! It reads replays only; a game's map is the copy its replay embeds. The rules for each mapping
//! are in `docs/spec/game-start.md` and `docs/spec/map-init.md`. Map entries are decoded, never
//! filtered: the engine applies the melee filters to them.

mod commands;
mod map;
pub mod turns;
mod ums;

use std::io::Cursor;

use broodling_core::command::FrameCommands;
use broodling_core::limits::PoolLimits;
use broodling_core::ruleset::{ClientBuild, GameSource, ReplayVersion};
use broodling_core::setup::{
    Dispatch, GameSetup, GameTemplate, LogicVersion, PLAYER_SLOTS, PlayerSetup, SharedControl,
};
use broodrep::{BroodrepError, DecompressionConfig, GameType, Replay, ReplaySection};

pub use commands::{
    CommandError, Reader, UserMap, command_length, decode_command, decode_commands,
    decode_commands_with,
};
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
    #[error("malformed replay: {0}")]
    Malformed(Malformed),
}

/// A replay the game would play, but which cannot hold the game that was played
/// (`docs/spec/game-start.md` 2.1). The game validates none of this: it plays whatever header it
/// is given. Loading such a replay is an error unless the caller opts in with
/// [`LoadOptions::accept_malformed`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Malformed {
    /// The header's game template has game type 0, which no lobby makes. The game plays an
    /// all-zero template as Use Map Settings, with no starting units and no resources.
    #[error(
        "the header's game template is empty (game type 0), so the replay does not hold the game \
         that was played; a ShieldBattery bug wrote such files"
    )]
    EmptyTemplate,
    /// The template's game type is not the header's own game type (0x3C), which a lobby writes
    /// from the same template.
    #[error(
        "the header's game template is for game type {template} but the header names game type \
         {header}, so the replay does not hold the game that was played"
    )]
    GameTypeMismatch { template: u16, header: u16 },
}

/// How a replay is read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LoadOptions {
    /// Load a [`Malformed`] replay anyway, as the real game would play it: for studying the
    /// file, or for comparing the engine with the game on it.
    pub accept_malformed: bool,
    /// The replay speed stock SC:R plays the replay at: the viewer's speed setting and the
    /// multiplier (1, 2, 4, 8 or 16). Its trigger waits count down by that speed's frame time, so
    /// a replay that waits plays out differently at each (`map-settings.md` 6). `None` counts
    /// them as the game was played ([`played_frame_ms`]), which is also how ShieldBattery plays
    /// any replay back, at every speed.
    pub replay_speed: Option<(u8, u32)>,
}

impl LoadOptions {
    /// Every replay the real game would play, malformed or not.
    pub const ACCEPT_MALFORMED: Self = Self {
        accept_malformed: true,
        replay_speed: None,
    };

    /// A replay as a capture of stock playback plays it: malformed or not, at Fastest and 16x
    /// (`tools/capture.ps1`).
    pub const CAPTURE: Self = Self {
        accept_malformed: true,
        replay_speed: Some((6, 16)),
    };
}

/// `apply_replay_speed`: a frame's milliseconds at a speed setting and
/// multiplier, the game speed's frame time divided by the multiplier, or for the slowest
/// speed multiplied by it.
pub fn replay_frame_ms(speed: u8, multiplier: u32) -> u32 {
    let base = broodling_core::triggers::frame_ms(speed);
    if speed == 0 {
        base.wrapping_mul(multiplier)
    } else {
        base / multiplier.max(1)
    }
}

/// The frame times SC:R's lobby plays a game at for a `#X1` to `#X5` tag in the game's name, by
/// level. They replace the frame time of every speed setting.
const SPEED_TAG_FRAME_MS: [u32; 5] = [36, 29, 21, 12, 1];

/// The frame time a game name's speed tag asks for, as SC:R's lobby reads the name: only its
/// first `#` can start the tag, an `X` of either case follows it, and the one character after
/// that is the level. Whatever comes after the level is ignored.
fn speed_tag_frame_ms(name: &[u8]) -> Option<u32> {
    let name = name.split(|&b| b == 0).next()?;
    let tag = name.iter().position(|&b| b == b'#')?;
    match *name.get(tag + 1..tag + 3)? {
        [b'X' | b'x', level @ b'1'..=b'5'] => Some(SPEED_TAG_FRAME_MS[usize::from(level - b'1')]),
        _ => None,
    }
}

/// The milliseconds a frame counted the trigger waits down by when the game was played
/// (`map-settings.md` 6): the frame time of the header's game speed, unless SC:R's lobby started
/// the game under a name with a speed tag. `name` is the header's game name, which keeps the
/// name's first 23 bytes: a tag that starts later is lost, and such a game counts as untagged.
/// A game ShieldBattery started (`shieldbattery`: the replay has its section) never went through
/// that lobby, and its name is not read.
pub fn played_frame_ms(speed: u8, name: &[u8], shieldbattery: bool) -> u32 {
    let tagged = match shieldbattery {
        true => None,
        false => speed_tag_frame_ms(name),
    };
    tagged.unwrap_or_else(|| broodling_core::triggers::frame_ms(speed))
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
    /// mid-write). SC:R's reader peeks it as the next frame tag and reads it as a batch only on a
    /// step whose frame is past the last full batch's (`read_replay_command_data`;
    /// `docs/spec/commands.md` 1.1). When the last batch is at or past the frame before the
    /// replay's end, no such step exists and the fragment is inert, so it is dropped; otherwise
    /// the engine cannot know what runs, and the fragment is refused. ShieldBattery's reader
    /// never runs a fragment, so under it every fragment is dropped.
    ///
    /// `dispatch` is the playback the game will start in (its setup's `dispatch`), whose reader
    /// decides whether a held batch past 512 bytes marks the run ([`Reader::of`]).
    pub fn commands(&mut self, dispatch: Dispatch) -> Result<Vec<FrameCommands>, LoadError> {
        self.commands_read_by(Reader::of(dispatch))
    }

    /// [`Self::commands`] as `reader` reads the stream.
    pub fn commands_read_by(&mut self, reader: Reader) -> Result<Vec<FrameCommands>, LoadError> {
        let Some(raw) = self.replay.read_raw_section(ReplaySection::Commands)? else {
            return Ok(Vec::new());
        };
        let users = UserMap::from_slots(self.replay.slots());
        Ok(decode_replay_commands(&raw, &users, self.frames, reader)?)
    }

    /// The raw command section, as the recording client wrote it (empty when there is none).
    pub fn raw_commands(&mut self) -> Result<Vec<u8>, LoadError> {
        Ok(self
            .replay
            .read_raw_section(ReplaySection::Commands)?
            .unwrap_or_default())
    }
}

/// [`decode_commands_with`] with the replay's end frame, which decides whether a trailing
/// fragment shorter than a record header is inert under SC:R's reader
/// ([`LoadedReplay::commands`]).
pub fn decode_replay_commands(
    raw: &[u8],
    users: &UserMap,
    end_frame: u32,
    reader: Reader,
) -> Result<Vec<FrameCommands>, CommandError> {
    match decode_commands_with(raw, users, reader) {
        Err(e @ CommandError::TrailingBytes { offset, .. }) => {
            let batches = decode_commands_with(&raw[..offset], users, reader)?;
            let last = batches.last().map_or(0, |b| b.frame);
            if reader == Reader::ShieldBattery || last.saturating_add(1) >= end_frame {
                Ok(batches)
            } else {
                Err(e)
            }
        }
        r => r,
    }
}

/// Reads a replay's header, version sections and embedded map, refusing a [`Malformed`] one.
pub fn game_setup_from_replay(bytes: &[u8]) -> Result<LoadedReplay, LoadError> {
    game_setup_from_replay_with(bytes, LoadOptions::default())
}

/// The limits the replay reader decompresses under: its own, which guard against a file made
/// to exhaust the reader, less the time limit where no clock exists to hold it to
/// (`wasm32-unknown-unknown`, where asking the time panics). The size and ratio limits bound
/// the work there.
fn decompression_limits() -> DecompressionConfig {
    let mut limits = DecompressionConfig::default();
    if cfg!(all(target_family = "wasm", target_os = "unknown")) {
        limits.max_decompression_time = None;
    }
    limits
}

/// [`game_setup_from_replay`] with options.
pub fn game_setup_from_replay_with(
    bytes: &[u8],
    options: LoadOptions,
) -> Result<LoadedReplay, LoadError> {
    let mut replay =
        Replay::new_with_decompression_config(Cursor::new(bytes.to_vec()), decompression_limits())?;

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
    let header_game_type = raw_game_type(replay.game_type());
    let frames = replay.frames();
    let header = replay
        .read_raw_section(ReplaySection::Header)?
        .unwrap_or_default();
    let template = header
        .get(HEADER_TEMPLATE..HEADER_TEMPLATE + GameTemplate::SIZE)
        .and_then(|b| b.try_into().ok())
        .map(GameTemplate::from_bytes)
        .ok_or(LoadError::BadReplaySection("header"))?;
    if let Some(m) = malformed(&template, header_game_type)
        && !options.accept_malformed
    {
        return Err(LoadError::Malformed(m));
    }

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
    let (mut ums, rules_overrides) = if template.uses_map_settings() {
        let parsed = broodmap::Chk::from_bytes(chk.to_vec(), None)?;
        let (mut ums, overrides) = ums::read_ums(&parsed, &chk)?;
        // A replay's user-select slots are the ones its lobby recorded, not the map's `SIDE`:
        // a replay whose header has none creates no starting units.
        let slots = header
            .get(HEADER_USER_SELECT..HEADER_USER_SELECT + 8)
            .ok_or(LoadError::BadReplaySection("header"))?;
        ums.user_select = core::array::from_fn(|p| slots[p] != 0);
        (Some(ums), overrides)
    } else {
        (None, None)
    };
    let shieldbattery = shieldbattery_playback(&mut replay)?;
    if let Some(ums) = &mut ums {
        ums.trigger_frame_ms = match options.replay_speed {
            Some((speed, multiplier)) => replay_frame_ms(speed, multiplier),
            None => played_frame_ms(
                header.get(HEADER_GAME_SPEED).copied().unwrap_or(6),
                header.get(HEADER_GAME_NAME).unwrap_or_default(),
                shieldbattery.is_some(),
            ),
        };
    }

    Ok(LoadedReplay {
        setup: GameSetup {
            seed,
            limits,
            source: GameSource::Replay(version),
            template,
            players,
            map,
            multiplayer: shieldbattery.is_some(),
            shared_control: shieldbattery.and_then(|s| s.shared_control),
            dispatch: if shieldbattery.is_some() {
                Dispatch::ShieldBattery
            } else {
                Dispatch::Stock
            },
            logic: shieldbattery.map(|s| s.logic).unwrap_or_default(),
            rules_overrides,
            ums,
            client: ClientBuild::Bits64,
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

/// The header's game name: 24 bytes, ended by its first zero.
const HEADER_GAME_NAME: core::ops::Range<usize> = 0x18..0x30;
/// The header's game speed, 0 (slowest) to 6 (fastest).
const HEADER_GAME_SPEED: usize = 0x3a;
/// The header holds the game template from 0x81 (`restore_game_data_from_replay_header`
/// copies it back).
const HEADER_TEMPLATE: usize = 0x81;
/// `replay_ums_user_select_slots` (header +0x271, 8 bytes), which the lobby's
/// `load_ums_user_select_slots` records for the replay.
const HEADER_USER_SELECT: usize = 0x271;

/// Why a template cannot be the one a game was played with, if it cannot.
fn malformed(template: &GameTemplate, header_game_type: u16) -> Option<Malformed> {
    if template.game_type == 0 {
        Some(Malformed::EmptyTemplate)
    } else if template.game_type != header_game_type {
        Some(Malformed::GameTypeMismatch {
            template: template.game_type,
            header: header_game_type,
        })
    } else {
        None
    }
}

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
