//! The event stream (`docs/events.md`): what happens in a game as it is stepped, recorded on
//! request for analysis.
//!
//! The log is output only. The simulation never reads it, it is not part of the exported state,
//! the digest or either state hash, and a copy, snapshot or restore of a game leaves it alone. A
//! game without a log does no work for it beyond one test at each place an event comes from. A
//! game with one allocates as its records grow; draining them every frame keeps that to the
//! first frames.
//!
//! Units are named by **ids** the log numbers from 1 in the order it first sees each unit and
//! never reuses. A slot is reused after one other allocation, and the game's own unit tag
//! (slot and a 5-bit use counter) wraps after 32 uses of a slot, so neither names a unit for a
//! whole game. A unit's `UnitCreated` carries its tag, which is what commands in a replay hold.
//!
//! A `supply` field is the player's used supply of their own race in the game's halves, as the
//! resource bar shows it, just before the event: a unit beginning is not yet in it, and a Drone
//! becoming a building still is. That is the count a build order gives ("9 Pool").
//!
//! Events come in two kinds. Most are emitted where the game decides something: a unit created,
//! a hit, a refused build. The rest come from a comparison at the end of each frame of what the
//! log saw last with the state now: orders, statuses, owners, sightings, research and upgrade
//! ends and the players' results. Those carry the frame's end, so a change made and undone
//! within one frame does not show.

mod command;
mod frame;
mod hooks;
#[cfg(test)]
mod tests;

pub use command::{CommandEvent, CommandKind};

use crate::game::{Game, Inexact};
use crate::list::Slot;

/// No unit, where an event field names one.
pub const NO_UNIT: u32 = 0;

/// What a log records beyond the default set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EventOptions {
    /// The noisy detail: workers' gathering orders, harvest beams, each resource delivery and
    /// every change in which other players see a unit.
    pub detail: bool,
}

/// One event and the frame counter when it happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    pub frame: u32,
    pub event: Event,
}

/// What happened. Unit fields are log ids ([`NO_UNIT`] for none), types are unit ids, and hit
/// points and shields are in the game's 1/256 units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// A unit came to be, or was there when the log started. `tag` is the game's reference to
    /// it, as commands carry it.
    UnitCreated {
        unit: u32,
        tag: u32,
        unit_type: u16,
        player: u8,
        x: i16,
        y: i16,
    },
    UnitCompleted {
        unit: u32,
        unit_type: u16,
        player: u8,
    },
    /// The unit changed type in place: a Drone into a building, a Larva into an egg and the egg
    /// into its unit, a Siege Tank between modes, a building into its next tier, a geyser into
    /// a refinery.
    UnitMorphed {
        unit: u32,
        from: u16,
        to: u16,
    },
    /// The unit died or was removed. `killer` is the unit a hit credits and `killer_player` the
    /// player the death is recorded against, when it died of a hit.
    UnitDied {
        unit: u32,
        unit_type: u16,
        player: u8,
        x: i16,
        y: i16,
        killer: u32,
        killer_player: Option<u8>,
    },
    OwnerChanged {
        unit: u32,
        from: u8,
        to: u8,
    },
    /// A command as it ran, before its effects.
    Command(CommandEvent),
    /// One unit the command before it acted on: the selection it ran with, or for a selection
    /// or hotkey command the selection it left.
    CommandUnit {
        unit: u32,
    },
    /// The game declined to do what a command or an order asked.
    Refused {
        unit: u32,
        unit_type: u16,
        phase: Phase,
        reason: Refusal,
    },
    /// A worker started a building, or a Terran building an add-on, paid for. A Drone becomes
    /// its building, so for one `builder` and `building` are the same unit, and the
    /// `UnitMorphed` into the building follows.
    ConstructionStarted {
        builder: u32,
        building: u32,
        unit_type: u16,
        player: u8,
        supply: u16,
    },
    /// A Train, Unit Morph or Building Morph command put a unit in the producer's queue.
    ProductionQueued {
        producer: u32,
        unit_type: u16,
    },
    /// The unit at the queue's head began, as the new `unit`. A Zerg morph (a Larva, Hydralisk
    /// or Mutalisk into its egg or cocoon, a building into its next tier) makes the unit in the
    /// producer itself, so `unit` is the producer.
    ProductionStarted {
        producer: u32,
        unit: u32,
        unit_type: u16,
        player: u8,
        supply: u16,
    },
    /// The unit at the queue's head cannot begin for want of supply; it begins on its own once
    /// there is room, with a `ProductionStarted`.
    ProductionStalled {
        producer: u32,
        unit_type: u16,
    },
    ProductionCanceled {
        producer: u32,
        unit_type: u16,
    },
    /// A weapon fired, or a melee blow landed, at `target`.
    Attack {
        unit: u32,
        target: u32,
        weapon: u8,
    },
    /// A hit. `hp` and `shields` are what it took of each; `hp_left` what the unit has after.
    /// `weapon` is none for Plague's ticks, the cost of Stim Packs and a Terran building burning.
    Damage {
        unit: u32,
        attacker: u32,
        player: Option<u8>,
        weapon: Option<u8>,
        hp: u32,
        shields: u32,
        hp_left: i32,
    },
    /// A spell's effect landed on `unit`: one event per unit it caught, all in the frame the
    /// spell hit. `weapon` names the spell (Stasis Field, Maelstrom, EMP Shockwave, ...).
    SpellHit {
        unit: u32,
        caster: u32,
        weapon: u8,
    },
    /// A spell with a weapon went off: the order and its target.
    SpellCast {
        unit: u32,
        order: u8,
        target: u32,
        x: i16,
        y: i16,
    },
    StatusChanged {
        unit: u32,
        status: Status,
        on: bool,
    },
    OrderChanged {
        unit: u32,
        order: u8,
        target: u32,
        x: i16,
        y: i16,
    },
    /// `unit` is the building researching, [`NO_UNIT`] for a research begun before the log.
    Research {
        unit: u32,
        player: u8,
        tech: u8,
        stage: Stage,
        supply: u16,
    },
    /// `level` is the level the upgrade goes to.
    Upgrade {
        unit: u32,
        player: u8,
        upgrade: u8,
        level: u8,
        stage: Stage,
        supply: u16,
    },
    /// Detail: a worker handed in its cargo.
    ResourcesDelivered {
        unit: u32,
        player: u8,
        gas: bool,
        amount: u8,
    },
    /// Another player saw the unit for the first time.
    Seen {
        unit: u32,
        by: u8,
    },
    /// Detail: the set of other players that see the unit changed; bit `p` is player `p`.
    VisionChanged {
        unit: u32,
        seen_by: u8,
    },
    PlayerLeft {
        player: u8,
    },
    /// The game's result byte for the player changed: 1 dropped, 2 defeated, 3 and up
    /// victorious.
    PlayerResult {
        player: u8,
        result: u8,
    },
    /// The run left the exact contract, for a reason not given before: what follows may differ
    /// from the real game.
    Inexact {
        reason: Inexact,
    },
}

/// When a refusal happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// As the command ran.
    Command,
    /// When the worker reached the site.
    Arrival,
}

/// Why the game declined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Minerals,
    Gas,
    Supply,
    /// The placement test's code (`construction.md` 1.1.1).
    Placement(u8),
    /// The worker stopped short of the site.
    OutOfRange,
    /// The worker could not move when it got there.
    Disabled,
    Requirements,
    QueueFull,
    /// A Drone was no longer at its spot.
    Moved,
}

impl Refusal {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Minerals => "minerals",
            Self::Gas => "gas",
            Self::Supply => "supply",
            Self::Placement(code) => placement_name(code),
            Self::OutOfRange => "out of range",
            Self::Disabled => "disabled",
            Self::Requirements => "requirements",
            Self::QueueFull => "queue full",
            Self::Moved => "moved",
        }
    }
}

/// A placement code's meaning (`construction.md` 1.1.1).
pub const fn placement_name(code: u8) -> &'static str {
    match code {
        1 => "invisible unit in the way",
        2 => "too close to resources",
        3 => "outside the map",
        4 => "blocked",
        5 => "no creep",
        6 => "no power",
        7 => "unreachable",
        8 => "no geyser",
        9 => "not visible",
        0xa => "unexplored",
        _ => "placement",
    }
}

/// A research's or upgrade's progress.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Started,
    Finished,
    Canceled,
}

impl Stage {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Started => "started",
            Self::Finished => "finished",
            Self::Canceled => "canceled",
        }
    }
}

/// A unit's condition that turns on and off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Burrowed,
    Cloaked,
    /// In a transport or a Bunker.
    Loaded,
    /// A Terran building in the air.
    Lifted,
    /// Unpowered, or held by Lockdown, Stasis or Maelstrom.
    Disabled,
    Hallucination,
    Stimmed,
    Stasis,
    Lockdown,
    Irradiated,
    Plagued,
    Ensnared,
    Maelstrom,
    DefensiveMatrix,
    AcidSpores,
    Blinded,
    Parasited,
}

impl Status {
    pub const ALL: [Self; 17] = [
        Self::Burrowed,
        Self::Cloaked,
        Self::Loaded,
        Self::Lifted,
        Self::Disabled,
        Self::Hallucination,
        Self::Stimmed,
        Self::Stasis,
        Self::Lockdown,
        Self::Irradiated,
        Self::Plagued,
        Self::Ensnared,
        Self::Maelstrom,
        Self::DefensiveMatrix,
        Self::AcidSpores,
        Self::Blinded,
        Self::Parasited,
    ];

    pub const fn bit(self) -> u32 {
        1 << self as u32
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Burrowed => "burrowed",
            Self::Cloaked => "cloaked",
            Self::Loaded => "loaded",
            Self::Lifted => "lifted",
            Self::Disabled => "disabled",
            Self::Hallucination => "hallucination",
            Self::Stimmed => "stimmed",
            Self::Stasis => "stasis",
            Self::Lockdown => "lockdown",
            Self::Irradiated => "irradiated",
            Self::Plagued => "plagued",
            Self::Ensnared => "ensnared",
            Self::Maelstrom => "maelstrom",
            Self::DefensiveMatrix => "defensive matrix",
            Self::AcidSpores => "acid spores",
            Self::Blinded => "blinded",
            Self::Parasited => "parasited",
        }
    }
}

/// What the log last saw of one slot's unit.
#[derive(Clone, Copy, Debug, Default)]
struct Tracked {
    /// The slot holds a unit the log follows.
    live: bool,
    owner: u8,
    order: u8,
    target: u32,
    status: u32,
    /// Other players that ever saw it, and that see it now.
    seen: u8,
    visible: u8,
    /// The hit that killed it, until its death is recorded.
    killer: u32,
    killer_player: Option<u8>,
    /// Its queue's head is waiting for supply.
    stalled: bool,
}

/// A game's event log ([`Game::enable_events`]).
#[derive(Clone, Debug)]
pub struct EventLog {
    options: EventOptions,
    records: Vec<Record>,
    /// Per slot, the id of its unit, 0 for none or a subunit.
    ids: Box<[u32]>,
    next_id: u32,
    units: Box<[Tracked]>,
    kinds: [u8; 8],
    results: [u8; 8],
    researching: [u64; 8],
    upgrading: [u64; 8],
    /// Per player and tech or upgrade, the unit researching it and the level it goes to.
    research_units: [[u32; 64]; 8],
    upgrade_units: [[(u32, u8); 64]; 8],
    /// The weapon and shield damage of the hit `damage_unit` is about to apply.
    pending_hit: Option<(u8, u32)>,
}

impl EventLog {
    fn new(options: EventOptions, slots: usize) -> Self {
        Self {
            options,
            records: Vec::with_capacity(4096),
            ids: vec![NO_UNIT; slots].into_boxed_slice(),
            next_id: 1,
            units: vec![Tracked::default(); slots].into_boxed_slice(),
            kinds: [0; 8],
            results: [0; 8],
            researching: [0; 8],
            upgrading: [0; 8],
            research_units: [[NO_UNIT; 64]; 8],
            upgrade_units: [[(NO_UNIT, 0); 64]; 8],
            pending_hit: None,
        }
    }

    fn push(&mut self, frame: u32, event: Event) {
        self.records.push(Record { frame, event });
    }

    fn id(&self, slot: Slot) -> u32 {
        slot.get()
            .and_then(|s| self.ids.get(s.index()))
            .copied()
            .unwrap_or(NO_UNIT)
    }
}

impl Game {
    /// Start recording events. Every unit already in the game is announced first, as created
    /// (and completed) at the current frame. Calling it again starts a fresh log.
    pub fn enable_events(&mut self, options: EventOptions) {
        let mut log = EventLog::new(options, self.units.records.len());
        log.kinds.copy_from_slice(&self.players.kinds[..8]);
        log.results = self.triggers.results;
        log.researching
            .copy_from_slice(&self.players.researching[..8]);
        log.upgrading.copy_from_slice(&self.players.upgrading[..8]);
        self.events = Some(Box::new(log));
        let mut present = Vec::new();
        for list in [self.units.active, self.units.hidden, self.units.revealers] {
            present.extend(self.units.walk(list));
        }
        for u in present {
            self.log_unit_created(u);
            if self.units[u].status_flags & crate::unit::status::COMPLETED != 0 {
                self.log_unit_completed(u);
            }
        }
    }

    /// Whether events are being recorded.
    pub const fn events_enabled(&self) -> bool {
        self.events.is_some()
    }

    /// The events recorded since the last drain, oldest first.
    pub fn drain_events(&mut self) -> impl Iterator<Item = Record> + '_ {
        self.events
            .as_deref_mut()
            .map(|log| log.records.drain(..))
            .into_iter()
            .flatten()
    }

    /// The log's id for the unit in `slot`, if the log follows it.
    pub fn event_unit_id(&self, slot: Slot) -> Option<u32> {
        let log = self.events.as_deref()?;
        let id = log.id(slot);
        (id != NO_UNIT && log.units[slot.index()].live).then_some(id)
    }

    /// The flag word of every tile, row-major (`vision.md` 1.1 for the vision bits).
    pub fn tile_flags(&self) -> &[u32] {
        self.world.tile_flags()
    }
}
