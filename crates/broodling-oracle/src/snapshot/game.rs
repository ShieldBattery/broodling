//! The game struct's per-player and game-wide tables, and the `players` array. Offsets and
//! evidence: [`layout::game`](super::layout::game).
//!
//! Tech and upgrade tables are split by the game into an original half and a Brood War half;
//! here they are joined into one row per player indexed by tech (0..44) or upgrade (0..61) id.
//!
//! Left out of the struct as not simulation state: the camera fields (not in the dump), bgm song,
//! map path and title, campaign and next-scenario fields, colour tables (self alliance, palette,
//! minimap), force names and objective strings (map text), and the scr colour block at the end.

use super::Pools;
use super::layout::game as g;
use super::unsynced::Local;
use super::{Point, globals::UNIT_TYPES};
use crate::error::DumpError;

/// Techs, upgrades and players.
pub const TECHS: usize = 44;
pub const UPGRADES: usize = 61;
pub const PLAYERS: usize = 12;
const TECHS_SC: usize = 24;
const UPGRADES_SC: usize = 46;

/// A trigger location (`bw_dat` `Location`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Location {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub unk: u16,
    pub flags: u16,
}

/// One entry of the `players` array (`bw_dat` `Player`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct PlayerSnap {
    pub id: u32,
    /// `u32::MAX` for an empty slot.
    pub storm_id: u32,
    /// 0 none, 1 computer, 2 human, ...
    pub player_type: u8,
    /// 0 Zerg, 1 Terran, 2 Protoss, 6 neutral, 7 none (as `bw_dat`).
    pub race: u8,
    pub team: u8,
    pub name: String,
}

/// The game struct's tables. Rows are per player (12) unless noted.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GameTables {
    pub minerals: [u32; PLAYERS],
    pub gas: [u32; PLAYERS],
    pub cumulative_gas: [u32; PLAYERS],
    pub cumulative_minerals: [u32; PLAYERS],
    /// `starting_local_player_id`: who the local client was.
    pub starting_local_player: Local<u32>,
    pub starting_player_types: [u8; PLAYERS],
    pub starting_races: [u8; PLAYERS],
    pub team_game_main_player: [u8; 4],
    /// `active_net_players`.
    pub active_net_players: u8,
    /// Shared vision: bit n of player p's mask lets p see what n sees.
    pub visions: [u32; PLAYERS],
    pub player_randomization: [u32; 8],
    pub frame_count: u32,
    /// `[player][unit type]`: 1 if the type may be built.
    pub unit_availability: Vec<[u8; UNIT_TYPES]>,
    /// `[kind][player]`, the 18 score kinds in BWAPI's order (see the layout).
    pub scores: [[u32; PLAYERS]; g::SCORE_KINDS],
    pub custom_score: [u32; PLAYERS],
    /// `[unit type][player]`.
    pub unit_kills: Vec<[u32; PLAYERS]>,
    pub deaths: Vec<[u32; PLAYERS]>,
    /// `[player][tech]`, both halves joined.
    pub tech_availability: [[u8; TECHS]; PLAYERS],
    pub tech_level: [[u8; TECHS]; PLAYERS],
    /// Bit t: tech t being researched.
    pub tech_in_progress: [u64; PLAYERS],
    /// The original game's research bits (techs 0..24), zero in every dump.
    pub tech_in_progress_legacy: [[u8; 3]; PLAYERS],
    /// `[player][upgrade]`, both halves joined.
    pub upgrade_limit: [[u8; UPGRADES]; PLAYERS],
    pub upgrade_level: [[u8; UPGRADES]; PLAYERS],
    /// Bit u: upgrade u in progress.
    pub upgrade_in_progress: [u64; PLAYERS],
    /// Players 0..8.
    pub player_forces: [u8; 8],
    pub force_flags: [u8; 4],
    /// `[player][other]`: 0 enemy, 1 allied, 2 allied victory.
    pub alliances: [[u8; PLAYERS]; PLAYERS],
    pub countdown_timer: u32,
    pub countdown_paused: u32,
    pub elapsed_seconds: u32,
    pub switches: [u32; 8],
    pub mission_objectives: [u32; PLAYERS],
    /// Players 0..8.
    pub victory_state: [u8; 8],
    /// The leaderboard block (computers flag, type, location, parameter, goal, string).
    pub leaderboard: [u8; 16],
    pub pauses_remaining: [u8; 8],
    pub start_positions: [Point; 8],
    pub locations: Vec<Location>,
    pub locations_legacy: Vec<Location>,
    pub is_bw: u8,
    /// The `players` array.
    pub players: Vec<PlayerSnap>,
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn words<const N: usize>(b: &[u8]) -> [u32; N] {
    std::array::from_fn(|i| le32(b, 4 * i))
}

fn locations(b: &[u8]) -> Vec<Location> {
    b.as_chunks::<{ g::LOCATION_SIZE as usize }>()
        .0
        .iter()
        .map(|c| Location {
            left: le32(c, 0) as i32,
            top: le32(c, 4) as i32,
            right: le32(c, 8) as i32,
            bottom: le32(c, 12) as i32,
            unk: u16::from_le_bytes([c[16], c[17]]),
            flags: u16::from_le_bytes([c[18], c[19]]),
        })
        .collect()
}

fn players(p: &Pools<'_>) -> Result<Vec<PlayerSnap>, DumpError> {
    let b = p.dump.bytes(p.dump.only("players")?)?;
    let size = super::layout::PLAYER_SIZE as usize;
    Ok(b.chunks_exact(size)
        .take(PLAYERS)
        .map(|c| {
            let name = &c[11..size];
            let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
            PlayerSnap {
                id: le32(c, 0),
                storm_id: le32(c, 4),
                player_type: c[8],
                race: c[9],
                team: c[10],
                name: String::from_utf8_lossy(&name[..end]).into_owned(),
            }
        })
        .collect())
}

pub(super) fn read(p: &Pools<'_>) -> Result<GameTables, DumpError> {
    let d = p.dump;
    let game = |off: u32, len: usize| d.read_named("game", off, len as u32);
    let row12 = |off: u32| game(off, 48).map(|b| words::<PLAYERS>(&b));
    let bytes = |off: u32, len: usize| game(off, len);
    let fixed = |off: u32| -> Result<[u8; PLAYERS], DumpError> {
        let b = bytes(off, PLAYERS)?;
        Ok(std::array::from_fn(|i| b[i]))
    };
    let by_type = |off: u32| -> Result<Vec<[u32; PLAYERS]>, DumpError> {
        Ok(game(off, UNIT_TYPES * 48)?
            .as_chunks::<48>()
            .0
            .iter()
            .map(|c| words::<PLAYERS>(c))
            .collect())
    };
    // `[player][id]` joined from a `[player][sc]` table and a `[player][bw]` table.
    let joined = |sc: u32, bw: u32, n_sc: usize, n: usize| -> Result<Vec<Vec<u8>>, DumpError> {
        let a = bytes(sc, PLAYERS * n_sc)?;
        let b = bytes(bw, PLAYERS * (n - n_sc))?;
        Ok((0..PLAYERS)
            .map(|pl| {
                let mut row = a[pl * n_sc..(pl + 1) * n_sc].to_vec();
                row.extend_from_slice(&b[pl * (n - n_sc)..(pl + 1) * (n - n_sc)]);
                row
            })
            .collect())
    };
    let techs = |sc, bw| -> Result<[[u8; TECHS]; PLAYERS], DumpError> {
        let rows = joined(sc, bw, TECHS_SC, TECHS)?;
        Ok(std::array::from_fn(|pl| {
            std::array::from_fn(|t| rows[pl][t])
        }))
    };
    let upgrades = |sc, bw| -> Result<[[u8; UPGRADES]; PLAYERS], DumpError> {
        let rows = joined(sc, bw, UPGRADES_SC, UPGRADES)?;
        Ok(std::array::from_fn(|pl| {
            std::array::from_fn(|u| rows[pl][u])
        }))
    };
    let bits = |off: u32, width: usize| -> Result<[u64; PLAYERS], DumpError> {
        let b = bytes(off, PLAYERS * width)?;
        Ok(std::array::from_fn(|pl| {
            b[pl * width..(pl + 1) * width]
                .iter()
                .rev()
                .fold(0u64, |acc, &x| acc << 8 | u64::from(x))
        }))
    };
    let mut scores = [[0; PLAYERS]; g::SCORE_KINDS];
    for (k, row) in scores.iter_mut().enumerate() {
        *row = row12(g::SCORES + 48 * k as u32)?;
    }
    let legacy = bytes(g::TECH_IN_PROGRESS_SC, PLAYERS * 3)?;
    let alliances = bytes(g::ALLIANCES, PLAYERS * PLAYERS)?;
    let starts = game(g::START_POSITIONS, 32)?;
    let one = |off: u32| game(off, 4).map(|b| le32(&b, 0));
    let eight = |off: u32| -> Result<[u8; 8], DumpError> {
        let b = bytes(off, 8)?;
        Ok(std::array::from_fn(|i| b[i]))
    };
    let tgmp = bytes(g::TEAM_GAME_MAIN_PLAYER, 4)?;
    let force_flags = bytes(g::FORCE_FLAGS, 4)?;
    let leaderboard = bytes(g::LEADERBOARD, 16)?;
    Ok(GameTables {
        minerals: row12(g::MINERALS)?,
        gas: row12(g::GAS)?,
        cumulative_gas: row12(g::CUMULATIVE_GAS)?,
        cumulative_minerals: row12(g::CUMULATIVE_MINERALS)?,
        starting_local_player: Local(one(g::STARTING_LOCAL_PLAYER)?),
        starting_player_types: fixed(g::STARTING_PLAYER_TYPES)?,
        starting_races: fixed(g::STARTING_RACES)?,
        team_game_main_player: std::array::from_fn(|i| tgmp[i]),
        active_net_players: bytes(g::GAME_FLAGS_F0 + 1, 1)?[0],
        visions: row12(g::VISIONS)?,
        player_randomization: words::<8>(&game(g::PLAYER_RANDOMIZATION, 32)?),
        frame_count: one(crate::view::GAME_FRAME_COUNT)?,
        unit_availability: bytes(g::UNIT_AVAILABILITY, PLAYERS * UNIT_TYPES)?
            .as_chunks::<UNIT_TYPES>()
            .0
            .iter()
            .map(|c| std::array::from_fn(|i| c[i]))
            .collect(),
        scores,
        custom_score: row12(g::CUSTOM_SCORE)?,
        unit_kills: by_type(g::UNIT_KILLS)?,
        deaths: by_type(g::DEATHS)?,
        tech_availability: techs(g::TECH_AVAILABILITY_SC, g::TECH_AVAILABILITY_BW)?,
        tech_level: techs(g::TECH_LEVEL_SC, g::TECH_LEVEL_BW)?,
        tech_in_progress: bits(g::TECH_IN_PROGRESS, 6)?,
        tech_in_progress_legacy: std::array::from_fn(|pl| {
            std::array::from_fn(|i| legacy[pl * 3 + i])
        }),
        upgrade_limit: upgrades(g::UPGRADE_LIMIT_SC, g::UPGRADE_LIMIT_BW)?,
        upgrade_level: upgrades(g::UPGRADE_LEVEL_SC, g::UPGRADE_LEVEL_BW)?,
        upgrade_in_progress: bits(g::UPGRADE_IN_PROGRESS, 8)?,
        player_forces: eight(g::PLAYER_FORCES)?,
        force_flags: std::array::from_fn(|i| force_flags[i]),
        alliances: std::array::from_fn(|a| std::array::from_fn(|b| alliances[a * PLAYERS + b])),
        countdown_timer: one(g::COUNTDOWN_TIMER)?,
        countdown_paused: one(g::COUNTDOWN_PAUSED)?,
        switches: words::<8>(&game(g::SWITCHES, 32)?),
        mission_objectives: row12(g::MISSION_OBJECTIVES)?,
        elapsed_seconds: one(g::ELAPSED_SECONDS)?,
        victory_state: eight(g::VICTORY_STATE)?,
        leaderboard: std::array::from_fn(|i| leaderboard[i]),
        pauses_remaining: eight(g::PAUSES_REMAINING)?,
        start_positions: std::array::from_fn(|i| Point {
            x: i16::from_le_bytes([starts[4 * i], starts[4 * i + 1]]),
            y: i16::from_le_bytes([starts[4 * i + 2], starts[4 * i + 3]]),
        }),
        locations: locations(&game(g::LOCATIONS, 255 * g::LOCATION_SIZE as usize)?),
        locations_legacy: locations(&game(g::LOCATIONS_LEGACY, 64 * g::LOCATION_SIZE as usize)?),
        is_bw: bytes(g::IS_BW, 1)?[0],
        players: players(p)?,
    })
}
