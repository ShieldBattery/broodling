//! The replay header (0x279 bytes), the player names block and the tagged sections, as a
//! 13515 client writes them for a Use Map Settings game or the scenario's own template. The
//! loader checks only that +0x46 is non-zero, clamps the turn rate at +0x40 and needs the Brood
//! War flag; the rest is copied into the game as it is.

use crate::container::{HEADER_SIZE, NAMES_SIZE};
use crate::scenario::Scenario;

/// The game's build, which `GCFG` records and a replay's version gates read.
const BUILD: u32 = 13515;
const USE_MAP_SETTINGS: u16 = 0x0a;
/// Slot types.
const HUMAN: u8 = 2;
const COMPUTER: u8 = 1;
const NONE: u8 = 0;
/// The storm id of an empty slot: no command's user byte maps to it.
const NO_STORM_ID: u32 = 0xffff_ffff;
/// The extended pool limits a 13515 game records (`LMTS`): images, sprites, lone sprites, units,
/// bullets, orders, fog sprites.
const LIMITS: [u32; 7] = [10000, 5000, 1000, 3400, 400, 4000, 1000];

/// The header for a map of `w` × `h` tiles.
pub fn header(s: &Scenario, w: u16, h: u16) -> Box<[u8; HEADER_SIZE]> {
    let mut d = Box::new([0u8; HEADER_SIZE]);
    d[0] = 1; // Brood War
    d[1..5].copy_from_slice(&s.end.to_le_bytes());
    d[7] = 0x48;
    d[8..0xc].copy_from_slice(&s.seed.to_le_bytes());
    d[0xc..0x14].fill(8);
    put_str(
        &mut d[0x18..0x30],
        s.name.as_deref().unwrap_or("broodling scenario"),
    );
    d[0x34..0x36].copy_from_slice(&w.to_le_bytes());
    d[0x36..0x38].copy_from_slice(&h.to_le_bytes());
    d[0x38] = 1;
    d[0x39] = s.players.len() as u8;
    d[0x3a] = 6; // Fastest
    let game_type = s.template.map_or(USE_MAP_SETTINGS, |t| t.game_type);
    d[0x3c..0x3e].copy_from_slice(&game_type.to_le_bytes());
    d[0x3e..0x40].copy_from_slice(&1u16.to_le_bytes());
    d[0x40] = 0x18; // turn rate
    d[0x44] = 4;
    d[0x46] = 1; // the replay flag the loader requires
    put_str(&mut d[0x48..0x60], "broodling");
    put_str(&mut d[0x61..0x81], "scenario");
    // The game template (`GameTemplate`): Use Map Settings, map default victory, resources and
    // starting units; fog on, fixed positions, computers allowed only with a computer player,
    // allies allowed.
    let t = &mut d[0x81..0xa1];
    t[0..2].copy_from_slice(&USE_MAP_SETTINGS.to_le_bytes());
    t[2..4].copy_from_slice(&1u16.to_le_bytes());
    t[0xb] = 2;
    t[0xd] = 1;
    t[0xe] = u8::from(!s.computers.is_empty());
    t[0xf] = 1;
    t[0x11] = u8::from(s.cheats);
    if let Some(m) = s.template {
        // Another game type: its victory, resources and starting units, which a lobby of that
        // type writes; a non-zero victory or starting units leaves the map's settings unused.
        t[0..2].copy_from_slice(&m.game_type.to_le_bytes());
        t[2..4].copy_from_slice(&m.sub_type.to_le_bytes());
        t[4..8].copy_from_slice(&m.value.to_le_bytes());
        t[8] = m.victory;
        t[9] = m.resources;
        t[0xc] = m.starting_units;
        t[0x10] = m.teams;
        t[0x17..0x1b].copy_from_slice(&m.minerals.to_le_bytes());
    }
    for i in 0..12 {
        let slot = &mut d[0xa1 + i * 0x24..0xa1 + (i + 1) * 0x24];
        slot[0..4].copy_from_slice(&(i as u32).to_le_bytes());
        let player = s.players.iter().find(|&&(p, _)| usize::from(p) == i);
        // A player's force, which the game takes from here in every game type; force 1 unless
        // the scenario says otherwise. An empty slot's is 0.
        let force = s.forces.iter().find(|&&(p, _)| usize::from(p) == i);
        if player.is_some() {
            slot[10] = force.map_or(1, |&(_, f)| f);
        }
        let passive = player.and_then(|&(p, _)| s.passive.iter().find(|&&(q, _)| q == p));
        match player {
            // A rescuable or neutral slot: the map's type, kept in a Use Map Settings game, and
            // no storm id.
            Some(&(_, race)) if passive.is_some() => {
                slot[4..8].copy_from_slice(&NO_STORM_ID.to_le_bytes());
                slot[8] = passive.map_or(NONE, |&(_, t)| t);
                slot[9] = race;
            }
            Some(&(p, race)) if s.computers.contains(&p) => {
                slot[4..8].copy_from_slice(&NO_STORM_ID.to_le_bytes());
                slot[8] = COMPUTER;
                slot[9] = race;
                put_str(&mut slot[11..0x24], "Computer");
            }
            Some(&(p, race)) => {
                slot[4..8].copy_from_slice(&u32::from(p).to_le_bytes());
                slot[8] = HUMAN;
                slot[9] = race;
                put_str(&mut slot[11..0x24], &format!("Player {}", p + 1));
            }
            None => {
                slot[4..8].copy_from_slice(&NO_STORM_ID.to_le_bytes());
                slot[8] = NONE;
                slot[9] = if i < 8 { 1 } else { 6 };
            }
        }
    }
    d
}

/// The player names block: 12 names of 96 bytes.
pub fn names(s: &Scenario) -> Box<[u8; NAMES_SIZE]> {
    let mut d = Box::new([0u8; NAMES_SIZE]);
    for &(p, _) in &s.players {
        let at = usize::from(p) * 96;
        put_str(&mut d[at..at + 96], &format!("Player {}", p + 1));
    }
    d
}

/// The tagged sections in the order the game writes them: `SKIN`, `LMTS`, `BFIX`, `CCLR`,
/// `GCFG`, and ShieldBattery's `Sbat` for a `shieldbattery` scenario. `BFIX` 4 and `GCFG`'s
/// build select the current rules in the version gates. A `limits legacy` scenario has no `LMTS`,
/// which gives the legacy pools; `limits <pool>=<n>` changes that pool's limit alone.
pub fn tagged(s: &Scenario) -> Vec<([u8; 4], Vec<u8>)> {
    let limits: Vec<u8> = LIMITS
        .iter()
        .zip(&s.limits)
        .flat_map(|(&v, set)| set.unwrap_or(v).to_le_bytes())
        .collect();
    let mut gcfg = vec![0u8; 0x19];
    gcfg[0..4].copy_from_slice(&1u32.to_le_bytes());
    gcfg[4..8].copy_from_slice(&BUILD.to_le_bytes());
    gcfg[0x10..0x15].copy_from_slice(&[5, 0, 1, 2, 1]);
    let mut out = vec![
        (*b"SKIN", vec![0; 0x15e0]),
        (*b"LMTS", limits),
        (*b"BFIX", vec![4, 0, 0, 0, 0, 0, 0, 0]),
        (*b"CCLR", vec![0; 0xc0]),
        (*b"GCFG", gcfg),
    ];
    if s.legacy_limits {
        out.retain(|(tag, _)| tag != b"LMTS");
    }
    if let Some((logic, disabled)) = s.shieldbattery {
        out.push((*b"Sbat", sbat(s, logic, disabled)));
    }
    out
}

/// ShieldBattery's `Sbat` section, format 2 (`add_shieldbattery_data`;
/// `docs/spec/live-vs-replay.md` 3.1): the client build, a version string, a shared control
/// game's main players, the lobby slots' starting races, a game id, user ids, the logic version
/// and the fixes turned off. A team's main player is its first human; its lobby slots
/// (`players_per_team` from the template's team count) take its humans' races in turn, which the
/// start's workers cycle over. A game without teams has no main players: four zeros, the table
/// ShieldBattery saves from such a game and takes as "not shared control".
fn sbat(s: &Scenario, logic: u16, disabled: u32) -> Vec<u8> {
    let mut d = vec![0u8; 0x5c];
    d[0..2].copy_from_slice(&2u16.to_le_bytes());
    d[2..6].copy_from_slice(&BUILD.to_le_bytes());
    put_str(&mut d[6..0x16], "broodling");
    let teams = s.template.map_or(0, |t| t.teams);
    let per_team = match teams {
        2 => 4,
        3 => 3,
        4 => 2,
        _ => 0,
    };
    let force = |p: u8| s.forces.iter().find(|f| f.0 == p).map_or(1, |f| f.1);
    let mut main = if teams == 0 { [0; 4] } else { [0xffu8; 4] };
    for (team, main) in main.iter_mut().enumerate().take(usize::from(teams)) {
        let humans: Vec<&(u8, u8)> = s
            .players
            .iter()
            .filter(|(p, _)| s.human(*p) && usize::from(force(*p)) == team + 1)
            .collect();
        let Some(first) = humans.first() else {
            continue;
        };
        *main = first.0;
        for k in 0..per_team {
            let slot = team * per_team + k;
            if slot < 12 {
                d[0x1a + slot] = humans[k % humans.len()].1;
            }
        }
    }
    d[0x16..0x1a].copy_from_slice(&main);
    for &(p, _) in &s.players {
        if usize::from(p) < 8 && s.human(p) {
            let at = 0x36 + usize::from(p) * 4;
            d[at..at + 4].copy_from_slice(&(u32::from(p) + 1).to_le_bytes());
        }
    }
    d[0x56..0x58].copy_from_slice(&logic.to_le_bytes());
    d[0x58..0x5c].copy_from_slice(&disabled.to_le_bytes());
    d
}

/// A NUL-terminated string in a fixed field.
fn put_str(field: &mut [u8], s: &str) {
    let n = s.len().min(field.len() - 1);
    field[..n].copy_from_slice(&s.as_bytes()[..n]);
}
