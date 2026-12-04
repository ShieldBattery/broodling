//! Unit, bullet and game fields kept apart from the main records: mostly state the real game holds
//! that no simulation code reads, carried so that a game imported mid-way (`crate::import`) holds
//! everything the real game had. Each struct says which of its fields the engine does use.
//!
//! Every unit and bullet reference is a slot; every sprite reference is a slot of the engine's
//! sprite arena.

/// A unit's held fields. The computer AI's (`ai`, `ai_spell_flags`, `ai_used_resource`) are read
/// and written in the step, outside the AI too. Creation zeroes `spread_high` and `unk125`;
/// nothing reads them, `unk86`, `attack_notify_timer` or `unk106`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UnitHeld {
    pub unk86: u8,
    pub attack_notify_timer: u8,
    /// The computer AI's spell target marks, cleared at the unit's next gated order step.
    pub ai_spell_flags: u8,
    pub unk106: u8,
    pub unk125: u8,
    /// The high byte of the spread word whose low byte is `Unit::spread_index`.
    pub spread_high: u8,
    /// What the unit's AI pointer names (`computer-ai.md` 2.1).
    pub ai: crate::ai::UnitAi,
    /// Resource view: the AI's use mark.
    pub ai_used_resource: u8,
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

/// Game-wide held state. The live game (`crate::live`) keeps the pause state (`pauses_remaining`,
/// `is_paused`) and writes `active_net_players`; the rest is only carried.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub player_forces: [u8; 8],
    pub force_flags: [u8; 4],
    pub pauses_remaining: [u8; 8],
    pub active_net_players: u8,
    pub player_randomization: [u32; 8],
    /// `(id, storm id, team)` of each of the 12 player records.
    pub player_records: Vec<(u32, u32, u8)>,
    pub is_paused: u32,
    pub draw_cursor_marker: u8,
}
