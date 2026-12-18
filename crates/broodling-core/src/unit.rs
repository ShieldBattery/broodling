//! The unit record and the unit arena.
//!
//! The record covers every field of the game's unit that the oracle decodes
//! (`broodling-oracle` `snapshot::UnitSnap` and its worker, resource and building views), with
//! the same meanings, plus the fields the specs name that the oracle lacks.
//!
//! Unit slot identity is observable (tags), so units live in a slot-indexed array allocated
//! through [`UnitPool`]. A freed slot's record is not cleared: `unit-creation.md` 7 lists the
//! leftovers a new occupant can observe (previous move target, repulse marker, previous type
//! id), and keeping the whole record reproduces them without special cases.

mod body;
mod create;
mod debug;
mod finish;
mod movers;
#[cfg(debug_assertions)]
mod quiet_check;
mod speed;
pub mod strength;
mod transform;

pub(crate) use body::{BODY_DETACHED, BODY_NONE, is_parked_body};
pub(crate) use create::max_energy;

/// Sentinel in [`Units::inert_block`]: unit has no sprite or is not parked in an inert block.
pub(crate) const NO_INERT_BLOCK: u16 = u16::MAX;

use crate::flingy::{Flingy, Target};
use crate::list::{Link, List, Slot};
use crate::unit_pool::UnitPool;
use broodling_rules::{OrderId, UnitId};

/// Unit status flag bits (`flags`, binary unit +0x140). Names follow OpenBW's, which uses the
/// game's numbering; the specs that rely on a bit are noted.
pub mod status {
    pub const COMPLETED: u32 = 0x1;
    pub const GROUNDED_BUILDING: u32 = 0x2;
    /// In the air (`LiftOffConditionalJump`, binary: `flags & 4`).
    pub const FLYING: u32 = 0x4;
    /// Retaliating: set when a unit attacks its previous attacker
    /// (`retaliate_against_previous_attacker`).
    pub const RETALIATING: u32 = 0x8;
    pub const BURROWED: u32 = 0x10;
    pub const IN_BUNKER: u32 = 0x20;
    pub const LOADED: u32 = 0x40;
    /// The two invisibility bits (sprites spec 6.3: "invisibility flags", bits 8..9).
    pub const REQUIRES_DETECTOR: u32 = 0x100;
    pub const CLOAKED: u32 = 0x200;
    pub const INVISIBILITY: u32 = REQUIRES_DETECTOR | CLOAKED;
    pub const DISABLED: u32 = 0x400;
    /// Cloaked passively (the arbiter field, Zerg burrow): no cloak upkeep (vision.md 1.9).
    pub const PASSIVELY_CLOAKED: u32 = 0x800;
    pub const ORDER_NOT_INTERRUPTIBLE: u32 = 0x1000;
    /// Set by `NoBreakCodeStart` with sprite flag 0x80 (sprites spec 6.6).
    pub const NO_BREAK: u32 = 0x2000;
    /// Set by Disruption Web; the order step and the attack code read it as "cannot attack"
    /// (`orders.md` 1.5).
    pub const CANNOT_ATTACK: u32 = 0x8000;
    pub const CAN_TURN: u32 = 0x10000;
    pub const CAN_MOVE: u32 = 0x20000;
    /// `movement.md` 2.
    pub const COLLISION: u32 = 0x40000;
    pub const IMMOVABLE: u32 = 0x80000;
    pub const GROUND_UNIT: u32 = 0x100000;
    pub const NO_COLLIDE: u32 = 0x200000;
    /// A harvester gathering (`gathering.md` 1.2, `movement.md` 6).
    pub const GATHERING: u32 = 0x800000;
    /// From units.dat flag 0x20000000, or a map unit's invincible property.
    pub const INVINCIBLE: u32 = 0x0400_0000;
    /// Read by the modified top speed.
    pub const SPEED_UPGRADE: u32 = 0x1000_0000;
    pub const COOLDOWN_UPGRADE: u32 = 0x2000_0000;
    pub const HALLUCINATION: u32 = 0x4000_0000;
}

/// The worker view of the unit unions (units with the units.dat worker flag).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WorkerFields {
    /// A carried powerup unit.
    pub powerup: Slot,
    pub harvest_target_pos: crate::geom::Point,
    pub current_harvest_target: Slot,
    pub repair_timer: u16,
    pub is_harvesting: u8,
    pub carried_resources: u8,
    pub harvest_target: Slot,
    /// Links in a resource's queue of waiting workers.
    pub prev_awaiting: Slot,
    pub next_awaiting: Slot,
    /// What the worker carries (binary unit +0x144): 1 gas, 2 minerals, other bits a powerup.
    pub cargo_flags: u8,
}

/// The resource view of the unit unions (resource containers).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResourceFields {
    /// Resources left; `CreateGasOverlays` picks the depleted smoke when it is 0.
    pub amount: u16,
    /// The animation the resource's amount selects (oracle `iscript_anim`).
    pub iscript_anim: u8,
    pub has_awaiting_workers: u8,
    pub first_awaiting_worker: Slot,
    pub resource_area: u8,
}

/// The building view of the unit unions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BuildingFields {
    pub addon: Slot,
    pub addon_type: u16,
    pub research_time: u16,
    /// Tech being researched (44 = none).
    pub tech: u8,
    /// Upgrade being researched (61 = none).
    pub upgrade: u8,
    pub larva_timer: u8,
    /// 1 while a flying building lands (+0x117).
    pub is_landing: u8,
    pub creep_timer: u8,
    pub upgrade_level: u8,
    /// A Nuclear Silo's missile, trained or training (+0x128).
    pub silo_nuke: Slot,
    /// A Nydus Canal's partner: its exit, or an exit's canal (+0x128).
    pub nydus_partner: Slot,
    /// 1 once the silo's missile is ready to launch (+0x130).
    pub silo_ready: u32,
}

/// The powerup view of the unit unions (units.dat flag 0x800; `special-units.md` 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PowerupFields {
    /// Where the powerup returns to (+0x128): its position when it was completed.
    pub origin: crate::geom::Point,
    /// The worker carrying it (+0x130); a drop clears it, a capture does not.
    pub carrier: Slot,
}

impl Default for PowerupFields {
    fn default() -> Self {
        Self {
            origin: crate::geom::Point::new(0, 0),
            carrier: Slot::NONE,
        }
    }
}

/// A `u8` field on [`Unit`] that deep sleep defers while a unit is parked (`kernel.md` 7).
///
/// External callers construct one when building a [`Unit`] literal (such as for state import),
/// and read settled values through [`Game::unit_order_timer`](crate::game::Game::unit_order_timer),
/// [`Game::unit_order_wait`](crate::game::Game::unit_order_wait),
/// [`Game::unit_move_target_update_timer`](crate::game::Game::unit_move_target_update_timer),
/// [`Game::unit_status_cycle`](crate::game::Game::unit_status_cycle) or
/// [`Game::unit`](crate::game::Game::unit).
///
/// ```compile_fail
/// use broodling_core::unit::DeferredU8;
/// let d = DeferredU8::new(5);
/// let _: u8 = d.0;
/// ```
///
/// ```compile_fail
/// use broodling_core::unit::DeferredU8;
/// let d = DeferredU8::new(5);
/// let _: u8 = d.get();
/// ```
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct DeferredU8(pub(crate) u8);

const _: () = assert!(size_of::<DeferredU8>() == 1);

impl DeferredU8 {
    /// Wrap an initial or imported value.
    pub const fn new(value: u8) -> Self {
        Self(value)
    }

    /// The stored value (crate-internal; callers must wake or settle deep sleepers first).
    #[inline]
    pub(crate) const fn get(self) -> u8 {
        self.0
    }
}

impl core::fmt::Debug for DeferredU8 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::Debug::fmt(&self.0, f)
    }
}

/// The status effect fields `initialize_unit` zeroes as one block (`unit-timers.md` 2.1), except
/// stim and ensnare, which [`Unit`] keeps beside the speed code that reads them.
///
/// Laid out under `#[repr(C)]` so `cycle` and `being_healed` sit at the front for the per-frame
/// body pass. `Debug` preserves the canonical field order (`unit/debug.rs`).
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct StatusEffects {
    /// Status cycle (`0..=7`; its wrap runs the status tick, `unit-timers.md` 3.2 step 5).
    /// Deferred while deep-sleeping; external readers use
    /// [`Game::unit_status_cycle`](crate::game::Game::unit_status_cycle) or
    /// [`Game::unit`](crate::game::Game::unit).
    pub cycle: DeferredU8,
    /// Cleared every frame (`unit-timers.md` 3.2 step 4).
    pub being_healed: u8,
    /// Defensive matrix hit points left, in 1/256.
    pub matrix_absorb: u16,
    /// Who the irradiate damage is credited to (+0x1A8), cleared when that unit dies or hides.
    pub irradiated_by: Slot,
    /// The player the irradiate damage is credited to (+0x1B0); 8 once an irradiate expires.
    pub irradiate_player: u8,
    pub matrix: u8,
    pub lockdown: u8,
    pub irradiate: u8,
    pub stasis: u8,
    pub plague: u8,
    pub storm: u8,
    pub maelstrom: u8,
    pub acid_spore_count: u8,
    pub acid_spores: [u8; 9],
}

const _: () = assert!(size_of::<StatusEffects>() == 24);

/// The detection status of a unit whose detection is yet to be computed (vision.md 1.8).
pub const NOT_COMPUTED: u32 = 0x8000_0000;

/// One unit.
///
/// The game overlays the worker, resource and building views in unions; they are kept apart
/// here because a few bytes per unit are cheaper than reasoning about which view is live.
///
/// Laid out under `#[repr(C)]` with `flingy` in the first 64 bytes (its tail holding `position`
/// and `sprite`), immediately followed by the hot fields read by movement, visibility, dormant
/// body steps and timers, and rare per-category views at the tail. `Debug` preserves the
/// canonical field order (`unit/debug.rs`).
#[repr(C)]
#[derive(Clone, PartialEq, Eq)]
pub struct Unit {
    /// Position and movement, shared with bullets (bytes 0..64).
    pub flingy: Flingy,
    /// Status flags, see [`status`].
    pub status_flags: u32,
    /// The unit type. Written only after the image's Init ran (`unit-creation.md` 3.2 step 5),
    /// so during Init it still holds the previous occupant's type.
    pub unit_id: UnitId,
    /// The turret, or [`Slot::NONE`]. A turret's own `subunit` names its parent (OpenBW).
    pub subunit: Slot,
    /// Movement state machine state (`movement.md` 4).
    pub movement_state: u8,
    pub order: OrderId,
    /// `order_timer`; deferred while deep-sleeping. External readers use
    /// [`Game::unit_order_timer`](crate::game::Game::unit_order_timer) or
    /// [`Game::unit`](crate::game::Game::unit).
    pub order_timer: DeferredU8,
    /// Main order gate wait (`kernel.md` 3.7); deferred while deep-sleeping. External readers use
    /// [`Game::unit_order_wait`](crate::game::Game::unit_order_wait) or
    /// [`Game::unit`](crate::game::Game::unit).
    pub order_wait: DeferredU8,
    /// `move_target_update_timer`; deferred while deep-sleeping. External readers use
    /// [`Game::unit_move_target_update_timer`](crate::game::Game::unit_move_target_update_timer)
    /// or [`Game::unit`](crate::game::Game::unit).
    pub move_target_update_timer: DeferredU8,
    pub secondary_order: OrderId,
    /// Secondary order wait (`kernel.md` 3.7).
    pub secondary_order_wait: u8,
    /// The computer AI's spell target marks, cleared at the unit's next gated order step.
    pub ai_spell_flags: u8,
    /// `invisibility_effects` (vision.md 1.9): the effects keeping the unit cloaked this frame,
    /// counted up by the order bodies and zeroed by passes 8 and 10 and at death.
    pub invisibility_effects: u8,
    pub player: u8,
    pub order_state: u8,
    /// Bit 0: the queued order may interrupt (binary unit +0xd7, read by `NoBreakCodeEnd`;
    /// OpenBW `user_action_flags`, set whenever an order is issued).
    pub order_flags: u8,
    /// The other status effects (`unit-timers.md` 2.1); `cycle` and `being_healed` sit at front.
    pub effects: StatusEffects,
    /// Shields in 1/256.
    pub shields: i32,
    /// The queued orders, over the order pool's links (`orders`).
    pub order_queue: List,
    /// Energy in 1/256.
    pub energy: u16,
    /// Removal countdown (hallucination lifetime and the like).
    pub death_timer: u16,
    /// Ground, air and spell weapon cooldowns.
    pub cooldowns: [u8; 3],
    /// Read by the modified top speed (iscript `Move`).
    pub stim_timer: u8,
    pub ensnare_timer: u8,
    /// `movement.md` 2: pathing flags and the collision counter.
    pub pathing_flags: u8,
    pub pathing_collision_counter: u8,
    pub secondary_order_state: u8,
    /// The cached terrain clearance rect (pathfinding.md 1.8.3; unit +0x194 in 64-bit).
    pub clearance: crate::finder::Rect,
    /// Bit n: player n detects the unit (vision.md 1.8); [`NOT_COMPUTED`] after a cloak until
    /// the recompute that follows it. Read only while the unit has invisibility flags.
    pub detection_status: u32,
    pub order_target: Target,
    pub secondary_order_target: Target,
    /// The unit's path record, if it has one (pathfinding.md 1.2).
    pub path: Option<crate::path::PathId>,
    /// What the unit's AI pointer (+0x1C8) names (`computer-ai.md` 2.1); creation clears it.
    pub ai: crate::ai::UnitAi,
    /// Queued orders whose rules `highlight` is not 0xFFFF (orders spec 1.1).
    pub order_queue_count: u8,
    /// `repulse_misc` (bit 0 is the per-slot repulse marker, `unit-creation.md` 7) and the
    /// repulse direction.
    pub repulse: (u8, u8),
    pub repulse_chunk: (u8, u8),
    pub last_attacking_player: u8,
    /// Bit n: player n parasited the unit.
    pub parasites: u8,
    /// Blinded by Optical Flare.
    pub blind: u8,
    /// A transport's passenger slots (+0xF4 and the high bits at +0x1C2): unique ids, 0 empty
    /// (`unit-modes.md` 1.2).
    pub passengers: [u32; 8],
    pub building: BuildingFields,
    pub worker: WorkerFields,
    pub resource: ResourceFields,
    pub powerup: PowerupFields,
    /// Unit ids queued for building (228 = empty).
    pub build_queue: [u16; 5],
    /// A hatchery's larva side weights (+0x128): left, top, right, bottom (placement.md 1.7).
    pub larva_weights: [i16; 4],
    /// A rally-capable building's rally point and unit (+0x170, +0x178; `production.md` 1.5).
    pub rally: Target,
    /// A Carrier's or Reaver's completed children in the hangar, newest first (+0x108 head,
    /// +0x118 count; special-units.md 1.4), over [`Units::hangar_links`].
    pub hangar_inside: List,
    /// A Carrier's or Reaver's children in flight, newest first (+0x110 head, +0x119 count).
    pub hangar_outside: List,
    /// The fog target's unit type (228 = none).
    pub order_fow_unit: u16,
    /// The previous attacker (+0xB8), cleared when an order activates for a unit without AI.
    pub previous_attacker: Slot,
    /// The connected unit (+0xC0): a larva's hatchery, a nuke's ghost.
    pub connected: Slot,
    pub remaining_build_time: u16,
    /// Hit point and shield gain per frame while building, in 1/256.
    pub build_gain: (u16, u16),
    pub previous_unit_id: u16,
    /// Integer hit points before the last type change, 0 made 1 (+0xF2): a canceled Zerg
    /// building gives them back to its Drone (`construction.md` 1.5.6).
    pub previous_hp: u16,
    /// The command card shown (+0xD8): the type once complete, 0xE4 to 0xF4 for the special
    /// cards (`unit_set_buttons_if_allowed`).
    pub buttons: u16,
    /// The computer AI's air and ground strength (+0x1D0, +0x1D2; [`strength`]). Not reset at
    /// creation: a new unit keeps its slot's old values until it completes.
    pub strength: (u16, u16),
    /// A Ghost's nuke target dot while it tracks a missile (+0x128): a lone sprite's sprite.
    pub nuke_dot: Slot,
    /// An Interceptor's or Scarab's Carrier or Reaver, from its creation; none once orphaned
    /// (child +0x108).
    pub hangar_parent: Slot,
    pub current_build_slot: u8,
    /// The damage flame state (+0xEB, `unit-timers.md` 3.8): the main image's flame states
    /// with no flames shown, one less for each flame step.
    pub overlay_state: u8,
    /// Drawn on creation (source 0x0F), `unit-creation.md` 3.2.
    pub wireframe_seed: u8,
    /// Kills credited (+0xD3), saturating at 255, and the rank (+0xD2), which only loading and
    /// EUD write; both zeroed at creation.
    pub kills: u8,
    pub rank: u8,
    /// A resource's computer AI use mark (resource view).
    pub ai_used_resource: u8,
    /// Fields the real game keeps that nothing in the step reads (`crate::held`).
    pub held: crate::held::UnitHeld,
    /// The next 3x3-area bullet's spread table index (unit +0x1C0, low byte; `weapons.md` 1.4
    /// behavior 8).
    pub spread_index: u8,
    /// A Vulture's spider mines (+0x108; special-units.md 1.2).
    pub mine_count: u8,
    /// An Interceptor or Scarab is in flight (child +0x120: 1 out, 0 in the hangar).
    pub hangar_in_flight: bool,
}

const _: () = assert!(size_of::<Unit>() <= 336);

impl Default for Unit {
    fn default() -> Self {
        Self {
            flingy: Flingy::default(),
            unit_id: UnitId(0),
            player: 0,
            shields: 0,
            energy: 0,
            status_flags: 0,
            subunit: Slot::NONE,
            movement_state: 0,
            order: OrderId(0),
            order_state: 0,
            order_fow_unit: 228,
            order_timer: DeferredU8::new(0),
            order_wait: DeferredU8::new(0),
            order_target: Target::default(),
            order_queue: List::EMPTY,
            order_queue_count: 0,
            previous_attacker: Slot::NONE,
            connected: Slot::NONE,
            last_attacking_player: 0,
            detection_status: 0,
            parasites: 0,
            blind: 0,
            larva_weights: [0; 4],
            order_flags: 0,
            secondary_order: OrderId(0),
            secondary_order_state: 0,
            secondary_order_wait: 0,
            secondary_order_target: Target::default(),
            cooldowns: [0; 3],
            build_queue: [228; 5],
            current_build_slot: 0,
            remaining_build_time: 0,
            build_gain: (0, 0),
            previous_unit_id: 0,
            previous_hp: 0,
            overlay_state: 0,
            wireframe_seed: 0,
            move_target_update_timer: DeferredU8::new(0),
            death_timer: 0,
            repulse: (0, 0),
            repulse_chunk: (0, 0),
            pathing_flags: 0,
            pathing_collision_counter: 0,
            stim_timer: 0,
            ensnare_timer: 0,
            effects: StatusEffects::default(),
            path: None,
            clearance: crate::finder::Rect::new(0, 0, 0, 0),
            invisibility_effects: 0,
            worker: WorkerFields::default(),
            resource: ResourceFields::default(),
            building: BuildingFields::default(),
            powerup: PowerupFields::default(),
            buttons: 0,
            kills: 0,
            rank: 0,
            strength: (0, 0),
            ai: crate::ai::UnitAi::None,
            ai_spell_flags: 0,
            ai_used_resource: 0,
            held: crate::held::UnitHeld::default(),
            spread_index: 0,
            rally: Target::default(),
            passengers: [0; 8],
            mine_count: 0,
            nuke_dot: Slot::NONE,
            hangar_inside: List::EMPTY,
            hangar_outside: List::EMPTY,
            hangar_parent: Slot::NONE,
            hangar_in_flight: false,
        }
    }
}

impl Unit {
    /// The two invisibility bits as a number 0..=3.
    pub const fn invisibility(&self) -> u32 {
        (self.status_flags & status::INVISIBILITY) >> 8
    }
}

/// Bits in [`Units::ref_hints`]: active or hidden units may hold a reference to the slot.
pub const REF_ACTIVE: u8 = 1;
pub const REF_HIDDEN: u8 = 2;
pub const REF_ANY: u8 = REF_ACTIVE | REF_HIDDEN;

/// The unit slots: records, the main lists and the per-player lists, and the slot allocator.
#[derive(Clone, Debug)]
pub struct Units {
    pub records: Box<[Unit]>,
    /// One link per slot, shared by the active, hidden, dying, revealer and free lists.
    pub links: Box<[Link]>,
    pub pool: UnitPool,
    /// Units on the map, in step order (kernel spec 3.3).
    pub active: List,
    /// Units not on the map: unfinished, in transports, hangar children.
    pub hidden: List,
    pub dying: List,
    /// Scanner sweeps and map revealers.
    pub revealers: List,
    /// One link per slot for the per-player lists.
    pub player_links: Box<[Link]>,
    /// Each player's units, most recently created first.
    pub players: [List; 12],
    /// The invisible list (`first_invisible_unit`, vision.md 1.9): units that gained an
    /// invisibility effect while not yet cloaked (Cloak secondary order, burrow, the arbiter
    /// field), newest at the head; pass 11 walks it from the head. A permanently cloaked unit
    /// (Dark Templar, Observer) is never on it.
    pub invisible: List,
    /// One link per slot for [`Units::invisible`] (binary unit +0x160 prev, +0x168 next).
    pub invisible_links: Box<[Link]>,
    /// One link per slot for a hangar child's place on its parent's inside or outside list
    /// (child +0x110 next, +0x118 previous).
    pub hangar_links: Box<[Link]>,
    /// Per [`TypeKind`], one bit per slot: the slot's unit type is of that kind, free slots
    /// included. The depot search and the hatchery's larva count take their candidates from
    /// them (`gathering.md` 7, `orders.md` 7).
    ///
    /// Derived from the records' unit types: every write of a type goes through
    /// [`Units::set_unit_id`], and an import calls [`Units::rebuild_type_index`].
    pub kind_bits: [Box<[u64]>; 2],
    /// Per slot, the queued orders whose target names a unit. While it is 0 the reference walk
    /// on a death or hide need not read the slot's queue (`death.md` 7).
    ///
    /// Derived from the queues: kept by the queue's inserts and its removal, reset with the
    /// queue when a slot is initialized, and counted afresh on import.
    pub queued_unit_targets: Box<[u16]>,
    /// Conservative per-slot hint of which unit lists may hold a reference to the slot
    /// ([`REF_ACTIVE`], [`REF_HIDDEN`]). Derived from the records and queues: every non-none
    /// reference write sets [`REF_ANY`], `remove_references` clears each list bit it walks,
    /// moving a unit from hidden to active notes its references, and import rebuilds it
    /// (`death.md` 7).
    pub ref_hints: Box<[u8]>,
    /// One per slot: the short body step the unit's next one is known to amount to, or 0 for
    /// the full step (`crate::dormant`). Derived, not state: 0 is always safe, and an import
    /// starts every unit at 0.
    pub(crate) dormant: Box<[u8]>,
    /// Incremented on every mutation of [`Self::active`], allowing the Pass 6 mover walk to
    /// detect a mid-pass list change and finish via [`Self::links`].
    pub(crate) active_version: u32,
    /// Active units that are not permanently movement-inert (`LUMP`, `FAKE_FLYER`, or `HIDDEN`
    /// with no subunit), kept in exact active-list order over [`Self::mover_links`]. Derived,
    /// not state; rebuilt lazily when `movers_dirty` is set.
    pub(crate) active_movers: List,
    pub(crate) mover_links: Box<[Link]>,
    /// Per-slot bit flags for [`Self::active_movers`]: bit 0 = on `active`, bit 1 = on
    /// `active_movers`.
    pub(crate) mover_state: Box<[u8]>,
    /// Per 8x8 vision block, the inert active units whose placement box's top-left tile lies in
    /// that block, linked over [`Self::mover_links`].
    pub(crate) inert_blocks: Box<[List; 1024]>,
    /// Bitset of non-empty [`Self::inert_blocks`] entries (block row `by` in word `by >> 1`).
    pub(crate) inert_nonempty: [u64; 16],
    /// For each inert active slot (`mover_state == 1`), its block index (`0..1024`) in
    /// [`Self::inert_blocks`], or [`NO_INERT_BLOCK`] when it has no sprite.
    pub(crate) inert_block: Box<[u16]>,
    pub(crate) movers_dirty: bool,
    /// True when Pass 8 must run in full over all active units before incremental dirty-block
    /// skipping can be used.
    pub(crate) pass8_full_needed: bool,
    /// Active units not currently deep-sleeping, in exact [`Self::active`] order over
    /// [`Self::body_links`]. Derived, not state.
    pub(crate) active_body: List,
    /// Deep-sleeping `NOTHING_FAST` / `DISABLED_FAST` active units, linked over
    /// [`Self::body_links`].
    pub(crate) deep_sleepers: List,
    /// Recently unlinked deep-sleeping units awaiting sprite sleep flush, over [`Self::body_links`].
    pub(crate) detached_deep: List,
    pub(crate) body_links: Box<[Link]>,
    pub(crate) body_state: Box<[u8]>,
    pub(crate) deep_park_step: Box<[u32]>,
    pub(crate) deep_wake_step: Box<[u32]>,
    pub(crate) body_step: u32,
    pub(crate) next_deep_wake: u32,
    pub(crate) body_dirty: bool,
    pub(crate) in_pass9: bool,
    pub(crate) pass9_cur: Slot,
    pub(crate) pass9_saved_next: Slot,
    pub(crate) pass9_fallback: bool,
    /// Debug builds: the frame whose short body step was last checked against the full step
    /// (`Game::check_dormant_steps`), or `None` while the check is off. Not state.
    #[cfg(debug_assertions)]
    pub(crate) dormant_check: Option<u32>,
    /// Debug builds: a deep sleeper's deferred fields as they stood when it parked (or when
    /// they were last rebased in place), which its record must still hold. Not state.
    #[cfg(debug_assertions)]
    pub(crate) deep_park_fields: Box<[[u8; 4]]>,
}

/// The kinds of unit type [`Units::kind_bits`] tracks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypeKind {
    /// A resource depot type (units.dat special ability flag 0x1000).
    Depot = 0,
    /// Larva (0x23).
    Larva = 1,
}

impl TypeKind {
    const ALL: [Self; 2] = [Self::Depot, Self::Larva];

    fn holds(self, id: UnitId) -> bool {
        match self {
            Self::Depot => {
                broodling_rules::generated::units::SPECIAL_ABILITY_FLAGS[id.index()]
                    & broodling_rules::special_ability::RESOURCE_DEPOT
                    != 0
            }
            Self::Larva => id.0 == 0x23,
        }
    }
}

impl Units {
    pub fn new(capacity: u32) -> Self {
        let n = capacity as usize;
        let mut links = vec![Link::UNLINKED; n].into_boxed_slice();
        let pool = UnitPool::new(capacity, &mut links);
        Self {
            records: vec![Unit::default(); n].into_boxed_slice(),
            links,
            pool,
            active: List::EMPTY,
            hidden: List::EMPTY,
            dying: List::EMPTY,
            revealers: List::EMPTY,
            player_links: vec![Link::UNLINKED; n].into_boxed_slice(),
            players: [List::EMPTY; 12],
            invisible: List::EMPTY,
            invisible_links: vec![Link::UNLINKED; n].into_boxed_slice(),
            hangar_links: vec![Link::UNLINKED; n].into_boxed_slice(),
            kind_bits: TypeKind::ALL.map(|_| vec![0; n.div_ceil(64)].into_boxed_slice()),
            queued_unit_targets: vec![0; n].into_boxed_slice(),
            ref_hints: vec![0; n].into_boxed_slice(),
            dormant: vec![0; n].into_boxed_slice(),
            active_version: 0,
            active_movers: List::EMPTY,
            mover_links: vec![Link::UNLINKED; n].into_boxed_slice(),
            mover_state: vec![0; n].into_boxed_slice(),
            inert_blocks: Box::new([List::EMPTY; 1024]),
            inert_nonempty: [0; 16],
            inert_block: vec![NO_INERT_BLOCK; n].into_boxed_slice(),
            movers_dirty: true,
            pass8_full_needed: true,
            active_body: List::EMPTY,
            deep_sleepers: List::EMPTY,
            detached_deep: List::EMPTY,
            body_links: vec![Link::UNLINKED; n].into_boxed_slice(),
            body_state: vec![BODY_NONE; n].into_boxed_slice(),
            deep_park_step: vec![0; n].into_boxed_slice(),
            deep_wake_step: vec![u32::MAX; n].into_boxed_slice(),
            body_step: 0,
            next_deep_wake: u32::MAX,
            body_dirty: false,
            in_pass9: false,
            pass9_cur: Slot::NONE,
            pass9_saved_next: Slot::NONE,
            pass9_fallback: false,
            #[cfg(debug_assertions)]
            dormant_check: None,
            #[cfg(debug_assertions)]
            deep_park_fields: vec![[0; 4]; n].into_boxed_slice(),
        }
    }

    /// Mark `slot` as possibly referenced by active or hidden units.
    #[inline]
    pub fn note_ref(&mut self, slot: Slot) {
        if let Some(s) = slot.get() {
            self.ref_hints[s.index()] = REF_ANY;
        }
    }

    /// Set a slot's unit type, keeping the kind bits. The unit wakes.
    pub fn set_unit_id(&mut self, slot: Slot, id: UnitId) {
        debug_assert!(
            !is_parked_body(self.body_state[slot.index()]),
            "set_unit_id called on parked unit {slot:?}"
        );
        self.records[slot.index()].unit_id = id;
        self.dormant[slot.index()] = 0;
        self.wake_mover(slot);
        let (word, bit) = (slot.index() / 64, 1u64 << (slot.index() % 64));
        for kind in TypeKind::ALL {
            let bits = &mut self.kind_bits[kind as usize][word];
            if kind.holds(id) {
                *bits |= bit;
            } else {
                *bits &= !bit;
            }
        }
    }

    /// Recompute the kind bits from the records.
    pub fn rebuild_type_index(&mut self) {
        self.kind_bits.iter_mut().for_each(|b| b.fill(0));
        for (i, r) in self.records.iter().enumerate() {
            for kind in TypeKind::ALL.into_iter().filter(|k| k.holds(r.unit_id)) {
                self.kind_bits[kind as usize][i / 64] |= 1 << (i % 64);
            }
        }
    }

    /// Whether the kind bits agree with the records.
    pub fn type_index_agrees(&self) -> bool {
        self.records.iter().enumerate().all(|(i, r)| {
            TypeKind::ALL.into_iter().all(|k| {
                (self.kind_bits[k as usize][i / 64] >> (i % 64) & 1 != 0) == k.holds(r.unit_id)
            })
        })
    }

    /// The slots whose unit type is of `kind`, live or not, in slot order.
    pub fn kind_slots(&self, kind: TypeKind) -> SetBits<'_> {
        SetBits {
            words: &self.kind_bits[kind as usize],
            word: 0,
            bits: 0,
        }
    }

    /// A list's units in order.
    pub fn walk(&self, list: List) -> impl Iterator<Item = Slot> + '_ {
        list.iter(&self.links)
    }

    /// A player's units in order.
    pub fn player_units(&self, player: u8) -> impl Iterator<Item = Slot> + '_ {
        self.players[usize::from(player)].iter(&self.player_links)
    }
}

/// The slots of a bit set, in slot order.
pub struct SetBits<'a> {
    words: &'a [u64],
    /// The index of the word after the one `bits` came from.
    word: usize,
    /// What is left of the current word.
    bits: u64,
}

impl Iterator for SetBits<'_> {
    type Item = Slot;

    fn next(&mut self) -> Option<Slot> {
        while self.bits == 0 {
            self.bits = *self.words.get(self.word)?;
            self.word += 1;
        }
        let i = self.bits.trailing_zeros() as usize;
        self.bits &= self.bits - 1;
        Some(Slot::new((self.word - 1) * 64 + i))
    }
}

impl core::ops::Index<Slot> for Units {
    type Output = Unit;
    fn index(&self, slot: Slot) -> &Unit {
        &self.records[slot.index()]
    }
}

impl core::ops::IndexMut<Slot> for Units {
    fn index_mut(&mut self, slot: Slot) -> &mut Unit {
        &mut self.records[slot.index()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_bits_follow_each_type_write() {
        let mut u = Units::new(130);
        for (slot, id) in [(3, 0x6a), (64, 0x83), (129, 0x9a), (5, 0x07)] {
            u.set_unit_id(Slot::new(slot), UnitId(id));
        }
        let listed = |u: &Units| {
            u.kind_slots(TypeKind::Depot)
                .map(Slot::index)
                .collect::<Vec<_>>()
        };
        assert_eq!(listed(&u), [3, 64, 129]);
        u.set_unit_id(Slot::new(9), UnitId(0x23));
        assert_eq!(
            u.kind_slots(TypeKind::Larva)
                .map(Slot::index)
                .collect::<Vec<_>>(),
            [9]
        );
        // A Hatchery becoming a Lair stays; a Command Center infested leaves.
        u.set_unit_id(Slot::new(64), UnitId(0x84));
        u.set_unit_id(Slot::new(3), UnitId(0x82));
        assert_eq!(listed(&u), [64, 129]);
        assert!(u.type_index_agrees());
        u.records[7].unit_id = UnitId(0x85);
        assert!(!u.type_index_agrees());
        u.rebuild_type_index();
        assert_eq!(listed(&u), [7, 64, 129]);
    }

    #[test]
    fn deferred_u8_formats_as_bare_number() {
        assert_eq!(format!("{:?}", DeferredU8::new(7)), "7");
        assert_eq!(format!("{:?}", DeferredU8::default()), "0");
    }
}
