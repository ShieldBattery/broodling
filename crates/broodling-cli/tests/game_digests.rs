//! Every game checked in under `testdata/games` is played in each mode it has and gives the state
//! digests checked in as `testdata/games/digests.tsv` (`game_digests.rs`), so a bare clone holds
//! the engine to the states the real game verified, and to everything else it has done. A debug
//! build plays the first 2000 frames of each game (`check_frames`), a release build every game to
//! its end. Nothing is skipped: a missing folder, a missing or empty `digests.tsv`, a game with no
//! line, a line with no game or an invalid `verified.tsv` fails.

use broodling_cli::game_digests::{DIGESTS, compare, games_folder, listing};

#[test]
fn games_reach_the_checked_in_digests() {
    let dir = games_folder();
    let limit = broodling_cli::check_frames();
    let played = listing(&dir, limit, broodling_cli::workers()).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        played.lines().next().is_some(),
        "{} holds no game",
        dir.display()
    );
    let path = dir.join(DIGESTS);
    let checked_in = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{} cannot be read: {e}", path.display()));
    assert!(
        checked_in
            .lines()
            .any(|l| !l.trim().is_empty() && !l.starts_with('#')),
        "{} holds no digests",
        path.display()
    );
    let differences = compare(&checked_in, &played, limit);
    assert!(
        differences.is_empty(),
        "{} game runs part from {DIGESTS} (the window is from the last equal entry to the first \
         differing one):\n{}",
        differences.len(),
        differences.join("\n")
    );
}
