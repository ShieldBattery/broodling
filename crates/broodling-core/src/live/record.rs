//! The replay a client records as its game runs (`add_to_replay_data`,
//! `begin_record`; `live-play.md` 2).
//!
//! Each command is written after its handler runs, whatever the handler did, under the storm id
//! of the slot whose turn holds it, into a record tagged with the frame counter (game +0x14C,
//! not the turn counter). A record is a `u32` frame, a size byte and its content, each command
//! preceded by its storm id. A new record opens when the frame differs from the open one's, or
//! when the command and its storm id would take the content to 255 bytes or more; a record that
//! closes empty leaves no trace. Commands of 256 bytes or more and the ids of [`EXCLUDED`] are
//! not written.
//!
//! The engine keeps the open record and hands the consumer each record as it closes, so a step
//! writes into memory reserved at start and the consumer owns the replay.

/// Never written (a table in the executable): keep-alive, save, load, restart, pause, resume,
/// sync, latency, turn rate, dynamic turn rate.
pub const EXCLUDED: [u8; 10] = [0x05, 0x06, 0x07, 0x08, 0x10, 0x11, 0x37, 0x55, 0x5f, 0x66];

/// The room reserved at start for the records one step closes: far more than eight turns hold.
const OUT_CAPACITY: usize = 0x10000;

/// The record being written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OpenRecord {
    /// Its frame tag, `None` before the first command.
    frame: Option<u32>,
    len: usize,
    content: [u8; 0x100],
}

impl OpenRecord {
    const EMPTY: Self = Self {
        frame: None,
        len: 0,
        content: [0; 0x100],
    };
}

/// The recorder: the open record, and the records closed since the step began.
#[derive(Clone, Debug)]
pub(crate) struct Recorder {
    pub(crate) open: OpenRecord,
    closed: Vec<u8>,
}

impl Recorder {
    pub(crate) fn new() -> Self {
        Self {
            open: OpenRecord::EMPTY,
            closed: Vec::with_capacity(OUT_CAPACITY),
        }
    }

    /// Forget the records handed out by the last step.
    pub(crate) fn begin_step(&mut self) {
        self.closed.clear();
    }

    /// `add_to_replay_data`: `cmd` from storm id `storm`, run while the frame counter read
    /// `frame`.
    pub(crate) fn add(&mut self, frame: u32, storm: u8, cmd: &[u8]) {
        let Some(&id) = cmd.first() else {
            return;
        };
        if cmd.len() >= 0x100 || EXCLUDED.contains(&id) {
            return;
        }
        let o = &self.open;
        if o.frame.is_some() && o.len + 1 + cmd.len() >= 0xff {
            self.begin(frame);
        }
        if self.open.frame != Some(frame) {
            self.begin(frame);
        }
        let o = &mut self.open;
        // At most 0x100 bytes: the content is under 0xff before, the command under 0x100.
        let end = (o.len + 1 + cmd.len()).min(o.content.len());
        o.content[o.len] = storm;
        o.content[o.len + 1..end].copy_from_slice(&cmd[..end - o.len - 1]);
        o.len = end;
    }

    /// `begin_record`: close the open record (dropped if empty) and open one tagged `frame`.
    fn begin(&mut self, frame: u32) {
        let o = &self.open;
        if let Some(f) = o.frame
            && o.len != 0
        {
            self.closed.extend_from_slice(&f.to_le_bytes());
            // The size byte: a 256-byte record (a 255-byte command into an empty record) wraps
            // it, as the game's byte store does.
            self.closed.push(o.len as u8);
            self.closed.extend_from_slice(&o.content[..o.len]);
        }
        self.open.frame = Some(frame);
        self.open.len = 0;
    }

    /// The records closed during the last step, in the replay's own format.
    pub(crate) fn closed(&self) -> &[u8] {
        &self.closed
    }

    /// The open record: its frame and content.
    pub(crate) fn open(&self) -> Option<(u32, &[u8])> {
        let o = &self.open;
        o.frame
            .filter(|_| o.len != 0)
            .map(|f| (f, &o.content[..o.len]))
    }
}
