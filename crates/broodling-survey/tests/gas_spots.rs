//! Where a building beside a geyser has it give more, on Fighting Spirit. The maps folder is
//! `BROODLING_MAPS`, else a standard install's; without the folder the tests print a notice and
//! pass, unless `BROODLING_REQUIRE_MAPS=1`.

mod common;

use broodling_survey::best::best_rate_from;
use broodling_survey::gas_spots::{GAIN, GasSpot, MINERALS_LOST, WORKERS, gas_spots};
use broodling_survey::survey::geyser_income;
use broodling_survey::{Base, Placed, Race, Standing, SurveyMap};

const MAP: &str = "ladder/2024Season1/(4)Fighting_Spirit_1.3.scx";

/// The map, or `None` (after the notice) without it.
fn fighting_spirit() -> Option<SurveyMap> {
    let bytes = common::load_maps(&[MAP])?.remove(0);
    Some(SurveyMap::from_map_file(&bytes).unwrap())
}

/// The base whose town hall is at `hall`, on the map with `added` standing on it, alone.
fn base_with(map: &SurveyMap, hall: (u16, u16), added: &[Placed]) -> (SurveyMap, Base) {
    let standing = Standing {
        added,
        ..Standing::default()
    };
    let (map, bases) = map.as_it_stands(&standing);
    let base = bases.into_iter().find(|b| b.depot == hall).unwrap();
    (map.alone(&base), base)
}

/// The gas of the base's first geyser.
fn gas((map, base): &(SurveyMap, Base), race: Race) -> f64 {
    let income = geyser_income(map, base, race, 0, WORKERS, &[1]);
    income.unwrap().per_minute
}

/// What the base's patches give together, one worker sent straight to each.
fn minerals((map, base): &(SurveyMap, Base), race: Race) -> f64 {
    let field = map.field(base, race, 1, 1).unwrap();
    (0..base.minerals.len() as u16)
        .map(|patch| best_rate_from(&field, patch, &[]).unwrap().straight)
        .sum()
}

#[test]
fn a_spot_gives_what_the_geyser_does_with_the_building_there() {
    let Some(map) = fighting_spirit() else { return };
    let hall = (3808, 1712);
    let race = Race::Protoss;
    let before = base_with(&map, hall, &[]);
    let spots = gas_spots(&before.0, &before.1, race, 0).unwrap();
    let best = spots[0];
    assert_eq!(best.pos, (3808, 1824), "{spots:?}");
    assert_eq!(best.per_minute.round(), 306.0);
    assert!(spots.iter().all(|x| x.per_minute <= best.per_minute));

    for GasSpot { pos, per_minute } in spots {
        let unit_id = race.gas_spot_building();
        let built = base_with(&map, hall, &[Placed { unit_id, pos }]);
        assert_eq!(gas(&built, race), per_minute);
        assert!(per_minute > gas(&before, race) + GAIN);
        assert!(minerals(&built, race) >= minerals(&before, race) - MINERALS_LOST);
    }
}

#[test]
fn what_stands_there_is_built_around() {
    let Some(map) = fighting_spirit() else { return };
    let hall = (3808, 1712);
    let pylon = |pos| Placed {
        unit_id: Race::Protoss.gas_spot_building(),
        pos,
    };
    // A Pylon on a tile of the best spot, off the workers' way.
    let (map, base) = base_with(&map, hall, &[pylon((3776, 1856))]);
    let spots = gas_spots(&map, &base, Race::Protoss, 0).unwrap();
    let on_it = |x: &GasSpot| x.pos.0.abs_diff(3776) < 64 && x.pos.1.abs_diff(1856) < 64;
    assert!(!spots.iter().any(on_it), "{spots:?}");
}

#[test]
fn a_geyser_whose_workers_take_no_detour_has_no_spots() {
    let Some(map) = fighting_spirit() else { return };
    let start = map.bases().into_iter().find(|b| b.start.is_some()).unwrap();
    let (map, base) = base_with(&map, start.depot, &[]);
    assert_eq!(gas_spots(&map, &base, Race::Terran, 0).unwrap(), []);
}
