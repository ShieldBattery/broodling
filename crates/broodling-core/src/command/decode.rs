//! Command bytes as the game reads them (`docs/spec/commands.md` 2): each command's length from
//! the game's table, and the decoding of one command into a [`Command`].

use super::{Command, HotkeyAction, Point};
use crate::unit_pool::UnitTag;
use broodling_rules::{OrderId, TechId, UnitId, UpgradeId};

/// The total length of a command including its id byte, from `game_command_length` (spec 2.1).
/// `count` is the byte after the id, needed only by the select family. `None` means the game has
/// no handler for the id: a live turn stops there (`process_commands`) and no replay
/// holds one. Sync (0x37) is seven bytes in a turn (`send_sync_command`); a replay
/// never holds it.
pub fn command_length(id: u8, count: Option<u8>) -> Option<usize> {
    Some(match id {
        0x09..=0x0b => 2 + 2 * usize::from(count?),
        0x63..=0x65 => 2 + 4 * usize::from(count?),
        0x05 | 0x08 | 0x10 | 0x11 | 0x18 | 0x19 | 0x1b | 0x1c | 0x1d | 0x24 | 0x27 | 0x2a
        | 0x2e | 0x31 | 0x33 | 0x34 | 0x36 | 0x5a => 1,
        0x0f | 0x1a | 0x1e | 0x21 | 0x22 | 0x25 | 0x26 | 0x28 | 0x2b | 0x2c | 0x2d | 0x30
        | 0x32 | 0x55 | 0x57 | 0x5f => 2,
        0x0d | 0x13 | 0x1f | 0x20 | 0x23 | 0x29 | 0x35 => 3,
        0x66 => 4,
        0x0e | 0x12 | 0x2f | 0x58 | 0x5d | 0x62 => 5,
        0x37 => 7,
        0x0c => 8,
        0x14 | 0x56 => 10,
        0x15 => 11,
        0x60 => 12,
        0x61 => 13,
        0x06 | 0x07 => 0x21,
        0x5c => 0x52,
        _ => return None,
    })
}

pub(crate) fn u16_at(b: &[u8], at: usize) -> u16 {
    b.get(at..at + 2)
        .map_or(0, |s| u16::from_le_bytes([s[0], s[1]]))
}

pub(crate) fn u32_at(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4)
        .map_or(0, |s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn byte_at(b: &[u8], at: usize) -> u8 {
    b.get(at).copied().unwrap_or(0)
}

fn point_at(b: &[u8], at: usize) -> Point {
    Point {
        x: u16_at(b, at) as i16,
        y: u16_at(b, at + 2) as i16,
    }
}

/// The tags of a select command (0x09 to 0x0b with 2-byte tags, 0x63 to 0x65 with 4-byte ones),
/// without allocating: `out` gets at most 13 of them (more than 12 is refused by every handler,
/// so a 13th is all that is ever needed). Returns the command's own count.
pub fn select_tags(b: &[u8], out: &mut [u32; 13]) -> usize {
    let wide = matches!(byte_at(b, 0), 0x63..=0x65);
    let count = usize::from(byte_at(b, 1));
    for (i, o) in out.iter_mut().enumerate().take(count) {
        let at = 2 + i * if wide { 4 } else { 2 };
        *o = if wide {
            u32_at(b, at)
        } else {
            u32::from(u16_at(b, at))
        };
    }
    count
}

fn tags(b: &[u8]) -> Vec<UnitTag> {
    let wide = matches!(byte_at(b, 0), 0x63..=0x65);
    let count = usize::from(byte_at(b, 1));
    (0..count)
        .map(|i| {
            let at = 2 + i * if wide { 4 } else { 2 };
            UnitTag::from_raw(if wide {
                u32_at(b, at)
            } else {
                u32::from(u16_at(b, at))
            })
        })
        .collect()
}

/// Decodes one command. `b` is the whole command, id first, of exactly the length
/// [`command_length`] gave. Only the select family allocates (its tag list).
pub fn decode_command(b: &[u8]) -> Command {
    let id = byte_at(b, 0);
    let queued = || byte_at(b, 1) != 0;
    match id {
        0x09 | 0x63 => Command::Select { tags: tags(b) },
        0x0a | 0x64 => Command::SelectAdd { tags: tags(b) },
        0x0b | 0x65 => Command::SelectRemove { tags: tags(b) },
        0x0c => Command::Build {
            order: OrderId(byte_at(b, 1)),
            tile: point_at(b, 2),
            unit_type: UnitId(u16_at(b, 6)),
        },
        0x0d => Command::SharedVision { mask: u16_at(b, 1) },
        0x0e => Command::Alliance {
            values: u32_at(b, 1),
        },
        0x0f => Command::GameSpeed {
            speed: byte_at(b, 1),
        },
        0x12 => Command::Cheat {
            flags: u32_at(b, 1),
        },
        0x13 => Command::Hotkey {
            action: match byte_at(b, 1) {
                0 => HotkeyAction::Assign,
                1 => HotkeyAction::Recall,
                2 => HotkeyAction::Add,
                other => HotkeyAction::Other(other),
            },
            group: byte_at(b, 2),
        },
        0x14 => Command::RightClick {
            pos: point_at(b, 1),
            target: UnitTag::from_raw(u32::from(u16_at(b, 5))),
            fow_type: UnitId(u16_at(b, 7)),
            queued: byte_at(b, 9) != 0,
        },
        0x60 => Command::RightClick {
            pos: point_at(b, 1),
            target: UnitTag::from_raw(u32_at(b, 5)),
            fow_type: UnitId(u16_at(b, 9)),
            queued: byte_at(b, 11) != 0,
        },
        0x15 => Command::TargetedOrder {
            pos: point_at(b, 1),
            target: UnitTag::from_raw(u32::from(u16_at(b, 5))),
            fow_type: UnitId(u16_at(b, 7)),
            order: OrderId(byte_at(b, 9)),
            queued: byte_at(b, 10) != 0,
        },
        0x61 => Command::TargetedOrder {
            pos: point_at(b, 1),
            target: UnitTag::from_raw(u32_at(b, 5)),
            fow_type: UnitId(u16_at(b, 9)),
            order: OrderId(byte_at(b, 11)),
            queued: byte_at(b, 12) != 0,
        },
        0x18 => Command::CancelConstruction,
        0x19 => Command::CancelMorph,
        0x1a => Command::Stop { queued: queued() },
        0x1b => Command::CarrierStop,
        0x1c => Command::ReaverStop,
        0x1d => Command::OrderNothing,
        0x1e => Command::ReturnCargo { queued: queued() },
        0x1f => Command::Train {
            unit_type: UnitId(u16_at(b, 1)),
        },
        0x20 => Command::CancelTrain { slot: u16_at(b, 1) },
        0x21 => Command::Cloak { queued: queued() },
        0x22 => Command::Decloak { queued: queued() },
        0x23 => Command::UnitMorph {
            unit_type: UnitId(u16_at(b, 1)),
        },
        0x25 => Command::Unsiege { queued: queued() },
        0x26 => Command::Siege { queued: queued() },
        0x27 => Command::TrainFighter,
        0x28 => Command::UnloadAll { queued: queued() },
        0x29 => Command::Unload {
            passenger: UnitTag::from_raw(u32::from(u16_at(b, 1))),
        },
        0x62 => Command::Unload {
            passenger: UnitTag::from_raw(u32_at(b, 1)),
        },
        0x2a => Command::MergeArchon,
        0x2b => Command::HoldPosition { queued: queued() },
        0x2c => Command::Burrow { queued: queued() },
        0x2d => Command::Unburrow { queued: queued() },
        0x2e => Command::CancelNuke,
        0x2f => Command::LiftOff {
            pos: point_at(b, 1),
        },
        0x30 => Command::Research {
            tech: TechId(byte_at(b, 1)),
        },
        0x31 => Command::CancelResearch,
        0x32 => Command::Upgrade {
            upgrade: UpgradeId(byte_at(b, 1)),
        },
        0x33 => Command::CancelUpgrade,
        0x34 => Command::CancelAddon,
        0x35 => Command::BuildingMorph {
            unit_type: UnitId(u16_at(b, 1)),
        },
        0x36 => Command::Stim,
        0x57 => Command::LeaveGame {
            reason: byte_at(b, 1),
        },
        0x5a => Command::MergeDarkArchon,
        id => Command::NoEffect { id },
    }
}
