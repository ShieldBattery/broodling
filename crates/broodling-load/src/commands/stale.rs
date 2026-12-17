//! What the game's replay reader leaves in its static batch buffers, and the commands a held
//! batch runs from them (`docs/spec/commands.md` 1.1, "Held batches over 512 bytes").
//!
//! `step_replay_commands` reads each batch with `read_replay_command_data` into a 512-byte data
//! buffer and a 512-entry length table, with each command's user byte in a table of its own. A
//! record that would take the data to 512 bytes or more moves the batch to a heap copy first, and
//! that copy is freed when the call returns. A batch read on an earlier step than it runs (held)
//! is run on its own step from the static buffers again: whole up to that record, and past it with
//! whatever lengths and bytes earlier batches left there.

use super::{CommandError, Reader, UserMap, command_length, decode_command};
use broodling_core::command::{FrameCommands, PlayerCommand};

/// The data buffer's size, and the number of lengths in the length table.
const DATA: usize = 0x200;
/// The data buffer and the length table, as one run of bytes.
const MEMORY: usize = DATA + 4 * DATA;
/// The user table's size; the model follows a later user of a batch as far as it goes.
const USERS: usize = 0x20c;

/// The static buffers, the step on which the last batch ran (-1 before the first), and whether
/// a held batch runs from them: SC:R's reader only.
pub(super) struct StaticBatch {
    memory: [u8; MEMORY],
    last_run: i64,
    holds: bool,
}

/// One batch being read: its data bytes, each command's user byte (an unknown user included),
/// and where it moved off the static buffers: the command index, the data offset and how many
/// commands the engine had kept by then.
#[derive(Default)]
pub(super) struct BatchRead {
    data: usize,
    users: Vec<u8>,
    moved: Option<(usize, usize, usize)>,
    held: bool,
    /// A user the model could not follow, so the engine cannot know its effect.
    lost: bool,
}

impl StaticBatch {
    pub(super) fn new(reader: Reader) -> Self {
        Self {
            memory: [0; MEMORY],
            last_run: -1,
            holds: reader == Reader::Stock,
        }
    }

    /// A batch tagged `frame` is read on the step after the last ran, and under SC:R's reader is
    /// held when its tag is later than that step (spec 1.1 step 3).
    pub(super) fn begin(&mut self, frame: u32) -> BatchRead {
        let read = self.last_run + 1;
        let tag = i64::from(frame);
        self.last_run = tag.max(read);
        BatchRead {
            held: self.holds && tag > read,
            ..BatchRead::default()
        }
    }

    /// Before a record of `size` bytes: the batch moves when the record would take its data to
    /// 512 bytes or more. `kept` is the engine's command count so far.
    pub(super) fn record(read: &mut BatchRead, size: usize, kept: usize) {
        if read.moved.is_none() && size + read.data >= DATA {
            read.moved = Some((read.users.len(), read.data, kept));
        }
    }

    /// One command read: `body` is the command, id first. Until the batch moves, its bytes and
    /// length land in the static buffers.
    pub(super) fn command(&mut self, read: &mut BatchRead, user: u8, body: &[u8]) {
        let k = read.users.len();
        if let Some(spill) = k.checked_sub(USERS) {
            // A user past the table, which the model follows as far as it goes.
            match self.memory.get_mut(spill) {
                Some(b) => *b = user,
                None => read.lost = true,
            }
        }
        if read.moved.is_none() {
            self.memory[read.data..read.data + body.len()].copy_from_slice(body);
            let at = DATA + 4 * k;
            self.memory[at..at + 4].copy_from_slice(&(body.len() as u32).to_le_bytes());
        }
        read.data += body.len();
        read.users.push(user);
    }

    /// The batch as it runs. A held batch that moved keeps what preceded the move; each later
    /// command runs as its own user with the stale length at its index, over the stale bytes at
    /// the running offset (`process_commands` with that length: nothing for 0, else every whole
    /// command those bytes hold, stopping at an id with no handler or a command past the end).
    pub(super) fn finish(
        &self,
        read: &BatchRead,
        batch: &mut FrameCommands,
        users: &UserMap,
    ) -> Result<(), CommandError> {
        let (Some((k0, data, kept)), true) = (read.moved, read.held) else {
            return Ok(());
        };
        let stale = CommandError::StaleBatch { frame: batch.frame };
        if read.lost {
            return Err(stale);
        }
        batch.commands.truncate(kept);
        let mut at = data;
        for (k, &user) in read.users.iter().enumerate().skip(k0) {
            let Some(l) = self.memory.get(DATA + 4 * k..DATA + 4 * k + 4) else {
                return Err(stale);
            };
            let len = u32::from_le_bytes([l[0], l[1], l[2], l[3]]) as usize;
            let bytes = self.memory.get(at..at + len).ok_or(stale)?;
            at += len;
            let Some(player) = users.player(user) else {
                continue;
            };
            let mut rest = bytes;
            while let Some(&id) = rest.first() {
                let n = match command_length(id, rest.get(1).copied()) {
                    Some(n) if n <= rest.len() && !no_handler(id) => n,
                    _ => break,
                };
                batch.commands.push(PlayerCommand {
                    player,
                    command: decode_command(&rest[..n]),
                });
                rest = &rest[n..];
            }
        }
        Ok(())
    }
}

/// Ids `process_commands` has no handler for, which end the call (spec 2.1).
const fn no_handler(id: u8) -> bool {
    matches!(
        id,
        0..=4 | 0x16 | 0x17 | 0x24 | 0x38..=0x54 | 0x59 | 0x5b | 0x5e | 0x67..=0xff
    )
}
