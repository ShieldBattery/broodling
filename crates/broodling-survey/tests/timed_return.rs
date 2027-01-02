//! Where pressing Return Cargo on every trip gains something, on Fighting Spirit's first start
//! location. The maps folder is `BROODLING_MAPS`, else a standard install's; without the folder the
//! tests print a notice and pass, unless `BROODLING_REQUIRE_MAPS=1`.

mod common;

use std::sync::LazyLock;
use std::thread;

use broodling_survey::best::{BestRate, VERSION, best_rate};
use broodling_survey::timed_return::{GAIN, LAG, TimedReturn, timed_return, timed_return_from};
use broodling_survey::{Field, Race, SurveyMap};

const MAP: &str = "ladder/2024Season1/(4)Fighting_Spirit_1.3.scx";

const RACES: [Race; 3] = [Race::Terran, Race::Protoss, Race::Zerg];

/// The patch of the start base that every race gains on.
const GAINING: u16 = 2;

/// The start base with one worker of a race, and what was found of its [`GAINING`] patch.
struct Base {
    field: Field,
    best: BestRate,
    found: TimedReturn,
}

/// The base for each of [`RACES`], or `None` (after the notice) without the map. Searched once for
/// all the tests, as that takes long unoptimized.
static BASES: LazyLock<Option<[Base; 3]>> = LazyLock::new(|| {
    let fields = start_base()?;
    Some(thread::scope(|scope| {
        let searches = fields.map(|field| {
            scope.spawn(|| {
                let (best, found) = searched(&field, GAINING);
                let found = found.unwrap();
                Base { field, best, found }
            })
        });
        searches.map(|x| x.join().unwrap())
    }))
});

fn start_base() -> Option<[Field; 3]> {
    let bytes = common::load_maps(&[MAP])?.remove(0);
    let map = SurveyMap::from_map_file(&bytes).unwrap();
    let base = map.bases().into_iter().find(|b| b.start.is_some()).unwrap();
    let map = map.alone(&base);
    Some(RACES.map(|race| map.field(&base, race, 1, 1).unwrap()))
}

fn searched(field: &Field, patch: u16) -> (BestRate, Option<TimedReturn>) {
    let best = best_rate(field, patch).unwrap();
    let found = timed_return(field, patch, best.best, &best.spots);
    (best, found)
}

/// A change that breaks this alters what is measured, and has to raise `VERSION`.
#[test]
fn the_timed_returns_of_this_version() {
    let Some(bases) = &*BASES else {
        return;
    };
    let expected = [(72.5, 9, (6, 16)), (72.3, 9, (6, 17)), (72.8, 10, (6, 15))];
    for ((race, base), expected) in RACES.iter().zip(bases).zip(expected) {
        let Base { best, found, .. } = base;
        let what = format!("{} in version {VERSION}", race.name());
        let per_minute = (found.per_minute * 10.0).round() / 10.0;
        assert_eq!((per_minute, found.acts, found.window), expected, "{what}");
        assert!(found.per_minute >= best.best + GAIN, "{what}");
        assert!(found.window.0 >= LAG, "{what}");

        // The two walks go from the patch to the town hall by different ways.
        for walk in [&found.walk, &found.walk_alone] {
            let (first, last) = (walk[0], walk[walk.len() - 1]);
            assert!(first.0 > 3940 && last.0 < 3900, "{what}: {walk:?}");
        }
        assert_ne!(found.walk.last(), found.walk_alone.last(), "{what}");
    }
}

#[test]
fn a_result_is_given_again_by_its_own_moment() {
    let Some([Base { field, best, found }, ..]) = &*BASES else {
        return;
    };
    let again = |acts| timed_return_from(field, GAINING, best.best, found.from, acts);
    assert_eq!(again(found.acts).as_ref(), Some(found));
    // Later than it gains enough, sooner than a player could, and after the walk.
    for acts in [found.window.1 + 6, LAG, 500] {
        assert_eq!(again(acts), None, "{acts}");
    }
    let off_the_map = Some((u16::MAX, u16::MAX));
    assert_eq!(
        timed_return_from(field, GAINING, best.best, off_the_map, found.acts),
        None
    );
}

#[test]
fn a_patch_it_gains_little_on_has_none() {
    let Some([_, Base { field, .. }, _]) = &*BASES else {
        return;
    };
    let (best, found) = searched(field, 3);
    assert_eq!(found, None);
    // What gains enough over one rate doesn't over a better one.
    assert_eq!(timed_return(field, GAINING, best.best, &[]), None);
}
