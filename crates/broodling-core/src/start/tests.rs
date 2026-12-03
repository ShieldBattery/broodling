//! What `Game::start` refuses, and the collision tracking a created building starts.

use super::*;
use crate::limits::PoolLimits;
use crate::ruleset::GameSource;
use crate::setup::{GameTemplate, MapSetup, PlayerSetup, victory};
use crate::terrain::flags::bit;

pub(crate) fn setup() -> GameSetup {
    let mut players = [PlayerSetup::default(); 12];
    players[0] = PlayerSetup {
        kind: player_kind::HUMAN,
        race: race::TERRAN,
        force: 0,
        storm_id: 0,
    };
    GameSetup {
        seed: 1,
        limits: PoolLimits::EXTENDED,
        source: GameSource::Live,
        template: crate::setup::GameTemplate::melee(2, 0),
        players,
        map: MapSetup {
            width: 64,
            height: 64,
            tileset: 0,
            tiles: vec![0; 64 * 64],
            ..MapSetup::default()
        },
        multiplayer: false,
        shared_control: None,
        dispatch: crate::setup::Dispatch::Stock,
        logic: crate::setup::LogicVersion::default(),
        rules_overrides: None,
        ums: None,
        client: crate::ruleset::ClientBuild::Bits64,
    }
}

#[test]
fn a_start_location_off_the_map_is_refused() {
    // Found by the `chk_in_replay` fuzz target: a start location past the map's edge has no region
    // tile.
    let mut s = setup();
    s.map.units.push(crate::setup::MapUnit {
        unit_id: 0xd6,
        owner: 0,
        x: 64 * 32,
        y: 100,
        ..crate::setup::MapUnit::default()
    });
    assert_eq!(
        Game::start(&s).err(),
        Some(StartError::Refused("a start location off the map"))
    );
}

#[test]
fn what_the_start_refuses() {
    let mut s = setup();
    s.template = GameTemplate::default();
    assert_eq!(Game::start(&s).err(), Some(StartError::MapSettings));
    let mut s = setup();
    s.template.victory_condition = victory::SLAUGHTER;
    assert_eq!(
        Game::start(&s).err(),
        Some(StartError::VictoryCondition(victory::SLAUGHTER))
    );
    let mut s = setup();
    s.template.starting_units = starting_units::MAP_DEFAULT;
    assert!(
        Game::start(&s).is_ok(),
        "the map's own units, without its settings"
    );
    let mut s = setup();
    s.players[1].kind = player_kind::COMPUTER_CONTROLLED;
    assert_eq!(Game::start(&s).err(), Some(StartError::ComputerPlayer(1)));
    let mut s = setup();
    s.players[1].kind = player_kind::COMPUTER;
    let g = Game::start(&s).expect("a computer game starts");
    assert!(g.ai.is_some());
    assert_eq!(g.scripts.active().count(), 1, "the computer's melee script");
    let mut s = setup();
    s.players[0].race = 6;
    assert_eq!(
        Game::start(&s).err(),
        Some(StartError::Race { player: 0, race: 6 })
    );
    let mut s = setup();
    s.template = GameTemplate::melee(11, 2);
    assert!(
        Game::start(&s).is_ok(),
        "a Team Melee replay starts as melee"
    );
    let mut s = setup();
    s.template = GameTemplate::melee(15, 0);
    assert!(Game::start(&s).is_ok(), "Top vs Bottom starts as melee");
    assert!(Game::start(&setup()).is_ok());
}

#[test]
fn a_building_occupies_its_footprint_until_tracking_ends() {
    let mut g = Game::start(&setup()).expect("starts");
    let draws = g.rng.seed();
    let cc = g
        .create_unit(UnitId(0x6a), 320, 320, 0)
        .expect("a Command Center fits");
    assert_ne!(g.rng.seed(), draws, "creation draws");
    assert!(g.finder.contains(cc));
    let w = usize::from(g.world.width());
    // 128 by 96 pixels: 4 by 3 tiles from (10 - 2, 10 - 1).
    let occupied: Vec<usize> = (0..g.world.flags.len())
        .filter(|&i| g.world.flags[i] & bit::OCCUPIED != 0)
        .collect();
    let want: Vec<usize> = (9..12)
        .flat_map(|y| (8..12).map(move |x| y * w + x))
        .collect();
    assert_eq!(occupied, want);
    g.end_collision_tracking(cc);
    assert!(!g.finder.contains(cc));
    assert!(g.world.flags.iter().all(|f| f & bit::OCCUPIED == 0));
}

#[test]
fn the_template_decides_the_starting_units_and_minerals() {
    // Player 0's Command Centers and SCVs, created whether placed or not, and its minerals.
    let start = |mode: u8| {
        let mut s = setup();
        s.template.starting_units = mode;
        s.template.mineral_value = 75;
        s.map.units = vec![crate::setup::MapUnit {
            x: 320,
            y: 320,
            unit_id: 0xd6,
            ..Default::default()
        }];
        let g = Game::start(&s).expect("starts");
        let all = &g.players.all.by_type;
        (all[0x6a][0], all[7][0], g.players.minerals[0])
    };
    assert_eq!(start(starting_units::WORKERS_AND_CENTER), (1, 4, 75));
    assert_eq!(start(starting_units::WORKERS), (0, 4, 75));
}

#[test]
fn a_placed_unit_gives_its_subunit_the_type_hit_points() {
    // `finish_unit`: a unit placed by finishing (a map unit, Create Unit) gives
    // its subunit the subunit type's hit points, which a map's `UNIx` may change; the turret
    // was created with 1/256 (soak #4224, a Siege Tank's turret raised to one point).
    const TANK: u16 = 0x05;
    const TURRET: usize = 0x06;
    let mut o = crate::rules_overrides::RulesOverrides::baked();
    o.unit_hit_points[TURRET] = 256;
    let mut s = setup();
    s.rules_overrides = Some(Box::new(o));
    let mut g = Game::start(&s).expect("starts");
    let tank = g.create_unit(UnitId(TANK), 320, 320, 0).expect("created");
    let turret = g.units[tank].subunit;
    assert_eq!(g.units[turret].flingy.hp, 1, "created with 1/256");
    g.finish_placed_subunit(tank, crate::geom::Point::new(320, 320));
    assert_eq!(g.units[turret].flingy.hp, 256);
}
