//! The plain Rust behind the bindings: a replay's bytes in, each player's result out.

use broodling_core::Game;
use broodling_core::command::FrameCommands;
use broodling_core::frame::ReplayCursor;
use broodling_core::setup::player_kind;

/// How the game had left a player when the replay ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerResult {
    /// Still playing: the replay holds no result for the player.
    Undecided,
    /// Left the game by losing their connection.
    Dropped,
    /// Left the game, or was eliminated.
    Defeated,
    Victorious,
    Draw,
}

impl PlayerResult {
    /// The result for a byte of the game's own results table (`Triggers::results`). A 4 marks a
    /// player whose map triggers ignore defeat, which says nothing about how the game went.
    const fn from_game(byte: u8) -> Self {
        match byte {
            1 => Self::Dropped,
            2 => Self::Defeated,
            3 => Self::Victorious,
            5 => Self::Draw,
            _ => Self::Undecided,
        }
    }

    /// The name JavaScript sees.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Undecided => "undecided",
            Self::Dropped => "dropped",
            Self::Defeated => "defeated",
            Self::Victorious => "victorious",
            Self::Draw => "draw",
        }
    }
}

/// One human or computer player of the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerOutcome {
    /// The player's slot in the game, 0 to 7.
    pub slot: u8,
    pub result: PlayerResult,
}

/// What playing a replay to its end showed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplayOutcome {
    /// The frames the replay holds.
    pub frames: u32,
    /// Whether the engine stayed exact to the end. When it did not, the results are those of a
    /// game that may have gone differently from the real one.
    pub exact: bool,
    /// The players the game started with, in slot order.
    pub players: Vec<PlayerOutcome>,
}

/// A replay being played.
pub struct ReplayGame {
    game: Game,
    batches: Vec<FrameCommands>,
    cursor: ReplayCursor,
    frames: u32,
    /// The slots that held a player when the game started.
    slots: Vec<u8>,
}

impl ReplayGame {
    /// Reads a replay file and sets its game up, ready to play.
    ///
    /// # Errors
    ///
    /// When the file is not a readable replay, or holds a game the engine refuses to start.
    pub fn start(bytes: &[u8]) -> Result<Self, String> {
        let mut loaded =
            broodling_load::game_setup_from_replay(bytes).map_err(|e| e.to_string())?;
        let batches = loaded
            .commands(loaded.setup.dispatch)
            .map_err(|e| e.to_string())?;
        let mut game = Game::start(&loaded.setup).map_err(|e| e.to_string())?;
        game.run_early_steps();

        // Before the first step: a player who leaves or is eliminated loses their kind.
        let slots = (0..8u8)
            .filter(|&slot| {
                matches!(
                    game.players.kinds[usize::from(slot)],
                    player_kind::HUMAN | player_kind::COMPUTER
                )
            })
            .collect();

        Ok(Self {
            game,
            batches,
            cursor: ReplayCursor::default(),
            frames: loaded.frames,
            slots,
        })
    }

    /// Plays up to `frames` more frames, and returns whether the replay has reached its end.
    pub fn advance(&mut self, frames: u32) -> bool {
        let until = self.frames.min(self.game.frame.saturating_add(frames));
        while self.game.frame < until {
            let commands = self
                .cursor
                .take(&self.batches, self.game.frame)
                .unwrap_or(&[]);
            self.game.step_frame(commands);
        }
        self.game.frame >= self.frames
    }

    /// How the game has left each player by the frame played to.
    pub fn outcome(&self) -> ReplayOutcome {
        ReplayOutcome {
            frames: self.frames,
            exact: self.game.inexact_reasons().next().is_none(),
            players: self
                .slots
                .iter()
                .map(|&slot| PlayerOutcome {
                    slot,
                    result: PlayerResult::from_game(self.game.triggers.results[usize::from(slot)]),
                })
                .collect(),
        }
    }
}
