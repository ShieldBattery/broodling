//! A live game driven turn by turn (`docs/spec/live-play.md`): what a relay runs to simulate a
//! game as the players' turns arrive.
//!
//! [`LiveGame`] owns the frame loop of `step_game_logic` for a game that is not a replay and is
//! multiplayer: each [`LiveGame::step_turn`] is one network step (the departures, then each
//! slot's turn, storm ids 7 down to 0, the turn counter and the sync record), then the frames the
//! turn timer gives, none while paused. Turns go through ShieldBattery's client-side filter
//! before the game's own command walk, as on every ShieldBattery client.
//!
//! Nothing allocates while stepping. A snapshot ([`LiveSnapshot`]) is a copy into buffers made
//! once, so a caller can step turns speculatively and roll back without allocating.

mod depart;
mod record;
mod sync;
#[cfg(test)]
mod tests;
mod turn;

pub use depart::DROPPED;
pub use record::EXCLUDED;
pub use sync::{SyncCheck, global_hash, row_hash, unit_hash, units_hash};

use crate::game::{Game, InexactEvent};
use crate::ruleset::GameSource;
use crate::setup::{GameSetup, player_kind};
use crate::start::StartError;
use crate::state_hash::StateHash;
use record::{OpenRecord, Recorder};
use sync::SyncRing;

/// One slot's turn for a network step.
#[derive(Clone, Copy, Debug)]
pub struct Turn<'a> {
    /// The storm id: the relay's slot. Observers (0x80 to 0x83) send turns the game never runs.
    pub slot: u8,
    /// The turn's command bytes as the slot sent them, before any filter.
    pub commands: &'a [u8],
}

/// A player leaving, applied at the start of a network step before any turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Leave {
    /// The storm id.
    pub slot: u8,
    /// Storm's reason: [`DROPPED`] for a drop, 3 for a player who left. 0 cancels nothing and
    /// applies nothing.
    pub reason: u32,
}

/// How network turns map to frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TurnTiming {
    /// `turn_duration_by_speed[speed]`: what each network turn adds to the turn timer, which
    /// pays 1000 for every iteration of the game loop. 1000 is one frame per turn.
    pub turn_duration: u32,
}

impl TurnTiming {
    /// ShieldBattery's games: Fastest at turn rate 24, one frame per turn.
    pub const SHIELDBATTERY: Self = Self {
        turn_duration: 1000,
    };
}

/// What the network step before the frame loop dispatches (`netcode_v2`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Netcode {
    /// Every slot's first turn: the first [`LiveGame::step_turn`] is that step and runs no
    /// frame, so turn n (from 0) runs while the frame counter reads n - 1, and turns 0 and 1
    /// both at frame 0.
    Lockstep,
    /// An empty turn for every slot, run by [`LiveGame::start`]: turn n runs while the frame
    /// counter reads n.
    Rollback,
}

/// What one [`LiveGame::step_turn`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StepReport {
    /// Frames stepped.
    pub frames: u32,
    /// Whether the game is paused after the step.
    pub paused: bool,
    /// The first departure from the exact contract, if any so far.
    pub inexact: Option<InexactEvent>,
}

/// Why a live game cannot start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LiveStartError {
    /// The setup is a replay's or is not multiplayer.
    NotLive,
    Start(StartError),
}

impl std::fmt::Display for LiveStartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotLive => write!(f, "a live game needs a live, multiplayer setup"),
            Self::Start(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for LiveStartError {}

/// A net player's state (`net_players[i]` +0).
pub(crate) const NET_ACTIVE: u8 = 1;
pub(crate) const NET_LEFT: u8 = 2;

/// The net player table: storm ids 0 to 7, then observers 0x80 to 0x83.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct NetPlayers {
    pub(crate) state: [u8; 12],
    /// `player_was_dropped` (game +0x2C72), by storm id.
    pub(crate) dropped: [u8; 8],
}

impl NetPlayers {
    fn active_count(&self) -> u8 {
        self.state.iter().filter(|&&s| s == NET_ACTIVE).count() as u8
    }
}

/// A storm id's index into the 12-entry net tables, `None` for one no table holds.
pub(crate) fn net_index(storm: u8) -> Option<usize> {
    match storm {
        0..=7 => Some(usize::from(storm)),
        0x80..=0x83 => Some(usize::from(storm & 0x7f) + 8),
        _ => None,
    }
}

/// The pause state and the net player count, which the real game keeps in its game record and
/// globals, kept on the game ([`Game::live`]) so that a game imported mid-way holds them.
/// [`LiveGame`] writes them, and its pause commands and its loop read them; no frame step does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LiveState {
    /// Pauses each player has left (game +0xE628): three each when a live game starts.
    pub pauses_remaining: [u8; 8],
    /// `is_paused`: the game is paused while its low byte is not 0 (`game_is_paused`).
    pub is_paused: u32,
    /// Storm's count of players still in the game (game +0xF1).
    pub active_net_players: u8,
}

/// Everything of a live game outside [`Game`], all plain values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Driver {
    timing: TurnTiming,
    /// The game loop's turn timer (`turn_timer_accumulator`), as the next iteration finds it.
    timer: i32,
    /// `game_frame_count`: network steps so far, which stamps the selection history.
    turn_count: u32,
    /// The pre-loop network step has not run yet.
    prelude_pending: bool,
    net: NetPlayers,
    sync: SyncRing,
}

/// A live game.
#[derive(Clone, Debug)]
pub struct LiveGame {
    game: Game,
    driver: Driver,
    recorder: Recorder,
}

/// A copy of a live game to restore later ([`LiveGame::snapshot`]).
#[derive(Clone, Debug)]
pub struct LiveSnapshot {
    game: Game,
    driver: Driver,
    open: OpenRecord,
}

impl LiveSnapshot {
    /// The game as it was.
    pub fn game(&self) -> &Game {
        &self.game
    }
}

impl LiveGame {
    /// Start from a lobby's setup: `source` [`GameSource::Live`] and `multiplayer` set, the
    /// seed of the host's 0x48 record, the roster with each slot's storm id.
    pub fn start(
        setup: &GameSetup,
        timing: TurnTiming,
        netcode: Netcode,
    ) -> Result<Self, LiveStartError> {
        Self::start_on(setup, timing, netcode, |tiles| {
            crate::terrain::Terrain::build(tiles).map(std::sync::Arc::new)
        })
    }

    /// [`Self::start`] on a terrain from `terrain`, as [`Game::start_on`]: a relay running many
    /// games on one map builds its terrain once and shares it.
    pub fn start_on(
        setup: &GameSetup,
        timing: TurnTiming,
        netcode: Netcode,
        terrain: impl FnOnce(
            &crate::terrain::MapTiles<'_>,
        ) -> Result<
            std::sync::Arc<crate::terrain::Terrain>,
            crate::terrain::TerrainError,
        >,
    ) -> Result<Self, LiveStartError> {
        if setup.source != GameSource::Live || !setup.multiplayer {
            return Err(LiveStartError::NotLive);
        }
        if let Some(i) = setup.players[..8]
            .iter()
            .position(|p| p.kind == player_kind::COMPUTER)
        {
            return Err(LiveStartError::Start(StartError::LiveComputer(i as u8)));
        }
        let mut game = Game::start_on(setup, terrain).map_err(LiveStartError::Start)?;
        game.run_early_steps();
        let mut net = NetPlayers::default();
        for p in &setup.players {
            if p.kind == player_kind::HUMAN
                && let Some(i) = net_index(p.storm_id)
            {
                net.state[i] = NET_ACTIVE;
            }
        }
        // Three pauses each (game +0xE628, 3 in every slot).
        game.live.pauses_remaining = [3; 8];
        game.live.active_net_players = net.active_count();
        let mut live = Self {
            game,
            driver: Driver {
                timing,
                // `run_game_step_loop`.
                timer: 1000,
                turn_count: 0,
                prelude_pending: true,
                net,
                sync: SyncRing::default(),
            },
            recorder: Recorder::new(),
        };
        // `initialize_turn_sync_checks`: one record before any turn.
        live.driver.sync.record(&live.game);
        if netcode == Netcode::Rollback {
            live.network_step(&[], &[]);
            live.driver.prelude_pending = false;
        }
        Ok(live)
    }

    /// One network step and the frames the turn timer then gives (one at ShieldBattery's
    /// timing, none while paused). `turns` holds each slot's turn, in any order: a slot with
    /// none (one that has left) has nothing run. `leaves` apply first, by storm id.
    pub fn step_turn(&mut self, leaves: &[Leave], turns: &[Turn<'_>]) -> StepReport {
        self.step_turn_with(leaves, turns, |_| {})
    }

    /// [`Self::step_turn`], calling `after_objects` after each frame's object step, before its
    /// trigger step: where a state dump's `objects` boundary is taken.
    pub fn step_turn_with(
        &mut self,
        leaves: &[Leave],
        turns: &[Turn<'_>],
        mut after_objects: impl FnMut(&Game),
    ) -> StepReport {
        self.recorder.begin_step();
        // The network iteration: the timer had reached 0 or below.
        self.driver.timer -= 1000;
        self.network_step(leaves, turns);
        let mut frames = 0;
        if self.driver.prelude_pending {
            // The pre-loop step: no frame, and the loop starts with the timer at 1000.
            self.driver.prelude_pending = false;
            self.driver.timer = 1000;
        } else {
            self.driver.timer += self.driver.timing.turn_duration as i32;
            loop {
                if !self.paused() {
                    self.step_frame(&mut after_objects);
                    frames += 1;
                }
                if self.driver.timer - 1000 <= 0 {
                    break;
                }
                self.driver.timer -= 1000;
            }
        }
        StepReport {
            frames,
            paused: self.paused(),
            inexact: self.game.inexact(),
        }
    }

    /// Commands a client runs outside the turns, as ShieldBattery's client runs the chat it
    /// receives over its relay's control stream (`netcode_v2`, through `process_game_commands`,
    /// before the next turns in lockstep): `slot`'s commands, run and recorded at the current
    /// frame. Each client injects chat at its own frame, so only its own replay holds chat where
    /// this puts it; nothing a client injects touches the simulation.
    pub fn inject(&mut self, slot: u8, commands: &[u8]) {
        self.recorder.begin_step();
        let (Some(unique), Some(user)) = (
            self.game.net_unique_player(slot),
            self.game.net_game_player(slot),
        ) else {
            return;
        };
        let stamp = self.driver.turn_count as u16;
        self.run_turn(slot, unique, user, commands, stamp);
    }

    /// The frame counter, the object step and the trigger step.
    fn step_frame(&mut self, after_objects: &mut impl FnMut(&Game)) {
        self.game.step_frame_objects(&[]);
        after_objects(&self.game);
        self.game.step_triggers();
    }

    /// Whether the game is paused (`game_is_paused`).
    pub fn paused(&self) -> bool {
        self.game.live.is_paused & 0xff != 0
    }

    /// The game.
    pub fn game(&self) -> &Game {
        &self.game
    }

    /// `game_frame_count`: the network steps run so far.
    pub fn turn_count(&self) -> u32 {
        self.driver.turn_count
    }

    /// The client-independent part of the sync command (0x37) the last network step recorded.
    pub fn sync_check(&self) -> SyncCheck {
        self.driver.sync.last
    }

    /// ShieldBattery's `StateHash` of the current state.
    pub fn state_hash(&self) -> StateHash {
        self.game.state_hash(self.game.game_seed, false)
    }

    /// The replay records the last [`Self::step_turn`] or [`Self::inject`] closed, in the
    /// replay's own format (`u32` frame, size byte, content): appended in order, with
    /// [`Self::replay_open_record`] at the end, they are a client's replay command section.
    pub fn replay_records(&self) -> &[u8] {
        self.recorder.closed()
    }

    /// The record still being written: its frame and content.
    pub fn replay_open_record(&self) -> Option<(u32, &[u8])> {
        self.recorder.open()
    }

    /// Whether `storm` has left (or never was in the game).
    pub fn has_left(&self, storm: u8) -> bool {
        net_index(storm).is_none_or(|i| self.driver.net.state[i] != NET_ACTIVE)
    }

    /// A buffer to take snapshots into. It allocates, so it belongs in set-up.
    pub fn snapshot_buffer(&self) -> LiveSnapshot {
        LiveSnapshot {
            game: self.game.copy_buffer(),
            driver: self.driver,
            open: self.recorder.open,
        }
    }

    /// Copy the current state into `snap`, allocating nothing.
    pub fn snapshot(&self, snap: &mut LiveSnapshot) {
        snap.game.copy_from(&self.game);
        snap.driver = self.driver;
        snap.open = self.recorder.open;
    }

    /// Return to `snap`'s state, allocating nothing. The replay records handed out since are
    /// the consumer's to drop.
    pub fn restore(&mut self, snap: &LiveSnapshot) {
        self.game.copy_from(&snap.game);
        self.driver = snap.driver;
        self.recorder.open = snap.open;
        self.recorder.begin_step();
    }
}
