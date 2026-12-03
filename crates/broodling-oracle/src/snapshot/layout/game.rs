//! Offsets into the game struct (`bw_dat` `Game`; it holds no pointers, so the 64-bit offsets the
//! specs quote are the same). The dump holds it in pieces: 0xe0..0xe4 (camera), 0x180..0x18c
//! (saved camera positions) and 0x2c70 (chat recipient) are left out as viewer-local.
//!
//! Evidence is from Pole Star at frame 14500 unless noted.

/// `minerals`, `gas`, `cumulative_gas`, `cumulative_minerals`: 12 u32 each. Verified (see
/// `globals.rs`); at 14500 the Terran has 561 minerals and 12186 mined in all.
pub const MINERALS: u32 = 0x00;
pub const GAS: u32 = 0x30;
pub const CUMULATIVE_GAS: u32 = 0x60;
pub const CUMULATIVE_MINERALS: u32 = 0x90;
/// `starting_local_player_id` (u32). Plausible: 0. Local in spirit (who watches), but constant.
pub const STARTING_LOCAL_PLAYER: u32 = 0xc0;
/// `starting_player_types`, `starting_races` (12 bytes each), `team_game_main_player` (4).
/// Verified: types 2 (human) in slots 0 and 3, races Terran (1) and Protoss (2) there.
pub const STARTING_PLAYER_TYPES: u32 = 0xc4;
pub const STARTING_RACES: u32 = 0xd0;
pub const TEAM_GAME_MAIN_PLAYER: u32 = 0xdc;
/// `map_width_tiles`, `map_height_tiles`, u16. Verified: 128x128 for Pole Star.
pub const MAP_TILES: u32 = 0xe4;
/// `tileset` (u16). Verified: 1 (Space Platform) on Pole Star.
pub const TILESET: u32 = 0xec;
/// `active_net_players` (0xf1), `player_race` (0xf2), `custom_singleplayer` (0xf3). Plausible.
pub const GAME_FLAGS_F0: u32 = 0xf0;
/// `visions`: 12 u32 shared-vision masks. Verified: `1 << player` for every player in a 1v1;
/// in the Fighting Spirit 2v2 each team's two players have both bits (0x9 and 0x6).
pub const VISIONS: u32 = 0xfc;
/// `player_randomization`: 8 u32. Plausible: a permutation of 0..8.
pub const PLAYER_RANDOMIZATION: u32 = 0x12c;
/// `unit_availability`: 12 players by 228 bytes. Plausible: 1 for every melee unit.
pub const UNIT_AVAILABILITY: u32 = 0x18c;
/// `scores`: 18 kinds by 12 u32, in BWAPI's order (units total, produced, owned, lost, killed,
/// unit score, kill score, buildings total, constructed, owned, lost, razed, building score,
/// razing score, factories constructed, owned, lost, razed). Verified for kinds 4 and 11: units
/// killed plus buildings razed equals the player's `unit_kills` summed over types, in every dump;
/// the rest plausible.
pub const SCORES: u32 = 0x2cf4;
pub const SCORE_KINDS: usize = 18;
/// `custom_score`: 12 u32. Unverified (zero; set only by triggers).
pub const CUSTOM_SCORE: u32 = 0x3204;
/// `unit_kills`, `deaths`: 228 types by 12 u32. Verified: for every type, kills summed over
/// players equal deaths summed over players, except one Terran bunker that died with no killer
/// (deaths 1, kills 0).
pub const UNIT_KILLS: u32 = 0x87b4;
pub const DEATHS: u32 = 0xb274;
/// `tech_availability_sc`, `tech_level_sc`: 12 by 24 bytes (techs 0..24). Verified: the Terran's
/// level has Spider Mines (3) and Siege Mode (5), the techs its vultures and tanks use.
pub const TECH_AVAILABILITY_SC: u32 = 0xdd34;
pub const TECH_LEVEL_SC: u32 = 0xde54;
/// `tech_in_progress_legacy`: 12 by 3 bytes, a bit per tech 0..24. Unverified: zero in every
/// dump; SC:R tracks research in [`TECH_IN_PROGRESS`].
pub const TECH_IN_PROGRESS_SC: u32 = 0xdf74;
/// `upgrade_limit_sc`, `upgrade_level_sc`: 12 by 46 bytes. Verified: the Terran has Vehicle
/// Weapons (8) and Ion Thrusters (17) at level 1; limits 3 for the armor and weapon upgrades.
pub const UPGRADE_LIMIT_SC: u32 = 0xdf98;
pub const UPGRADE_LEVEL_SC: u32 = 0xe1c0;
/// `player_forces` (8 bytes), `force_flags` (4). Plausible: every player in force 1.
pub const PLAYER_FORCES: u32 = 0xe4c0;
pub const FORCE_FLAGS: u32 = 0xe4c8;
/// `alliances`: 12 by 12 bytes. Verified: in a 1v1 each player is allied (1) with itself and
/// with neutral player 11, which is allied with everyone; in the 2v2 team members have 2 (allied
/// victory) with each other and themselves, matching the `players` teams.
pub const ALLIANCES: u32 = 0xe544;
/// `countdown_timer`, `elapsed_seconds` (u32). Verified: elapsed is `frame / 16` rounded down
/// once the tick timer has run (906 at 14500).
pub const COUNTDOWN_TIMER: u32 = 0xe604;
/// `mission_objectives`: 12 u32 string ids, set by the Set Mission Objectives action.
pub const MISSION_OBJECTIVES: u32 = 0xe5d4;
/// `switches`: 256 bits, set by the Set Switch action.
pub const SWITCHES: u32 = 0xeb50;
/// `countdown_paused` (u32), set by Pause Timer.
pub const COUNTDOWN_PAUSED: u32 = 0xff5c;
pub const ELAPSED_SECONDS: u32 = 0xe608;
/// `victory_state`: 8 bytes. Unverified: zero (no one won during a capture).
pub const VICTORY_STATE: u32 = 0xe610;
/// `computers_in_leaderboard` (u32), `leaderboard_type`, `_location`, `_parameter` (u16),
/// `_goal` (u32), `_string` (u32). Unverified (UMS-only state).
pub const LEADERBOARD: u32 = 0xe618;
/// `pauses_remaining`: 8 bytes. Verified: 3 per player.
pub const PAUSES_REMAINING: u32 = 0xe628;
/// `start_position`: 8 `(x, y)` u16 pairs. Verified: Pole Star's four start locations, equal to
/// the resource areas flagged as start locations.
pub const START_POSITIONS: u32 = 0xe630;
/// `locations_legacy`: 64 locations of 20 bytes (`{left, top, right, bottom: i32, unk, flags:
/// u16}`), and `locations`: 255. Unverified: all zero in every capture, Anywhere included, so
/// SC:R's live locations are elsewhere.
pub const LOCATIONS_LEGACY: u32 = 0xe650;
pub const LOCATIONS: u32 = 0xeb70;
pub const LOCATION_SIZE: u32 = 20;
/// `tech_availability_bw`, `tech_level_bw`: 12 by 20 bytes (techs 24..44). Plausible: all
/// available, none researched.
pub const TECH_AVAILABILITY_BW: u32 = 0xff60;
pub const TECH_LEVEL_BW: u32 = 0x10050;
/// `tech_in_progress`: 12 by 6 bytes, a bit per tech 0..44. Verified where a building researches:
/// the bit of its `tech` is set for its player.
pub const TECH_IN_PROGRESS: u32 = 0x10140;
/// `upgrade_limit_bw`, `upgrade_level_bw`: 12 by 15 bytes (upgrades 46..61).
pub const UPGRADE_LIMIT_BW: u32 = 0x10188;
pub const UPGRADE_LEVEL_BW: u32 = 0x1023c;
/// `upgrade_in_progress`: 12 by 8 bytes, a bit per upgrade 0..61. Verified: exactly the bits of
/// the `upgrade` of each upgrading building (Pole Star 14500: the Protoss forge's Plasma Shields).
pub const UPGRADE_IN_PROGRESS: u32 = 0x102f0;
/// `is_bw`. Verified: 1.
pub const IS_BW: u32 = 0x10350;
