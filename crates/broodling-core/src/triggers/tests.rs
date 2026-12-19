use super::program::{Action, Condition, TriggerBody, TriggerCopy};
use super::trigger_flags as f;
use crate::setup::player_kind;
use crate::testkit;
use proptest::prelude::*;
use std::sync::Arc;

fn melee() -> crate::Game {
    let mut g = testkit::game();
    g.players.kinds[0] = player_kind::HUMAN;
    g.players.kinds[3] = player_kind::HUMAN;
    g.players.all.buildings[0] = 1;
    g.players.all.buildings[3] = 1;
    g.initialize_melee_triggers();
    g
}

fn run(g: &mut crate::Game) {
    g.triggers.execution_timer = 0;
    g.step_triggers();
}

/// A list's (Defeat, Victory) copies' run state.
fn run_states(g: &crate::Game, p: usize) -> [(u32, u8); 2] {
    let l = &g.triggers.lists[p];
    assert_eq!(l.len(), 2, "player {p}'s list");
    [0, 1].map(|i| (l[i].flags, l[i].current_action))
}

const FRESH: (u32, u8) = (0, 0);
const FIRED: (u32, u8) = (f::RUNNING | f::DISABLED, 64);

#[test]
fn melee_lists_copy_melee_trg_in_file_order() {
    let g = melee();
    let fresh = |body| TriggerCopy {
        body,
        ..Default::default()
    };
    assert_eq!(g.triggers.lists[0], vec![fresh(0), fresh(1)]);
    assert!(g.triggers.lists[1].is_empty());
}

#[test]
fn the_timers_follow_the_captured_cycle() {
    let mut g = melee();
    let mut runs = Vec::new();
    for frame in 1..=96u32 {
        let before = g.triggers.execution_timer;
        g.step_triggers();
        if before == 0 {
            runs.push(frame);
        }
    }
    assert_eq!(runs, vec![2, 33, 64, 95]);
    // Frame 96's end: execution 29, tick 15, six seconds.
    assert_eq!(g.triggers.execution_timer, 29);
    assert_eq!(g.triggers.tick_timer, 15);
    assert_eq!(g.triggers.leaderboard_timer, 15);
    assert_eq!(g.triggers.elapsed_seconds, 6);
    // 0 at init, 8 after the first run; nothing else written.
    assert_eq!(g.triggers.current_player, 8);
    assert_eq!(run_states(&g, 0), [FRESH, FRESH]);
    assert_eq!(g.triggers.result_check_timer, 0);
}

#[test]
fn opponents_and_defeat() {
    let mut g = melee();
    assert_eq!(g.opponent_count(0), 1);
    g.players.alliances[0][3] = 2;
    assert_eq!(
        g.opponent_count(0),
        1,
        "one-sided allied victory still counts"
    );
    g.players.alliances[3][0] = 2;
    assert_eq!(g.opponent_count(0), 0);
    let mut g = melee();
    g.players.all.buildings[3] = 0;
    run(&mut g);
    assert_eq!(g.triggers.results, [0, 0, 0, 2, 0, 0, 0, 0]);
    assert_eq!(g.triggers.victory_states, [0, 0, 0, 2, 0, 0, 0, 0]);
    assert_eq!(g.triggers.result_check_timer, 45);
    // The defeated player keeps its list in a replay, its Defeat done.
    assert_eq!(run_states(&g, 3), [FIRED, FRESH]);
}

/// A player leaves (its list freed), and at the next run player 0's Victory fires: flags 9,
/// action 64, states [3, 0, ..], timer 45, and player 0 keeps its list. The run after clears
/// the states and writes nothing else.
#[test]
fn a_leave_then_the_victory() {
    let mut g = melee();
    g.command_leave_game(3, 0);
    assert!(g.triggers.lists[3].is_empty());
    assert_eq!(g.triggers.results[3], 2);
    run(&mut g);
    assert_eq!(g.triggers.victory_states, [3, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(g.triggers.results, [3, 0, 0, 2, 0, 0, 0, 0]);
    assert_eq!(g.triggers.result_check_timer, 45);
    assert_eq!(g.triggers.current_player, 8);
    assert_eq!(run_states(&g, 0), [FRESH, FIRED]);
    run(&mut g);
    assert_eq!(g.triggers.victory_states, [0; 8]);
    assert_eq!(g.triggers.result_check_timer, 45);
    assert_eq!(run_states(&g, 0), [FRESH, FIRED]);
}

/// A preserved trigger is rearmed after its actions; one that ignores Defeat holds its
/// player at 4, and its own Defeat then stops at action 0, running, to resume next run.
#[test]
fn preserve_and_ignore_defeat() {
    let mut g = melee();
    g.players.alliances[0][3] = 2;
    g.players.alliances[3][0] = 2;
    g.triggers.lists[0][1].flags = f::PRESERVE;
    g.triggers.lists[3][0].flags = f::IGNORE_DEFEAT;
    g.players.all.buildings[3] = 0;
    run(&mut g);
    assert_eq!(run_states(&g, 0)[1], (f::PRESERVE, 0));
    assert_eq!(run_states(&g, 3)[0], (f::IGNORE_DEFEAT | f::RUNNING, 0));
    // Player 3's own Victory then overwrites the 4 with 3.
    assert_eq!(g.triggers.victory_states[..4], [5, 0, 0, 5]);
}

/// There Is No Cow Level wins for the local player, whichever slot it is, and the others are
/// defeated; with no local player known the run is inexact.
#[test]
fn the_result_cheats_act_on_the_local_player() {
    let mut g = melee();
    g.play.local_player = Some(3);
    g.players.cheat_flags = crate::cheats::bit::NO_COW_LEVEL;
    run(&mut g);
    assert_eq!(g.triggers.victory_states[..4], [2, 0, 0, 3]);
    assert!(g.inexact().is_none());
    let mut g = melee();
    g.players.cheat_flags = crate::cheats::bit::NO_COW_LEVEL;
    run(&mut g);
    assert!(g.inexact().is_some());
}

/// One record for player 0 with an Always condition and these actions.
fn map_game(actions: &[Action]) -> crate::Game {
    let mut g = testkit::game();
    g.players.kinds[0] = player_kind::HUMAN;
    let mut body = TriggerBody {
        conditions: [Condition::default(); 16],
        actions: [Action::default(); 64],
        flags: 0,
        players: [0; 27],
        current_action: 0,
    };
    body.conditions[0].condition = 22;
    body.actions[..actions.len()].copy_from_slice(actions);
    body.players[0] = 1;
    g.triggers.program = Arc::from(vec![body]);
    g.triggers.lists[0] = vec![TriggerCopy::of(&g.triggers.program, 0)];
    g
}

fn action(action: u8) -> Action {
    Action {
        action,
        ..Default::default()
    }
}

/// A running trigger that ignores Defeat holds its player at 4, which defeats every other
/// active player at 0 with no action setting the result-check timer: only the local player's
/// forced defeat sets it, to 45.
#[test]
fn the_local_players_forced_defeat_sets_the_result_timer() {
    for (local, timer) in [(Some(1), 45), (Some(0), 0), (Some(2), 0)] {
        let mut g = map_game(&[action(47)]);
        g.players.kinds[1] = player_kind::HUMAN;
        g.triggers.lists[0][0].flags = f::IGNORE_DEFEAT;
        g.play.replay = true;
        g.play.local_player = local;
        run(&mut g);
        assert_eq!(g.triggers.victory_states[..2], [4, 2], "local {local:?}");
        assert_eq!(g.triggers.result_check_timer, timer, "local {local:?}");
        assert!(g.inexact().is_none());
    }
    // A replay whose local player is unknown cannot tell, and says so.
    let mut g = map_game(&[action(47)]);
    g.players.kinds[1] = player_kind::HUMAN;
    g.triggers.lists[0][0].flags = f::IGNORE_DEFEAT;
    g.play.replay = true;
    run(&mut g);
    assert!(g.inexact().is_some());
}

/// A Wait stops its trigger and starts the player's wait; the wait's end sets the execution
/// timer to 1, so the trigger resumes on the next frame and passes the Wait.
#[test]
fn a_wait_ends_and_forces_the_next_run() {
    let wait = Action {
        time: 100,
        ..action(4)
    };
    let mut g = map_game(&[wait, action(47)]);
    run(&mut g);
    let t = g.triggers.lists[0][0];
    assert_eq!((t.flags, t.current_action, t.started), (f::RUNNING, 0, 1));
    assert!(g.triggers.wait_active[0]);
    assert_eq!(g.triggers.wait_timers[0], 100);
    // 100 ms is three frames of 42: 58, 16, then done with the timer forced to 1.
    g.step_triggers();
    g.step_triggers();
    assert_eq!(g.triggers.wait_timers[0], 16);
    g.step_triggers();
    assert!(!g.triggers.wait_active[0]);
    assert_eq!(g.triggers.execution_timer, 0);
    g.step_triggers();
    let t = g.triggers.lists[0][0];
    assert_eq!(
        (t.flags, t.current_action, t.started),
        (f::RUNNING | f::DISABLED, 64, 0)
    );
}

const WAIT_FRAME_DELAYS: [u32; 7] = [167, 111, 83, 67, 56, 48, 42];

fn check_wait_time(g: &mut crate::Game, duration: u32, frame_ms: u32, preserved: bool) {
    let t = &mut g.triggers;
    Arc::get_mut(&mut t.program).unwrap()[0].actions[0].time = duration;
    t.lists[0][0] = TriggerCopy::of(&t.program, 0);
    t.lists[0][0].flags = if preserved { f::PRESERVE } else { 0 };
    t.execution_timer = 1;
    t.tick_timer = 15;
    t.leaderboard_timer = 15;
    t.elapsed_seconds = 0;
    t.wait_active = [false; 8];
    t.wait_timers = [0; 8];
    t.switches = [0; 8];
    t.frame_ms = frame_ms;
    run(g);
    assert!(g.triggers.wait_active[0]);
    assert_eq!(g.triggers.wait_timers[0], duration);

    // Time starts accruing on the frame after the action started the wait.
    let frames = duration.div_ceil(frame_ms).max(1);
    for elapsed_frames in 1..=frames {
        g.step_triggers();
        let remaining = duration.saturating_sub(elapsed_frames * frame_ms);
        assert_eq!(g.triggers.wait_timers[0], remaining);
        assert_eq!(g.triggers.wait_active[0], elapsed_frames < frames);
        assert_eq!(g.triggers.switches[1] & (1 << 5), 0);
    }
    assert_eq!(g.triggers.execution_timer, 0);
    g.step_triggers();
    assert_eq!(g.triggers.switches[1] & (1 << 5), 1 << 5);
    let copy = g.triggers.lists[0][0];
    if preserved {
        assert_eq!(
            (copy.flags, copy.current_action, copy.started),
            (f::PRESERVE, 0, 0)
        );
        run(g);
        assert!(g.triggers.wait_active[0]);
        assert_eq!(g.triggers.wait_timers[0], duration);
    } else {
        assert_eq!(
            (copy.flags, copy.current_action, copy.started),
            (f::RUNNING | f::DISABLED, 64, 0)
        );
    }
}

#[test]
fn wait_time_model_resumes_and_rearms() {
    let set = Action {
        param: 37,
        modifier: 4,
        ..action(13)
    };
    let game = std::cell::RefCell::new(map_game(&[action(4), set]));
    for frame_ms in WAIT_FRAME_DELAYS {
        for duration in [0, frame_ms - 1, frame_ms, frame_ms + 1, 2 * frame_ms] {
            for preserved in [false, true] {
                check_wait_time(&mut game.borrow_mut(), duration, frame_ms, preserved);
            }
        }
    }
    proptest!(|(duration in 0u32..4000,
               frame_ms in prop::sample::select(&WAIT_FRAME_DELAYS),
               preserved in any::<bool>())| {
        check_wait_time(&mut game.borrow_mut(), duration, frame_ms, preserved);
    });
}

#[test]
fn switches_and_the_countdown() {
    let set = Action {
        param: 37,
        modifier: 4,
        ..action(13)
    };
    let countdown = Action {
        time: 2,
        modifier: 7,
        ..action(14)
    };
    let mut g = map_game(&[set, countdown]);
    run(&mut g);
    assert_eq!(g.triggers.switches[1], 1 << 5);
    assert_eq!(g.triggers.countdown, 2);
    // The countdown counts game seconds and forces a run when it reaches 0.
    g.triggers.tick_timer = 0;
    g.triggers.execution_timer = 20;
    g.step_triggers();
    assert_eq!(g.triggers.countdown, 1);
    g.triggers.tick_timer = 0;
    g.step_triggers();
    assert_eq!(g.triggers.countdown, 0);
    assert_eq!(g.triggers.execution_timer, 0);
}

#[test]
fn set_resources_sets_the_cumulative_count_too() {
    let set = Action {
        player: 13,
        param: 500,
        unit_id: 2,
        modifier: 7,
        ..action(26)
    };
    let mut g = map_game(&[set]);
    run(&mut g);
    let p = &g.players;
    assert_eq!((p.minerals[0], p.gas[0]), (500, 500));
    assert_eq!((p.cumulative_minerals[0], p.cumulative_gas[0]), (500, 500));
}

/// Set Alliance to allied for all players: each entry of the current player's row but its own
/// becomes 1; the own entry is already 1, so the rest of the row is left as it was.
#[test]
fn set_alliance_writes_the_current_players_row() {
    let ally = Action {
        player: 17,
        unit_id: 1,
        ..action(57)
    };
    let mut g = map_game(&[ally]);
    g.players.kinds[1] = player_kind::HUMAN;
    run(&mut g);
    let a = &g.players.alliances;
    assert_eq!(a[0][..4], [1, 1, 0, 0]);
    assert_eq!(a[0][8..], [1, 1, 1, 1]);
    assert_eq!(a[1][0], 0, "only the current player's row");
}

/// Run AI Script +Vi1 for player 0: the next object step gives player 0 player 1's vision.
#[test]
fn a_vision_script_runs_on_the_next_object_step() {
    let script = Action {
        param: u32::from_le_bytes(*b"+Vi1"),
        ..action(15)
    };
    let mut g = map_game(&[script]);
    run(&mut g);
    assert_eq!(g.scripts.active().count(), 1);
    assert_eq!(g.players.shared_vision[1] & 1, 0);
    g.step_ai_scripts();
    assert_eq!(g.scripts.active().count(), 0);
    assert_eq!(g.players.shared_vision[1] & 1, 1);
}

/// Order names its destination by the whole param, Move Unit by the param's low byte less 1
/// once the whole is non-zero: a destination past location 255 marks the run.
#[test]
fn a_destination_past_the_locations_marks_the_run() {
    for (id, param, marked) in [
        (46, 255, false),
        (46, 256, true),
        (46, 257, true),
        (39, 0, false),
        (39, 255, false),
        (39, 256, true),
        (39, 257, false),
    ] {
        let order = Action {
            location: 1,
            param,
            ..action(id)
        };
        let mut g = map_game(&[order]);
        run(&mut g);
        assert_eq!(g.inexact().is_some(), marked, "action {id}, param {param}");
    }
}

/// The box is clamped on 16 bits and the shift applied to the 32-bit point: a center outside the
/// 16-bit range keeps its high bits.
#[test]
fn the_map_clamp_keeps_a_far_centers_high_bits() {
    let g = testkit::game();
    let (mw, _) = g.map_size_i32();
    let depot = broodling_rules::UnitId(0x6d);
    let [l, _, r, _] = broodling_rules::generated::units::BOUNDS[depot.index()].map(i32::from);
    assert_eq!(g.clamp_box_into_map(depot, 40000, 100).0, 0x10000 + l);
    let x = -40704;
    let high = i32::from((x + r) as i16);
    assert!(high >= mw);
    assert_eq!(g.clamp_box_into_map(depot, x, 100).0, x - 1 + mw - high);
    assert_eq!(g.clamp_box_into_map(depot, -5, 100).0, l);
    assert_eq!(g.clamp_box_into_map(depot, mw + 5, 100).0, mw - 1 - r);
}

/// Outside multiplayer a human's Center View waits with no end; only the replay's local
/// player's would be ended by the viewer, so the start refuses that, whichever slot it is.
#[test]
fn center_view_waits_for_good_outside_multiplayer() {
    let view = Action {
        location: 1,
        ..action(10)
    };
    let mut g = map_game(&[view, action(47)]);
    g.play.local_player = Some(0);
    assert!(g.viewer_wait_refusal().is_some());
    g.play.multiplayer = true;
    assert!(g.viewer_wait_refusal().is_none());
    g.play.multiplayer = false;
    // Unknown, the start cannot tell; the action marks the run when it starts the wait.
    g.play.local_player = None;
    assert!(g.viewer_wait_refusal().is_none());
    g.players.kinds[1] = player_kind::HUMAN;
    g.triggers.lists.swap(0, 1);
    g.play.local_player = Some(1);
    assert!(g.viewer_wait_refusal().is_some());
    g.play.local_player = Some(0);
    assert!(g.viewer_wait_refusal().is_none());
    run(&mut g);
    assert!(g.inexact().is_none());
    let t = g.triggers.lists[1][0];
    assert_eq!((t.flags, t.current_action, t.started), (f::RUNNING, 0, 1));
    assert!(g.triggers.wait_active[1]);
    assert_eq!(g.triggers.wait_timers[1], super::ENDLESS_WAIT);
    for _ in 0..100 {
        g.step_triggers();
    }
    assert!(g.triggers.wait_active[1]);
    assert_eq!(g.triggers.lists[1][0].current_action, 0);
}

/// A human's endless wait marks the run when that human is the replay's local player, or may
/// be because the local player is unknown.
#[test]
fn a_viewer_wait_marks_the_local_player_only() {
    let view = Action {
        location: 1,
        ..action(10)
    };
    for (local, marked) in [(Some(0), true), (Some(1), false), (None, true)] {
        let mut g = map_game(&[view, action(47)]);
        g.play.local_player = local;
        run(&mut g);
        assert!(g.triggers.wait_active[0]);
        assert_eq!(g.inexact().is_some(), marked, "local {local:?}");
    }
}

/// Unit 228 (None): the values the engine gives (scenario `trig-none`): kills are the player's
/// Marine deaths, deaths 0x01010101 with every tech available, the completed count every Marine.
#[test]
fn none_counts() {
    let mut g = map_game(&[]);
    g.players.scores.deaths[0][1] = 3;
    g.players.tech_available[1][4] = 0;
    assert_eq!(g.trigger_kills(1, 228), 3);
    assert_eq!(g.trigger_deaths(0, 228), 0x0101_0101);
    assert_eq!(g.trigger_deaths(7, 228), 0x0101_0100);
    g.triggers.all_units_cache[0][2] = 2;
    g.triggers.completed_units_cache[0][2] = 1;
    assert_eq!(g.trigger_unit_count(2, 228, true), 2);
}

/// Command of None "at most" has no value in the engine: the start marks a run whose lists
/// hold it.
#[test]
fn command_of_none_at_most_marks_the_start() {
    let mut g = map_game(&[]);
    let mut program = g.triggers.program.to_vec();
    program[0].conditions[0] = Condition {
        condition: 2,
        comparison: 0,
        unit_id: 228,
        ..Default::default()
    };
    g.distribute_triggers(Arc::from(program.clone()));
    assert!(g.inexact().is_none(), "at least reads the completed count");
    g.players.kinds[0] = 0;
    program[0].conditions[0].comparison = 1;
    g.distribute_triggers(Arc::from(program.clone()));
    assert!(g.inexact().is_none(), "no list holds it");
    g.players.kinds[0] = player_kind::HUMAN;
    g.distribute_triggers(Arc::from(program));
    assert!(g.inexact().is_some());
}
