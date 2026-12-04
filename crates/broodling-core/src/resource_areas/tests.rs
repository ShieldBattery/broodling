//! The resource-area build on a small flat map, where every path distance is the direct one.

use super::*;
use crate::limits::PoolLimits;
use crate::ruleset::GameSource;
use crate::setup::{GameSetup, MapSetup, MapUnit, PlayerSetup, race};

const START: u16 = 0xd6;
const MINERAL: u16 = 0xb0;
const GEYSER: u16 = 0xbc;

fn unit(id: u16, x: u16, y: u16, owner: u8, resources: u32) -> MapUnit {
    MapUnit {
        x,
        y,
        unit_id: id,
        owner,
        valid_elements: 0x10,
        hp_percent: 100,
        resources,
        ..MapUnit::default()
    }
}

/// Player 0 plays Terran from (320, 320); slot 1 has a start location at (1600, 320) and nobody
/// in it. Mineral fields by each, a geyser with two fields in the south, and a lone field.
fn setup() -> GameSetup {
    let mut players = [PlayerSetup::default(); 12];
    players[0] = PlayerSetup {
        kind: player_kind::HUMAN,
        race: race::TERRAN,
        force: 0,
        storm_id: 0,
    };
    let units = vec![
        unit(START, 320, 320, 0, 0),
        unit(START, 1600, 320, 1, 0),
        unit(MINERAL, 320, 128, 11, 1500),
        unit(MINERAL, 1600, 128, 11, 1500),
        unit(GEYSER, 960, 1600, 11, 5000),
        unit(MINERAL, 960, 1680, 11, 1500),
        unit(MINERAL, 1020, 1700, 11, 1000),
        unit(MINERAL, 1800, 1800, 11, 8),
    ];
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
            units,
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

/// The area byte of the resource at map position `(x, y)`.
fn area_at(g: &Game, x: i16, y: i16) -> u8 {
    let u = g
        .units
        .walk(g.units.active)
        .find(|&u| g.unit_pos(u) == Point::new(x, y) && g.units[u].unit_id.0 != 0x6a)
        .expect("a unit there");
    g.units[u].resource.resource_area
}

fn area(center: (i16, i16), minerals: (u8, u32), gas: (u8, u32), start: bool) -> ResourceArea {
    ResourceArea {
        center: Point::new(center.0, center.1),
        mineral_fields: minerals.0,
        minerals: minerals.1,
        geysers: gas.0,
        gas: gas.1,
        start_location: start,
        occupied: false,
        reserved: false,
    }
}

#[test]
fn start_locations_then_geysers_then_minerals() {
    let mut g = Game::start(&setup()).expect("starts");
    let areas = g.rebuild_resource_areas();
    let mut first = area((320, 320), (1, 1500), (0, 0), true);
    first.occupied = true;
    // Slot 1 is empty but has a start location, so it still numbers an area.
    let second = area((1600, 320), (1, 1500), (0, 0), true);
    // The geyser seeds; the field nearest the centroid of what it reaches, (980, 1660), stands
    // for the area, which then takes all three and centers on their bounding box.
    let third = area((990, 1650), (2, 2500), (1, 5000), false);
    let fourth = area((1800, 1800), (1, 8), (0, 0), false);
    assert_eq!(areas, [first, second, third, fourth]);
    assert_eq!(
        [
            (320, 128),
            (1600, 128),
            (960, 1600),
            (960, 1680),
            (1020, 1700),
            (1800, 1800)
        ]
        .map(|(x, y)| area_at(&g, x, y)),
        [1, 2, 3, 3, 3, 4]
    );
}

#[test]
fn game_start_writes_the_bytes_and_a_rebuild_repeats_them() {
    let g = Game::start(&setup()).expect("starts");
    let bytes = |g: &Game| -> Vec<u8> {
        g.units
            .walk(g.units.active)
            .map(|u| g.units[u].resource.resource_area)
            .collect()
    };
    let before = bytes(&g);
    assert!(before.iter().filter(|&&b| b != 0).count() == 6);
    let mut again = g.clone();
    let first = again.clone().rebuild_resource_areas();
    assert_eq!(again.rebuild_resource_areas(), first);
    assert_eq!(bytes(&again), before);
}

#[test]
fn a_dying_resource_is_left_alone() {
    let mut g = Game::start(&setup()).expect("starts");
    let lone = g
        .units
        .walk(g.units.active)
        .find(|&u| g.unit_pos(u) == Point::new(1800, 1800))
        .expect("the lone field");
    g.units[lone].order = broodling_rules::OrderId(0);
    g.units[lone].resource.resource_area = 7;
    let areas = g.rebuild_resource_areas();
    assert_eq!(areas.len(), 3, "no area for the dying field");
    assert_eq!(g.units[lone].resource.resource_area, 7);
}

#[test]
fn weights_cap_at_four() {
    assert_eq!(
        [0, 499, 500, 1499, 1500, 5000, u16::MAX].map(weight),
        [1, 1, 2, 3, 4, 4, 4]
    );
}

#[test]
fn bounds_wrap_in_sixteen_bits() {
    let b = around(Point::new(32_000, -32_000));
    assert_eq!(
        (b.left, b.top, b.right, b.bottom),
        (31_040, 32_576, -32_576, -31_040)
    );
}
