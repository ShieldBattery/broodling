//! The unit record and the unit arena.
//!
//! The record covers every field of the game's unit that the oracle decodes
//! (`broodling-oracle` `snapshot::UnitSnap` and its worker, resource and building views), with
//! the same meanings, plus the fields the specs name that the oracle lacks. Nothing here
//! creates, moves or orders units yet; this stage only defines what the next ones need.
//!
//! Unit slot identity is observable (tags), so units live in a slot-indexed array allocated
//! through [`UnitPool`]. A freed slot's record is not cleared: `unit-creation.md` 7 lists the
//! leftovers a new occupant can observe (previous move target, repulse marker, previous type
//! id), and keeping the whole record reproduces them without special cases.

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
    pub const BURROWED: u32 = 0x10;
    pub const IN_BUNKER: u32 = 0x20;
    pub const LOADED: u32 = 0x40;
    /// The two invisibility bits (sprites spec 6.3: "invisibility flags", bits 8..9).
    pub const REQUIRES_DETECTOR: u32 = 0x100;
    pub const CLOAKED: u32 = 0x200;
    pub const INVISIBILITY: u32 = REQUIRES_DETECTOR | CLOAKED;
    pub const DISABLED: u32 = 0x400;
    pub const ORDER_NOT_INTERRUPTIBLE: u32 = 0x1000;
    /// Set by `NoBreakCodeStart` with sprite flag 0x80 (sprites spec 6.6).
    pub const NO_BREAK: u32 = 0x2000;
    pub const CAN_TURN: u32 = 0x10000;
    pub const CAN_MOVE: u32 = 0x20000;
    /// `movement.md` 2.
    pub const COLLISION: u32 = 0x40000;
    pub const IMMOVABLE: u32 = 0x80000;
    pub const GROUND_UNIT: u32 = 0x100000;
    pub const NO_COLLIDE: u32 = 0x200000;
    /// Read by the modified top speed.
    pub const SPEED_UPGRADE: u32 = 0x1000_0000;
    pub const COOLDOWN_UPGRADE: u32 = 0x2000_0000;
    /// Verified on real dumps (oracle layout `FLAGS`).
    pub const HALLUCINATION: u32 = 0x4000_0000;
}

/// The worker view of the unit unions (units with the units.dat worker flag).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WorkerFields {
    /// A carried powerup unit. Oracle: unverified.
    pub powerup: Slot,
    pub harvest_target_pos: crate::geom::Point,
    pub current_harvest_target: Slot,
    pub repair_timer: u16,
    pub is_harvesting: u8,
    pub carried_resources: u8,
    pub harvest_target: Slot,
    /// Links in a resource's queue of waiting workers. Oracle: unverified.
    pub prev_awaiting: Slot,
    pub next_awaiting: Slot,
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
    pub creep_timer: u8,
    pub upgrade_level: u8,
}

/// One unit.
///
/// The game overlays the worker, resource and building views in unions; they are kept apart
/// here because a few bytes per unit are cheaper than reasoning about which view is live.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unit {
    /// Position and movement, shared with bullets.
    pub flingy: Flingy,
    /// The unit type. Written only after the image's Init ran (`unit-creation.md` 3.2 step 5),
    /// so during Init it still holds the previous occupant's type.
    pub unit_id: UnitId,
    pub player: u8,
    /// Shields in 1/256.
    pub shields: i32,
    /// Energy in 1/256.
    pub energy: u16,
    /// Status flags, see [`status`].
    pub status_flags: u32,
    /// The turret, or [`Slot::NONE`]. A turret's own `subunit` names its parent (OpenBW).
    pub subunit: Slot,
    /// Movement state machine state (`movement.md` 4).
    pub movement_state: u8,
    pub order: OrderId,
    pub order_state: u8,
    /// The fog target's unit type (228 = none).
    pub order_fow_unit: u16,
    pub order_timer: u8,
    /// Main order gate wait (`kernel.md` 3.7).
    pub order_wait: u8,
    pub order_target: Target,
    /// The queued orders. later: the orders arena whose link set this list uses.
    pub order_queue: List,
    /// Bit 0: the queued order may interrupt (binary unit +0xd7, read by `NoBreakCodeEnd`;
    /// OpenBW `user_action_flags`, set whenever an order is issued).
    pub order_flags: u8,
    pub secondary_order: OrderId,
    pub secondary_order_state: u8,
    /// Secondary order wait (`kernel.md` 3.7).
    pub secondary_order_wait: u8,
    pub secondary_order_target: Target,
    /// Ground, air and spell weapon cooldowns.
    pub cooldowns: [u8; 3],
    /// Unit ids queued for building (228 = empty).
    pub build_queue: [u16; 5],
    pub current_build_slot: u8,
    pub remaining_build_time: u16,
    /// Hit point and shield gain per frame while building, in 1/256.
    pub build_gain: (u16, u16),
    pub previous_unit_id: u16,
    /// Drawn on creation (source 0x0F), `unit-creation.md` 3.2.
    pub wireframe_seed: u8,
    pub move_target_update_timer: u8,
    /// Removal countdown (hallucination lifetime and the like).
    pub death_timer: u16,
    /// `repulse_misc` (bit 0 is the per-slot repulse marker, `unit-creation.md` 7) and the
    /// repulse direction.
    pub repulse: (u8, u8),
    pub repulse_chunk: (u8, u8),
    /// `movement.md` 2: pathing flags and the collision counter.
    pub pathing_flags: u8,
    pub pathing_collision_counter: u8,
    /// Read by the modified top speed (iscript `Move`).
    pub stim_timer: u8,
    pub ensnare_timer: u8,
    pub worker: WorkerFields,
    pub resource: ResourceFields,
    pub building: BuildingFields,
}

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
            order_timer: 0,
            order_wait: 0,
            order_target: Target::default(),
            order_queue: List::EMPTY,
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
            wireframe_seed: 0,
            move_target_update_timer: 0,
            death_timer: 0,
            repulse: (0, 0),
            repulse_chunk: (0, 0),
            pathing_flags: 0,
            pathing_collision_counter: 0,
            stim_timer: 0,
            ensnare_timer: 0,
            worker: WorkerFields::default(),
            resource: ResourceFields::default(),
            building: BuildingFields::default(),
        }
    }
}

impl Unit {
    /// The two invisibility bits as a number 0..=3.
    pub const fn invisibility(&self) -> u32 {
        (self.status_flags & status::INVISIBILITY) >> 8
    }
}

/// The unit slots: records, the shared main-list link set and the slot allocator.
#[derive(Clone, Debug)]
pub struct Units {
    pub records: Box<[Unit]>,
    /// One link per slot, shared by the active, hidden, dying, revealer and free lists.
    pub links: Box<[Link]>,
    pub pool: UnitPool,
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
        }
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
