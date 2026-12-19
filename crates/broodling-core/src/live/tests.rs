//! The live driver's own rules, on a small hand-built game: the turn timer, the pre-loop step,
//! pause, the replay recorder, departures, ShieldBattery's filter, the sync ring and snapshots.

use super::*;
use crate::limits::PoolLimits;
use crate::setup::{Dispatch, GameTemplate, LogicVersion, MapSetup, PlayerSetup, race};

mod recording;

/// `n` human players with storm ids 0 to n - 1 on an empty 64 by 64 map.
fn setup(n: usize) -> GameSetup {
    let mut players = [PlayerSetup::default(); 12];
    for (i, p) in players.iter_mut().take(n).enumerate() {
        *p = PlayerSetup {
            kind: player_kind::HUMAN,
            race: race::TERRAN,
            force: 0,
            storm_id: i as u8,
        };
    }
    GameSetup {
        seed: 7,
        limits: PoolLimits::EXTENDED,
        source: GameSource::Live,
        template: GameTemplate::melee(2, 0),
        players,
        map: MapSetup {
            width: 64,
            height: 64,
            tileset: 0,
            tiles: vec![0; 64 * 64],
            ..MapSetup::default()
        },
        multiplayer: true,
        shared_control: None,
        dispatch: Dispatch::Stock,
        logic: LogicVersion::default(),
        rules_overrides: None,
        ums: None,
        client: crate::ruleset::ClientBuild::Bits64,
    }
}

fn live(timing: TurnTiming, netcode: Netcode) -> LiveGame {
    LiveGame::start(&setup(2), timing, netcode).expect("the game starts")
}

fn sb() -> LiveGame {
    live(TurnTiming::SHIELDBATTERY, Netcode::Rollback)
}

fn turn(slot: u8, commands: &[u8]) -> Turn<'_> {
    Turn { slot, commands }
}

/// `records`, then the open record: the replay's command section so far.
fn section(records: &[u8], g: &LiveGame) -> Vec<u8> {
    let mut out = records.to_vec();
    if let Some((f, c)) = g.replay_open_record() {
        out.extend_from_slice(&f.to_le_bytes());
        out.push(c.len() as u8);
        out.extend_from_slice(c);
    }
    out
}

#[test]
fn a_single_player_setup_is_refused() {
    let mut s = setup(2);
    s.multiplayer = false;
    let r = LiveGame::start(&s, TurnTiming::SHIELDBATTERY, Netcode::Rollback);
    assert_eq!(r.err(), Some(LiveStartError::NotLive));
}

#[test]
fn the_turn_timer_carries_the_fraction_of_a_frame() {
    // Turn rate 20 at Fastest: 1190 per turn, about 1.19 frames.
    let mut g = live(
        TurnTiming {
            turn_duration: 1190,
        },
        Netcode::Rollback,
    );
    let frames: Vec<u32> = (0..6).map(|_| g.step_turn(&[], &[]).frames).collect();
    assert_eq!(frames, [2, 1, 1, 1, 1, 2]);
    let rest: u32 = (0..94).map(|_| g.step_turn(&[], &[]).frames).sum();
    assert_eq!(8 + rest, 119);
}

#[test]
fn the_lockstep_prelude_takes_a_turn_and_steps_no_frame() {
    let mut g = live(TurnTiming::SHIELDBATTERY, Netcode::Lockstep);
    assert_eq!(g.turn_count(), 0);
    assert_eq!(g.step_turn(&[], &[]).frames, 0);
    assert_eq!((g.turn_count(), g.game().frame), (1, 0));
    assert_eq!(g.step_turn(&[], &[]).frames, 1);
    assert_eq!((g.turn_count(), g.game().frame), (2, 1));
    // Rollback's prelude ran at start: turn n runs while the frame counter reads n.
    let g = sb();
    assert_eq!((g.turn_count(), g.game().frame), (1, 0));
}

#[test]
fn a_pause_stops_frames_not_turns_and_anyone_resumes() {
    let mut g = sb();
    let r = g.step_turn(&[], &[turn(0, &[0x10])]);
    assert!(r.paused);
    assert_eq!(r.frames, 0);
    assert_eq!(g.game().live.pauses_remaining[0], 2);
    let (frame, turns) = (g.game().frame, g.turn_count());
    assert_eq!(g.step_turn(&[], &[]).frames, 0);
    assert_eq!((g.game().frame, g.turn_count()), (frame, turns + 1));
    // A pause while paused is refused and costs nothing.
    g.step_turn(&[], &[turn(1, &[0x10])]);
    assert_eq!(g.game().live.pauses_remaining[1], 3);
    let r = g.step_turn(&[], &[turn(1, &[0x11])]);
    assert!(!r.paused);
    assert_eq!(r.frames, 1);
}

#[test]
fn a_player_with_no_pause_left_cannot_pause() {
    let mut g = sb();
    g.game.live.pauses_remaining[0] = 0;
    assert!(!g.step_turn(&[], &[turn(0, &[0x10])]).paused);
    // Nor can a slot that is not a human player's (here an empty one, storm id 2).
    let mut s = setup(3);
    s.players[2].kind = player_kind::OPEN;
    let mut g = LiveGame::start(&s, TurnTiming::SHIELDBATTERY, Netcode::Rollback).unwrap();
    assert!(!g.step_turn(&[], &[turn(2, &[0x10])]).paused);
}

#[test]
fn the_recorder_writes_commands_by_frame_and_storm_id() {
    let mut g = sb();
    let mut records = Vec::new();
    // Frame 0: storm 1 before storm 0, whatever the order given. Keep-alive and sync run but are
    // never written; a Leave Game command is written though it does nothing live.
    g.step_turn(
        &[],
        &[
            turn(0, &[0x05, 0x1a, 0x00]),
            turn(1, &[0x37, 1, 2, 3, 4, 5, 6, 0x57, 0x03]),
        ],
    );
    records.extend_from_slice(g.replay_records());
    // Frame 1: nothing. Frame 2: one command.
    g.step_turn(&[], &[]);
    records.extend_from_slice(g.replay_records());
    g.step_turn(&[], &[turn(0, &[0x2b, 0x01])]);
    records.extend_from_slice(g.replay_records());
    let want = [
        0, 0, 0, 0, 6, 1, 0x57, 3, 0, 0x1a, 0, // frame 0
        2, 0, 0, 0, 3, 0, 0x2b, 1, // frame 2
    ];
    assert_eq!(section(&records, &g), want);
    assert!(!g.has_left(1));
}

#[test]
fn a_record_splits_before_it_would_reach_255_bytes() {
    // Four turns of 26 two-byte stops, each written as three bytes: 312 in one frame. The
    // command that would take the content to 255 opens a second record of the same frame.
    let turn_bytes: Vec<u8> = [0x1a, 0x00].repeat(26);
    let turns: Vec<Turn<'_>> = (0..4).map(|s| turn(s, &turn_bytes)).collect();
    let mut g = LiveGame::start(&setup(4), TurnTiming::SHIELDBATTERY, Netcode::Rollback)
        .expect("the game starts");
    g.step_turn(&[], &turns);
    let out = section(g.replay_records(), &g);
    assert_eq!(&out[..5], &[0, 0, 0, 0, 252]);
    assert_eq!(&out[257..262], &[0, 0, 0, 0, 60]);
    assert_eq!(out.len(), 257 + 5 + 60);
}

#[test]
fn a_drop_records_its_reason_and_writes_result_1() {
    let mut g = sb();
    let leave = Leave {
        slot: 1,
        reason: DROPPED,
    };
    let r = g.step_turn(&[leave], &[turn(0, &[0x1a, 0x00])]);
    assert_eq!(r.frames, 1);
    assert!(g.has_left(1));
    assert_eq!(g.game().triggers.results[1], 1);
    assert_eq!(g.game().live.active_net_players, 1);
    assert_eq!(
        section(g.replay_records(), &g),
        [0, 0, 0, 0, 6, 1, 0x57, 6, 0, 0x1a, 0]
    );
    let mut g = sb();
    g.step_turn(&[Leave { slot: 0, reason: 3 }], &[]);
    assert_eq!(g.game().triggers.results[0], 2);
}

#[test]
fn shieldbatterys_filter_drops_bad_commands_and_the_unparsed_tail() {
    // A right click on tag 0x0FFF (index 4095, past a 3400-slot pool), a hotkey on group 18, a
    // stop, then bytes no command starts with: the stop alone runs and is written.
    let bytes = [
        0x14, 0, 0, 0, 0, 0xff, 0x0f, 0xe4, 0, 0, //
        0x13, 0, 18, //
        0x1a, 0, //
        0x16, 0x99,
    ];
    let mut g = sb();
    g.step_turn(&[], &[turn(0, &bytes)]);
    assert_eq!(section(g.replay_records(), &g), [0, 0, 0, 0, 3, 0, 0x1a, 0]);
    // With nothing dropped the game walks the turn as sent, up to an id with no handler.
    let mut g = sb();
    g.step_turn(&[], &[turn(0, &[0x1a, 0, 0x24, 0x2b, 0])]);
    assert_eq!(section(g.replay_records(), &g), [0, 0, 0, 0, 3, 0, 0x1a, 0]);
}

#[test]
fn a_restored_snapshot_steps_as_before() {
    let mut g = sb();
    let mut snap = g.snapshot_buffer();
    g.step_turn(&[], &[turn(0, &[0x10])]);
    g.snapshot(&mut snap);
    let cmd = |t: u8| if t == 3 { vec![0x11] } else { vec![0x1a, 0] };
    let mut first = Vec::new();
    for t in 0..10u8 {
        g.step_turn(&[], &[turn(t % 2, &cmd(t))]);
        first.push((
            g.game().digest(),
            g.state_hash(),
            g.sync_check(),
            g.turn_count(),
        ));
    }
    g.restore(&snap);
    assert_eq!(snap.game().frame, g.game().frame);
    for (t, want) in (0..10u8).zip(&first) {
        g.step_turn(&[], &[turn(t % 2, &cmd(t))]);
        let got = (
            g.game().digest(),
            g.state_hash(),
            g.sync_check(),
            g.turn_count(),
        );
        assert_eq!(&got, want);
    }
}

#[test]
fn the_sync_ring_advances_its_slot_and_kind_each_step() {
    let mut g = live(TurnTiming::SHIELDBATTERY, Netcode::Lockstep);
    // The record at start: slot 1, kind 2.
    assert_eq!((g.sync_check().slot, g.sync_check().kind), (1, 2));
    let seen: Vec<(u8, u8)> = (0..16)
        .map(|_| {
            g.step_turn(&[], &[]);
            (g.sync_check().slot, g.sync_check().kind)
        })
        .collect();
    assert_eq!(&seen[..2], &[(2, 1), (3, 2)]);
    assert_eq!(&seen[13..15], &[(15, 2), (0, 1)]);
    let s = g.sync_check();
    assert_eq!(s.command_bytes()[1], s.kind | s.slot << 4);
}
