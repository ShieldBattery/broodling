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
            storm_id: 0,
        };
    }
    GameSetup {
        seed: 7,
        limits: PoolLimits::EXTENDED,
        source: GameSource::Live,
        template: crate::setup::GameTemplate::melee(2, 0),
        players,
        multiplayer: false,
        shared_control: None,
        dispatch: crate::setup::Dispatch::Stock,
        logic: crate::setup::LogicVersion::default(),
        rules_overrides: None,
        ums: None,
        client: crate::ruleset::ClientBuild::Bits64,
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

/// A slot's use counter wraps to 0 on its 32nd unit; the slot's record still comes back out.
#[test]
fn a_slot_whose_counter_wrapped_survives_export_and_import() {
    let s = setup();
    let mut a = Game::start(&s).expect("starts");
    a.run_early_steps();
    let slot = a
        .create_unit(broodling_rules::UnitId(7), 600, 600, 0)
        .expect("scv");
    let mut image = a.export();
    let i = image
        .units
        .iter()
        .position(|u| u.slot == slot)
        .expect("used");
    image.units[i].use_counter = 0;
    let terrain = Arc::new(Terrain::build(&MapTiles::from(&s.map)).expect("terrain"));
    let b = Game::import(&s, Some(terrain), &image).expect("imports");
    assert!(image == b.export(), "the slot comes back out");
}

/// An import given no terrain builds it from the setup's map, so it paths as the started game
/// does: a worker sent across the map takes the same route in both.
#[test]
fn an_import_without_a_shared_terrain_paths_like_the_original() {
    use crate::flingy::Target;
    use crate::geom::Point;
    use crate::list::Slot;
    let s = setup();
    let mut a = Game::start(&s).expect("starts");
    a.run_early_steps();
    let worker = a
        .create_unit(broodling_rules::UnitId(7), 300, 300, 0)
        .expect("an SCV");
    a.complete_unit_without_placement(worker);
    let mut b = Game::import(&s, None, &a.export()).expect("imports");
    assert!(b.terrain().is_some());
    let from = a.units[worker].flingy.position;
    let to = Target {
        pos: Point::new(1800, 1800),
        unit: Slot::NONE,
    };
    for g in [&mut a, &mut b] {
        g.prepare_issue_order(
            worker,
            broodling_rules::OrderId(6),
            to,
            crate::orders::NO_FOW,
            false,
        );
        for _ in 0..120 {
            g.step_frame(&[]);
        }
    }
    assert_ne!(a.units[worker].flingy.position, from, "the worker moved");
    assert!(a.export() == b.export(), "both moved alike");
}

#[test]
fn identical_trigger_records_survive_export_and_import() {
    use crate::setup::ums::{Location, UmsSetup};
    use crate::triggers::program::{Action, TriggerBody};
    // Two records equal but for their execution flags: a copy refers to the first, at the start
    // as after an import, so the image comes back out as it went in.
    let mut a = TriggerBody {
        conditions: Default::default(),
        actions: [Action::default(); 64],
        flags: 0,
        players: [0; 27],
        current_action: 0,
    };
    a.players[0] = 1;
    a.actions[0].action = 3;
    let mut b = a.clone();
    b.flags = 4;
    let mut s = setup();
    s.template.victory_condition = 0;
    s.template.starting_units = 0;
    s.ums = Some(Box::new(UmsSetup {
        user_select: [true; 8],
        force_flags: [0; 4],
        mask: Vec::new(),
        unit_available: Box::new([[1; crate::setup::ums::UNIT_TYPES]; 12]),
        upgrades: Vec::new(),
        techs: Vec::new(),
        unit_properties: Box::new([[0; 20]; 64]),
        locations: Box::new([Location::default(); 255]),
        triggers: Arc::from(vec![a, b]),
        eud: false,
        trigger_frame_ms: 42,
    }));
    let g = Game::start(&s).expect("starts");
    let list = &g.triggers.lists[0];
    assert_eq!(list.iter().map(|c| c.body).collect::<Vec<_>>(), [0, 0]);
    assert_eq!(
        list[1].flags, 4,
        "the second copy keeps its own record's flags"
    );
    let image = g.export();
    let terrain = Arc::new(Terrain::build(&MapTiles::from(&s.map)).expect("terrain"));
    let h = Game::import(&s, Some(terrain), &image).expect("imports");
    assert!(image == h.export(), "the import holds what was exported");
}
