use crate::ai::AiState;
use crate::game::Game;
use crate::geom::Point;
use crate::resource_areas::ResourceArea;
use crate::testkit;
use broodling_rules::UnitId;

const SCV: UnitId = UnitId(0x07);
const COMSAT: UnitId = UnitId(0x6b);
const COMMAND_CENTER: UnitId = UnitId(0x6a);
const MINERAL_FIELD: UnitId = UnitId(0xb0);

fn ai_game() -> Game {
    let mut g = testkit::game();
    g.ai = Some(Box::new(AiState::new(0)));
    g
}

/// A remembered search fails at once while the player's byte is set; one not remembered
/// neither reads nor writes it. A remembered search that fails sets it.
#[test]
fn placement_failed_gates_and_records_remembered_searches() {
    let mut g = ai_game();
    let worker = g.create_unit(SCV, 500, 500, 1).unwrap();
    g.ai_mut().players[1].placement_failed = 1;
    let at = Point::new(500, 500);
    assert_eq!(
        g.ai_place_building_near(worker, COMSAT, at, true, 0x40),
        None
    );
    g.ai_mut().players[1].placement_failed = 0;
    // Off the map nothing can be placed, by the add-on's own spot or its parent's search.
    let off = Point::new(-2000, -2000);
    assert_eq!(
        g.ai_place_building_near(worker, COMSAT, off, false, 3),
        None
    );
    assert_eq!(g.ai().players[1].placement_failed, 0);
    assert_eq!(g.ai_place_building_near(worker, COMSAT, off, true, 3), None);
    assert_eq!(g.ai().players[1].placement_failed, 1);
    assert_eq!(g.inexact_reasons().count(), 0);
}

/// An add-on whose spot beside its parent is free is placed where the parent stands: the
/// result is the parent's tile-aligned centre.
#[test]
fn an_addon_in_place_keeps_its_parent_where_it_is() {
    let mut g = ai_game();
    let cc = g.create_unit(COMMAND_CENTER, 992, 1008, 1).unwrap();
    let at = g.units[cc].flingy.position;
    assert_eq!(
        g.ai_place_building_near(cc, COMSAT, at, false, 3),
        Some(Point::new(992, 1008))
    );
}

fn area_at(x: i16, y: i16) -> ResourceArea {
    ResourceArea {
        center: Point::new(x, y),
        mineral_fields: 0,
        geysers: 0,
        start_location: false,
        occupied: false,
        reserved: false,
        minerals: 0,
        gas: 0,
    }
}

/// The town hall point is 192 pixels from the area's farthest resource toward its centre, or
/// the centre itself when that step would reach past it or the area has no resource.
#[test]
fn town_hall_position_steps_from_the_farthest_resource() {
    let mut g = ai_game();
    g.ai_mut().resource_areas.areas = vec![area_at(1000, 1000), area_at(2000, 2000)];
    assert_eq!(g.resource_area_town_hall_position(0), None);
    assert_eq!(g.resource_area_town_hall_position(250), None);
    assert_eq!(
        g.resource_area_town_hall_position(2),
        Some(Point::new(2000, 2000))
    );
    let near = g.create_unit(MINERAL_FIELD, 1000, 1100, 11).unwrap();
    g.units[near].resource.resource_area = 1;
    assert_eq!(
        g.resource_area_town_hall_position(1),
        Some(Point::new(1000, 1000)),
        "a step of 192 from 100 pixels away overshoots"
    );
    let far = g.create_unit(MINERAL_FIELD, 1000, 1500, 11).unwrap();
    g.units[far].resource.resource_area = 1;
    assert_eq!(
        g.resource_area_town_hall_position(1),
        Some(Point::new(1000, 1308))
    );
}
