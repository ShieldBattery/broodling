//! Lobby resolution (`docs/spec/lobby.md`): from a lobby and its seed to the players the game
//! starts with.
//!
//! A live game makes its random choices (races, colours, start positions) itself, from the seed
//! the host sends, before it simulates anything. [`resolve`] makes the same choices outside the
//! game, in the game's order and with the game's draws, so a relay that knows the lobby and the
//! seed can write the replay header's players before the game has.
//!
//! This crate has no dependencies, so a relay can use it without the engine. Its draws use the
//! game's synced generator (the same formula as `broodling_core::rng`), and the game discards
//! all of them by reseeding with the same seed before it touches the map (`game-start.md` 2), so
//! nothing here reaches the simulation.

mod colors;
mod races;
mod rng;
mod slots;

pub use colors::{Color, ColorChoice, PALETTE_SIZE};
pub use races::initial_races;

/// The player slots a lobby has: players 0 to 7. Observers are not slots.
pub const SLOTS: usize = 8;

/// A race as a lobby offers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RaceChoice {
    Zerg,
    Terran,
    Protoss,
    /// Random. For an empty slot this is what decides whether it draws (`lobby.md` 4.1): the
    /// game's record holds 6 or 7 there in a ShieldBattery lobby, and both behave as random.
    Random,
}

/// A resolved race.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Race {
    Zerg,
    Terran,
    Protoss,
}

impl Race {
    /// The game's race id: 0 Zerg, 1 Terran, 2 Protoss.
    pub const fn id(self) -> u8 {
        self as u8
    }

    const fn from_id(id: u32) -> Self {
        match id {
            0 => Self::Zerg,
            1 => Self::Terran,
            _ => Self::Protoss,
        }
    }
}

/// Who is in a lobby slot. Open, closed and unused slots are all empty: they resolve alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Occupant {
    Empty,
    Human,
    Computer,
}

/// One lobby slot as the lobby left it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub occupant: Occupant,
    pub race: RaceChoice,
    /// The force (team) byte. Melee lobbies hold 0; Top vs Bottom 1 or 2. It moves with the
    /// player.
    pub force: u8,
    pub color: ColorChoice,
}

impl Slot {
    /// An empty slot as ShieldBattery sets one up: random race, random colour.
    pub const EMPTY: Self = Self {
        occupant: Occupant::Empty,
        race: RaceChoice::Random,
        force: 0,
        color: ColorChoice::Random,
    };
}

/// The game types resolved here: the melee family, which shares one path through the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GameType {
    Melee,
    FreeForAll,
    OneOnOne,
    TopVsBottom,
}

impl GameType {
    /// The game's type id.
    pub const fn id(self) -> u16 {
        match self {
            Self::Melee => 2,
            Self::FreeForAll => 3,
            Self::OneOnOne => 4,
            Self::TopVsBottom => 15,
        }
    }
}

impl TryFrom<u16> for GameType {
    type Error = LobbyError;

    fn try_from(id: u16) -> Result<Self, LobbyError> {
        match id {
            2 => Ok(Self::Melee),
            3 => Ok(Self::FreeForAll),
            4 => Ok(Self::OneOnOne),
            15 => Ok(Self::TopVsBottom),
            10 => Err(LobbyError::UseMapSettings),
            11..=13 => Err(LobbyError::SharedControl(id)),
            _ => Err(LobbyError::UnknownGameType(id)),
        }
    }
}

/// What the map contributes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Map {
    /// The `OWNR` bytes of players 0 to 7, as stored. They decide which slots a player can be
    /// moved to.
    pub owners: [u8; SLOTS],
    /// The tileset, `ERA & 7`. It takes a few colours out of the random pool.
    pub tileset: u8,
}

/// A lobby at the moment the game starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lobby {
    /// The seed the host sends; the replay header records it.
    pub seed: u32,
    pub game_type: GameType,
    /// Slots 0 to 7 in lobby order.
    pub slots: [Slot; SLOTS],
    pub map: Map,
    /// Whether the game randomises colours: true for a multiplayer game outside tournament mode
    /// and without a matchmaker string, which includes ShieldBattery's games.
    pub randomize_colors: bool,
}

/// A player in its final slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Player {
    /// The lobby slot the player came from.
    pub lobby_slot: u8,
    /// [`Occupant::Human`] or [`Occupant::Computer`].
    pub occupant: Occupant,
    pub race: Race,
    pub force: u8,
}

impl Player {
    /// The player type the replay header records: 2 human, 1 computer.
    pub const fn kind_id(&self) -> u8 {
        match self.occupant {
            Occupant::Computer => 1,
            _ => 2,
        }
    }
}

/// The result of a lobby.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resolution {
    /// Each final slot's player; `None` for a slot that ends inactive. The replay header's
    /// records 0 to 7 (an inactive record keeps the map's lobby bytes, which this does not
    /// decide).
    pub players: [Option<Player>; SLOTS],
    /// Each final slot's colour (the `CCLR` section), or `None` when the game does not
    /// randomise colours and they stay as the lobby had them.
    pub colors: Option<[Color; SLOTS]>,
    /// The races in lobby order right after they are resolved, empty slots included: the
    /// game's initial-race table, which ShieldBattery records as `starting_races`.
    pub initial_races: [Race; SLOTS],
    /// The start location display order, header offset 0x251 (`lobby.md` 4.5).
    pub start_order: [u8; SLOTS],
    /// Draws made from the seed. The game discards them all.
    pub draws: u32,
}

/// Why a lobby cannot be resolved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LobbyError {
    /// Use Map Settings moves players by the map's forces (`lobby.md` 4.4), not resolved here.
    UseMapSettings,
    /// A shared control game (Team Melee, Team Free For All, Team Capture The Flag) places
    /// teams differently (`lobby.md` 4.4) and is not resolved here.
    SharedControl(u16),
    /// A game type whose start position setting no capture has shown.
    UnknownGameType(u16),
    /// More players than slots the map lets players start in: the game would overwrite slot 0.
    TooManyPlayers { players: u8, slots: u8 },
    /// A colour index above the palette.
    Color(u8),
}

impl std::fmt::Display for LobbyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UseMapSettings => write!(f, "Use Map Settings lobbies are not resolved"),
            Self::SharedControl(t) => {
                write!(f, "game type {t} is a shared control game, not resolved")
            }
            Self::UnknownGameType(t) => write!(f, "game type {t} is not a known melee type"),
            Self::TooManyPlayers { players, slots } => {
                write!(f, "{players} players but the map has {slots} start slots")
            }
            Self::Color(c) => write!(f, "colour {c} is not in the palette"),
        }
    }
}

impl std::error::Error for LobbyError {}

/// Resolves a lobby: random races, colours, start slots and the start location order, in the
/// game's order (`lobby.md` 4).
pub fn resolve(lobby: &Lobby) -> Result<Resolution, LobbyError> {
    let mut rng = rng::Rng::new(lobby.seed);
    let initial_races = races::resolve(&mut rng, &lobby.slots);
    let colors = if lobby.randomize_colors {
        Some(colors::randomize(
            &mut rng,
            &lobby.slots,
            lobby.map.tileset,
        )?)
    } else {
        colors::validate(&lobby.slots)?;
        None
    };
    let placed = slots::shuffle(&mut rng, lobby)?;
    let start_order = slots::start_order(&mut rng);

    let mut players = [None; SLOTS];
    let mut final_colors = colors;
    for (from, to) in placed.iter().enumerate() {
        let Some(to) = *to else { continue };
        let slot = &lobby.slots[from];
        players[usize::from(to)] = Some(Player {
            lobby_slot: from as u8,
            occupant: slot.occupant,
            race: initial_races[from],
            force: slot.force,
        });
        // The colour moves with the player (`randomize_players_across_starting_slots`).
        if let (Some(out), Some(pre)) = (final_colors.as_mut(), colors) {
            out[usize::from(to)] = pre[from];
        }
    }
    Ok(Resolution {
        players,
        colors: final_colors,
        initial_races,
        start_order,
        draws: rng.draws(),
    })
}
