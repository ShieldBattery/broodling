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

mod create;
mod finish;
mod speed;
pub mod strength;
mod transform;

pub(crate) use create::max_energy;

use crate::flingy::{Flingy, Target};
use crate::list::{Link, List, Slot};
use crate::unit_pool::UnitPool;
use broodling_rules::generated::units::BOUNDS;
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

/// The status effect fields `initialize_unit` zeroes as one block (`unit-timers.md` 2.1), except
/// stim and ensnare, which [`Unit`] keeps beside the speed code that reads them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatusEffects {
    /// Defensive matrix hit points left, in 1/256.
    pub matrix_absorb: u16,
    pub matrix: u8,
    pub lockdown: u8,
    pub irradiate: u8,
    /// Who the irradiate damage is credited to (+0x1A8), cleared when that unit dies or hides.
    pub irradiated_by: Slot,
    /// The player the irradiate damage is credited to (+0x1B0); 8 once an irradiate expires.
    pub irradiate_player: u8,
    pub stasis: u8,
    pub plague: u8,
    pub storm: u8,
    pub maelstrom: u8,
    pub acid_spore_count: u8,
    pub acid_spores: [u8; 9],
    /// Counts 0..=7; its wrap runs the status tick (`unit-timers.md` 3.2 step 5).
    pub cycle: u8,
    /// Cleared every frame (`unit-timers.md` 3.2 step 4).
    pub being_healed: u8,
}

/// The detection status of a unit whose detection is yet to be computed (vision.md 1.8).
pub const NOT_COMPUTED: u32 = 0x8000_0000;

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
    /// The queued orders, over the order pool's links (`orders`).
    pub order_queue: List,
    /// Queued orders whose rules `highlight` is not 0xFFFF (orders spec 1.1).
    pub order_queue_count: u8,
    /// The previous attacker (+0xB8), cleared when an order activates for a unit without AI.
    pub previous_attacker: Slot,
    /// The connected unit (+0xC0): a larva's hatchery, a nuke's ghost.
    pub connected: Slot,
    pub last_attacking_player: u8,
    /// Bit n: player n detects the unit (vision.md 1.8); [`NOT_COMPUTED`] after a cloak until
    /// the recompute that follows it. Read only while the unit has invisibility flags.
    pub detection_status: u32,
    /// Bit n: player n parasited the unit.
    pub parasites: u8,
    /// Blinded by Optical Flare.
    pub blind: u8,
    /// A hatchery's larva side weights (+0x128): left, top, right, bottom (placement.md 1.7).
    pub larva_weights: [i16; 4],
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
    /// Integer hit points before the last type change, 0 made 1 (+0xF2): a canceled Zerg
    /// building gives them back to its Drone (`construction.md` 1.5.6).
    pub previous_hp: u16,
    /// The damage flame state (+0xEB, `unit-timers.md` 3.8): the main image's flame states
    /// with no flames shown, one less for each flame step.
    pub overlay_state: u8,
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
    /// The other status effects (`unit-timers.md` 2.1).
    pub effects: StatusEffects,
    /// The unit's path record, if it has one (pathfinding.md 1.2).
    pub path: Option<crate::path::PathId>,
    /// The cached terrain clearance rect (pathfinding.md 1.8.3; unit +0x194 in 64-bit).
    pub clearance: crate::finder::Rect,
    /// `invisibility_effects` (vision.md 1.9): the effects keeping the unit cloaked this frame,
    /// counted up by the order bodies and zeroed by passes 8 and 10 and at death.
    pub invisibility_effects: u8,
    pub worker: WorkerFields,
    pub resource: ResourceFields,
    pub building: BuildingFields,
    pub powerup: PowerupFields,
    /// The command card shown (+0xD8): the type once complete, 0xE4 to 0xF4 for the special
    /// cards (`unit_set_buttons_if_allowed`).
    pub buttons: u16,
    /// Kills credited (+0xD3), saturating at 255, and the rank (+0xD2), which only loading and
    /// EUD write; both zeroed at creation.
    pub kills: u8,
    pub rank: u8,
    /// The computer AI's air and ground strength (+0x1D0, +0x1D2; [`strength`]). Not reset at
    /// creation: a new unit keeps its slot's old values until it completes.
    pub strength: (u16, u16),
    /// What the unit's AI pointer (+0x1C8) names (`computer-ai.md` 2.1); creation clears it.
    pub ai: crate::ai::UnitAi,
    /// The computer AI's spell target marks, cleared at the unit's next gated order step.
    pub ai_spell_flags: u8,
    /// A resource's computer AI use mark (resource view).
    pub ai_used_resource: u8,
    /// Fields the real game keeps that nothing in the step reads (`crate::held`).
    pub held: crate::held::UnitHeld,
    /// The next 3x3-area bullet's spread table index (unit +0x1C0, low byte; `weapons.md` 1.4
    /// behavior 8).
    pub spread_index: u8,
    /// A rally-capable building's rally point and unit (+0x170, +0x178; `production.md` 1.5).
    pub rally: Target,
    /// A transport's passenger slots (+0xF4 and the high bits at +0x1C2): unique ids, 0 empty
    /// (`unit-modes.md` 1.2).
    pub passengers: [u32; 8],
    /// A Vulture's spider mines (+0x108; special-units.md 1.2).
    pub mine_count: u8,
    /// A Ghost's nuke target dot while it tracks a missile (+0x128): a lone sprite's sprite.
    pub nuke_dot: Slot,
    /// A Carrier's or Reaver's completed children in the hangar, newest first (+0x108 head,
    /// +0x118 count; special-units.md 1.4), over [`Units::hangar_links`].
    pub hangar_inside: List,
    /// A Carrier's or Reaver's children in flight, newest first (+0x110 head, +0x119 count).
    pub hangar_outside: List,
    /// An Interceptor's or Scarab's Carrier or Reaver, from its creation; none once orphaned
    /// (child +0x108).
    pub hangar_parent: Slot,
    /// An Interceptor or Scarab is in flight (child +0x120: 1 out, 0 in the hangar).
    pub hangar_in_flight: bool,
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
            move_target_update_timer: 0,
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
    pub kind_bits: [Box<[u64]>; 2],
    /// Per unit type, how many slots hold it, free slots included.
    pub type_slots: Box<[u16]>,
    /// The largest collision extent on each side, `[left, top, right, bottom]`, over the types
    /// some slot holds: a bound on every unit in the finder (`unit-finder.md` 8).
    pub(crate) max_extent: [i16; 4],
    // The three fields above are derived from the records' unit types: every write of a type
    // goes through `Units::set_unit_id`, and an import calls `Units::rebuild_type_index`.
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
            type_slots: {
                let mut t = vec![0; BOUNDS.len()];
                t[0] = n as u16;
                t.into_boxed_slice()
            },
            max_extent: BOUNDS[0],
        }
    }

    /// Set a slot's unit type, keeping the kind bits, the type counts and the extent bound.
    pub fn set_unit_id(&mut self, slot: Slot, id: UnitId) {
        let old = core::mem::replace(&mut self.records[slot.index()].unit_id, id);
        let (word, bit) = (slot.index() / 64, 1u64 << (slot.index() % 64));
        for kind in TypeKind::ALL {
            let bits = &mut self.kind_bits[kind as usize][word];
            if kind.holds(id) {
                *bits |= bit;
            } else {
                *bits &= !bit;
            }
        }
        if old != id {
            self.type_slots[old.index()] -= 1;
            self.type_slots[id.index()] += 1;
            if self.type_slots[old.index()] == 0 {
                self.max_extent = self.present_extent();
            } else if self.type_slots[id.index()] == 1 {
                let b = BOUNDS[id.index()];
                for (m, e) in self.max_extent.iter_mut().zip(b) {
                    *m = (*m).max(e);
                }
            }
        }
    }

    /// The largest extent on each side over the types some slot holds.
    fn present_extent(&self) -> [i16; 4] {
        let mut m = [0; 4];
        for (t, _) in self.type_slots.iter().enumerate().filter(|&(_, &n)| n > 0) {
            for (m, e) in m.iter_mut().zip(BOUNDS[t]) {
                *m = (*m).max(e);
            }
        }
        m
    }

    /// The largest collision extent on each side, `[left, top, right, bottom]`, of any unit:
    /// at least that of every unit in the finder.
    pub fn max_extent(&self) -> [i32; 4] {
        self.max_extent.map(i32::from)
    }

    /// Recompute the kind bits, the type counts and the extent bound from the records.
    pub fn rebuild_type_index(&mut self) {
        self.kind_bits.iter_mut().for_each(|b| b.fill(0));
        self.type_slots.fill(0);
        for (i, r) in self.records.iter().enumerate() {
            for kind in TypeKind::ALL.into_iter().filter(|k| k.holds(r.unit_id)) {
                self.kind_bits[kind as usize][i / 64] |= 1 << (i % 64);
            }
            self.type_slots[r.unit_id.index()] += 1;
        }
        self.max_extent = self.present_extent();
    }

    /// Whether the kind bits, the type counts and the extent bound agree with the records.
    pub fn type_index_agrees(&self) -> bool {
        let mut counts = vec![0u16; BOUNDS.len()];
        for r in &self.records {
            counts[r.unit_id.index()] += 1;
        }
        *counts == *self.type_slots
            && self.max_extent == self.present_extent()
            && self.records.iter().enumerate().all(|(i, r)| {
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
    fn the_extent_bound_follows_the_types_present() {
        let mut u = Units::new(4);
        assert_eq!(u.max_extent(), BOUNDS[0].map(i32::from));
        // A Xel'Naga Temple (0xCC) raises the bound and lowers it again when its slot is retyped.
        u.set_unit_id(Slot::new(1), UnitId(0xcc));
        assert_eq!(u.max_extent(), [128, 64, 127, 63]);
        u.set_unit_id(Slot::new(2), UnitId(0x6a));
        u.set_unit_id(Slot::new(1), UnitId(0x00));
        assert_eq!(u.max_extent(), [58, 41, 58, 41]);
        assert!(u.type_index_agrees());
    }
}
