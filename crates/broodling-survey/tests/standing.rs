//! The bases of a map as it stands in a running game, on some of the game's ladder maps. The maps
//! folder is `BROODLING_MAPS`, else a standard install's; without the folder the tests print a
//! notice and pass, unless `BROODLING_REQUIRE_MAPS=1`.

mod common;

use broodling_survey::map::GEYSER;
use broodling_survey::{Base, Placed, Race, Standing, SurveyMap};

const MAPS: &[&str] = &[
    "ladder/2024Season1/(4)Fighting_Spirit_1.3.scx",
    "ladder/2024Season1/(3)Apocalypse_1.4.scx",
    "ladder/2024Season1/(2)Blitz Y 1.0.scx",
    "ladder/(4)Ashrigo.scm",
    "ladder/Season 11/(3)Neo_Sylphid_3.0.scx",
];

const COMMAND_CENTER: u16 = 0x6a;
const SUPPLY_DEPOT: u16 = 0x6d;

fn maps() -> Option<Vec<SurveyMap>> {
    let maps = common::load_maps(MAPS)?;
    let read = |bytes: Vec<u8>| SurveyMap::from_map_file(&bytes).unwrap();
    Some(maps.into_iter().map(read).collect())
}

fn fighting_spirit() -> Option<SurveyMap> {
    Some(maps()?.remove(0))
}

const fn hall(pos: (u16, u16)) -> Placed {
    Placed {
        unit_id: COMMAND_CENTER,
        pos,
    }
}

/// The unit the map has at `pos`.
fn at(map: &SurveyMap, pos: (u16, u16)) -> Placed {
    let unit = map.neutral_units().find(|u| (u.x, u.y) == pos).unwrap();
    Placed {
        unit_id: unit.unit_id,
        pos,
    }
}

/// Every base of `map` with its identity.
fn identities(map: &SurveyMap, bases: &[Base]) -> Vec<((u16, u16), Vec<u8>)> {
    bases
        .iter()
        .map(|b| (b.depot, map.base_identity(b)))
        .collect()
}

#[test]
fn bases_nothing_was_done_to_are_those_of_the_file() {
    let Some(maps) = maps() else { return };
    for map in maps {
        let bases = map.bases();
        let all: Vec<Placed> = bases.iter().map(|b| hall(b.depot)).collect();
        for town_halls in [&all[..], &all[..1], &all[1..3], &[]] {
            let (standing, now) = map.as_it_stands(&Standing {
                town_halls,
                ..Standing::default()
            });
            assert_eq!(now, bases);
            assert_eq!(identities(&standing, &now), identities(&map, &bases));
        }
    }
}

#[test]
fn only_the_base_something_was_done_to_changes() {
    let Some(map) = fighting_spirit() else { return };
    let bases = map.bases();
    let before = identities(&map, &bases);
    let first = &bases[0];
    let patch = at(&map, first.minerals[0]);
    let moved = Placed {
        pos: (patch.pos.0 - 32, patch.pos.1),
        ..patch
    };
    let depot = Placed {
        unit_id: SUPPLY_DEPOT,
        pos: (first.depot.0 + 112, first.depot.1),
    };
    let town_halls = [hall(first.depot)];
    let changes: [(&[Placed], &[Placed], usize); 4] = [
        (&[patch], &[], 8),
        (&[patch], &[moved], 9),
        (&[], &[depot], 9),
        (&[], &[patch], 10),
    ];
    for (gone, added, minerals) in changes {
        let (standing, now) = map.as_it_stands(&Standing {
            gone,
            added,
            town_halls: &town_halls,
        });
        assert_eq!(now[0].minerals.len(), minerals, "{gone:?} {added:?}");
        let after = identities(&standing, &now);
        assert_ne!(after[0], before[0], "{gone:?} {added:?}");
        assert_eq!(after[1..], before[1..], "{gone:?} {added:?}");
    }

    // Put back where it was, holding what a new one does.
    let (standing, now) = map.as_it_stands(&Standing {
        gone: &[patch],
        added: &[patch],
        town_halls: &town_halls,
    });
    assert_eq!(identities(&standing, &now), before);
}

#[test]
fn a_town_hall_beside_its_place_works_the_base_from_there() {
    let Some(map) = fighting_spirit() else { return };
    let bases = map.bases();
    // A start location's and another one's.
    for b in [&bases[0], bases.iter().find(|b| b.start.is_none()).unwrap()] {
        let towards = |from: u16, to: u16| if from < to { from + 32 } else { from - 32 };
        // A tile further from the minerals.
        let away = 2 * b.depot.0 - towards(b.depot.0, b.minerals[0].0);
        let town_halls = [hall((away, b.depot.1))];
        let (standing, now) = map.as_it_stands(&Standing {
            town_halls: &town_halls,
            ..Standing::default()
        });
        assert_eq!(now.len(), bases.len());
        assert!(now.iter().all(|x| x.depot != b.depot));
        let moved = now.iter().find(|x| x.depot == town_halls[0].pos).unwrap();
        let sorted = |mut all: Vec<(u16, u16)>| {
            all.sort_unstable();
            all
        };
        assert_eq!(sorted(moved.minerals.clone()), sorted(b.minerals.clone()));
        assert_eq!(moved.geysers, b.geysers);
        let alone = standing.alone(moved);
        for race in Race::ALL {
            alone.field(moved, race, 1, 1).unwrap();
        }
    }
}

#[test]
fn a_town_hall_with_resources_put_around_it_is_a_base() {
    let Some(map) = fighting_spirit() else { return };
    let bases = map.bases();
    let is_far = |&(x, y): &(u16, u16)| {
        map.resources()
            .iter()
            .all(|r| r.pos.0.abs_diff(x).max(r.pos.1.abs_diff(y)) > 700)
    };
    let center = (16..map.setup.height - 16)
        .flat_map(|ty| (16..map.setup.width - 16).map(move |tx| (tx * 32, ty * 32 + 16)))
        .find(is_far)
        .unwrap();
    let town_halls = [hall(center), hall(bases[0].depot)];
    let added: Vec<Placed> = [(0xb0, 224, 0), (0xb1, 224, 32), (GEYSER, 0, 224)]
        .iter()
        .map(|&(unit_id, x, y)| Placed {
            unit_id,
            pos: (center.0 + x, center.1 + y),
        })
        .collect();
    let (standing, now) = map.as_it_stands(&Standing {
        added: &added,
        town_halls: &town_halls,
        ..Standing::default()
    });
    assert_eq!(now.len(), bases.len() + 1);
    let new = now.iter().find(|b| b.depot == town_halls[0].pos).unwrap();
    assert_eq!((new.minerals.len(), new.geysers.len()), (2, 1));
    assert_eq!(identities(&standing, &now)[0], identities(&map, &bases)[0]);

    // Without them it is a building, and in nobody's way there.
    let (standing, now) = map.as_it_stands(&Standing {
        town_halls: &town_halls,
        ..Standing::default()
    });
    assert_eq!(now, bases);
    assert_eq!(identities(&standing, &now), identities(&map, &bases));
}

#[test]
fn a_second_town_hall_at_a_base_is_in_the_way_and_no_more() {
    let Some(map) = fighting_spirit() else { return };
    let bases = map.bases();
    let second = hall((bases[0].depot.0, bases[0].depot.1 + 160));
    let town_halls = [hall(bases[0].depot), second];
    let (standing, now) = map.as_it_stands(&Standing {
        town_halls: &town_halls,
        ..Standing::default()
    });
    assert_eq!(now, bases);
    let (before, after) = (identities(&map, &bases), identities(&standing, &now));
    assert_ne!(after[0], before[0]);
    assert_eq!(after[1..], before[1..]);
}
