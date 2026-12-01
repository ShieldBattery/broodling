//! Decodes a replay's raw command section into [`FrameCommands`], as the game reads it
//! (`docs/spec/commands.md` sections 1.1, 2 and 9).
//!
//! The stream is a run of records: frame tag (`u32`), size (`u8`), then that many bytes of
//! commands, each a user byte, an id byte and the command's body. The length of a command comes
//! from the game's table, never from the record. Consecutive records with one frame tag form one
//! batch. Unit tags are kept raw: their width only matters when a tag is looked up
//! (`broodling_core::command::split_tag`).

use broodling_core::command::{Command, FrameCommands, HotkeyAction, PlayerCommand, Point};
use broodling_core::unit_pool::UnitTag;
use broodling_rules::{OrderId, TechId, UnitId, UpgradeId};
use broodrep::Player;

mod stale;
#[cfg(test)]
mod tests;

use stale::{BatchRead, StaticBatch};

/// Why a command stream was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CommandError {
    /// The stream or a record ends inside a frame header or a command.
    #[error("command stream is truncated at byte {offset} (frame {frame})")]
    Truncated { frame: u32, offset: usize },
    /// An id the game has no replay length for, so no replay it wrote has one (spec 2.1), and
    /// neither do ids 0x37, 0x5d, 0x5f and 0x66, which are never recorded.
    #[error("command id {id:#04x} cannot occur in a replay (frame {frame}, byte {offset})")]
    UnwritableId { frame: u32, id: u8, offset: usize },
    /// Fewer than the 5 bytes of a record header remain.
    #[error("{left} stray bytes after the last command record, at byte {offset}")]
    TrailingBytes { offset: usize, left: usize },
    /// A held batch that outgrew the static buffers, whose run the engine cannot know (spec 1.1).
    #[error("the held batch of frame {frame} outgrew the batch buffers")]
    StaleBatch { frame: u32 },
}

/// Maps the user byte of a command to a player id, as the game does: the first of the replay's
/// slots whose storm id (`network_id`) equals the byte. No match means the command is skipped.
#[derive(Clone, Debug)]
pub struct UserMap([Option<u8>; 256]);

impl UserMap {
    /// Builds the map from the header's slots in header order. A slot id that does not fit a
    /// byte (never in a real replay) gives no mapping.
    pub fn from_slots(slots: &[Player]) -> Self {
        let mut map = [None; 256];
        for slot in slots {
            let entry = &mut map[usize::from(slot.network_id)];
            if entry.is_none() {
                *entry = u8::try_from(slot.slot_id).ok();
            }
        }
        Self(map)
    }

    /// A map where user byte `i` is player `i` for `i` below `players`.
    pub fn identity(players: u8) -> Self {
        let mut map = [None; 256];
        for i in 0..players {
            map[usize::from(i)] = Some(i);
        }
        Self(map)
    }

    /// The player a user byte runs as.
    pub fn player(&self, user: u8) -> Option<u8> {
        self.0[usize::from(user)]
    }
}

/// The total length of a command including its id byte, from `game_command_length` (spec 2.1).
/// `count` is the byte after the id, needed only by the select family. `None` means the game has
/// no replay length for the id.
pub fn command_length(id: u8, count: Option<u8>) -> Option<usize> {
    Some(match id {
        0x09..=0x0b => 2 + 2 * usize::from(count?),
        0x63..=0x65 => 2 + 4 * usize::from(count?),
        0x05 | 0x08 | 0x10 | 0x11 | 0x18 | 0x19 | 0x1b | 0x1c | 0x1d | 0x24 | 0x27 | 0x2a
        | 0x2e | 0x31 | 0x33 | 0x34 | 0x36 | 0x37 | 0x5a => 1,
        0x0f | 0x1a | 0x1e | 0x21 | 0x22 | 0x25 | 0x26 | 0x28 | 0x2b | 0x2c | 0x2d | 0x30
        | 0x32 | 0x55 | 0x57 | 0x5f => 2,
        0x0d | 0x13 | 0x1f | 0x20 | 0x23 | 0x29 | 0x35 => 3,
        0x66 => 4,
        0x0e | 0x12 | 0x2f | 0x58 | 0x5d | 0x62 => 5,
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

fn u16_at(b: &[u8], at: usize) -> u16 {
    b.get(at..at + 2)
        .map_or(0, |s| u16::from_le_bytes([s[0], s[1]]))
}

fn u32_at(b: &[u8], at: usize) -> u32 {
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

fn tags(b: &[u8], width: usize) -> Vec<UnitTag> {
    let count = usize::from(byte_at(b, 1));
    (0..count)
        .map(|i| {
            let at = 2 + i * width;
            UnitTag::from_raw(if width == 2 {
                u32::from(u16_at(b, at))
            } else {
                u32_at(b, at)
            })
        })
        .collect()
}

/// Decodes one command. `b` is the whole command, id first, of exactly the length
/// [`command_length`] gave.
pub fn decode_command(b: &[u8]) -> Command {
    let id = byte_at(b, 0);
    let queued = || byte_at(b, 1) != 0;
    match id {
        0x09 => Command::Select { tags: tags(b, 2) },
        0x0a => Command::SelectAdd { tags: tags(b, 2) },
        0x0b => Command::SelectRemove { tags: tags(b, 2) },
        0x63 => Command::Select { tags: tags(b, 4) },
        0x64 => Command::SelectAdd { tags: tags(b, 4) },
        0x65 => Command::SelectRemove { tags: tags(b, 4) },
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

/// Decodes the whole raw command section.
pub fn decode_commands(data: &[u8], users: &UserMap) -> Result<Vec<FrameCommands>, CommandError> {
    let mut batches: Vec<FrameCommands> = Vec::new();
    let mut buffers = StaticBatch::new();
    let mut read = BatchRead::default();
    let mut at = 0usize;
    while at < data.len() {
        let header = data.get(at..at + 5).ok_or(CommandError::TrailingBytes {
            offset: at,
            left: data.len() - at,
        })?;
        let frame = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
        let start = at + 5;
        let end = start + usize::from(header[4]);
        let block = data.get(start..end).ok_or(CommandError::Truncated {
            frame,
            offset: start,
        })?;
        if batches.last().is_none_or(|b| b.frame != frame) {
            if let Some(last) = batches.last_mut() {
                buffers.finish(&read, last, users)?;
            }
            read = buffers.begin(frame);
            batches.push(FrameCommands {
                frame,
                commands: Vec::new(),
            });
        }
        let Some(batch) = batches.last_mut() else {
            unreachable!("a batch was just pushed");
        };
        StaticBatch::record(&mut read, block.len(), batch.commands.len());

        let mut pos = 0usize;
        while pos < block.len() {
            let offset = start + pos;
            let truncated = CommandError::Truncated { frame, offset };
            let user = block[pos];
            let id = *block.get(pos + 1).ok_or(truncated)?;
            let count = block.get(pos + 2).copied();
            let len = match command_length(id, count) {
                Some(len) if !matches!(id, 0x37 | 0x5d | 0x5f | 0x66) => len,
                None if matches!(id, 0x09..=0x0b | 0x63..=0x65) => return Err(truncated),
                _ => {
                    return Err(CommandError::UnwritableId {
                        frame,
                        id,
                        offset: offset + 1,
                    });
                }
            };
            let body = block.get(pos + 1..pos + 1 + len).ok_or(truncated)?;
            if let Some(player) = users.player(user) {
                batch.commands.push(PlayerCommand {
                    player,
                    command: decode_command(body),
                });
            }
            buffers.command(&mut read, user, body);
            pos += 1 + len;
        }
        at = end;
    }
    if let Some(last) = batches.last_mut() {
        buffers.finish(&read, last, users)?;
    }
    Ok(batches)
}
