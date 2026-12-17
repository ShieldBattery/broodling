//! The event stream (`docs/events.md`): what happens in a game as it is stepped, recorded on
//! request for analysis.
//!
//! The log is output only. The simulation never reads it, it is not part of the exported state,
//! the digest or either state hash, and a copy, snapshot or restore of a game leaves it alone. A
//! game without a log does no work for it beyond one test at each place an event comes from. A
//! game with one allocates as its records grow; draining them every frame keeps that to the
//! first frames.
//!
//! Events say what happened in the game's terms, not in the engine's steps: a building placed is
//! a building started rather than a unit created, and a Larva, the Egg it becomes and the Drone
//! that hatches are one unit started and completed. Each event names its units with their type,
//! owner and position at the time ([`UnitRef`]), so it reads on its own.
//!
//! Units are named by **ids** the log numbers from 1 in the order it first sees each unit and
//! never reuses. A slot is reused after one other allocation, and the game's own unit tag
//! (slot and a 5-bit use counter) wraps after 32 uses of a slot, so neither names a unit for a
//! whole game. The event that first names a unit carries its tag, which is what commands in a
//! replay hold.
//!
//! A `supply` field is the player's used supply of their own race in the game's halves, as the
//! resource bar shows it, when the game carries the order out and just before it takes effect:
//! a unit beginning is not yet in it, and a Drone becoming its building or its Extractor still
//! is. That is the count a build order gives ("12 Hatch").
//!
//! Events come in two kinds. Most are emitted where the game decides something: a unit created,
//! a hit, a refused build. The rest come from a comparison at the end of each frame of what the
//! log saw last with the state now: orders, statuses, owners, sightings, research and upgrade
//! ends and the players' results. Those carry the frame's end, so a change made and undone
//! within one frame does not show.

mod command;
mod frame;
mod hooks;
mod lifecycle;
#[cfg(test)]
mod tests;

pub use command::{CommandEvent, CommandKind};
pub(crate) use hooks::building_center;
pub use lifecycle::is_building;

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

/// A unit as an event names it, as it was at the event: the log's id, its type, its owner and
/// its position in pixels. A subunit (a turret) is named as its base unit. [`UnitRef::NONE`]
/// names no unit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UnitRef {
    pub id: u32,
    pub unit_type: u16,
    pub player: u8,
    pub x: i16,
    pub y: i16,
}

impl UnitRef {
    pub const NONE: Self = Self {
        id: NO_UNIT,
        unit_type: 0,
        player: 0,
        x: 0,
        y: 0,
    };

    pub const fn is_none(&self) -> bool {
        self.id == NO_UNIT
    }

    /// The same unit named as `unit_type`: what it is being made into.
    const fn as_type(self, unit_type: u16) -> Self {
        Self { unit_type, ..self }
    }
}

/// What happened, named for what it is in the game rather than for the engine's steps: a Larva
/// becoming an Egg and the Egg its Drone is one unit started and completed, a Drone becoming
/// its building is a building started. Hit points and shields are in the game's 1/256 units,
/// types are unit ids and supply is in halves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// A unit came to be that none of the events below announces, or was there when the log
    /// started: the units of the start, Larvae, the second Zergling or Scourge of an egg,
    /// Broodlings, hallucinations, Spider Mines, Scanner Sweeps, Dark Swarm and Disruption Web,
    /// the Drone a canceled Extractor gives back, a map's or a trigger's units and the
    /// Interceptors or Scarabs such a unit comes with. `tag` is the game's reference to it, as commands carry it; `source` the
    /// unit it came from, where there is one. It is complete unless a completion follows.
    UnitCreated {
        unit: UnitRef,
        tag: u32,
        source: UnitRef,
    },
    /// A unit began, paid for: trained (Interceptors and Scarabs included), or a Zerg unit morph
    /// (a Larva into a Drone, a Hydralisk into a Lurker). `unit` is named as what it will be. A morph makes the unit in its
    /// producer, so for one the two ids are the same.
    UnitStarted {
        unit: UnitRef,
        tag: u32,
        producer: UnitRef,
        supply: u16,
    },
    /// A unit started finished: trained, hatched or morphed; or a unit created incomplete is
    /// done. A Zergling or Scourge pair completes as its first; the second is created complete.
    UnitCompleted {
        unit: UnitRef,
    },
    /// A unit that had begun was canceled; it is removed, or for a Cocoon or Lurker Egg goes
    /// back to `reverts_to`. `unit` is named as what it would have been.
    UnitCanceled {
        unit: UnitRef,
        reverts_to: Option<u16>,
    },
    /// The unit changed type in place where no other event says so: a Siege Tank between its
    /// modes, a Templar into an Archon. `unit` is named as its new type.
    UnitMorphed {
        unit: UnitRef,
        from: u16,
    },
    /// A unit that is not a building died or was removed. `killer` is the unit the killing hit
    /// came from and `killer_player` the player the death is recorded against.
    UnitDied {
        unit: UnitRef,
        cause: Cause,
        killer: UnitRef,
        killer_player: Option<u8>,
    },
    /// A building began, paid for: placed by a worker, an add-on begun by its building, a Zerg
    /// building's next tier (Lair, Hive, Greater Spire, Sunken and Spore Colony) or a Nydus
    /// Canal's exit. `builder` is the worker, the building with the add-on, the building
    /// morphing or the canal. A Drone becomes its building, and a building's next tier is the
    /// same building, so for those the two ids are the same. A gas building is a unit of its
    /// own: the geyser under it keeps its id for when the building is gone.
    BuildingStarted {
        unit: UnitRef,
        tag: u32,
        builder: UnitRef,
        supply: u16,
    },
    BuildingCompleted {
        unit: UnitRef,
    },
    /// A building under construction, or a Zerg building's next tier, was canceled. It is
    /// removed, or goes back to `reverts_to`: a Zerg building to its Drone, a next tier to the
    /// building it was. `unit` is named as what it would have been.
    BuildingCanceled {
        unit: UnitRef,
        reverts_to: Option<u16>,
    },
    /// A building was destroyed or removed, as [`Event::UnitDied`] for a unit.
    BuildingDestroyed {
        unit: UnitRef,
        cause: Cause,
        killer: UnitRef,
        killer_player: Option<u8>,
    },
    /// `unit` is named with its new owner.
    OwnerChanged {
        unit: UnitRef,
        from: u8,
    },
    /// A command as it ran, before its effects.
    Command(CommandEvent),
    /// One unit the command before it acted on: the selection it ran with, or for a selection
    /// or hotkey command the selection it left.
    CommandUnit {
        unit: u32,
    },
    /// The game declined to make `item` with `unit`, as the command ran or when the worker
    /// reached the site. `site` is the building's center, for a building.
    Refused {
        unit: UnitRef,
        item: u16,
        site: Option<(i16, i16)>,
        phase: Phase,
        reason: Refusal,
    },
    /// A Train, Unit Morph or Building Morph command put `item` in the queue of `unit`.
    ProductionQueued {
        unit: UnitRef,
        item: u16,
    },
    /// The queue's head cannot begin for want of supply; it begins on its own once there is
    /// room, with a [`Event::UnitStarted`].
    ProductionStalled {
        unit: UnitRef,
        item: u16,
    },
    /// An item that had not begun left the queue, refunded. One that had begun is a
    /// [`Event::UnitCanceled`].
    ProductionCanceled {
        unit: UnitRef,
        item: u16,
    },
    /// A weapon fired, or a melee blow landed, at `target`.
    Attack {
        unit: UnitRef,
        target: UnitRef,
        weapon: u8,
    },
    /// A hit on `unit`. `hp` and `shields` are what it took of each; `hp_left` what the unit
    /// has after. `attacker_player` is the player the hit is credited to. `weapon` is none for
    /// Plague's ticks, the cost of Stim Packs and a Terran building burning.
    Damage {
        unit: UnitRef,
        attacker: UnitRef,
        attacker_player: Option<u8>,
        weapon: Option<u8>,
        hp: u32,
        shields: u32,
        hp_left: i32,
    },
    /// A spell's effect landed on `unit`: one event per unit it caught, all in the frame the
    /// spell hit. `weapon` names the spell (Stasis Field, Maelstrom, EMP Shockwave, ...).
    SpellHit {
        unit: UnitRef,
        caster: UnitRef,
        weapon: u8,
    },
    /// A spell with a weapon went off: the order, its target and the point it aimed at.
    SpellCast {
        unit: UnitRef,
        order: u8,
        target: UnitRef,
        target_x: i16,
        target_y: i16,
    },
    StatusChanged {
        unit: UnitRef,
        status: Status,
        on: bool,
    },
    /// The unit's order or its target changed; `target_x`, `target_y` is the order's point.
    OrderChanged {
        unit: UnitRef,
        order: u8,
        target: UnitRef,
        target_x: i16,
        target_y: i16,
    },
    /// `unit` is the building researching, none for a research begun before the log.
    Research {
        unit: UnitRef,
        player: u8,
        tech: u8,
        stage: Stage,
        supply: u16,
    },
    /// `level` is the level the upgrade goes to.
    Upgrade {
        unit: UnitRef,
        player: u8,
        upgrade: u8,
        level: u8,
        stage: Stage,
        supply: u16,
    },
    /// Detail: a worker handed in its cargo.
    ResourcesDelivered {
        unit: UnitRef,
        gas: bool,
        amount: u8,
    },
    /// Another player saw the unit for the first time.
    Seen {
        unit: UnitRef,
        by: u8,
    },
    /// Detail: the set of other players that see the unit changed; bit `p` is player `p`.
    VisionChanged {
        unit: UnitRef,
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

/// Why a unit or building died or was removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// A hit or a spell killed it (Spawn Broodlings included), or the transport or Carrier it
    /// was in died of one.
    Killed,
    /// A Templar that went into an Archon with its partner.
    Merged,
    /// The Drone an Extractor was made from, or a unit a Defiler consumed (the Defiler is its
    /// killer).
    Consumed,
    /// Its time ran out: a hallucination, a Broodling, Dark Swarm, Disruption Web, a Scanner
    /// Sweep, an Interceptor its Carrier left in flight.
    Expired,
    /// It used itself up: a Scourge or Infested Terran that struck, a Spider Mine or Scarab that
    /// went off, a Nuclear Missile that landed.
    Spent,
    /// A mineral field mined out.
    Depleted,
    /// Anything else: a trigger, a Nydus Canal's other end, what a unit removed took along.
    Removed,
}

impl Cause {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Killed => "killed",
            Self::Merged => "merged",
            Self::Consumed => "consumed",
            Self::Expired => "expired",
            Self::Spent => "spent",
            Self::Depleted => "depleted",
            Self::Removed => "removed",
        }
    }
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
    killer: UnitRef,
    killer_player: Option<u8>,
    /// Why it is about to die, where something other than a hit decided it.
    cause: Option<Cause>,
    /// It was reported started and is not yet complete: its type changes until then are the
    /// engine's steps of that (a Larva into an Egg into a Drone, a Drone into its building).
    making: bool,
    /// Its making was canceled and it goes back to what it was: the type change and the
    /// completion back are not reported.
    reverting: bool,
    /// Its cancel was reported, which its removal is.
    canceled: bool,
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
    /// Per slot of a gas building, the id of the geyser under it, which the slot takes back
    /// when the building is gone.
    geysers: Box<[u32]>,
    /// The unit just created, held back while the code that made it may still claim it for a
    /// richer event (a building or unit started) or name where it came from.
    pending: Option<(Slot, Record)>,
    /// The killer of the last unit whose death was recorded, for the passengers it takes along.
    last_killer: (UnitRef, Option<u8>),
    kinds: [u8; 8],
    results: [u8; 8],
    researching: [u64; 8],
    upgrading: [u64; 8],
    /// Per player and tech or upgrade, the building researching it and the level it goes to.
    research_units: [[UnitRef; 64]; 8],
    upgrade_units: [[(UnitRef, u8); 64]; 8],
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
            geysers: vec![NO_UNIT; slots].into_boxed_slice(),
            pending: None,
            last_killer: (UnitRef::NONE, None),
            kinds: [0; 8],
            results: [0; 8],
            researching: [0; 8],
            upgrading: [0; 8],
            research_units: [[UnitRef::NONE; 64]; 8],
            upgrade_units: [[(UnitRef::NONE, 0); 64]; 8],
            pending_hit: None,
        }
    }

    fn push(&mut self, frame: u32, event: Event) {
        self.flush_pending();
        self.records.push(Record { frame, event });
    }

    /// The held-back creation goes in as it is.
    fn flush_pending(&mut self) {
        if let Some((_, r)) = self.pending.take() {
            self.records.push(r);
        }
    }

    fn id(&self, slot: Slot) -> u32 {
        slot.get()
            .and_then(|s| self.ids.get(s.index()))
            .copied()
            .unwrap_or(NO_UNIT)
    }

    /// Whether the log follows the unit in `slot`.
    fn live(&self, slot: Slot) -> bool {
        slot.get()
            .and_then(|s| self.units.get(s.index()))
            .is_some_and(|t| t.live)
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
            .map(|log| {
                log.flush_pending();
                log.records.drain(..)
            })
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
