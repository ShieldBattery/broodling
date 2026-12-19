//! Simulation engine wrapper (`LiveGame` vs `Game` with computer AI), latency buffer, and match
//! outcome summary builders for [`super`].

use std::collections::VecDeque;
use std::time::Instant;

use broodling_core::Game;
use broodling_core::command::{PlayerCommand, command_length, decode_command};
use broodling_core::live::{Leave, LiveGame, Netcode, Turn, TurnTiming};
use broodling_core::scores::row;
use broodling_core::setup::{PlayerSetup, player_kind};
use broodling_lobby::GameType;

use super::{EndReason, InProcessBot, MatchOutcome, PlayerSummary};
use crate::map::{LoadedMap, LobbyPlayer, ResolvedMatch, resolve_match};
use crate::replay::write_match_replay;
use crate::snapshot::PlayerView;
use crate::wire::GameData;

/// Unifies `LiveGame` (bot-only multiplayer with replay recording) and plain `Game` (used when
/// built-in Brood War computer AI players are present).
pub(super) enum SimEngine {
    Live {
        live: Box<LiveGame>,
        recorded_commands: Vec<u8>,
    },
    WithComputer {
        game: Box<Game>,
        left: [bool; 8],
    },
}

impl SimEngine {
    pub(super) fn start(resolved: &ResolvedMatch, map: &LoadedMap) -> Result<Self, String> {
        let terrain = map.terrain.clone();
        if resolved.has_computers {
            let mut game = Game::start_on(&resolved.setup, |_| Ok(terrain))
                .map_err(|e| format!("game start: {e}"))?;
            game.run_early_steps();
            Ok(Self::WithComputer {
                game: Box::new(game),
                left: [false; 8],
            })
        } else {
            let live = LiveGame::start_on(
                &resolved.setup,
                TurnTiming::SHIELDBATTERY,
                Netcode::Rollback,
                |_| Ok(terrain),
            )
            .map_err(|e| format!("live game start: {e}"))?;
            Ok(Self::Live {
                live: Box::new(live),
                recorded_commands: Vec::new(),
            })
        }
    }

    pub(super) fn game(&self) -> &Game {
        match self {
            Self::Live { live, .. } => live.game(),
            Self::WithComputer { game, .. } => game,
        }
    }

    pub(super) fn paused(&self) -> bool {
        match self {
            Self::Live { live, .. } => live.paused(),
            Self::WithComputer { .. } => false,
        }
    }

    pub(super) fn inexact(&self) -> Option<String> {
        self.game().inexact().map(|ev| format!("{ev:?}"))
    }

    pub(super) fn has_left_array(&self) -> [bool; 8] {
        match self {
            Self::Live { live, .. } => std::array::from_fn(|p| live.has_left(p as u8)),
            Self::WithComputer { left, .. } => *left,
        }
    }

    pub(super) fn step_turn(&mut self, leaves: &[Leave], turns: &[Turn<'_>]) {
        match self {
            Self::Live {
                live,
                recorded_commands,
            } => {
                live.step_turn(leaves, turns);
                recorded_commands.extend_from_slice(live.replay_records());
            }
            Self::WithComputer { game, left } => {
                for l in leaves {
                    if usize::from(l.slot) < 8 && !left[usize::from(l.slot)] {
                        left[usize::from(l.slot)] = true;
                        game.depart_player(l.slot, l.reason);
                    }
                }
                let mut cmds: Vec<PlayerCommand> = Vec::new();
                // Run descending by slot id, matching SC:R's live turn order.
                let mut ordered: Vec<Turn<'_>> = turns.to_vec();
                ordered.sort_by_key(|t| std::cmp::Reverse(t.slot));
                for turn in ordered {
                    decode_turn_bytes(turn.slot, turn.commands, &mut cmds);
                }
                game.step_frame(&cmds);
            }
        }
    }

    pub(super) fn finish_replay_commands(&self) -> Option<Vec<u8>> {
        match self {
            Self::Live {
                live,
                recorded_commands,
            } => {
                let mut out = recorded_commands.clone();
                if let Some((frame, open)) = live.replay_open_record()
                    && !open.is_empty()
                {
                    out.extend_from_slice(&frame.to_le_bytes());
                    out.push(open.len() as u8);
                    out.extend_from_slice(open);
                }
                Some(out)
            }
            Self::WithComputer { .. } => None,
        }
    }
}

fn decode_turn_bytes(player: u8, bytes: &[u8], out: &mut Vec<PlayerCommand>) {
    let mut at = 0;
    while at < bytes.len() {
        let id = bytes[at];
        let count = bytes.get(at + 1).copied();
        let Some(len) = command_length(id, count) else {
            break;
        };
        if at + len > bytes.len() {
            break;
        }
        out.push(PlayerCommand {
            player,
            command: decode_command(&bytes[at..at + len]),
        });
        at += len;
    }
}

/// Maximum SC:R wire command bytes emitted per player turn, matching SC:R's 512-byte frame
/// command budget and keeping `LiveGame`'s preallocated replay recorder free of reallocations.
const MAX_TURN_BYTES: usize = 512;

/// Maximum buffered command bytes retained across turns when a bot exceeds [`MAX_TURN_BYTES`]
/// repeatedly. Excess commands past this cap are dropped and counted under `turn_budget_exceeded`.
const MAX_OVERFLOW_BYTES: usize = 16 * 1024;

/// Upper bound on simulated latency frames to prevent unbounded queue preallocation.
pub(super) const MAX_LATENCY_FRAMES: u32 = 60;

/// Per-bot latency ring buffer delaying submitted command bytes by `latency_frames - 1` steps
/// and carrying excess bytes past [`MAX_TURN_BYTES`] to subsequent turns at command boundaries.
pub(super) struct LatencyQueue {
    delay: usize,
    queue: VecDeque<Vec<u8>>,
    overflow: Vec<u8>,
}

impl LatencyQueue {
    pub(super) fn new(latency_frames: u32) -> Self {
        let delay = latency_frames
            .clamp(1, MAX_LATENCY_FRAMES)
            .saturating_sub(1) as usize;
        let mut queue = VecDeque::with_capacity(delay + 1);
        for _ in 0..delay {
            queue.push_back(Vec::new());
        }
        Self {
            delay,
            queue,
            overflow: Vec::new(),
        }
    }

    /// Pushes one frame's command bytes and returns `(due_turn_bytes, dropped_commands)`.
    pub(super) fn push_and_pop(&mut self, commands: Vec<u8>) -> (Vec<u8>, u64) {
        let due = if self.delay == 0 {
            commands
        } else {
            self.queue.push_back(commands);
            self.queue.pop_front().unwrap_or_default()
        };
        if self.overflow.is_empty() && due.len() <= MAX_TURN_BYTES {
            return (due, 0);
        }
        self.overflow.extend_from_slice(&due);
        let mut dropped = 0u64;
        if self.overflow.len() > MAX_OVERFLOW_BYTES {
            let keep = split_turn_boundary(&self.overflow, MAX_OVERFLOW_BYTES);
            dropped = count_wire_actions(&self.overflow[keep..]);
            self.overflow.truncate(keep);
        }
        if self.overflow.len() <= MAX_TURN_BYTES {
            return (std::mem::take(&mut self.overflow), dropped);
        }
        let split = split_turn_boundary(&self.overflow, MAX_TURN_BYTES);
        (self.overflow.drain(..split).collect(), dropped)
    }
}

/// Counts non-selection SC:R command records in a wire byte slice.
fn count_wire_actions(bytes: &[u8]) -> u64 {
    let mut at = 0;
    let mut actions = 0u64;
    while at < bytes.len() {
        let id = bytes[at];
        let count = bytes.get(at + 1).copied();
        let Some(len) = command_length(id, count) else {
            break;
        };
        if at + len > bytes.len() {
            break;
        }
        if id != 0x63 {
            actions += 1;
        }
        at += len;
    }
    actions.max(u64::from(!bytes.is_empty()))
}

/// Finds the largest command boundary `<= limit` in `bytes`, keeping `0x63` selection records
/// paired with the immediately following action record whenever possible.
fn split_turn_boundary(bytes: &[u8], limit: usize) -> usize {
    let mut at = 0;
    let mut last_safe = 0;
    while at < bytes.len() {
        let id = bytes[at];
        let count = bytes.get(at + 1).copied();
        let Some(len) = command_length(id, count) else {
            break;
        };
        let end = at + len;
        if end > bytes.len() {
            break;
        }
        if end > limit {
            break;
        }
        at = end;
        if id != 0x63 {
            last_safe = at;
        }
    }
    if last_safe > 0 {
        last_safe
    } else if at > 0 {
        at
    } else {
        bytes.len().min(limit)
    }
}

pub(super) fn match_finished(game: &Game, resolved: &ResolvedMatch) -> bool {
    let mut active = 0usize;
    let mut decided = 0usize;
    for (i, p) in resolved.setup.players.iter().enumerate().take(8) {
        if matches!(p.kind, player_kind::HUMAN | player_kind::COMPUTER) {
            active += 1;
            if matches!(game.triggers.results[i], 1..=3) {
                decided += 1;
            }
        }
    }
    active > 0 && decided == active
}

pub(super) fn summary_row(
    game: &Game,
    slot: usize,
    p: &PlayerSetup,
    name: &str,
    view: Option<&PlayerView>,
) -> PlayerSummary {
    PlayerSummary {
        game_slot: slot as u8,
        name: name.to_owned(),
        race: p.race,
        is_computer: p.kind == player_kind::COMPUTER,
        result: game.triggers.results[slot],
        accepted_commands: view.map_or(0, |v| v.accepted_commands),
        rejected_commands: view.map_or(0, |v| v.rejected_commands),
        largest_command_batch: view.map_or(0, |v| v.largest_command_batch),
        rejection_reasons: view.map_or_else(Default::default, |v| v.rejection_reasons.clone()),
        minerals: game.players.minerals[slot],
        gas: game.players.gas[slot],
        gathered_minerals: game.players.cumulative_minerals[slot],
        gathered_gas: game.players.cumulative_gas[slot],
        unit_score: game.players.scores.rows[row::UNIT_SCORE][slot],
        kill_score: game.players.scores.rows[row::KILL_SCORE][slot],
        building_score: game.players.scores.rows[row::BUILDING_SCORE][slot],
        razing_score: game.players.scores.rows[row::RAZING_SCORE][slot],
    }
}

/// Runs a deterministic match with in-process Rust bots (no OS IPC; works on every platform).
pub fn run_in_process_match(
    map: &LoadedMap,
    specs: Vec<(LobbyPlayer, Option<Box<dyn InProcessBot>>)>,
    game_type: GameType,
    seed: u32,
    latency_frames: u32,
    max_frames: u32,
) -> Result<MatchOutcome, String> {
    let lobby_players: Vec<LobbyPlayer> = specs.iter().map(|(p, _)| p.clone()).collect();
    let resolved = resolve_match(
        map,
        &lobby_players,
        game_type,
        seed,
        latency_frames,
        false,
        false,
        false,
    )?;
    let mut sim = SimEngine::start(&resolved, map)?;

    struct InProcSlot {
        game_slot: u8,
        view: PlayerView,
        data: Box<GameData>,
        latency: LatencyQueue,
        bot: Box<dyn InProcessBot>,
        left: bool,
    }

    let mut bots: Vec<InProcSlot> = Vec::new();
    for (idx, (_, maybe_bot)) in specs.into_iter().enumerate() {
        let Some(bot) = maybe_bot else { continue };
        let game_slot = resolved.player_slots[idx];
        bots.push(InProcSlot {
            game_slot,
            view: PlayerView::new(
                game_slot,
                u32::from(game_slot) + 1,
                resolved.view_info.clone(),
            ),
            data: GameData::boxed_zeroed(),
            latency: LatencyQueue::new(latency_frames),
            bot,
            left: false,
        });
    }

    let t0 = Instant::now();
    let mut reason = EndReason::FrameLimit;
    let mut pending_leaves: Vec<Leave> = Vec::new();
    let mut paused_turns: u32 = 0;
    const MAX_PAUSED_TURNS: u32 = 240;

    // Frame 0 (`MatchStart` + `MatchFrame`).
    {
        let has_left = sim.has_left_array();
        let paused = sim.paused();
        let game = sim.game();
        for b in &mut bots {
            b.view.write_frame(game, paused, &has_left, &mut b.data);
            if b.view.is_exhausted() {
                b.left = true;
                b.view.write_match_end(game, &has_left, false, &mut b.data);
                b.bot.on_snapshot(&mut b.data);
                pending_leaves.push(Leave {
                    slot: b.game_slot,
                    reason: broodling_core::live::DROPPED,
                });
            } else {
                b.bot.on_snapshot(&mut b.data);
            }
        }
    }

    while sim.game().frame < max_frames {
        let mut leaves = std::mem::take(&mut pending_leaves);
        let mut turn_bufs = Vec::with_capacity(bots.len());
        for b in &mut bots {
            if b.left {
                continue;
            }
            let consumed = b.view.consume_inbound(sim.game(), &mut b.data);
            if consumed.requested_leave {
                b.left = true;
                let has_left = sim.has_left_array();
                b.view
                    .write_match_end(sim.game(), &has_left, false, &mut b.data);
                b.bot.on_snapshot(&mut b.data);
                leaves.push(Leave {
                    slot: b.game_slot,
                    reason: 3,
                });
            } else {
                let (bytes, dropped) = b.latency.push_and_pop(consumed.command_bytes);
                b.view.record_turn_budget_drop(dropped);
                turn_bufs.push((b.game_slot, bytes));
            }
        }
        let prev_frame = sim.game().frame;
        let turns: Vec<Turn<'_>> = turn_bufs
            .iter()
            .map(|(slot, bytes)| Turn {
                slot: *slot,
                commands: bytes.as_slice(),
            })
            .collect();
        sim.step_turn(&leaves, &turns);

        if let Some(ev) = sim.inexact() {
            reason = EndReason::Inexact(ev);
            break;
        }
        if sim.game().frame == prev_frame && sim.paused() {
            paused_turns += 1;
            if paused_turns >= MAX_PAUSED_TURNS {
                reason = EndReason::FrameLimit;
                break;
            }
        } else {
            paused_turns = 0;
        }

        if match_finished(sim.game(), &resolved) {
            reason = EndReason::Victory;
            break;
        }

        let has_left = sim.has_left_array();
        let paused = sim.paused();
        let game = sim.game();
        for b in &mut bots {
            if b.left {
                continue;
            }
            b.view.write_frame(game, paused, &has_left, &mut b.data);
            if b.view.is_exhausted() {
                b.left = true;
                b.view.write_match_end(game, &has_left, false, &mut b.data);
                b.bot.on_snapshot(&mut b.data);
                pending_leaves.push(Leave {
                    slot: b.game_slot,
                    reason: broodling_core::live::DROPPED,
                });
            } else {
                b.bot.on_snapshot(&mut b.data);
            }
        }
    }

    let has_left = sim.has_left_array();
    for b in &mut bots {
        if b.left {
            continue;
        }
        let won = sim.game().triggers.results[usize::from(b.game_slot)] == 3;
        b.view
            .write_match_end(sim.game(), &has_left, won, &mut b.data);
        b.bot.on_snapshot(&mut b.data);
    }

    let replay_bytes = sim.finish_replay_commands().map(|cmds| {
        write_match_replay(
            &resolved.setup,
            &map.chk,
            &cmds,
            sim.game().frame,
            &map.map_name,
            &resolved.view_info.player_names,
            &resolved.color_indices,
        )
    });

    let players = resolved
        .setup
        .players
        .iter()
        .enumerate()
        .take(8)
        .filter(|(_, p)| matches!(p.kind, player_kind::HUMAN | player_kind::COMPUTER))
        .map(|(slot, p)| {
            let stats = bots.iter().find(|b| usize::from(b.game_slot) == slot);
            summary_row(
                sim.game(),
                slot,
                p,
                &resolved.view_info.player_names[slot],
                stats.map(|b| &b.view),
            )
        })
        .collect();

    Ok(MatchOutcome {
        frames: sim.game().frame,
        wall_time: t0.elapsed(),
        reason,
        players,
        replay_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latency_queue_caps_overflow_and_reports_dropped_commands() {
        let mut q = LatencyQueue::new(1);
        // Each Stop pair is 6 (select) + 2 (stop) = 8 bytes. 4000 pairs = 32_000 bytes > 16 KiB.
        let mut burst = Vec::with_capacity(4_000 * 8);
        for _ in 0..4_000 {
            burst.extend_from_slice(&[0x63, 1, 1, 0, 0, 0, 0x1a, 0]);
        }
        let (turn, dropped) = q.push_and_pop(burst);
        assert!(turn.len() <= MAX_TURN_BYTES);
        assert!(q.overflow.len() <= MAX_OVERFLOW_BYTES);
        assert!(dropped > 0, "excess commands past overflow cap must drop");
    }
}
