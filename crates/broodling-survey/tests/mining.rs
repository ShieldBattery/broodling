//! The survey's measurements on Fighting Spirit's first start location: fields start for every
//! race, a written replay plays back to the totals the field reached, searched rates never fall
//! below simpler ones, and a base asked for more workers than fit is an error. The maps folder
//! is `BROODLING_MAPS`, else a standard install's; without the map the tests print a notice and
//! pass, unless `BROODLING_REQUIRE_MAPS=1`.

mod common;

use broodling_survey::boost::Legs;
use broodling_survey::field::{ACTIONS_PER_FRAME, Action, Field, replay_gathers};
use broodling_survey::mining::{self, Boost};
use broodling_survey::{Base, Race, SurveyError, SurveyMap};

const MAP: &str = r"Ladder\2024Season1\(4)Fighting_Spirit_1.3.scx";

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
    let rates = mining::patch_rates(&field, 4, Boost::ReturnCargo).unwrap();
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
    let rates = mining::patch_rates(&field, 0, Boost::Both).unwrap();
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
