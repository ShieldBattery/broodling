//! SC:R 13515 `.rep` replay writer for matches played through `broodling-bwapi`.
//!
//! Packs the recorded command stream from `LiveGame` alongside the map's `CHK`, header, player
//! names, and tagged sections (`SKIN`, `BFIX`, `CCLR`, `GCFG`, `Sbat`) using the shared
//! `broodling-scenario` replay container writer. Legacy pool limits omit the `LMTS` section.

use broodling_core::setup::{GameSetup, GameTemplate, player_kind};
use broodling_scenario::container::{HEADER_SIZE, NAMES_SIZE, ReplayParts, write_replay};

const BUILD: u32 = 13_515;
const NO_STORM_ID: u32 = 0xffff_ffff;

/// Writes a playable SC:R `.rep` file for a completed match.
pub fn write_match_replay(
    setup: &GameSetup,
    chk: &[u8],
    commands: &[u8],
    frames: u32,
    map_name: &str,
    player_names: &[String; 12],
    colors: &[u8; 8],
) -> Vec<u8> {
    let header = build_header(setup, frames, map_name, player_names, colors);
    let names = build_names(player_names);
    let tagged = build_tagged(setup);
    write_replay(&ReplayParts {
        header: &header,
        commands,
        chk,
        names: &names,
        tagged: &tagged,
    })
}

fn build_header(
    setup: &GameSetup,
    frames: u32,
    map_name: &str,
    player_names: &[String; 12],
    colors: &[u8; 8],
) -> Box<[u8; HEADER_SIZE]> {
    let mut d = Box::new([0u8; HEADER_SIZE]);
    d[0] = 1; // Brood War
    d[1..5].copy_from_slice(&frames.to_le_bytes());
    d[7] = 0x48;
    d[8..0x0c].copy_from_slice(&setup.seed.to_le_bytes());
    d[0x0c..0x14].fill(8);
    put_str(&mut d[0x18..0x30], "broodling bwapi");
    d[0x34..0x36].copy_from_slice(&setup.map.width.to_le_bytes());
    d[0x36..0x38].copy_from_slice(&setup.map.height.to_le_bytes());
    d[0x38] = 1;
    let active_players = setup.players[..8]
        .iter()
        .filter(|p| matches!(p.kind, player_kind::HUMAN | player_kind::COMPUTER))
        .count() as u8;
    d[0x39] = active_players;
    d[0x3a] = 6; // Fastest
    d[0x3c..0x3e].copy_from_slice(&setup.template.game_type.to_le_bytes());
    d[0x3e..0x40].copy_from_slice(&setup.template.game_sub_type.to_le_bytes());
    d[0x40] = 0x18; // turn rate 24
    d[0x44] = 4;
    d[0x46] = 1; // replay flag
    put_str(&mut d[0x48..0x60], "broodling");
    put_str(&mut d[0x61..0x81], map_name);
    d[0x81..0xa1].copy_from_slice(&encode_template(&setup.template));

    for i in 0..12 {
        let slot = &mut d[0xa1 + i * 0x24..0xa1 + (i + 1) * 0x24];
        slot[0..4].copy_from_slice(&(i as u32).to_le_bytes());
        let p = setup.players[i];
        let storm = if p.kind == player_kind::HUMAN && p.storm_id < 8 {
            u32::from(p.storm_id)
        } else {
            NO_STORM_ID
        };
        slot[4..8].copy_from_slice(&storm.to_le_bytes());
        slot[8] = p.kind;
        slot[9] = p.race;
        slot[10] = p.force;
        put_str(&mut slot[11..0x24], &player_names[i]);
    }
    for (i, &c) in colors.iter().enumerate() {
        let at = 0x251 + i * 4;
        d[at..at + 4].copy_from_slice(&u32::from(c).to_le_bytes());
    }
    d
}

fn encode_template(t: &GameTemplate) -> [u8; GameTemplate::SIZE] {
    let mut b = [0u8; GameTemplate::SIZE];
    b[0..2].copy_from_slice(&t.game_type.to_le_bytes());
    b[2..4].copy_from_slice(&t.game_sub_type.to_le_bytes());
    b[4..8].copy_from_slice(&t.sub_type_value.to_le_bytes());
    b[8] = t.victory_condition;
    b[9] = t.resource_type;
    b[0x0a] = t.unit_stats;
    b[0x0b] = t.fog_of_war;
    b[0x0c] = t.starting_units;
    b[0x0d] = t.fixed_positions;
    b[0x0e] = t.restrictions;
    b[0x0f] = t.allies_enabled;
    b[0x10] = t.num_teams;
    b[0x11] = t.cheats_enabled;
    b[0x12] = t.tournament_mode;
    b[0x13..0x17].copy_from_slice(&t.victory_value.to_le_bytes());
    b[0x17..0x1b].copy_from_slice(&t.mineral_value.to_le_bytes());
    b[0x1b..0x1f].copy_from_slice(&t.gas_value.to_le_bytes());
    b
}

fn build_names(player_names: &[String; 12]) -> Box<[u8; NAMES_SIZE]> {
    let mut d = Box::new([0u8; NAMES_SIZE]);
    for (i, name) in player_names.iter().enumerate() {
        let at = i * 96;
        put_str(&mut d[at..at + 96], name);
    }
    d
}

fn build_tagged(setup: &GameSetup) -> Vec<([u8; 4], Vec<u8>)> {
    let mut gcfg = vec![0u8; 0x19];
    gcfg[0..4].copy_from_slice(&1u32.to_le_bytes());
    gcfg[4..8].copy_from_slice(&BUILD.to_le_bytes());
    gcfg[0x10..0x15].copy_from_slice(&[5, 0, 1, 2, 1]);

    // Minimal ShieldBattery `Sbat` v2 section so `broodling-load` replays with multiplayer/live
    // dispatch semantics; stock SC:R ignores unrecognized tagged sections.
    let mut sbat = vec![0u8; 0x5c];
    sbat[0..2].copy_from_slice(&2u16.to_le_bytes());
    sbat[2..6].copy_from_slice(&BUILD.to_le_bytes());
    put_str(&mut sbat[6..0x16], "broodling");
    for (i, p) in setup.players.iter().enumerate().take(8) {
        if p.kind == player_kind::HUMAN {
            let at = 0x36 + i * 4;
            sbat[at..at + 4].copy_from_slice(&(i as u32 + 1).to_le_bytes());
        }
    }
    sbat[0x56..0x58].copy_from_slice(&setup.logic.version.to_le_bytes());
    sbat[0x58..0x5c].copy_from_slice(&setup.logic.disabled.to_le_bytes());

    // Omit `LMTS` because BWAPI matches use legacy pool limits (`PoolLimits::LEGACY`).
    // `CCLR` holds 12 RGBA float entries (192 bytes); zeroed here like `broodling-scenario`.
    vec![
        (*b"SKIN", vec![0; 0x15e0]),
        (*b"BFIX", vec![4, 0, 0, 0, 0, 0, 0, 0]),
        (*b"CCLR", vec![0; 0xc0]),
        (*b"GCFG", gcfg),
        (*b"Sbat", sbat),
    ]
}

fn put_str(dst: &mut [u8], s: &str) {
    let b = s.as_bytes();
    let n = b.len().min(dst.len().saturating_sub(1));
    dst[..n].copy_from_slice(&b[..n]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use broodling_scenario::container::StoredReplay;

    #[test]
    fn replay_blocks_pass_strict_checksum_validation() {
        use broodling_core::limits::PoolLimits;
        use broodling_core::ruleset::{ClientBuild, GameSource};
        use broodling_core::setup::{Dispatch, LogicVersion, MapSetup, PlayerSetup};
        let setup = GameSetup {
            seed: 1,
            limits: PoolLimits::LEGACY,
            source: GameSource::Live,
            template: GameTemplate::melee(2, 0),
            players: [PlayerSetup {
                kind: player_kind::INACTIVE,
                race: 0,
                force: 0,
                storm_id: 0xff,
            }; 12],
            map: MapSetup::default(),
            multiplayer: true,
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
        let names = std::array::from_fn(|i| format!("P{i}"));
        let bytes = write_match_replay(
            &setup,
            b"TYPE\x04\x00\x00\x00RAWS",
            &[0, 0, 0, 0, 1, 0x05],
            10,
            "TestMap",
            &names,
            &[0, 1, 2, 3, 4, 5, 6, 7],
        );
        let parsed = StoredReplay::read(&bytes).expect("StoredReplay verifies SC:R CRC-32");
        assert_eq!(parsed.header.len(), HEADER_SIZE);
        assert_eq!(parsed.names.len(), NAMES_SIZE);
        assert_eq!(parsed.commands, &[0, 0, 0, 0, 1, 0x05]);
        assert!(parsed.tagged.iter().any(|(t, _)| t == b"CCLR"));
        assert!(parsed.tagged.iter().any(|(t, _)| t == b"Sbat"));
        assert!(!parsed.tagged.iter().any(|(t, _)| t == b"LMTS"));
    }
}
