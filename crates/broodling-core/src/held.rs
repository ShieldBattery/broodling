//! Unit, bullet and game fields the real game keeps that nothing in the engine's step reads,
//! carried so that a game imported mid-way (`crate::import`) holds everything the real game had.
//!
//! Every unit and bullet reference is a slot; every sprite reference is a slot of the engine's
//! sprite arena.

/// A unit's held fields. Creation zeroes `spread_high` and `unk125`; nothing reads any of them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UnitHeld {
    pub unk86: u8,
    pub attack_notify_timer: u8,
    pub unk106: u8,
    pub unk125: u8,
    /// The high byte of the spread word whose low byte is `Unit::spread_index`.
    pub spread_high: u8,
}

/// A bullet's unit-shaped fields. Creation resets them and nothing in the step reads them;
/// ShieldBattery's state hash includes `order_timer`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BulletHeld {
    pub order_state: u8,
    pub order_signal: u8,
    pub order_fow_unit: u16,
    pub order_timer: u8,
    pub cooldowns: [u8; 3],
}

impl Default for BulletHeld {
    /// A new bullet's: the fog unit type reads 228 (none) in every capture.
    fn default() -> Self {
        Self {
            order_state: 0,
            order_signal: 0,
            order_fow_unit: 228,
            order_timer: 0,
            cooldowns: [0; 3],
        }
    }
}

/// Game-wide held state: only carried.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub player_forces: [u8; 8],
    pub force_flags: [u8; 4],
    pub player_randomization: [u32; 8],
    /// `(id, storm id, team)` of each of the 12 player records.
    pub player_records: Vec<(u32, u32, u8)>,
    pub draw_cursor_marker: u8,
}
