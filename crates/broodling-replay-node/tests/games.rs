//! The results of the games under `testdata/games` that were played to a decision, and of ones
//! that were not.

use broodling_replay_node::outcome::PlayerResult::{self, Defeated, Undecided, Victorious};
use broodling_replay_node::outcome::ReplayGame;

fn results(name: &str) -> Vec<(u8, PlayerResult)> {
    let path = format!(
        "{}/../../testdata/games/{name}.rep",
        env!("CARGO_MANIFEST_DIR")
    );
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let mut game = ReplayGame::start(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
    while !game.advance(500) {}
    let outcome = game.outcome();
    assert!(outcome.exact, "{name} left the exact contract");
    outcome.players.iter().map(|p| (p.slot, p.result)).collect()
}

/// An opponent who leaves loses, in a replay from before Remastered and in one from it.
#[test]
fn a_player_who_leaves_is_defeated() {
    assert_eq!(results("zvz-gaia-1.16"), [(0, Victorious), (1, Defeated)]);
    assert_eq!(
        results("pvp-fighting-spirit-b13515"),
        [(1, Victorious), (3, Defeated)]
    );
}

/// A computer never leaves, so this one was beaten by losing its last building.
#[test]
fn an_eliminated_player_is_defeated() {
    assert_eq!(
        results("ai-zvp-fighting-spirit-b13515"),
        [(2, Defeated), (3, Victorious)]
    );
}

/// The recorder quit, and a replay does not hold its recorder's departure.
#[test]
fn a_game_the_recorder_quit_is_undecided() {
    assert_eq!(
        results("ai-tvz-fighting-spirit-b9651"),
        [(0, Undecided), (1, Undecided)]
    );
}

#[test]
fn a_file_that_is_no_replay_is_an_error() {
    assert!(ReplayGame::start(b"not a replay").is_err());
    assert!(ReplayGame::start(&[]).is_err());
}
