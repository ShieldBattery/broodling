//! A stream of records: each one's length as a varint, then its bytes.

use crate::v1::Record;
use prost::Message;
use std::io::{self, BufRead, Write};

/// The longest record a reader takes, in bytes. Real ones are a few kilobytes at most; a longer
/// length means the input is no stream of records.
pub const MAX_RECORD: usize = 16 << 20;

/// Write `record` to the end of a stream. `buffer` is scratch space, reused between calls.
pub fn write_record(out: &mut impl Write, record: &Record, buffer: &mut Vec<u8>) -> io::Result<()> {
    buffer.clear();
    record
        .encode_length_delimited(buffer)
        .map_err(io::Error::other)?;
    out.write_all(buffer)
}

/// The records of a stream as their encoded bytes.
pub struct Frames<R> {
    input: R,
    buffer: Vec<u8>,
}

impl<R: BufRead> Frames<R> {
    pub const fn new(input: R) -> Self {
        Self {
            input,
            buffer: Vec::new(),
        }
    }

    /// The next record's bytes, or `None` at the end of the stream.
    pub fn next_frame(&mut self) -> io::Result<Option<&[u8]>> {
        if self.input.fill_buf()?.is_empty() {
            return Ok(None);
        }
        let length = self.length()?;
        self.buffer.resize(length, 0);
        self.input.read_exact(&mut self.buffer)?;
        Ok(Some(&self.buffer))
    }

    fn length(&mut self) -> io::Result<usize> {
        let mut length = 0u64;
        for shift in (0..64).step_by(7) {
            let mut byte = [0];
            self.input.read_exact(&mut byte)?;
            length |= u64::from(byte[0] & 0x7f) << shift;
            if byte[0] & 0x80 == 0 {
                break;
            }
        }
        match usize::try_from(length) {
            Ok(n) if n <= MAX_RECORD => Ok(n),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("a record of {length} bytes: not a stream of records"),
            )),
        }
    }
}

/// The records of a stream. A record of a later minor version reads as what this one knows of
/// it: `kind` is `None` for a kind it does not.
pub struct Reader<R> {
    frames: Frames<R>,
}

impl<R: BufRead> Reader<R> {
    pub const fn new(input: R) -> Self {
        Self {
            frames: Frames::new(input),
        }
    }
}

impl<R: BufRead> Iterator for Reader<R> {
    type Item = io::Result<Record>;

    fn next(&mut self) -> Option<Self::Item> {
        let frame = self.frames.next_frame().transpose()?;
        Some(frame.and_then(|bytes| {
            Record::decode(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v1::{Event, PlayerLeft, event, record};

    fn record(seq: u32) -> Record {
        Record {
            kind: Some(record::Kind::Event(Event {
                seq,
                frame: 300,
                kind: Some(event::Kind::PlayerLeft(PlayerLeft { player: 2 })),
            })),
        }
    }

    fn stream(n: u32) -> Vec<u8> {
        let (mut out, mut buffer) = (Vec::new(), Vec::new());
        for seq in 0..n {
            write_record(&mut out, &record(seq), &mut buffer).expect("written");
        }
        out
    }

    #[test]
    fn records_read_back_in_order() {
        let read: Result<Vec<_>, _> = Reader::new(&stream(300)[..]).collect();
        let written: Vec<_> = (0..300).map(record).collect();
        assert_eq!(read.expect("read"), written);
    }

    #[test]
    fn a_stream_cut_short_is_an_error_and_not_an_end() {
        let bytes = stream(2);
        let mut reader = Reader::new(&bytes[..bytes.len() - 1]);
        assert!(reader.next().expect("a record").is_ok());
        let error = reader.next().expect("a record").expect_err("cut short");
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn another_kind_of_file_is_refused_before_its_length_is_believed() {
        let error = Reader::new(&b"\xff\xff\xff\xff\x7f..."[..])
            .next()
            .expect("a record")
            .expect_err("too long");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }
}
