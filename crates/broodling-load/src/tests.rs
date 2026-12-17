//! Tests over the replays checked in under `testdata` (`replays` and `games`). A missing file
//! fails the test.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use broodling_core::limits::PoolLimits;
use broodling_core::ruleset::GameSource;
use broodling_core::setup::{GameSetup, player_kind, race};
use broodling_core::terrain::MapTiles;

use super::*;

fn replay_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata")
}

fn load(name: &str) -> LoadedReplay {
    let path = replay_dir().join(name);
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    game_setup_from_replay(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn report(name: &str, setup: &GameSetup) {
    let map = &setup.map;
    let thg2_sprites = map.doodads.iter().filter(|d| d.flags & 0x1000 != 0).count();
    let mut start = Vec::new();
    let (mut minerals, mut geysers, mut others) = (0, 0, BTreeMap::new());
    for unit in &map.units {
        match unit.unit_id {
            0xD6 => start.push(unit.owner),
            0xB0..=0xB2 => minerals += 1,
            0xBC => geysers += 1,
            id => *others.entry(id).or_insert(0usize) += 1,
        }
    }
    eprintln!(
        "{name}: seed {} type {}/{} limits {:?}\n  source {:?}\n  map {}x{} tileset {} \
         THG2 {} (sprites {} units {}) UNIT {} in sections {:?}\n  start locations owners {:?} \
         minerals {} geysers {} others {:?}",
        setup.seed,
        setup.template.game_type,
        setup.template.game_sub_type,
        setup.limits,
        setup.source,
        map.width,
        map.height,
        map.tileset,
        map.doodads.len(),
        thg2_sprites,
        map.doodads.len() - thg2_sprites,
        map.units.len(),
        map.unit_section_lengths,
        start,
        minerals,
        geysers,
        others,
    );
    eprintln!(
        "  players {:?}",
        setup
            .players
            .iter()
            .map(|p| (p.kind, p.race, p.force))
            .collect::<Vec<_>>()
    );
}

fn check_map(setup: &GameSetup) {
    let map = &setup.map;
    assert_eq!(
        map.tiles.len(),
        usize::from(map.width) * usize::from(map.height)
    );
    assert_eq!(
        map.unit_section_lengths.iter().sum::<u32>() as usize,
        map.units.len()
    );
    let tiles = MapTiles::from(map);
    assert_eq!(tiles.tiles.len(), map.tiles.len());
}

#[test]
fn tvp_pole_star() {
    let loaded = load("games/TvP-1v1-Pole_Star_1.1-1775940490.rep");
    let setup = &loaded.setup;
    report("pole star", setup);
    check_map(setup);
    assert_eq!((setup.map.width, setup.map.height), (128, 128));
    assert_eq!(setup.players[0].kind, player_kind::HUMAN);
    assert_eq!(setup.players[0].race, race::TERRAN);
    assert_eq!(setup.players[3].kind, player_kind::HUMAN);
    assert_eq!(setup.players[3].race, race::PROTOSS);
    assert_eq!(setup.limits, PoolLimits::EXTENDED);
    assert!(matches!(setup.source, GameSource::Replay(_)));
    assert!(loaded.frames > 0);
    let starts = setup.map.units.iter().filter(|u| u.unit_id == 0xD6).count();
    assert!(starts >= 2);
}

#[test]
fn zvp_anthem() {
    let loaded = load("games/ZvP-1v1-Anthem_0.910-1774561239.rep");
    report("anthem", &loaded.setup);
    check_map(&loaded.setup);
    let kinds: Vec<_> = loaded
        .setup
        .players
        .iter()
        .map(|p| (p.kind, p.race))
        .collect();
    assert!(kinds.contains(&(player_kind::HUMAN, race::ZERG)));
    assert!(kinds.contains(&(player_kind::HUMAN, race::PROTOSS)));
}

/// Every replay in the two folders of `dir`, each of which must hold some.
fn replays_under(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for folder in ["replays", "games"] {
        let dir = dir.join(folder);
        let entries = std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
        let before = found.len();
        found.extend(
            entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "rep")),
        );
        assert!(found.len() > before, "no replays in {}", dir.display());
    }
    found.sort();
    found
}

#[test]
fn every_replay_loads_or_fails_cleanly() {
    let paths = replays_under(&replay_dir());
    assert!(
        !paths.is_empty(),
        "no replays in {}",
        replay_dir().display()
    );
    for path in paths {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        match game_setup_from_replay(&bytes) {
            Ok(loaded) => {
                check_map(&loaded.setup);
                eprintln!(
                    "ok   {name}: {}x{} source {:?} limits.units {}",
                    loaded.setup.map.width,
                    loaded.setup.map.height,
                    loaded.setup.source,
                    loaded.setup.limits.units
                );
            }
            Err(e) => eprintln!("err  {name}: {e}"),
        }
    }
}

#[test]
fn malformed_input_is_an_error() {
    assert!(game_setup_from_replay(&[]).is_err());
    assert!(game_setup_from_replay(&[0u8; 1000]).is_err());
}

#[test]
fn a_template_no_lobby_makes_is_malformed() {
    let melee = GameTemplate::melee(2, 0);
    assert_eq!(malformed(&melee, 2), None);
    assert_eq!(
        malformed(&GameTemplate::default(), 2),
        Some(Malformed::EmptyTemplate)
    );
    assert_eq!(
        malformed(&melee, 4),
        Some(Malformed::GameTypeMismatch {
            template: 2,
            header: 4
        })
    );
}

#[test]
fn a_speed_tag_is_read_as_the_lobby_reads_it() {
    let ms = |name: &str| played_frame_ms(6, name.as_bytes(), false);
    assert_eq!(ms("a game"), 42);
    assert_eq!(ms("#X1"), 36);
    assert_eq!(ms("#X12"), 36);
    assert_eq!(ms("bounds #x3"), 21);
    assert_eq!(ms("#X5"), 1);
    // Only the first `#` can start the tag.
    assert_eq!(ms("#X3#X5"), 21);
    for untagged in ["a#b #X3", "#1 #X3", "#X0", "#X6", "#X", "# X3", "#", "X3"] {
        assert_eq!(ms(untagged), 42, "{untagged}");
    }
    // The name ends at its first zero, and a field with none is read whole.
    assert_eq!(played_frame_ms(6, b"game\0#X3", false), 42);
    assert_eq!(played_frame_ms(6, b"0123456789abcdefghijk#X4", false), 12);
    assert_eq!(played_frame_ms(6, b"0123456789abcdefghijkl#X", false), 42);
}

#[test]
fn the_played_frame_time_is_the_speed_setting_s_without_a_tag() {
    for (speed, ms) in [167, 111, 83, 67, 56, 48, 42].into_iter().enumerate() {
        assert_eq!(played_frame_ms(speed as u8, b"game", false), ms);
    }
    assert_eq!(played_frame_ms(7, b"game", false), 42);
    assert_eq!(played_frame_ms(2, b"#X3", false), 21);
    // A game ShieldBattery started never read its name.
    assert_eq!(played_frame_ms(2, b"#X3", true), 83);
}
