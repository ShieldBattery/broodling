//! Map loading (`.scm`/`.scx` or embedded map from `.rep`), SHA-1 map hashing, and lobby resolution.

use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;

use broodling_core::limits::PoolLimits;
use broodling_core::ruleset::{ClientBuild, GameSource};
use broodling_core::setup::{
    Dispatch, GameSetup, GameTemplate, LogicVersion, MapSetup, PLAYER_SLOTS, PlayerSetup,
    player_kind,
};
use broodling_core::terrain::Terrain;
use broodling_lobby::{ColorChoice, GameType, Lobby, Map as LobbyMap, Occupant, RaceChoice, Slot};
use broodrep::{Replay, ReplaySection};

use crate::snapshot::MatchViewInfo;

/// Standard StarCraft palette color indices matching BWAPI's `Colors::*` for slots 0..12.
const PALETTE_COLORS: [i32; 12] = [111, 165, 159, 164, 179, 19, 255, 135, 117, 128, 0, 128];

/// A loaded map ready to host one or more matches.
#[derive(Clone, Debug)]
pub struct LoadedMap {
    pub chk: Vec<u8>,
    pub setup: MapSetup,
    pub terrain: Arc<Terrain>,
    pub map_name: String,
    pub map_file_name: String,
    pub map_path_name: String,
    pub map_hash: String,
}

impl LoadedMap {
    /// Loads a `.scm`/`.scx` map file, or extracts the embedded map from a `.rep` replay.
    pub fn load(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let file_name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "map.scx".to_owned());
        let path_name = path.to_string_lossy().into_owned();

        let is_replay = path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("rep"));

        let (chk, hash_source) = if is_replay {
            let mut replay =
                Replay::new(Cursor::new(bytes)).map_err(|e| format!("{}: {e}", path.display()))?;
            let chk = replay
                .read_raw_section(ReplaySection::MapData)
                .map_err(|e| format!("{}: {e}", path.display()))?
                .ok_or_else(|| format!("{}: replay has no embedded map", path.display()))?;
            let hash = sha1_hex(&chk);
            (chk, hash)
        } else {
            let hash = sha1_hex(&bytes);
            let mut chk = Vec::new();
            broodmap::extract_chk_from_map_with(&bytes, None, None, &Default::default(), |b| {
                chk.extend_from_slice(b);
            })
            .map_err(|e| format!("{}: {e}", path.display()))?;
            (chk, hash)
        };

        Self::from_chk(chk, file_name, path_name, hash_source)
    }

    /// Builds a [`LoadedMap`] directly from raw `CHK` bytes (useful for tests).
    pub fn from_chk(
        chk: Vec<u8>,
        file_name: String,
        path_name: String,
        map_hash: String,
    ) -> Result<Self, String> {
        let setup = broodling_load::read_map(&chk).map_err(|e| format!("map CHK: {e}"))?;
        let terrain = Terrain::build(&(&setup).into()).map_err(|e| format!("terrain: {e}"))?;
        let map_name = read_chk_map_name(&chk).unwrap_or_else(|| {
            file_name
                .rsplit_once('.')
                .map_or(file_name.clone(), |(stem, _)| stem.to_owned())
        });
        Ok(Self {
            chk,
            setup,
            terrain: Arc::new(terrain),
            map_name,
            map_file_name: file_name,
            map_path_name: path_name,
            map_hash,
        })
    }
}

/// One player slot in a match configuration before lobby resolution.
#[derive(Clone, Debug)]
pub struct LobbyPlayer {
    pub name: String,
    pub race: RaceChoice,
    pub force: u8,
    pub is_computer: bool,
}

/// Resolved match setup: engine `GameSetup`, BWAPI `MatchViewInfo`, and mapping from lobby index
/// to resolved game player slot (`0..8`).
#[derive(Clone, Debug)]
pub struct ResolvedMatch {
    pub setup: GameSetup,
    pub view_info: MatchViewInfo,
    /// For each input `LobbyPlayer` index, its resolved game player slot (`0..8`).
    pub player_slots: Vec<u8>,
    /// Resolved colors per game slot `0..8` (palette indices `0..11`).
    pub color_indices: [u8; 8],
    pub has_computers: bool,
}

/// Resolves a lobby onto `map` with `seed`, using SC:R's exact lobby resolution rules
/// (`broodling_lobby::resolve`).
// Lobby resolution takes independent match configuration knobs from both external and in-process
// runners without forcing a duplicate wrapper struct.
#[allow(clippy::too_many_arguments)]
pub fn resolve_match(
    map: &LoadedMap,
    players: &[LobbyPlayer],
    game_type: GameType,
    seed: u32,
    latency_frames: u32,
    fixed_positions: bool,
    allow_complete_map_info: bool,
    initial_complete_map_info: bool,
) -> Result<ResolvedMatch, String> {
    if players.is_empty() || players.len() > 8 {
        return Err(format!("expected 1..=8 players, got {}", players.len()));
    }

    let mut slots = [Slot::EMPTY; 8];
    for (i, p) in players.iter().enumerate() {
        slots[i] = Slot {
            occupant: if p.is_computer {
                Occupant::Computer
            } else {
                Occupant::Human
            },
            race: p.race,
            force: p.force,
            color: ColorChoice::Random,
        };
    }

    let owners = map.setup.owners.unwrap_or([5; 8]);
    let lobby = Lobby {
        seed,
        game_type,
        slots,
        map: LobbyMap {
            owners,
            tileset: map.setup.tileset,
        },
        randomize_colors: true,
    };
    let resolution = broodling_lobby::resolve(&lobby).map_err(|e| e.to_string())?;

    let mut game_players = [PlayerSetup::default(); PLAYER_SLOTS];
    let mut player_names: [String; 12] = std::array::from_fn(|i| {
        if i == 11 {
            "Neutral".to_owned()
        } else {
            String::new()
        }
    });
    let mut player_colors = [0i32; 12];
    let mut color_indices = [0u8; 8];
    let mut lobby_races = [None; 12];
    let mut player_slots = vec![0u8; players.len()];

    if fixed_positions {
        for (i, p) in players.iter().enumerate() {
            let race = resolution.initial_races[i].id();
            game_players[i] = PlayerSetup {
                kind: if p.is_computer {
                    player_kind::COMPUTER
                } else {
                    player_kind::HUMAN
                },
                race,
                force: p.force,
                storm_id: if p.is_computer { 0xff } else { i as u8 },
            };
            player_names[i] = p.name.clone();
            color_indices[i] = i as u8;
            player_colors[i] = PALETTE_COLORS[i];
            lobby_races[i] = fixed_race(p.race);
            player_slots[i] = i as u8;
        }
    } else {
        for (slot_idx, resolved) in resolution.players.iter().enumerate() {
            let Some(rp) = resolved else { continue };
            let orig = usize::from(rp.lobby_slot);
            let is_comp = rp.occupant == Occupant::Computer;
            game_players[slot_idx] = PlayerSetup {
                kind: rp.kind_id(),
                race: rp.race.id(),
                force: rp.force,
                storm_id: if is_comp { 0xff } else { slot_idx as u8 },
            };
            player_names[slot_idx] = players[orig].name.clone();
            let c_idx = match resolution.colors.map(|c| c[slot_idx]) {
                Some(broodling_lobby::Color::Palette(c)) => c,
                _ => slot_idx as u8,
            };
            color_indices[slot_idx] = c_idx;
            player_colors[slot_idx] = PALETTE_COLORS
                .get(usize::from(c_idx))
                .copied()
                .unwrap_or(PALETTE_COLORS[slot_idx]);
            lobby_races[slot_idx] = fixed_race(players[orig].race);
            player_slots[orig] = slot_idx as u8;
        }
    }

    // Neutral slot (11).
    game_players[11] = PlayerSetup {
        kind: player_kind::NEUTRAL,
        race: 6,
        force: 0,
        storm_id: 0xff,
    };

    let has_computers = players.iter().any(|p| p.is_computer);
    let template = GameTemplate::melee(game_type.id(), 0);

    let setup = GameSetup {
        seed,
        // BWAPI 4.4's shared-memory `unit_array` (1700) and `bullets` (100) require legacy limits.
        limits: PoolLimits::LEGACY,
        source: GameSource::Live,
        template,
        players: game_players,
        map: map.setup.clone(),
        multiplayer: !has_computers,
        shared_control: None,
        dispatch: Dispatch::ShieldBattery,
        logic: LogicVersion {
            version: 0,
            disabled: 0,
        },
        rules_overrides: None,
        ums: None,
        client: ClientBuild::Bits64,
    };

    let view_info = MatchViewInfo {
        game_type: game_type.id(),
        map_name: map.map_name.clone(),
        map_file_name: map.map_file_name.clone(),
        map_path_name: map.map_path_name.clone(),
        map_hash: map.map_hash.clone(),
        player_names,
        player_colors,
        lobby_races,
        latency_frames,
        allow_complete_map_info,
        initial_complete_map_info,
    };

    Ok(ResolvedMatch {
        setup,
        view_info,
        player_slots,
        color_indices,
        has_computers,
    })
}

fn fixed_race(choice: RaceChoice) -> Option<u8> {
    match choice {
        RaceChoice::Zerg => Some(0),
        RaceChoice::Terran => Some(1),
        RaceChoice::Protoss => Some(2),
        RaceChoice::Random => None,
    }
}

/// Reads the scenario title string from CHK `SPRP` + `STR`/`STRx`, stripping color control bytes.
fn read_chk_map_name(chk: &[u8]) -> Option<String> {
    let mut sprp_id: Option<u16> = None;
    let mut str_sec: Option<&[u8]> = None;
    let mut strx_sec: Option<&[u8]> = None;

    let mut at = 0;
    while at + 8 <= chk.len() {
        let tag = &chk[at..at + 4];
        let len = i32::from_le_bytes(chk[at + 4..at + 8].try_into().ok()?);
        at += 8;
        if len < 0 {
            break;
        }
        let end = at.saturating_add(len as usize).min(chk.len());
        let data = &chk[at..end];
        if tag == b"SPRP" && data.len() >= 2 {
            sprp_id = Some(u16::from_le_bytes([data[0], data[1]]));
        } else if tag == b"STR " {
            str_sec = Some(data);
        } else if tag == b"STRx" {
            strx_sec = Some(data);
        }
        at = end;
    }

    let id = usize::from(sprp_id?);
    if id == 0 {
        return None;
    }

    let raw = if let Some(sec) = strx_sec {
        let count = u32::from_le_bytes(sec.get(0..4)?.try_into().ok()?) as usize;
        if id > count {
            return None;
        }
        let off_pos = 4 + (id - 1) * 4;
        let off = u32::from_le_bytes(sec.get(off_pos..off_pos + 4)?.try_into().ok()?) as usize;
        let slice = sec.get(off..)?;
        let nul = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
        &slice[..nul]
    } else {
        let sec = str_sec?;
        let count = usize::from(u16::from_le_bytes(sec.get(0..2)?.try_into().ok()?));
        if id > count {
            return None;
        }
        let off_pos = 2 + (id - 1) * 2;
        let off = usize::from(u16::from_le_bytes(
            sec.get(off_pos..off_pos + 2)?.try_into().ok()?,
        ));
        let slice = sec.get(off..)?;
        let nul = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
        &slice[..nul]
    };

    let clean: Vec<u8> = raw.iter().copied().filter(|&b| b >= 0x20).collect();
    if clean.is_empty() {
        None
    } else {
        Some(String::from_utf8_lossy(&clean).into_owned())
    }
}

/// Computes lowercase hex SHA-1 (RFC 3174) for BWAPI's `Game::mapHash()`.
pub fn sha1_hex(data: &[u8]) -> String {
    let mut h: [u32; 5] = [
        0x6745_2301,
        0xefcd_ab89,
        0x98ba_dcfe,
        0x1032_5476,
        0xc3d2_e1f0,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity((data.len() + 9).next_multiple_of(64));
    padded.extend_from_slice(data);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 80];
    for chunk in padded.as_chunks::<64>().0 {
        for (i, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5a82_7999),
                20..=39 => (b ^ c ^ d, 0x6ed9_eba1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8f1b_bcdc),
                _ => (b ^ c ^ d, 0xca62_c1d6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }

    format!(
        "{:08x}{:08x}{:08x}{:08x}{:08x}",
        h[0], h[1], h[2], h[3], h[4]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha1_matches_rfc3174_vectors() {
        assert_eq!(sha1_hex(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(
            sha1_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );
    }
}
