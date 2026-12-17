//! Decodes a replay's raw command section into [`FrameCommands`], as the game reads it
//! (`docs/spec/commands.md` sections 1.1, 2 and 9).
//!
//! The stream is a run of records: frame tag (`u32`), size (`u8`), then that many bytes of
//! commands, each a user byte, an id byte and the command's body. The length of a command comes
//! from the game's table, never from the record. Consecutive records with one frame tag form one
//! batch. Unit tags are kept raw: their width only matters when a tag is looked up
//! (`broodling_core::command::split_tag`).

use broodling_core::command::{Command, FrameCommands, PlayerCommand};
use broodling_core::setup::Dispatch;
use broodrep::Player;

#[cfg(test)]
mod tests;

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

pub use broodling_core::command::{command_length, decode_command};

/// The replay reader a playback runs (spec 1.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reader {
    /// SC:R's `step_replay_commands`, which runs the tail of a held batch past 512 bytes from
    /// stale buffers: stock playback. The engine does not follow that: the batch is decoded
    /// whole, with a [`Command::StaleBatch`] where the reader leaves the commands.
    #[default]
    Stock,
    /// ShieldBattery's replacement, which keeps no static buffers (`live-vs-replay.md` 3.2 item
    /// 5): ShieldBattery playback.
    ShieldBattery,
}

impl Reader {
    /// The reader of a playback with `dispatch`.
    pub const fn of(dispatch: Dispatch) -> Self {
        match dispatch {
            Dispatch::Stock => Self::Stock,
            Dispatch::ShieldBattery => Self::ShieldBattery,
        }
    }
}

/// The data buffer SC:R's reader copies a batch into (spec 1.1).
const BATCH_BUFFER: usize = 0x200;

/// Which batch SC:R's reader runs from stale buffers (spec 1.1). A batch tagged later than the
/// step it is read on is held, and a held batch leaves the buffers at the record that would
/// take its data to [`BATCH_BUFFER`] bytes or more.
struct Held {
    /// Whether the reader holds a batch at all: SC:R's only.
    holds: bool,
    /// The step on which the last batch ran, -1 before the first.
    last_run: i64,
    /// Whether the batch being read is held.
    held: bool,
    /// Its command bytes read so far, user bytes not counted.
    data: usize,
    /// Whether it has left the buffers.
    left: bool,
}

impl Held {
    fn new(reader: Reader) -> Self {
        Self {
            holds: reader == Reader::Stock,
            last_run: -1,
            held: false,
            data: 0,
            left: false,
        }
    }

    /// A batch tagged `frame` is read on the step after the last ran (spec 1.1 step 3).
    fn begin(&mut self, frame: u32) {
        let read = self.last_run + 1;
        let tag = i64::from(frame);
        self.last_run = tag.max(read);
        self.held = self.holds && tag > read;
        self.data = 0;
        self.left = false;
    }

    /// Before a record of `size` bytes: whether it is the one a held batch leaves the buffers
    /// at.
    fn leaves_the_buffers(&mut self, size: usize) -> bool {
        let leaves = self.held && !self.left && size + self.data >= BATCH_BUFFER;
        self.left |= leaves;
        leaves
    }
}

/// Decodes the whole raw command section as SC:R's reader reads it ([`decode_commands_with`]).
pub fn decode_commands(data: &[u8], users: &UserMap) -> Result<Vec<FrameCommands>, CommandError> {
    decode_commands_with(data, users, Reader::Stock)
}

/// Decodes the whole raw command section as `reader` reads it.
pub fn decode_commands_with(
    data: &[u8],
    users: &UserMap,
    reader: Reader,
) -> Result<Vec<FrameCommands>, CommandError> {
    let mut batches: Vec<FrameCommands> = Vec::new();
    let mut held = Held::new(reader);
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
                last.commands.shrink_to_fit();
            }
            held.begin(frame);
            batches.push(FrameCommands {
                frame,
                commands: Vec::new(),
            });
        }
        let Some(batch) = batches.last_mut() else {
            unreachable!("a batch was just pushed");
        };
        if held.leaves_the_buffers(block.len()) {
            batch.commands.push(PlayerCommand {
                player: 0,
                command: Command::StaleBatch,
            });
        }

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
            held.data += body.len();
            pos += 1 + len;
        }
        at = end;
    }
    if let Some(last) = batches.last_mut() {
        last.commands.shrink_to_fit();
    }
    // Most batches hold one command, which growth would give room for four: a replay's
    // commands are held for the whole game, so each vector is cut to its length.
    batches.shrink_to_fit();
    Ok(batches)
}
