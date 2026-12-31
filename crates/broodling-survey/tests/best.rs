//! The best rate of a patch and what tells a base from another, on Fighting Spirit's first start
//! location. The maps folder is `BROODLING_MAPS`, else a standard install's; without the folder
//! the tests print a notice and pass, unless `BROODLING_REQUIRE_MAPS=1`.

mod common;

use std::sync::Arc;

use broodling_core::terrain::Terrain;
use broodling_survey::best::{SAME, VERSION, best_rate, best_rate_from};
use broodling_survey::map::{GEYSER, is_mineral_field};
use broodling_survey::survey::geyser_income;
use broodling_survey::{Base, Race, SurveyMap};

const MAP: &str = "ladder/2024Season1/(4)Fighting_Spirit_1.3.scx";

/// The map and its first start location base, or `None` (after the notice) without the map.
fn start_base() -> Option<(SurveyMap, Base)> {
    let bytes = common::load_maps(&[MAP])?.remove(0);
    let map = SurveyMap::from_map_file(&bytes).unwrap();
    let base = map.bases().into_iter().find(|b| b.start.is_some()).unwrap();
    Some((map, base))
}

/// The base's topmost patch, which a worker coming from below hands in from at the side of the
/// town hall, and one coming from a strip beside it at the corner.
fn topmost(base: &Base) -> u16 {
    let top = base.minerals.iter().enumerate().min_by_key(|(_, m)| m.1);
    top.unwrap().0 as u16
}

#[test]
fn a_patch_with_a_faster_path_has_the_spots_that_lead_to_it() {
    let Some((map, base)) = start_base() else {
        return;
    };
    let field = map.field(&base, Race::Terran, 1, 1).unwrap();
    let patch = topmost(&base);
    let found = best_rate(&field, patch).unwrap();
    assert!(found.best > found.straight + SAME, "{found:?}");
    assert!(!found.spots.is_empty(), "{found:?}");
    assert!(found.spots.is_sorted_by_key(|&(x, y)| (y, x)), "{found:?}");

    // Its own spots give the result again, and one that isn't among them gives a lower rate.
    let checked = best_rate_from(&field, patch, &found.spots).unwrap();
    assert_eq!(checked, found);
    let (x, y) = base.minerals[usize::from(patch)];
    let elsewhere = (x - 80, y + 40);
    assert!(!found.spots.contains(&elsewhere), "{found:?}");
    let other = best_rate_from(&field, patch, &[elsewhere]).unwrap();
    assert_eq!(other.straight, found.straight);
    assert!(other.best < found.best, "{other:?} against {found:?}");
}

/// A change that breaks this alters what is measured, and has to raise `VERSION`.
#[test]
fn the_rates_of_this_version() {
    let Some((map, base)) = start_base() else {
        return;
    };
    let alone = map.alone(&base);
    let expected = [
        (Race::Terran, 0, [65.097, 65.097], 305.594),
        (Race::Terran, 2, [62.657, 64.774], 305.594),
        (Race::Protoss, 3, [75.660, 75.660], 303.994),
        (Race::Zerg, 0, [67.908, 76.164], 303.994),
    ];
    let rounded = |x: f64| (x * 1000.0).round() / 1000.0;
    for (race, patch, rates, gas) in expected {
        let field = alone.field(&base, race, 1, 1).unwrap();
        let found = best_rate(&field, patch).unwrap();
        let what = format!("{} at patch {patch} in version {VERSION}", race.name());
        assert_eq!([found.straight, found.best].map(rounded), rates, "{what}");
        let income = geyser_income(&alone, &base, race, 0, 3, &[1]).unwrap();
        assert_eq!(rounded(income.per_minute), gas, "{what}");
    }
}

#[test]
fn spots_a_worker_cannot_be_sent_from_give_the_straight_rate() {
    let Some((map, base)) = start_base() else {
        return;
    };
    let field = map.field(&base, Race::Terran, 1, 1).unwrap();
    let off_the_map = (u16::MAX, u16::MAX);
    let in_the_town_hall = base.depot;
    let found = best_rate_from(&field, 0, &[off_the_map, in_the_town_hall]).unwrap();
    assert_eq!(found.best, found.straight);
    assert!(found.spots.is_empty());
}

/// The map after `change` was made to its units and tiles.
fn changed(map: &SurveyMap, change: impl FnOnce(&mut SurveyMap)) -> SurveyMap {
    let mut map = map.clone();
    change(&mut map);
    map.terrain = Arc::new(Terrain::build(&(&map.setup).into()).unwrap());
    map
}

#[test]
fn a_base_is_told_apart_by_what_can_change_its_mining() {
    let Some((map, base)) = start_base() else {
        return;
    };
    let same = map.base_identity(&base);
    let patch = |map: &SurveyMap| {
        let mut units = map.setup.units.iter();
        units.position(|u| (u.x, u.y) == base.minerals[0]).unwrap()
    };
    let identity = |change: &dyn Fn(&mut SurveyMap)| {
        let map = changed(&map, change);
        let base = map.bases().into_iter().find(|b| b.start == base.start);
        map.base_identity(&base.unwrap())
    };

    // The order of the file, and what is far away.
    assert_eq!(identity(&reorder_resources), same);
    let far = map
        .bases()
        .into_iter()
        .find(|b| b.start == Some(2))
        .unwrap();
    assert_eq!(
        identity(&|m| m.setup.units.retain(|u| (u.x, u.y) != far.minerals[0])),
        same
    );

    // A patch gone, moved, or holding another amount.
    let changes: [&dyn Fn(&mut SurveyMap); 3] = [
        &|m| {
            let i = patch(m);
            m.setup.units.remove(i);
        },
        &|m| {
            let i = patch(m);
            m.setup.units[i].x += 32;
        },
        &|m| {
            let i = patch(m);
            m.setup.units[i].resources += 100;
        },
    ];
    for (i, change) in changes.into_iter().enumerate() {
        assert_ne!(identity(change), same, "change {i}");
    }

    // Ground beside the town hall that can no longer be walked on.
    let blocked = |m: &mut SurveyMap| {
        let width = usize::from(m.setup.width);
        let beside = usize::from(base.depot.1 / 32) * width + usize::from(base.depot.0 / 32) - 4;
        m.setup.tiles[beside] = 0;
    };
    assert_ne!(identity(&blocked), same);

    // Every base of the map is its own.
    let mut all: Vec<_> = map.bases().iter().map(|b| map.base_identity(b)).collect();
    let count = all.len();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), count);
}

/// Puts the mineral fields and geysers last in the file, in the opposite order.
fn reorder_resources(map: &mut SurveyMap) {
    let units = std::mem::take(&mut map.setup.units);
    let (resources, mut rest): (Vec<_>, Vec<_>) = units
        .into_iter()
        .partition(|u| is_mineral_field(u.unit_id) || u.unit_id == GEYSER);
    rest.extend(resources.into_iter().rev());
    map.setup.units = rest;
}
