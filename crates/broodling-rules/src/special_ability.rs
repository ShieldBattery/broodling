//! Named bits of units.dat's special-ability flag word (`units::SPECIAL_ABILITY_FLAGS`).
//!
//! Names follow the standard units.dat editors. The engine reads the word only through these
//! constants; other flag words (unit status, tile, weapon) have their own definitions.

/// A structure.
pub const BUILDING: u32 = 0x1;
/// An addon attached to a structure (Comsat Station, Nuclear Silo, and so on).
pub const ADDON: u32 = 0x2;
/// Moves through the air.
pub const FLYER: u32 = 0x4;
/// A worker (SCV, Probe, Drone).
pub const WORKER: u32 = 0x8;
/// A subunit, such as a turret riding on a base unit.
pub const SUBUNIT: u32 = 0x10;
/// A structure that can lift off.
pub const FLYING_BUILDING: u32 = 0x20;
/// A hero unit.
pub const HERO: u32 = 0x40;
/// Regenerates hit points.
pub const REGENERATES_HP: u32 = 0x80;
/// Plays its idle animation.
pub const ANIMATED_IDLE: u32 = 0x100;
/// Can be cloaked.
pub const CLOAKABLE: u32 = 0x200;
/// Two units hatch from one egg.
pub const TWO_UNITS_IN_ONE_EGG: u32 = 0x400;
/// A single entity that is not selected or targeted like a unit (powerups, for instance).
pub const SINGLE_ENTITY: u32 = 0x800;
/// Accepts resource deliveries.
pub const RESOURCE_DEPOT: u32 = 0x1000;
/// Holds minerals or gas.
pub const RESOURCE_CONTAINER: u32 = 0x2000;
/// A robotic unit.
pub const ROBOTIC_UNIT: u32 = 0x4000;
/// Detects cloaked units.
pub const DETECTOR: u32 = 0x8000;
/// An organic unit.
pub const ORGANIC_UNIT: u32 = 0x10000;
/// Must be placed on creep.
pub const REQUIRES_CREEP: u32 = 0x20000;
/// Unused bit.
pub const UNUSED: u32 = 0x40000;
/// Must be placed within psi power.
pub const REQUIRES_PSI: u32 = 0x80000;
/// Can burrow.
pub const BURROWABLE: u32 = 0x100000;
/// Has energy and casts spells.
pub const SPELLCASTER: u32 = 0x200000;
/// Permanently cloaked.
pub const PERMANENT_CLOAK: u32 = 0x400000;
/// Can be picked up as an item.
pub const PICKUP_ITEM: u32 = 0x800000;
/// Ignores the supply check when produced.
pub const IGNORE_SUPPLY_CHECK: u32 = 0x1000000;
/// Uses the medium selection and health overlays.
pub const USE_MEDIUM_OVERLAYS: u32 = 0x2000000;
/// Uses the large selection and health overlays.
pub const USE_LARGE_OVERLAYS: u32 = 0x4000000;
/// Reacts to being attacked.
pub const BATTLE_REACTIONS: u32 = 0x8000000;
/// Attacks automatically without orders.
pub const FULL_AUTO_ATTACK: u32 = 0x10000000;
/// Cannot be damaged.
pub const INVINCIBLE: u32 = 0x20000000;
/// A mechanical unit.
pub const MECHANICAL: u32 = 0x40000000;
/// Produces units.
pub const PRODUCES_UNITS: u32 = 0x80000000;
