//! Player commands as the simulation takes them: typed, with the player already resolved.
//!
//! One command's bytes are decoded here (`decode`), since a live game hands the engine raw turns;
//! a replay's record framing is `broodling-load`'s business (`docs/spec/commands.md` sections 1
//! and 2 say what the game reads). Here too: the data a frame's batch carries, the pure rules for
//! unit tags, and each command's execution.

use broodling_rules::{OrderId, TechId, UnitId, UpgradeId};

use crate::unit_pool::UnitTag;

/// Unit capacity at or below which tags use 11 bits for the slot (`docs/spec/commands.md` 2.2).
const LEGACY_TAG_CAPACITY: u32 = 1700;

/// The width in bits of the slot field of a tag: 13 above a unit capacity of 1700, else 11.
pub const fn tag_shift(unit_capacity: u32) -> u32 {
    if unit_capacity > LEGACY_TAG_CAPACITY {
        13
    } else {
        11
    }
}

/// A tag taken apart. Neither part is checked against any pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TagParts {
    /// The pool slot, or `None` for a slot field of 0 (no valid client sends it).
    pub slot: Option<u32>,
    /// Everything above the slot field. The game compares it in full with the unit's 5-bit use
    /// counter, so a value above 31 never matches.
    pub use_counter: u32,
}

/// Splits a tag into slot and use counter for the given slot-field width (see [`tag_shift`]).
pub const fn split_tag(tag: UnitTag, shift: u32) -> TagParts {
    let raw = tag.raw();
    let field = raw & ((1 << shift) - 1);
    TagParts {
        slot: field.checked_sub(1),
        use_counter: raw >> shift,
    }
}

/// What a hotkey command does with its group (`docs/spec/commands.md` 3.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotkeyAction {
    Assign,
    Recall,
    Add,
    /// Any other operation byte; the game does nothing.
    Other(u8),
}

/// A point or tile coordinate pair. Right click compares them as unsigned, lift off as signed:
/// the bits are the command's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    pub x: i16,
    pub y: i16,
}

/// One command a simulation can act on. Legacy and extended wire forms decode to the same
/// variant. A `queued` flag is the wire byte being non-zero.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// 0x09 / 0x63. The count is not limited here; the game ignores more than 12.
    Select { tags: Vec<UnitTag> },
    /// 0x0a / 0x64.
    SelectAdd { tags: Vec<UnitTag> },
    /// 0x0b / 0x65.
    SelectRemove { tags: Vec<UnitTag> },
    /// 0x0c. Offsets are from `broodrep`, not checked byte by byte in the binary.
    Build {
        order: OrderId,
        tile: Point,
        unit_type: UnitId,
    },
    /// 0x0d. `mask` is the wire `u16`; the game reads its low byte.
    SharedVision { mask: u16 },
    /// 0x0e: twelve 2-bit alliance values.
    Alliance { values: u32 },
    /// 0x0f. Changes nothing here: the trigger step's frame delay, the one thing a speed
    /// reaches, comes from the setup (`trigger_frame_ms`).
    GameSpeed { speed: u8 },
    /// 0x12. Acts only in a game whose template allows cheats, outside multiplayer.
    Cheat { flags: u32 },
    /// 0x13.
    Hotkey { action: HotkeyAction, group: u8 },
    /// 0x14 / 0x60. `fow_type` is the unit type of a fogged target (0xe4 means none).
    RightClick {
        pos: Point,
        target: UnitTag,
        fow_type: UnitId,
        queued: bool,
    },
    /// 0x15 / 0x61.
    TargetedOrder {
        pos: Point,
        target: UnitTag,
        fow_type: UnitId,
        order: OrderId,
        queued: bool,
    },
    /// 0x18.
    CancelConstruction,
    /// 0x19.
    CancelMorph,
    /// 0x1a.
    Stop { queued: bool },
    /// 0x1b.
    CarrierStop,
    /// 0x1c.
    ReaverStop,
    /// 0x1d.
    OrderNothing,
    /// 0x1e.
    ReturnCargo { queued: bool },
    /// 0x1f.
    Train { unit_type: UnitId },
    /// 0x20. 0xfe is "the last queued unit", 0xff nothing.
    CancelTrain { slot: u16 },
    /// 0x21.
    Cloak { queued: bool },
    /// 0x22.
    Decloak { queued: bool },
    /// 0x23.
    UnitMorph { unit_type: UnitId },
    /// 0x25.
    Unsiege { queued: bool },
    /// 0x26.
    Siege { queued: bool },
    /// 0x27.
    TrainFighter,
    /// 0x28.
    UnloadAll { queued: bool },
    /// 0x29 / 0x62. The tag names the passenger.
    Unload { passenger: UnitTag },
    /// 0x2a.
    MergeArchon,
    /// 0x2b.
    HoldPosition { queued: bool },
    /// 0x2c.
    Burrow { queued: bool },
    /// 0x2d.
    Unburrow { queued: bool },
    /// 0x2e.
    CancelNuke,
    /// 0x2f. Signed pixels.
    LiftOff { pos: Point },
    /// 0x30.
    Research { tech: TechId },
    /// 0x31.
    CancelResearch,
    /// 0x32.
    Upgrade { upgrade: UpgradeId },
    /// 0x33.
    CancelUpgrade,
    /// 0x34.
    CancelAddon,
    /// 0x35.
    BuildingMorph { unit_type: UnitId },
    /// 0x36.
    Stim,
    /// 0x57. In a replay it eliminates the player, so it is simulation input.
    LeaveGame { reason: u8 },
    /// 0x5a.
    MergeDarkArchon,
    /// A command the game reads and then does nothing with in a replay: keep alive, save and load,
    /// restart, pause, resume, latency, replay speed, minimap ping, chat, and ids with a length
    /// but no handler (0x24). The id is kept so a reader can count them.
    NoEffect { id: u8 },
    /// Not a command of the stream. The loader puts it in a batch that SC:R's replay reader
    /// holds past 512 bytes, before the record from which that reader runs stale buffers
    /// instead of the commands (`commands.md` 1.1). The engine runs the whole batch, as the game
    /// was played, and this marks the run inexact.
    StaleBatch,
}

/// A command and the player it runs as: the player id the game gets from the command's user byte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerCommand {
    pub player: u8,
    pub command: Command,
}

/// One batch: every consecutive record of the stream with the same frame tag, in file order.
/// The engine runs at most one batch per step, so batches are never merged across the stream or
/// reordered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameCommands {
    pub frame: u32,
    pub commands: Vec<PlayerCommand>,
}

pub(crate) mod decode;
mod exec;
mod group;
mod right_click;
mod simple;
mod targeted;

pub use decode::{command_length, decode_command, select_tags};
pub(crate) use right_click::{can_rally, is_mineral_field, race_of};

#[cfg(test)]
mod tests;
