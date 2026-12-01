//! Export then import gives the same game: equal descriptions now, and after stepping both.

use crate::game::Game;
use crate::limits::PoolLimits;
use crate::ruleset::GameSource;
use crate::setup::{GameSetup, MapSetup, PlayerSetup, player_kind, race};
use crate::terrain::{MapTiles, Terrain};
use std::sync::Arc;

fn setup() -> GameSetup {
    let mut players = [PlayerSetup::default(); 12];
    for (p, r) in [(0, race::TERRAN), (1, race::ZERG)] {
        players[p] = PlayerSetup {
            kind: player_kind::HUMAN,
            race: r,
            force: 0,
        };
    }
    GameSetup {
        seed: 7,
        limits: PoolLimits::EXTENDED,
        source: GameSource::Live,
        game_type: 2,
        game_sub_type: 0,
        players,
        num_teams: 0,
        alliances_allowed: false,
        map: MapSetup {
            width: 64,
            height: 64,
            tileset: 0,
            tiles: vec![0; 64 * 64],
            ..MapSetup::default()
        },
    }
}

#[test]
fn an_imported_game_steps_like_the_original() {
    let s = setup();
    let mut a = Game::start(&s).expect("starts");
    a.run_early_steps();
    for _ in 0..30 {
        a.step_frame(&[]);
    }
    let image = a.export();
    let terrain = Arc::new(Terrain::build(&MapTiles::from(&s.map)).expect("terrain"));
    let mut b = Game::import(&s, Some(terrain), &image).expect("imports");
    assert!(image == b.export(), "the import holds what was exported");
    assert!(!image.units.is_empty() && !image.sprites.is_empty());
    for _ in 0..200 {
        a.step_frame(&[]);
        b.step_frame(&[]);
    }
    assert!(a.export() == b.export(), "stepping agrees");
    assert_eq!(a.rng.seed(), b.rng.seed());
}

#[test]
fn hangar_lists_survive_export_and_import() {
    let s = setup();
    let mut a = Game::start(&s).expect("starts");
    a.run_early_steps();
    let id = broodling_rules::UnitId;
    let p = a.create_unit(id(0x48), 600, 600, 0).expect("carrier");
    let c = a.create_unit(id(0x49), 600, 600, 0).expect("interceptor");
    let mut image = a.export();
    let at = |slot| {
        image
            .units
            .iter()
            .position(|u| u.slot == slot)
            .expect("used")
    };
    let (pi, ci) = (at(p), at(c));
    image.units[pi].hangar = (vec![c], Vec::new());
    image.units[ci].unit.hangar_parent = p;
    let terrain = Arc::new(Terrain::build(&MapTiles::from(&s.map)).expect("terrain"));
    let b = Game::import(&s, Some(terrain), &image).expect("imports");
    let inside: Vec<_> = b.units[p]
        .hangar_inside
        .iter(&b.units.hangar_links)
        .collect();
    assert_eq!(inside, vec![c]);
    assert!(image == b.export(), "the lists come back out");
}
