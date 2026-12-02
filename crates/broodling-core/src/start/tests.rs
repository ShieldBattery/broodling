//! What `Game::start` refuses, and the collision tracking a created building starts.

use super::*;
use crate::limits::PoolLimits;
use crate::ruleset::GameSource;
use crate::setup::{MapSetup, PlayerSetup};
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
        game_type: 2,
        game_sub_type: 0,
        players,
        map: MapSetup {
            width: 64,
            height: 64,
            tileset: 0,
            tiles: vec![0; 64 * 64],
            ..MapSetup::default()
        },
        num_teams: 0,
        alliances_allowed: false,
        multiplayer: false,
        shared_control: None,
        dispatch: crate::setup::Dispatch::Stock,
        logic: crate::setup::LogicVersion::default(),
        rules_overrides: None,
        starting_minerals: 50,
        ums: None,
    }
}

#[test]
fn only_human_melee_games_start() {
    let mut s = setup();
    s.game_type = 10;
    assert_eq!(Game::start(&s).err(), Some(StartError::GameType(10)));
    let mut s = setup();
    s.players[1].kind = player_kind::COMPUTER;
    assert_eq!(Game::start(&s).err(), Some(StartError::ComputerPlayer(1)));
    let mut s = setup();
    s.players[0].race = 6;
    assert_eq!(
        Game::start(&s).err(),
        Some(StartError::Race { player: 0, race: 6 })
    );
    let mut s = setup();
    s.game_type = 11;
    s.num_teams = 2;
    assert!(
        Game::start(&s).is_ok(),
        "a Team Melee replay starts as melee"
    );
    let mut s = setup();
    s.game_type = 15;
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
