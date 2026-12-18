//! The flingy part shared by units and bullets: position and movement state.
//!
//! Field meanings follow the oracle's decoding of the real record (`broodling-oracle`
//! `snapshot::Flingy`) and `movement.md` section 2. Fixed-point fields keep the game's formats:
//! speeds and exact positions in 1/256 pixels.

use crate::geom::{self, Point};
use crate::list::Slot;
use broodling_rules::FlingyId;

/// A point and an optional unit: the shape of every order and movement target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Target {
    pub pos: Point,
    /// A unit slot, or [`Slot::NONE`].
    pub unit: Slot,
}

/// Movement flag bits (`movement.md` 2).
pub mod flags {
    /// A turn is pending.
    pub const TURN_PENDING: u8 = 0x01;
    /// Moving.
    pub const MOVING: u8 = 0x02;
    /// Coasting to a stop point.
    pub const COASTING: u8 = 0x04;
    /// No walk animation; also the flag the attack code reads to refuse a new attack, cleared
    /// by `GotoRepeatAttack` and run-to-idle (binary: `flingy_flags &= 0xf7`).
    pub const NO_WALK_ANIM_OR_ATTACKING: u8 = 0x08;
    /// Path-end hint: set when the path's waypoint is updated, cleared when the next waypoint is
    /// the move target.
    pub const PATH_END_A: u8 = 0x10;
    /// A queued order follows.
    pub const QUEUED_ORDER_FOLLOWS: u8 = 0x20;
    /// Path-end hint: the next waypoint is within 16 of the path's destination.
    pub const PATH_END_B: u8 = 0x40;
}

/// Movement state of a unit or bullet.
///
/// Laid out under `#[repr(C)]` in 64 bytes with `facing_target`, `move_target`, `position` and
/// `sprite` at the tail so they sit adjacent to the hot `Unit` fields that follow `flingy`.
/// `Debug` preserves the canonical field order.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Flingy {
    /// Hit points in 1/256 (`thingy` hp; a bullet's is unused but present).
    pub hp: i32,
    /// Top speed in force, 1/256 pixels per frame.
    pub top_speed: u32,
    pub current_speed: i32,
    pub next_speed: i32,
    /// Position in 1/256 pixels.
    pub exact_position: (i32, i32),
    /// Per-axis velocity, 1/256 pixels per frame.
    pub velocity: (i32, i32),
    /// Movement flags, see [`flags`].
    pub flags: u8,
    /// Movement control kind (flingy.dat), `movement.md` 5.3.
    pub movement_type: u8,
    /// The direction the unit faces (0..=255).
    pub facing: u8,
    /// Movement direction (OpenBW `next_velocity_direction`).
    pub movement_direction: u8,
    /// The direction velocity is computed from (OpenBW `current_velocity_direction`).
    pub new_direction: u8,
    /// The direction being turned towards (OpenBW `desired_velocity_direction`).
    pub target_direction: u8,
    /// Turn rate in force (flingy.dat turn radius until modified).
    pub turn_rate: u8,
    /// Order signal bits, set and cleared by `SignalOrder` / `OrderDone` and the warp flash.
    pub order_signal: u8,
    pub next_waypoint: Point,
    pub acceleration: u16,
    /// The flingy type (flingy.dat row).
    pub flingy_id: FlingyId,
    /// The facing target (OpenBW `next_target_waypoint`; written by `SetSpawnFrame` and every
    /// direction set).
    pub facing_target: Point,
    pub move_target: Target,
    /// Position in pixels.
    pub position: Point,
    /// The sprite, or [`Slot::NONE`] once it is gone (sprites spec 3.5).
    pub sprite: Slot,
}

const _: () = assert!(size_of::<Flingy>() == 64);

impl core::fmt::Debug for Flingy {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let Self {
            exact_position,
            top_speed,
            current_speed,
            next_speed,
            velocity,
            hp,
            flingy_id,
            acceleration,
            next_waypoint,
            facing_target,
            flags,
            facing,
            turn_rate,
            movement_direction,
            movement_type,
            new_direction,
            target_direction,
            order_signal,
            move_target,
            position,
            sprite,
        } = self;
        f.debug_struct("Flingy")
            .field("flingy_id", flingy_id)
            .field("sprite", sprite)
            .field("hp", hp)
            .field("flags", flags)
            .field("facing", facing)
            .field("turn_rate", turn_rate)
            .field("movement_direction", movement_direction)
            .field("movement_type", movement_type)
            .field("new_direction", new_direction)
            .field("target_direction", target_direction)
            .field("position", position)
            .field("exact_position", exact_position)
            .field("top_speed", top_speed)
            .field("current_speed", current_speed)
            .field("next_speed", next_speed)
            .field("velocity", velocity)
            .field("acceleration", acceleration)
            .field("move_target", move_target)
            .field("next_waypoint", next_waypoint)
            .field("facing_target", facing_target)
            .field("order_signal", order_signal)
            .finish()
    }
}

impl Default for Flingy {
    fn default() -> Self {
        Self {
            flingy_id: FlingyId(0),
            sprite: Slot::NONE,
            hp: 0,
            flags: 0,
            facing: 0,
            turn_rate: 0,
            movement_direction: 0,
            movement_type: 0,
            new_direction: 0,
            target_direction: 0,
            position: Point::default(),
            exact_position: (0, 0),
            top_speed: 0,
            current_speed: 0,
            next_speed: 0,
            velocity: (0, 0),
            acceleration: 0,
            move_target: Target::default(),
            next_waypoint: Point::default(),
            facing_target: Point::default(),
            order_signal: 0,
        }
    }
}

impl Flingy {
    /// `set_flingy_move_target`: only if the point differs, the move target (with
    /// no unit) and the next waypoint, coasting cleared and a turn pending. The facing target is
    /// untouched.
    pub fn set_move_target(&mut self, p: Point) {
        if self.move_target.pos == p {
            return;
        }
        self.move_target.pos = p;
        self.move_target.unit = Slot::NONE;
        self.next_waypoint = p;
        self.flags = (self.flags & !flags::COASTING) | flags::TURN_PENDING;
    }

    /// Set the speed as `flingy_set_speed` does (used by iscript `Move`):
    /// next speed always; current speed and velocity only if the current speed changes.
    pub fn set_speed(&mut self, speed: i32) {
        self.next_speed = speed;
        if self.current_speed != speed {
            self.current_speed = speed;
            self.velocity = geom::velocity(self.new_direction, speed);
        }
    }
}
