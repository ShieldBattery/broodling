//! The commands SC:R's replay reader ran for a stock capture, where they are not the replay's
//! (`docs/spec/commands.md` 1.1, "Held batches over 512 bytes").
//!
//! `step_replay_commands` reads each batch with `read_replay_command_data` into a 512-byte data
//! buffer and a 512-entry length table, with each command's user byte in a table of its own. A
//! record that would take the data to 512 bytes or more moves the batch to a heap copy first, and
//! that copy is freed when the call returns. A batch read on an earlier step than it runs (held)
//! is run on its own step from the static buffers again: whole up to that record, and past it with
//! whatever lengths and bytes earlier batches left there.
//!
//! The loader does not follow this: it decodes such a batch whole and puts a
//! [`Command::StaleBatch`] at the record, which marks the run inexact. A capture of stock
//! playback holds what the reader did run, so the comparison with it replaces the marker and what
//! follows it with the commands this model gives.

use broodling_core::command::{
    Command, FrameCommands, PlayerCommand, command_length, decode_command,
};
use broodling_load::UserMap;

/// The data buffer's size, and the number of lengths in the length table.
const DATA: usize = 0x200;
/// The data buffer and the length table, as one run of bytes.
const MEMORY: usize = DATA + 4 * DATA;
/// The user table's size; the model follows a later user of a batch as far as it goes.
const USERS: usize = 0x20c;

/// The static buffers, and the step on which the last batch ran (-1 before the first).
struct StaticBatch {
    memory: [u8; MEMORY],
    last_run: i64,
}

/// One batch being read: its data bytes, each command's user byte (an unknown user included),
/// and where it moved off the static buffers: the command index, the data offset and how many
/// commands the engine had kept by then.
#[derive(Default)]
struct BatchRead {
    data: usize,
    users: Vec<u8>,
    moved: Option<(usize, usize, usize)>,
    held: bool,
    /// A user the model could not follow, so what ran cannot be known.
    lost: bool,
}

impl StaticBatch {
    const fn new() -> Self {
        Self {
            memory: [0; MEMORY],
            last_run: -1,
        }
    }

    /// A batch tagged `frame` is read on the step after the last ran, and is held when its tag
    /// is later than that step (spec 1.1 step 3).
    fn begin(&mut self, frame: u32) -> BatchRead {
        let read = self.last_run + 1;
        let tag = i64::from(frame);
        self.last_run = tag.max(read);
        BatchRead {
            held: tag > read,
            ..BatchRead::default()
        }
    }

    /// Before a record of `size` bytes: the batch moves when the record would take its data to
    /// 512 bytes or more. `kept` is the engine's command count so far.
    fn record(read: &mut BatchRead, size: usize, kept: usize) {
        if read.moved.is_none() && size + read.data >= DATA {
            read.moved = Some((read.users.len(), read.data, kept));
        }
    }

    /// One command read: `body` is the command, id first. Until the batch moves, its bytes and
    /// length land in the static buffers.
    fn command(&mut self, read: &mut BatchRead, user: u8, body: &[u8]) {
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

    /// The commands a held batch that moved runs past the move: each as its own user with the
    /// stale length at its index, over the stale bytes at the running offset (`process_commands`
    /// with that length: nothing for 0, else every whole command those bytes hold, stopping at
    /// an id with no handler or a command past the end). `None` for any other batch, which runs
    /// whole; an error when the batch outgrew what the model follows.
    fn stale_tail(
        &self,
        read: &BatchRead,
        frame: u32,
        users: &UserMap,
    ) -> Result<Option<(usize, Vec<PlayerCommand>)>, String> {
        let (Some((k0, data, kept)), true) = (read.moved, read.held) else {
            return Ok(None);
        };
        let outgrew = || format!("the held batch of frame {frame} outgrew the batch buffers");
        if read.lost {
            return Err(outgrew());
        }
        let mut tail = Vec::new();
        let mut at = data;
        for (k, &user) in read.users.iter().enumerate().skip(k0) {
            let Some(l) = self.memory.get(DATA + 4 * k..DATA + 4 * k + 4) else {
                return Err(outgrew());
            };
            let len = u32::from_le_bytes([l[0], l[1], l[2], l[3]]) as usize;
            let bytes = self.memory.get(at..at + len).ok_or_else(outgrew)?;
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
                tail.push(PlayerCommand {
                    player,
                    command: decode_command(&rest[..n]),
                });
                rest = &rest[n..];
            }
        }
        Ok(Some((kept, tail)))
    }
}

/// Ids `process_commands` has no handler for, which end the call (spec 2.1).
const fn no_handler(id: u8) -> bool {
    matches!(
        id,
        0..=4 | 0x16 | 0x17 | 0x24 | 0x38..=0x54 | 0x59 | 0x5b | 0x5e | 0x67..=0xff
    )
}

/// Turns `batches`, the loader's decode of the command section `raw` under SC:R's reader, into
/// the commands that reader ran: each [`Command::StaleBatch`] and the commands after it in its
/// batch give way to what the static buffers held. An error when a held batch outgrew what the
/// model follows, or when `batches` is not the decode of `raw`.
pub fn as_the_stock_reader_ran(
    raw: &[u8],
    users: &UserMap,
    batches: &mut [FrameCommands],
) -> Result<(), String> {
    let mut buffers = StaticBatch::new();
    let mut at = 0usize;
    for batch in batches.iter_mut() {
        let mut read = buffers.begin(batch.frame);
        let mut kept = 0usize;
        // Every consecutive record with the batch's tag. The loader has read them all, so a
        // record or command that does not parse is past what it kept (a trailing fragment).
        while let Some(header) = raw.get(at..at + 5) {
            let frame = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
            let Some(block) = raw.get(at + 5..at + 5 + usize::from(header[4])) else {
                break;
            };
            if frame != batch.frame {
                break;
            }
            StaticBatch::record(&mut read, block.len(), kept);
            let mut pos = 0usize;
            while let Some(&[user, id]) = block.get(pos..pos + 2) {
                let Some(body) = command_length(id, block.get(pos + 2).copied())
                    .and_then(|len| block.get(pos + 1..pos + 1 + len))
                else {
                    break;
                };
                kept += usize::from(users.player(user).is_some());
                buffers.command(&mut read, user, body);
                pos += 1 + body.len();
            }
            at += 5 + block.len();
        }
        let marker = batch
            .commands
            .iter()
            .position(|c| c.command == Command::StaleBatch);
        let tail = buffers.stale_tail(&read, batch.frame, users)?;
        match (marker, tail) {
            (None, None) => {}
            (Some(m), Some((kept, tail))) if m == kept => {
                batch.commands.truncate(kept);
                batch.commands.extend(tail);
            }
            (marker, tail) => {
                return Err(format!(
                    "the batch of frame {} is marked at {marker:?} where the reader's buffers \
                     give {:?}",
                    batch.frame,
                    tail.map(|(kept, _)| kept)
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use broodling_load::{Reader, decode_commands_with};

    fn record(frame: u32, body: &[u8]) -> Vec<u8> {
        let mut out = frame.to_le_bytes().to_vec();
        out.push(body.len() as u8);
        out.extend_from_slice(body);
        out
    }

    /// Two records of 28 Builds each (448 data bytes, 56 commands), then `last`.
    fn big_batch(frame: u32, user: u8, last: &[u8]) -> Vec<u8> {
        let build = [user, 0x0c, 0x1e, 1, 0, 2, 0, 0x6a, 0];
        let full: Vec<u8> = build.iter().copied().cycle().take(9 * 28).collect();
        let mut data = record(frame, &full);
        data.extend(record(frame, &full));
        data.extend(record(frame, last));
        data
    }

    fn ran(data: &[u8], users: &UserMap) -> Result<Vec<FrameCommands>, String> {
        let mut batches = decode_commands_with(data, users, Reader::Stock).unwrap();
        as_the_stock_reader_ran(data, users, &mut batches)?;
        Ok(batches)
    }

    #[test]
    fn a_held_batch_past_512_bytes_runs_from_the_static_buffers() {
        let users = UserMap::identity(2);
        let stops: Vec<u8> = [1, 0x1a, 1].iter().copied().cycle().take(3 * 22).collect();
        // Frame 1 leaves a Stop as the 57th length and at data offset 448; frame 3's third record
        // takes it past 512 bytes, so held on step 2 it runs that Stop as its 57th command, as
        // player 1, and nothing after it (the lengths past it are still zero).
        let mut data = big_batch(1, 0, &[0, 0x1a, 0]);
        data.extend(big_batch(3, 1, &stops));
        let batches = ran(&data, &users).unwrap();
        assert_eq!(batches[0].commands.len(), 57);
        let held = &batches[1].commands;
        assert_eq!(held.len(), 57);
        assert_eq!(
            held[56],
            PlayerCommand {
                player: 1,
                command: Command::Stop { queued: false }
            }
        );
        // Run on the step it is read (tag 2), the same batch runs whole from the heap copy.
        let mut whole = big_batch(1, 0, &[0, 0x1a, 0]);
        whole.extend(big_batch(2, 1, &stops));
        assert_eq!(ran(&whole, &users).unwrap()[1].commands.len(), 56 + 22);
    }

    #[test]
    fn a_held_batch_past_the_buffers_cannot_be_followed() {
        let users = UserMap::identity(1);
        // More commands than the user table and the buffers past it hold.
        let stops: Vec<u8> = [0, 0x1a, 0].iter().copied().cycle().take(3 * 84).collect();
        let mut data = record(1, &[0, 0x1a, 0]);
        for _ in 0..37 {
            data.extend(record(3, &stops));
        }
        assert!(ran(&data, &users).is_err());
    }
}
