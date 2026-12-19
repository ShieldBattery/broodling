//! Multi-bot BWAPI match runner over `broodling_core`.
//!
//! Drives a StarCraft match where 1 to 8 players are BWAPI 4.4 bots (either external processes
//! connected via [`Server`] or in-process [`InProcessBot`] implementations for testing) and
//! optional remaining slots are built-in Brood War computer AI players.
//!
//! On every frame:
//! 1. All active bots receive their fog-filtered snapshot simultaneously, so their `onFrame`
//!    callbacks execute in parallel across OS processes/cores.
//! 2. Once all active bots finish their frame, their commands are encoded to SC:R command bytes,
//!    buffered by `latency_frames`, and stepped through `LiveGame` (or `Game` when computer AI
//!    players are present).
//! 3. When the match concludes (melee victory, leave, disconnect, or frame limit), every
//!    connected bot receives `MatchEnd(won)` followed by `MenuFrame` so it can flush its
//!    learning files before exiting cleanly.

mod sim;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use broodling_core::Game;
use broodling_core::live::{Leave, Turn};
use broodling_core::setup::player_kind;
use broodling_lobby::{GameType, RaceChoice};

use crate::map::{LoadedMap, LobbyPlayer, ResolvedMatch, resolve_match};
use crate::replay::write_match_replay;
use crate::snapshot::PlayerView;
use crate::transport::{Server, WaitStatus};
use crate::wire::GameData;
pub use sim::run_in_process_match;
use sim::{LatencyQueue, SimEngine, match_finished, summary_row};

/// How a bot player is driven during a match.
#[derive(Clone, Debug)]
pub enum BotLaunch {
    /// Spawn a child executable (or command + args) with `SB_BWAPI_INSTANCE` pointing at this
    /// player's isolated discovery table.
    Spawn {
        program: PathBuf,
        args: Vec<String>,
        cwd: Option<PathBuf>,
        env: Vec<(String, String)>,
        /// When `true`, inherit stdout/stderr; otherwise suppress to `Stdio::null()`.
        inherit_stdio: bool,
        /// When `true`, register in the default shared `Local\bwapi_shared_memory_game_list`
        /// table instead of an isolated `SB_BWAPI_INSTANCE` table (for stock BWAPI 4.4 clients).
        use_default_table: bool,
    },
    /// Open a BWAPI server endpoint and wait for an externally launched bot to connect.
    /// When `instance` is `None`, registers in the default `Local\bwapi_shared_memory_game_list`.
    Manual { instance: Option<String> },
}

/// Configuration for one player slot in a match.
#[derive(Clone, Debug)]
pub enum PlayerSpec {
    Bot {
        name: String,
        race: RaceChoice,
        force: u8,
        launch: BotLaunch,
    },
    Computer {
        name: String,
        race: RaceChoice,
        force: u8,
    },
}

impl PlayerSpec {
    fn to_lobby_player(&self) -> LobbyPlayer {
        match self {
            Self::Bot {
                name, race, force, ..
            } => LobbyPlayer {
                name: name.clone(),
                race: *race,
                force: *force,
                is_computer: false,
            },
            Self::Computer { name, race, force } => LobbyPlayer {
                name: name.clone(),
                race: *race,
                force: *force,
                is_computer: true,
            },
        }
    }
}

/// Top-level match configuration for [`run_external_match`].
#[derive(Clone, Debug)]
pub struct MatchConfig {
    pub map: LoadedMap,
    pub players: Vec<PlayerSpec>,
    pub game_type: GameType,
    pub seed: u32,
    /// Simulated command latency in frames (`>= 1`). Default: `2` (LAN Low Latency).
    pub latency_frames: u32,
    /// Maximum frames to simulate before stopping with [`EndReason::FrameLimit`].
    pub max_frames: u32,
    /// How long to wait for all bots to connect at match start.
    pub connect_timeout: Duration,
    /// Timeout for frame 0 (`onStart` + `onFrame(0)`, where map analysis runs).
    pub frame0_timeout: Duration,
    /// Per-frame timeout for frames `>= 1`.
    pub frame_timeout: Duration,
    /// Timeout waiting for `onEnd` acknowledgement after match end.
    pub end_timeout: Duration,
    pub fixed_positions: bool,
    pub allow_complete_map_info: bool,
    pub initial_complete_map_info: bool,
    /// Optional path to write a SC:R `.rep` replay (supported when no computer AI is present).
    pub replay_out: Option<PathBuf>,
    /// Print frame progress every N frames when `Some(n)`.
    pub progress_interval: Option<u32>,
}

impl MatchConfig {
    pub fn new(map: LoadedMap, players: Vec<PlayerSpec>) -> Self {
        Self {
            map,
            players,
            game_type: GameType::Melee,
            seed: 1,
            latency_frames: 2,
            max_frames: 86_400, // ~60 minutes at 24 fps
            connect_timeout: Duration::from_secs(30),
            frame0_timeout: Duration::from_secs(60),
            frame_timeout: Duration::from_secs(10),
            end_timeout: Duration::from_secs(5),
            fixed_positions: false,
            allow_complete_map_info: false,
            initial_complete_map_info: false,
            replay_out: None,
            progress_interval: None,
        }
    }
}

/// Why a match ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EndReason {
    /// Normal victory/defeat resolved by StarCraft's triggers.
    Victory,
    /// Reached [`MatchConfig::max_frames`].
    FrameLimit,
    /// All bots disconnected or timed out.
    Disconnected,
    /// The simulation reported an inexact condition.
    Inexact(String),
}

/// Per-player summary returned in [`MatchOutcome`].
#[derive(Clone, Debug)]
pub struct PlayerSummary {
    pub game_slot: u8,
    pub name: String,
    pub race: u8,
    pub is_computer: bool,
    pub result: u8,
    pub accepted_commands: u64,
    pub rejected_commands: u64,
    pub largest_command_batch: usize,
    pub rejection_reasons: BTreeMap<&'static str, u64>,
    pub minerals: u32,
    pub gas: u32,
    pub gathered_minerals: u32,
    pub gathered_gas: u32,
    pub unit_score: u32,
    pub kill_score: u32,
    pub building_score: u32,
    pub razing_score: u32,
}

/// Summary of a completed match.
#[derive(Clone, Debug)]
pub struct MatchOutcome {
    pub frames: u32,
    pub wall_time: Duration,
    pub reason: EndReason,
    pub players: Vec<PlayerSummary>,
    pub replay_bytes: Option<Vec<u8>>,
}

/// In-process bot trait for deterministic headless tests and Rust-native bots.
pub trait InProcessBot {
    /// Called after each server snapshot is written to `data`. Populate `data.unit_commands` or
    /// `data.commands` before returning.
    fn on_snapshot(&mut self, data: &mut GameData);
}

struct ExternalSlot {
    game_slot: u8,
    server: Server,
    view: PlayerView,
    latency: LatencyQueue,
    child: Option<Child>,
    connected: bool,
    left: bool,
}

impl Drop for ExternalSlot {
    fn drop(&mut self) {
        if let Some(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Runs a match with external BWAPI 4.4 bot processes (and optional built-in computer AI).
pub fn run_external_match(config: &MatchConfig) -> Result<MatchOutcome, String> {
    let lobby_players: Vec<LobbyPlayer> = config
        .players
        .iter()
        .map(PlayerSpec::to_lobby_player)
        .collect();
    let resolved = resolve_match(
        &config.map,
        &lobby_players,
        config.game_type,
        config.seed,
        config.latency_frames,
        config.fixed_positions,
        config.allow_complete_map_info,
        config.initial_complete_map_info,
    )?;

    let mut sim = SimEngine::start(&resolved, &config.map)?;
    let pid = std::process::id();
    let mut bots: Vec<ExternalSlot> = Vec::new();

    for (idx, spec) in config.players.iter().enumerate() {
        let PlayerSpec::Bot { name, launch, .. } = spec else {
            continue;
        };
        let game_slot = resolved.player_slots[idx];
        let instance_name = match launch {
            BotLaunch::Spawn {
                use_default_table: true,
                ..
            } => None,
            BotLaunch::Spawn {
                use_default_table: false,
                ..
            } => Some(format!("broodling-{pid}-p{game_slot}")),
            BotLaunch::Manual { instance } => instance.clone(),
        };
        let server = Server::new(instance_name.as_deref())
            .map_err(|e| format!("failed to start BWAPI server for {name}: {e}"))?;
        let server_id = server.server_id();
        let view = PlayerView::new(game_slot, server_id, resolved.view_info.clone());

        let child = match launch {
            BotLaunch::Spawn {
                program,
                args,
                cwd,
                env,
                inherit_stdio,
                ..
            } => {
                let mut cmd = Command::new(program);
                cmd.args(args);
                if let Some(dir) = cwd {
                    cmd.current_dir(dir);
                }
                if let Some(inst) = &instance_name {
                    cmd.env("SB_BWAPI_INSTANCE", inst);
                }
                if let Some((shm_path, sock_path, runtime_dir)) = server.endpoint_paths() {
                    cmd.env("BROODLING_BWAPI_SHM", shm_path);
                    cmd.env("BROODLING_BWAPI_SOCK", sock_path);
                    cmd.env("BROODLING_BWAPI_DIR", runtime_dir);
                }
                for (k, v) in env {
                    cmd.env(k, v);
                }
                if !*inherit_stdio {
                    cmd.stdout(Stdio::null()).stderr(Stdio::null());
                }
                let child = cmd.spawn().map_err(|e| {
                    format!("failed to spawn bot {name} ({}): {e}", program.display())
                })?;
                Some(child)
            }
            BotLaunch::Manual { .. } => {
                if let Some((shm_path, sock_path, _)) = server.endpoint_paths() {
                    eprintln!(
                        "waiting for BWAPI bot '{name}' (player slot {game_slot}, server_id={server_id}, shm={}, sock={})",
                        shm_path.display(),
                        sock_path.display(),
                    );
                } else {
                    eprintln!(
                        "waiting for BWAPI bot '{name}' (player slot {game_slot}, server_id={server_id}, instance={})",
                        instance_name.as_deref().unwrap_or("<default>")
                    );
                }
                None
            }
        };

        bots.push(ExternalSlot {
            game_slot,
            server,
            view,
            latency: LatencyQueue::new(config.latency_frames),
            child,
            connected: false,
            left: false,
        });
    }

    // 1. Wait for all bots to connect and send their initial MenuFrame request.
    let connect_deadline = deadline_after(config.connect_timeout);
    for bot in &mut bots {
        let rem = connect_deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            return Err(format!(
                "timed out waiting for bot in player slot {} to connect",
                bot.game_slot
            ));
        }
        let connected = bot
            .server
            .wait_connect(rem, |data| bot.view.write_menu_frame(data))
            .map_err(|e| format!("connect error for slot {}: {e}", bot.game_slot))?;
        if !connected {
            return Err(format!(
                "bot in player slot {} did not connect within {:?}",
                bot.game_slot, config.connect_timeout
            ));
        }
        bot.connected = true;
    }

    // Wait for each bot to acknowledge MenuFrame before publishing frame 0 (MatchStart).
    for bot in &mut bots {
        let rem = connect_deadline.saturating_duration_since(Instant::now());
        match bot
            .server
            .wait_request(rem)
            .map_err(|e| format!("initial handshake error for slot {}: {e}", bot.game_slot))?
        {
            WaitStatus::Ready => {}
            status => {
                return Err(format!(
                    "bot in player slot {} failed initial handshake: {status:?}",
                    bot.game_slot
                ));
            }
        }
    }

    let t0 = Instant::now();
    let mut pending_leaves: Vec<Leave> = Vec::new();

    // 2. Publish frame 0 (`MatchStart` + `MatchFrame`) to all bots simultaneously.
    {
        let has_left = sim.has_left_array();
        let paused = sim.paused();
        let game = sim.game();
        for bot in &mut bots {
            bot.view
                .write_frame(game, paused, &has_left, bot.server.game_data_mut());
            if bot.view.is_exhausted() {
                finish_bot_early(bot, game, &has_left, config.end_timeout);
                pending_leaves.push(Leave {
                    slot: bot.game_slot,
                    reason: broodling_core::live::DROPPED,
                });
            } else if !bot
                .server
                .publish_snapshot(Duration::from_secs(5))
                .unwrap_or(false)
            {
                bot.connected = false;
                bot.left = true;
                pending_leaves.push(Leave {
                    slot: bot.game_slot,
                    reason: broodling_core::live::DROPPED,
                });
            }
        }
    }

    // 3. Synchronous lockstep match loop.
    let mut reason = EndReason::FrameLimit;
    let mut paused_turns: u32 = 0;
    const MAX_PAUSED_TURNS: u32 = 240;
    while sim.game().frame < config.max_frames {
        let timeout = if sim.game().frame == 0 {
            config.frame0_timeout
        } else {
            config.frame_timeout
        };
        let frame_deadline = deadline_after(timeout);

        let mut leaves = std::mem::take(&mut pending_leaves);
        let mut turn_bufs: Vec<(u8, Vec<u8>)> = Vec::with_capacity(bots.len());
        let mut any_connected = false;

        for bot in &mut bots {
            if !bot.connected || bot.left {
                continue;
            }
            let rem = frame_deadline.saturating_duration_since(Instant::now());
            let status = bot
                .server
                .wait_request(rem)
                .unwrap_or(WaitStatus::Disconnected);
            match status {
                WaitStatus::Ready => {
                    any_connected = true;
                    let batch = bot.server.take_inbound();
                    let consumed = bot.view.consume_inbound_batch(sim.game(), batch);
                    if consumed.requested_leave {
                        let has_left = sim.has_left_array();
                        finish_bot_early(bot, sim.game(), &has_left, config.end_timeout);
                        leaves.push(Leave {
                            slot: bot.game_slot,
                            reason: 3,
                        });
                    } else {
                        let (ready_bytes, dropped) =
                            bot.latency.push_and_pop(consumed.command_bytes);
                        bot.view.record_turn_budget_drop(dropped);
                        turn_bufs.push((bot.game_slot, ready_bytes));
                    }
                }
                WaitStatus::Timeout | WaitStatus::Disconnected => {
                    bot.connected = false;
                    bot.left = true;
                    leaves.push(Leave {
                        slot: bot.game_slot,
                        reason: broodling_core::live::DROPPED,
                    });
                }
            }
        }

        if !any_connected && leaves.is_empty() && !bots.is_empty() {
            reason = EndReason::Disconnected;
            break;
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

        if let Some(interval) = config.progress_interval
            && interval > 0
            && sim.game().frame > 0
            && sim.game().frame.is_multiple_of(interval)
        {
            eprintln!(
                "frame {:>6} ({:.1}s wall, {:.0} fps)",
                sim.game().frame,
                t0.elapsed().as_secs_f64(),
                f64::from(sim.game().frame) / t0.elapsed().as_secs_f64().max(1e-6),
            );
        }

        if match_finished(sim.game(), &resolved) {
            reason = EndReason::Victory;
            break;
        }

        // Publish next frame to all active, connected bots in parallel.
        let has_left = sim.has_left_array();
        let paused = sim.paused();
        let game = sim.game();
        for bot in &mut bots {
            if !bot.connected || bot.left {
                continue;
            }
            bot.view
                .write_frame(game, paused, &has_left, bot.server.game_data_mut());
            if bot.view.is_exhausted() {
                finish_bot_early(bot, game, &has_left, config.end_timeout);
                pending_leaves.push(Leave {
                    slot: bot.game_slot,
                    reason: broodling_core::live::DROPPED,
                });
            } else if !bot
                .server
                .publish_snapshot(Duration::from_secs(5))
                .unwrap_or(false)
            {
                bot.connected = false;
                bot.left = true;
                pending_leaves.push(Leave {
                    slot: bot.game_slot,
                    reason: broodling_core::live::DROPPED,
                });
            }
        }
    }

    // 4. MatchEnd + MenuFrame teardown so bots can write learning files cleanly.
    let has_left = sim.has_left_array();
    for bot in &mut bots {
        if !bot.connected || bot.left {
            continue;
        }
        let won = sim.game().triggers.results[usize::from(bot.game_slot)] == 3;
        bot.view
            .write_match_end(sim.game(), &has_left, won, bot.server.game_data_mut());
        let _ = bot.server.publish_snapshot(Duration::from_secs(2));
    }
    let end_deadline = deadline_after(config.end_timeout);
    for bot in &mut bots {
        if !bot.connected || bot.left {
            continue;
        }
        let rem = end_deadline.saturating_duration_since(Instant::now());
        if matches!(bot.server.wait_request(rem), Ok(WaitStatus::Ready)) {
            bot.view.write_menu_frame(bot.server.game_data_mut());
            let _ = bot.server.publish_snapshot(Duration::from_secs(1));
        }
        bot.connected = false;
    }

    // Give spawned child processes a short window to exit cleanly before Drop kills them.
    let exit_deadline = Instant::now() + Duration::from_secs(2);
    for bot in &mut bots {
        if let Some(child) = &mut bot.child {
            while Instant::now() < exit_deadline {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }

    let wall_time = t0.elapsed();
    let replay_bytes = sim.finish_replay_commands().map(|cmds| {
        write_match_replay(
            &resolved.setup,
            &config.map.chk,
            &cmds,
            sim.game().frame,
            &config.map.map_name,
            &resolved.view_info.player_names,
            &resolved.color_indices,
        )
    });
    if let (Some(path), Some(bytes)) = (&config.replay_out, &replay_bytes) {
        std::fs::write(path, bytes)
            .map_err(|e| format!("failed to write replay {}: {e}", path.display()))?;
    }

    let players = build_summaries(sim.game(), &resolved, &bots);
    Ok(MatchOutcome {
        frames: sim.game().frame,
        wall_time,
        reason,
        players,
        replay_bytes,
    })
}

fn deadline_after(timeout: Duration) -> Instant {
    let now = Instant::now();
    now.checked_add(timeout)
        .unwrap_or_else(|| now + Duration::from_secs(86_400))
}

fn finish_bot_early(bot: &mut ExternalSlot, game: &Game, has_left: &[bool; 8], timeout: Duration) {
    bot.left = true;
    if !bot.connected {
        return;
    }
    bot.view
        .write_match_end(game, has_left, false, bot.server.game_data_mut());
    if bot
        .server
        .publish_snapshot(Duration::from_secs(2))
        .unwrap_or(false)
        && matches!(bot.server.wait_request(timeout), Ok(WaitStatus::Ready))
    {
        bot.view.write_menu_frame(bot.server.game_data_mut());
        let _ = bot.server.publish_snapshot(Duration::from_secs(1));
    }
    bot.connected = false;
}

fn build_summaries(
    game: &Game,
    resolved: &ResolvedMatch,
    bots: &[ExternalSlot],
) -> Vec<PlayerSummary> {
    resolved
        .setup
        .players
        .iter()
        .enumerate()
        .take(8)
        .filter(|(_, p)| matches!(p.kind, player_kind::HUMAN | player_kind::COMPUTER))
        .map(|(slot, p)| {
            let bot = bots.iter().find(|b| usize::from(b.game_slot) == slot);
            summary_row(
                game,
                slot,
                p,
                &resolved.view_info.player_names[slot],
                bot.map(|b| &b.view),
            )
        })
        .collect()
}
