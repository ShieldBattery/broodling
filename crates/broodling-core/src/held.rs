//! State the engine carries without modelling it yet.
//!
//! A game imported mid-way (`crate::import`) holds everything the real game had, including state
//! of subsystems that are not built: hangars, trigger lists.
//! Nothing in the step reads these fields except to report that a
//! subsystem that does not exist would have acted on them. When a subsystem is built, its
//! fields move out of here into the records it owns.
//!
//! Every unit and bullet reference is a slot; every sprite reference is a slot of the engine's
//! sprite arena.

use crate::geom::Point;
use crate::list::Slot;

/// A unit's fields that no built subsystem reads or writes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UnitHeld {
    pub unk86: u8,
    pub attack_notify_timer: u8,
    pub ai_spell_flags: u8,
    pub unk106: u8,
    pub irradiated_by: Slot,
    pub irradiate_player: u8,
    pub unk125: u8,
    /// The high byte of the spread word whose low byte is `Unit::spread_index`.
    pub spread_high: u8,
    /// The AI pointer, as presence.
    pub has_ai: bool,
    pub hangar: Option<Hangar>,
    pub hangar_child: Option<HangarChild>,
    pub nydus_exit: Option<Slot>,
    pub powerup: Option<Powerup>,
    pub nuke_silo: Option<NukeSilo>,
    /// Resource view: the AI's use mark.
    pub ai_used_resource: u8,
}

/// A carrier's or reaver's hangar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hangar {
    pub first_inside: Slot,
    pub first_outside: Slot,
    pub inside_count: u8,
    pub outside_count: u8,
}

/// An interceptor's or scarab's place in its parent's hangar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HangarChild {
    pub parent: Slot,
    pub next: Slot,
    pub prev: Slot,
    pub is_outside: u8,
}

/// A powerup's origin and carrier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Powerup {
    pub origin: Point,
    pub carrier: Slot,
}

/// A nuclear silo's missile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NukeSilo {
    pub nuke: Slot,
    pub has_nuke: u32,
}

/// A bullet's unit-shaped fields, which no bullet behaviour built so far writes.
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

/// One trigger: its conditions, actions and players, as plain words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trigger {
    /// `(location, player, amount, unit_id, comparison, condition, kind, flags, mask)`.
    pub conditions: Vec<[u32; 9]>,
    /// `(location, string, sound, time, player, param, unit_id, action, modifier, flags, mask)`.
    pub actions: Vec<[u32; 11]>,
    pub flags: u32,
    pub players: [u8; 27],
    pub current_action: u8,
}

/// Game-wide state no built subsystem reads or writes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub custom_score: [u32; 12],
    pub player_forces: [u8; 8],
    pub force_flags: [u8; 4],
    pub countdown_timer: u32,
    pub leaderboard: [u8; 16],
    pub pauses_remaining: [u8; 8],
    pub team_game_main_player: [u8; 4],
    pub active_net_players: u8,
    pub player_randomization: [u32; 8],
    /// `(id, storm id, team)` of each of the 12 player records.
    pub player_records: Vec<(u32, u32, u8)>,
    pub is_paused: u32,
    pub draw_cursor_marker: u8,
    /// The trigger step's state beyond the melee timers (`triggers::Triggers`).
    pub trigger_current_player: u32,
    pub trigger_result_check_timer: u16,
    pub trigger_victory_states: [u8; 8],
    pub trigger_wait_active: [u8; 8],
    pub trigger_wait_timers: [u32; 8],
    pub trigger_lists: Vec<Vec<Trigger>>,
}
