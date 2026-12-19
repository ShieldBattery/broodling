//! End-to-end tests of the BWAPI adapter using in-process bots over checked-in maps.

use std::path::PathBuf;

use broodling_bwapi::commands::kind as ucmd;
use broodling_bwapi::wire::{Command, GameData, UnitCommand, event_kind, game_command_kind};
use broodling_bwapi::{EndReason, InProcessBot, LoadedMap, LobbyPlayer, run_in_process_match};
use broodling_core::Game;
use broodling_lobby::{GameType, RaceChoice};

fn fighting_spirit_map() -> LoadedMap {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/games/pvp-fighting-spirit-b13515.rep");
    LoadedMap::load(&path).expect("load map from checked-in Fighting Spirit replay")
}

/// A minimal BWAPI bot that sends its starting workers to mine nearby minerals, trains one worker,
/// and optionally calls `leaveGame()` at a target frame.
struct MiningBot {
    leave_at: Option<i32>,
    saw_match_start: bool,
    saw_match_end: bool,
    won: Option<bool>,
    initial_minerals_seen: usize,
    trained: bool,
    sent_gather: bool,
}

impl MiningBot {
    fn new(leave_at: Option<i32>) -> Self {
        Self {
            leave_at,
            saw_match_start: false,
            saw_match_end: false,
            won: None,
            initial_minerals_seen: 0,
            trained: false,
            sent_gather: false,
        }
    }
}

impl InProcessBot for MiningBot {
    fn on_snapshot(&mut self, data: &mut GameData) {
        for i in 0..data.event_count as usize {
            let ev = data.events[i];
            if ev.kind == event_kind::MATCH_START {
                self.saw_match_start = true;
                // Count normalized Resource_Mineral_Field (176) units exposed on frame 0.
                self.initial_minerals_seen = (0..data.initial_unit_count as usize)
                    .filter(|&u| data.units[u].exists != 0 && data.units[u].kind == 176)
                    .count();
            } else if ev.kind == event_kind::MATCH_END {
                self.saw_match_end = true;
                self.won = Some(ev.value1 != 0);
            }
        }
        if self.saw_match_end {
            return;
        }

        let me = data.self_;
        if let Some(frame) = self.leave_at
            && data.frame_count >= frame
        {
            data.commands[0] = Command {
                kind: game_command_kind::LEAVE_GAME,
                value1: 0,
                value2: 0,
            };
            data.command_count = 1;
            return;
        }

        // Send all idle workers to the nearest visible mineral patch on frame 0.
        if !self.sent_gather && data.frame_count == 0 {
            let mut minerals: Vec<(i32, i32, i32)> = Vec::new();
            let mut workers: Vec<(i32, i32, i32)> = Vec::new();
            for unit in &data.units[..data.initial_unit_count as usize] {
                if unit.exists == 0 {
                    continue;
                }
                if unit.kind == 176 {
                    minerals.push((unit.id, unit.position_x, unit.position_y));
                } else if unit.player == me && matches!(unit.kind, 7 | 41 | 64) {
                    workers.push((unit.id, unit.position_x, unit.position_y));
                }
            }
            for (wid, wx, wy) in workers {
                if let Some(&(mid, _, _)) = minerals
                    .iter()
                    .min_by_key(|&&(_, mx, my)| (mx - wx).pow(2) + (my - wy).pow(2))
                {
                    let n = data.unit_command_count as usize;
                    data.unit_commands[n] = UnitCommand {
                        kind: ucmd::GATHER,
                        unit_index: wid,
                        target_index: mid,
                        x: 0,
                        y: 0,
                        extra: 0,
                    };
                    data.unit_command_count += 1;
                }
            }
            self.sent_gather = true;
        }

        // Train one SCV / Probe once we have 50 minerals.
        if !self.trained && data.players[me as usize].minerals >= 50 {
            for unit in &data.units[..data.initial_unit_count as usize] {
                if unit.exists != 0 && unit.player == me && matches!(unit.kind, 106 | 154) {
                    let worker_type = if unit.kind == 106 { 7 } else { 64 };
                    let n = data.unit_command_count as usize;
                    data.unit_commands[n] = UnitCommand {
                        kind: ucmd::TRAIN,
                        unit_index: unit.id,
                        target_index: -1,
                        x: 0,
                        y: 0,
                        extra: worker_type,
                    };
                    data.unit_command_count += 1;
                    self.trained = true;
                    break;
                }
            }
        }
    }
}

#[test]
fn two_bwapi_bots_mine_train_resolve_victory_and_record_exact_replay() {
    let map = fighting_spirit_map();
    let bot0 = Box::new(MiningBot::new(None));
    let bot1 = Box::new(MiningBot::new(Some(600)));

    let outcome = run_in_process_match(
        &map,
        vec![
            (
                LobbyPlayer {
                    name: "TerranBot".to_owned(),
                    race: RaceChoice::Terran,
                    force: 0,
                    is_computer: false,
                },
                Some(bot0),
            ),
            (
                LobbyPlayer {
                    name: "ProtossBot".to_owned(),
                    race: RaceChoice::Protoss,
                    force: 0,
                    is_computer: false,
                },
                Some(bot1),
            ),
        ],
        GameType::Melee,
        12345,
        2,
        1_200,
    )
    .expect("in-process match runs");

    assert_eq!(outcome.reason, EndReason::Victory);
    assert!(outcome.frames >= 600 && outcome.frames < 700);
    assert_eq!(outcome.players.len(), 2);

    let winner = outcome
        .players
        .iter()
        .find(|p| p.name == "TerranBot")
        .unwrap();
    let loser = outcome
        .players
        .iter()
        .find(|p| p.name == "ProtossBot")
        .unwrap();
    assert_eq!(
        winner.result, 3,
        "TerranBot should win after ProtossBot leaves"
    );
    assert_eq!(
        loser.result, 2,
        "ProtossBot should be defeated after leaving"
    );
    assert!(winner.accepted_commands >= 5, "mined and trained");
    assert_eq!(winner.rejected_commands, 0);
    // Both bots gathered well over starting 50 minerals (even after spending 50 on a 5th worker).
    assert!(
        winner.gathered_minerals > 100,
        "winner gathered minerals: {}",
        winner.gathered_minerals
    );

    // Replay round-trip: verify strict SC:R container checksums and exact simulation replay.
    let replay_bytes = outcome.replay_bytes.expect("replay bytes recorded");
    broodling_scenario::container::StoredReplay::read(&replay_bytes)
        .expect("saved replay passes strict SC:R block checksum validation");
    let mut loaded =
        broodling_load::game_setup_from_replay(&replay_bytes).expect("saved replay loads cleanly");
    let batches = loaded
        .commands(loaded.setup.dispatch)
        .expect("saved replay commands decode cleanly");
    let mut game = Game::start(&loaded.setup).expect("saved replay starts in core");
    game.run_early_steps();
    let mut batch_idx = 0;
    for _ in 0..outcome.frames {
        let cmds = if batch_idx < batches.len() && batches[batch_idx].frame == game.frame {
            let c = batches[batch_idx].commands.as_slice();
            batch_idx += 1;
            c
        } else {
            &[]
        };
        game.step_frame(cmds);
    }
    assert_eq!(game.triggers.results[usize::from(winner.game_slot)], 3);
    assert_eq!(
        game.players.minerals[usize::from(winner.game_slot)],
        winner.minerals
    );
}

#[test]
fn bot_plays_against_builtin_computer_ai() {
    let map = fighting_spirit_map();
    let outcome = run_in_process_match(
        &map,
        vec![
            (
                LobbyPlayer {
                    name: "ProtossBot".to_owned(),
                    race: RaceChoice::Protoss,
                    force: 0,
                    is_computer: false,
                },
                Some(Box::new(MiningBot::new(None))),
            ),
            (
                LobbyPlayer {
                    name: "Computer".to_owned(),
                    race: RaceChoice::Zerg,
                    force: 0,
                    is_computer: true,
                },
                None,
            ),
        ],
        GameType::Melee,
        99,
        2,
        400,
    )
    .expect("bot vs computer match runs");

    assert_eq!(outcome.frames, 400);
    let bot = outcome
        .players
        .iter()
        .find(|p| p.name == "ProtossBot")
        .unwrap();
    let comp = outcome.players.iter().find(|p| p.is_computer).unwrap();
    assert!(
        bot.gathered_minerals > 50,
        "bot gathered: {}",
        bot.gathered_minerals
    );
    assert!(
        comp.gathered_minerals > 50,
        "built-in computer gathered: {}",
        comp.gathered_minerals
    );
}

/// Submits 599 Stop commands followed by a Move command at index 599 in one frame to verify that
/// batches larger than 256/512 are consumed in full rather than truncated.
struct LargeBatchBot {
    actor_id: Option<i32>,
    start_pos: (i32, i32),
    moved: bool,
    saw_initial_gathered: i32,
}

impl InProcessBot for LargeBatchBot {
    fn on_snapshot(&mut self, data: &mut GameData) {
        if data.is_in_game == 0 {
            return;
        }
        let me = data.self_;
        if self.actor_id.is_none() && data.frame_count == 0 {
            self.saw_initial_gathered = data.players[me as usize].gathered_minerals;
            for unit in &data.units[..data.initial_unit_count as usize] {
                if unit.exists != 0 && unit.player == me && unit.kind == 41 {
                    // Non-building units must report TechTypes::None (44) / UpgradeTypes::None (61).
                    assert_eq!(unit.tech, 44);
                    assert_eq!(unit.upgrade, 61);
                    self.actor_id = Some(unit.id);
                    self.start_pos = (unit.position_x, unit.position_y);
                    data.unit_commands[..599].fill(UnitCommand {
                        kind: ucmd::STOP,
                        unit_index: unit.id,
                        target_index: -1,
                        x: 0,
                        y: 0,
                        extra: 0,
                    });
                    let dest_x = (unit.position_x + 96).clamp(0, data.map_width * 32 - 1);
                    let dest_y = (unit.position_y + 96).clamp(0, data.map_height * 32 - 1);
                    data.unit_commands[599] = UnitCommand {
                        kind: ucmd::MOVE,
                        unit_index: unit.id,
                        target_index: -1,
                        x: dest_x,
                        y: dest_y,
                        extra: 0,
                    };
                    data.unit_command_count = 600;
                    break;
                }
            }
        } else if let Some(id) = self.actor_id
            && data.frame_count >= 60
        {
            let u = &data.units[id as usize];
            if (u.position_x, u.position_y) != self.start_pos {
                self.moved = true;
            }
        }
    }
}

#[test]
fn large_command_batch_executes_commands_beyond_512() {
    let map = fighting_spirit_map();
    let moved = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let saw_gathered = std::sync::Arc::new(std::sync::atomic::AtomicI32::new(0));

    struct RecordingBot {
        inner: LargeBatchBot,
        moved: std::sync::Arc<std::sync::atomic::AtomicBool>,
        saw_gathered: std::sync::Arc<std::sync::atomic::AtomicI32>,
    }
    impl InProcessBot for RecordingBot {
        fn on_snapshot(&mut self, data: &mut GameData) {
            self.inner.on_snapshot(data);
            if self.inner.moved {
                self.moved.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            if self.inner.saw_initial_gathered > 0 {
                self.saw_gathered.store(
                    self.inner.saw_initial_gathered,
                    std::sync::atomic::Ordering::Relaxed,
                );
            }
        }
    }

    let bot0 = Box::new(RecordingBot {
        inner: LargeBatchBot {
            actor_id: None,
            start_pos: (0, 0),
            moved: false,
            saw_initial_gathered: 0,
        },
        moved: std::sync::Arc::clone(&moved),
        saw_gathered: std::sync::Arc::clone(&saw_gathered),
    });
    let bot1 = Box::new(MiningBot::new(None));

    let outcome = run_in_process_match(
        &map,
        vec![
            (
                LobbyPlayer {
                    name: "BatchBot".to_owned(),
                    race: RaceChoice::Zerg,
                    force: 0,
                    is_computer: false,
                },
                Some(bot0),
            ),
            (
                LobbyPlayer {
                    name: "Opponent".to_owned(),
                    race: RaceChoice::Terran,
                    force: 0,
                    is_computer: false,
                },
                Some(bot1),
            ),
        ],
        GameType::Melee,
        7,
        2,
        120,
    )
    .expect("large batch match runs");

    let batch_player = outcome
        .players
        .iter()
        .find(|p| p.name == "BatchBot")
        .unwrap();
    assert_eq!(batch_player.accepted_commands, 600);
    assert_eq!(batch_player.rejected_commands, 0);
    assert_eq!(batch_player.largest_command_batch, 600);
    assert!(
        moved.load(std::sync::atomic::Ordering::Relaxed),
        "Move command at index 599 must execute"
    );
    assert_eq!(
        saw_gathered.load(std::sync::atomic::Ordering::Relaxed),
        50,
        "starting gathered_minerals should be exported on frame 0"
    );
}

#[test]
fn three_player_leave_delivers_match_end_once_and_continues() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    let map = fighting_spirit_map();
    let leave_end_events = Arc::new(AtomicU32::new(0));
    let frames_after_leave = Arc::new(AtomicU32::new(0));

    struct EarlyLeaver {
        left_sent: bool,
        end_events: Arc<AtomicU32>,
        after_leave: Arc<AtomicU32>,
    }

    impl InProcessBot for EarlyLeaver {
        fn on_snapshot(&mut self, data: &mut GameData) {
            for ev in &data.events[..data.event_count as usize] {
                if ev.kind == broodling_bwapi::wire::event_kind::MATCH_END {
                    self.end_events.fetch_add(1, Ordering::Relaxed);
                }
            }
            if self.left_sent {
                if !data.events[..data.event_count as usize]
                    .iter()
                    .any(|e| e.kind == broodling_bwapi::wire::event_kind::MATCH_END)
                {
                    self.after_leave.fetch_add(1, Ordering::Relaxed);
                }
                return;
            }
            if data.is_in_game != 0 && data.frame_count >= 20 {
                data.commands[0] = Command {
                    kind: game_command_kind::LEAVE_GAME,
                    value1: 0,
                    value2: 0,
                };
                data.command_count = 1;
                self.left_sent = true;
            }
        }
    }

    let outcome = run_in_process_match(
        &map,
        vec![
            (
                LobbyPlayer {
                    name: "Leaver".to_owned(),
                    race: RaceChoice::Zerg,
                    force: 0,
                    is_computer: false,
                },
                Some(Box::new(EarlyLeaver {
                    left_sent: false,
                    end_events: Arc::clone(&leave_end_events),
                    after_leave: Arc::clone(&frames_after_leave),
                })),
            ),
            (
                LobbyPlayer {
                    name: "BotB".to_owned(),
                    race: RaceChoice::Terran,
                    force: 0,
                    is_computer: false,
                },
                Some(Box::new(MiningBot::new(None))),
            ),
            (
                LobbyPlayer {
                    name: "BotC".to_owned(),
                    race: RaceChoice::Protoss,
                    force: 0,
                    is_computer: false,
                },
                Some(Box::new(MiningBot::new(None))),
            ),
        ],
        GameType::FreeForAll,
        13,
        2,
        100,
    )
    .expect("3-player FFA match runs");

    assert_eq!(outcome.frames, 100);
    assert_eq!(leave_end_events.load(Ordering::Relaxed), 1);
    assert_eq!(
        frames_after_leave.load(Ordering::Relaxed),
        0,
        "leaving bot must not receive further MatchFrames after MatchEnd"
    );
}

#[test]
fn bot_leaving_against_computer_ai_resolves_victory_without_inexact() {
    let map = fighting_spirit_map();
    let outcome = run_in_process_match(
        &map,
        vec![
            (
                LobbyPlayer {
                    name: "LeavingBot".to_owned(),
                    race: RaceChoice::Terran,
                    force: 0,
                    is_computer: false,
                },
                Some(Box::new(MiningBot::new(Some(30)))),
            ),
            (
                LobbyPlayer {
                    name: "Computer".to_owned(),
                    race: RaceChoice::Zerg,
                    force: 0,
                    is_computer: true,
                },
                None,
            ),
        ],
        GameType::Melee,
        55,
        2,
        200,
    )
    .expect("bot leaving vs computer runs");

    assert_eq!(outcome.reason, EndReason::Victory);
    assert!(
        outcome.frames < 100,
        "match ended at frame {}",
        outcome.frames
    );
    let bot = outcome
        .players
        .iter()
        .find(|p| p.name == "LeavingBot")
        .unwrap();
    let comp = outcome.players.iter().find(|p| p.is_computer).unwrap();
    assert_eq!(bot.result, 2, "voluntary leave marks defeat");
    assert_eq!(comp.result, 3, "computer wins when bot leaves");
}
