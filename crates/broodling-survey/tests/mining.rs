//! The survey's measurements on Fighting Spirit's first start location: fields start for every
//! race, a written replay plays back to the totals the field reached, searched rates never fall
//! below simpler ones, and a base asked for more workers than fit is an error. The setup is
//! checked on Circuit Breaker's first base, whose patches include one with a faster path than
//! the plain run's and one with a single path. The maps folder is `BROODLING_MAPS`, else a
//! standard install's; without the folder the tests print a notice and pass, unless
//! `BROODLING_REQUIRE_MAPS=1`. A folder without a map fails the test.

mod common;

use broodling_survey::boost::Legs;
use broodling_survey::field::{ACTIONS_PER_FRAME, Action, Field, replay_gathers};
use broodling_survey::mining::{self, Boost};
use broodling_survey::replay::{Subject, replay};
use broodling_survey::{Base, Race, SurveyError, SurveyMap};

const MAP: &str = "ladder/2024Season1/(4)Fighting_Spirit_1.3.scx";
const CIRCUIT_BREAKER: &str = "ladder/2019Season2/(4)CircuitBreakers1.0.scx";

/// The map and its first start location base, or `None` (after the notice) without the map.
fn start_base() -> Option<(SurveyMap, Base)> {
    let bytes = common::load_maps(&[MAP])?.remove(0);
    let map = SurveyMap::from_map_file(&bytes).unwrap();
    let base = map.bases().into_iter().find(|b| b.start.is_some()).unwrap();
    Some((map, base))
}

/// Plays `field` for `frames` frames, giving its planned commands.
fn run(field: &mut Field, frames: u32) {
    let until = field.game.frame + frames;
    while field.game.frame < until {
        field.advance();
    }
}

/// Checks that `field`'s replay plays back to the totals the field reached.
fn assert_replay_matches(map: &SurveyMap, field: &Field, what: &str) {
    let replay = field.replay(map).unwrap();
    let played = replay_gathers(&replay).unwrap();
    assert_eq!(played, (field.gathered(), field.gathered_gas()), "{what}");
}

#[test]
fn workers_of_every_race_gather_minerals() {
    let Some((map, base)) = start_base() else {
        return;
    };
    for race in Race::ALL {
        let mut field = map.field(&base, race, 4, 1).unwrap();
        assert_eq!(field.gathered(), 0, "{}", race.name());
        field.send_all();
        run(&mut field, 2000);
        assert!(field.gathered() > 0, "{}: nothing gathered", race.name());
    }
}

#[test]
fn a_replay_of_one_worker_with_return_cargo_commands_plays_back_to_the_same_totals() {
    let Some((map, base)) = start_base() else {
        return;
    };
    let field = map.field(&base, Race::Protoss, 1, 1).unwrap();
    let (rate, played) = mining::patch_rate(&field, 0, Legs::RETURN);
    assert!(rate.is_some());
    assert!(played.gathered() > 0);
    assert!(
        played
            .log()
            .iter()
            .any(|(_, a)| matches!(a, Action::Return { .. })),
        "the search found no Return Cargo to replay"
    );
    assert_replay_matches(&map, &played, "one worker, one patch, Return Cargo");
}

#[test]
fn a_replay_of_a_base_left_alone_plays_back_to_the_same_totals() {
    let Some((map, base)) = start_base() else {
        return;
    };
    let workers = base.minerals.len() * 2;
    let mut field = map.field(&base, Race::Terran, workers, 7).unwrap();
    field.send_all();
    run(&mut field, 3000);
    assert!(field.gathered() > 0);
    assert_replay_matches(&map, &field, "two workers a patch");
}

#[test]
fn a_replay_of_workers_on_gas_plays_back_to_the_same_totals() {
    let Some((map, base)) = start_base() else {
        return;
    };
    let mut field = map.field_with_gas(&base, Race::Zerg, 3, 3).unwrap();
    let actions: Vec<Action> = (0..3)
        .map(|worker| Action::GatherGas { worker, gas: 0 })
        .collect();
    for batch in actions.chunks(ACTIONS_PER_FRAME) {
        field.step(batch);
    }
    run(&mut field, 3000);
    assert!(field.gathered_gas() > 0, "no gas gathered");
    assert_replay_matches(&map, &field, "three workers on gas");
}

#[test]
fn a_return_cargo_patch_rate_is_never_below_the_plain_one() {
    let Some((map, base)) = start_base() else {
        return;
    };
    let field = map.field(&base, Race::Terran, 1, 1).unwrap();
    let rates = mining::patch_rates(&field, 4, Boost::ReturnCargo, false).unwrap();
    let return_cargo = rates.return_cargo.expect("Return Cargo was searched");
    assert!(rates.both.is_none(), "{rates:?}");
    assert!(
        return_cargo.frames_per_trip <= rates.plain.frames_per_trip,
        "{rates:?}"
    );
    assert!(
        return_cargo.per_minute >= rates.plain.per_minute,
        "{rates:?}"
    );
}

#[test]
#[ignore = "searching both legs takes minutes unoptimized: run with --release -- --ignored"]
fn a_patch_rate_with_commands_on_both_legs_is_never_below_the_simpler_ones() {
    let Some((map, base)) = start_base() else {
        return;
    };
    let field = map.field(&base, Race::Terran, 1, 1).unwrap();
    let rates = mining::patch_rates(&field, 0, Boost::Both, false).unwrap();
    let return_cargo = rates.return_cargo.expect("Return Cargo was searched");
    let both = rates.both.expect("both legs were searched");
    assert!(return_cargo.frames_per_trip <= rates.plain.frames_per_trip);
    assert!(both.frames_per_trip <= return_cargo.frames_per_trip);
    assert!(return_cargo.per_minute >= rates.plain.per_minute);
    assert!(both.per_minute >= return_cargo.per_minute);
}

#[test]
fn asking_for_far_more_workers_than_fit_is_an_error() {
    let Some((map, base)) = start_base() else {
        return;
    };
    let result = map.field(&base, Race::Protoss, 2000, 1);
    assert!(
        matches!(result, Err(SurveyError::Field(_))),
        "expected a field error, got {:?}",
        result.map(|_| ())
    );
}

/// Circuit Breaker and a Zerg field at its first base, or `None` (after the notice) without
/// the map.
fn circuit_breaker() -> Option<(SurveyMap, Field)> {
    let bytes = common::load_maps(&[CIRCUIT_BREAKER])?.remove(0);
    let map = SurveyMap::from_map_file(&bytes).unwrap();
    let base = map.bases().remove(0);
    let field = map.field(&base, Race::Zerg, 1, 1).unwrap();
    Some((map, field))
}

#[test]
fn a_setup_puts_the_worker_on_a_faster_path_where_there_is_one() {
    let Some((_, field)) = circuit_breaker() else {
        return;
    };
    // The second patch: the plain run's worker hands in on the town hall's side, and from
    // other approaches it settles onto a path through the corner.
    let rates = mining::patch_rates(&field, 1, Boost::None, true).unwrap();
    let setup = rates.setup.as_ref().expect("the setup was measured");
    assert!(setup.move_to.is_some(), "{rates:?}");
    assert!(setup.paths.len() >= 2, "{rates:?}");
    assert!(
        setup.rate.per_minute >= rates.plain.per_minute * 1.08,
        "{rates:?}"
    );
    // Many spots lead to that path, some of them a trip's walk away behind the minerals. The
    // one chosen costs a fraction of a trip and is ahead within a few hand-ins.
    let cost = setup.cost.expect("a setup with a move has its cost");
    assert!(
        f64::from(cost.late) < rates.plain.frames_per_trip / 2.0,
        "{rates:?}"
    );
    assert!(cost.ahead_from.is_some_and(|n| n <= 8), "{rates:?}");
}

#[test]
fn a_setup_on_a_patch_of_one_speed_is_the_plain_run() {
    let Some((_, field)) = circuit_breaker() else {
        return;
    };
    // The first patch faces the town hall squarely: a worker digs wherever along that side it
    // came in, so its paths are many but all of one speed.
    let rates = mining::patch_rates(&field, 0, Boost::None, true).unwrap();
    let setup = rates.setup.as_ref().expect("the setup was measured");
    assert_eq!(setup.paths.len(), 1, "{rates:?}");
    assert_eq!(setup.move_to, None, "{rates:?}");
    assert_eq!(setup.cost, None, "{rates:?}");
    assert_eq!(setup.rate, rates.plain);
}

#[test]
fn a_replay_of_a_setup_plays_back_to_the_same_totals() {
    let Some((map, _)) = circuit_breaker() else {
        return;
    };
    // `replay` plays the file back and fails if it does not gather what the field did.
    let replayed = replay(&map, 0, Race::Zerg, &Subject::Setup(1), 0).unwrap();
    assert!(replayed.what.starts_with("moved to "), "{}", replayed.what);
    assert!(replayed.minerals > 0);
}
