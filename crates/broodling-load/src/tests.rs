//! Tests over real replays. Each skips with a message when its files are absent.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use broodling_core::limits::PoolLimits;
use broodling_core::ruleset::GameSource;
use broodling_core::setup::{GameSetup, player_kind, race};
use broodling_core::terrain::MapTiles;

use super::*;

fn repo(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)
}

fn load(path: &Path) -> Option<LoadedReplay> {
    let Ok(bytes) = std::fs::read(path) else {
        eprintln!("skipped: {} is absent", path.display());
        return None;
    };
    Some(game_setup_from_replay(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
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
    let Some(loaded) = load(&repo(
        "../../../neobrood/assets/replays/TvP-1v1-Pole_Star_1.1-1775940490.rep",
    )) else {
        return;
    };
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
fn zvp_anthem_copy() {
    let Some(loaded) = load(&repo(
        "../../assets/oracle/anthem-zvp/ZvP-1v1-Anthem_0.910-1774561239.rep",
    )) else {
        return;
    };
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

fn replays_under(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "rep"))
        .collect();
    found.sort();
    found
}

#[test]
fn every_replay_loads_or_fails_cleanly() {
    let mut seen = 0;
    for dir in [
        "../../../neobrood/assets/replays",
        "../../../broodrep/broodrep/testdata",
    ] {
        for path in replays_under(&repo(dir)) {
            seen += 1;
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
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
    if seen == 0 {
        eprintln!("skipped: no replay directories found");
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
