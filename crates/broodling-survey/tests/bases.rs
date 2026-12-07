//! The bases found on some of the game's ladder maps: each start location's resources, taken as
//! an expansion, put the town hall on the start location, and the game places a town hall and a
//! worker at every base for each race. The maps folder is `BROODLING_MAPS`, else a standard
//! install's; without the maps the test prints a notice and passes, unless
//! `BROODLING_REQUIRE_MAPS=1`.

mod common;

use broodling_survey::{Race, SurveyMap};

/// Maps checked, under the maps folder, with the bases each should have: start locations,
/// then all.
const MAPS: &[(&str, usize, usize)] = &[
    (r"Ladder\2024Season1\(4)Fighting_Spirit_1.3.scx", 4, 13),
    (r"Ladder\2024Season1\(3)Apocalypse_1.4.scx", 3, 12),
    (r"Ladder\2024Season1\(2)Blitz Y 1.0.scx", 2, 11),
    (r"Ladder\(4)Ashrigo.scm", 4, 13),
    (r"Ladder\Season 11\(3)Neo_Sylphid_3.0.scx", 3, 15),
];

/// A map checked: its name, its start location bases, all its bases, and its bytes.
type Checked = (&'static str, usize, usize, Vec<u8>);

/// The maps' bytes, or `None` (after the notice) when the folder or a map is missing.
fn maps() -> Option<Vec<Checked>> {
    let names: Vec<&str> = MAPS.iter().map(|m| m.0).collect();
    let bytes = common::load_maps(&names)?;
    Some(
        MAPS.iter()
            .zip(bytes)
            .map(|(&(name, starts, all), bytes)| (name, starts, all, bytes))
            .collect(),
    )
}

#[test]
fn start_locations_are_where_the_bases_put_the_town_hall() {
    let Some(maps) = maps() else { return };
    for (name, starts, all, bytes) in maps {
        let map = SurveyMap::from_map_file(&bytes).unwrap();
        let bases = map.bases();
        let expansions = map.expansions();
        assert_eq!(bases.len(), all, "{name}: bases");
        assert_eq!(expansions.len(), all, "{name}: expansions");
        let start_bases: Vec<_> = bases.iter().filter(|b| b.start.is_some()).collect();
        assert_eq!(start_bases.len(), starts, "{name}: start bases");
        for b in start_bases {
            let e = expansions.iter().find(|e| e.depot == b.depot);
            let e = e.unwrap_or_else(|| panic!("{name}: no expansion at start {:?}", b.depot));
            assert_eq!(e.minerals, b.minerals, "{name}: {:?}", b.depot);
            assert_eq!(e.geysers, b.geysers, "{name}: {:?}", b.depot);
        }
        for b in &bases {
            assert!(!b.minerals.is_empty() || !b.geysers.is_empty(), "{name}");
        }
    }
}

#[test]
fn every_base_is_playable() {
    let Some(maps) = maps() else { return };
    for (name, _, _, bytes) in maps.into_iter().take(2) {
        let map = SurveyMap::from_map_file(&bytes).unwrap();
        for b in map.bases() {
            for race in Race::ALL {
                if let Err(e) = map.field(&b, race, 1, 1) {
                    panic!("{name}: {:?} for {}: {e}", b.depot, race.name());
                }
            }
        }
    }
}

#[test]
fn fighting_spirit_has_its_familiar_bases() {
    let Some(maps) = maps() else { return };
    let (_, _, _, bytes) = &maps[0];
    let map = SurveyMap::from_map_file(bytes).unwrap();
    let shape: Vec<_> = map
        .bases()
        .iter()
        .map(|b| (b.depot, b.start, b.minerals.len(), b.geysers.len()))
        .collect();
    assert_eq!(
        shape,
        [
            ((3808, 272), Some(0), 9, 1),
            ((288, 240), Some(1), 9, 1),
            ((288, 3760), Some(2), 9, 1),
            ((3808, 3792), Some(3), 9, 1),
            ((1664, 240), None, 8, 1),
            ((2880, 464), None, 7, 1),
            ((512, 1264), None, 7, 1),
            ((3808, 1712), None, 8, 1),
            ((2080, 2064), None, 12, 2),
            ((288, 2352), None, 8, 1),
            ((3584, 2864), None, 7, 1),
            ((1216, 3632), None, 7, 1),
            ((2464, 3824), None, 8, 1),
        ]
    );
}
