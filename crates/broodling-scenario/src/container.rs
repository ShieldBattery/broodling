//! The replay file as the 13515 client writes it (`save_replay`) and reads it
//! (`load_replay_file_contents`): the `seRS` id, a raw offset to the tagged
//! sections, then the header, the commands, the map and the player names as compressed blocks,
//! then the tagged sections.

use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use std::io::{Read, Write};

/// A block's chunks are this many bytes before compression, the last one shorter.
const CHUNK: usize = 0x2000;

/// The parts of a replay.
pub struct ReplayParts<'a> {
    pub header: &'a [u8; HEADER_SIZE],
    pub commands: &'a [u8],
    pub chk: &'a [u8],
    pub names: &'a [u8; NAMES_SIZE],
    /// Tagged sections in file order, each with its decoded payload.
    pub tagged: &'a [([u8; 4], Vec<u8>)],
}

pub const HEADER_SIZE: usize = 0x279;
pub const NAMES_SIZE: usize = 0x480;

/// The whole file.
pub fn write_replay(p: &ReplayParts) -> Vec<u8> {
    let mut out = write_front(p.header, p.commands, p.chk, p.names);
    for (tag, payload) in p.tagged {
        // Blizzard's sections wrap their payload in a block; ShieldBattery's `Sbat` is raw.
        let mut block = Vec::new();
        if tag == b"Sbat" {
            block.extend_from_slice(payload);
        } else {
            write_block(&mut block, payload);
        }
        out.extend_from_slice(tag);
        out.extend_from_slice(&(block.len() as u32).to_le_bytes());
        out.extend_from_slice(&block);
    }
    out
}

/// The file up to its tagged sections, with their offset set to its end.
fn write_front(header: &[u8], commands: &[u8], chk: &[u8], names: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    write_block(&mut out, MAGIC);
    // The offset of the tagged sections, a raw u32 (not a block), patched below.
    let offset_at = out.len();
    out.extend_from_slice(&[0; 4]);
    write_block(&mut out, header);
    write_block(&mut out, &(commands.len() as u32).to_le_bytes());
    // A block of size 0 is refused: an empty command stream has its size block only.
    if !commands.is_empty() {
        write_block(&mut out, commands);
    }
    write_block(&mut out, &(chk.len() as u32).to_le_bytes());
    write_block(&mut out, chk);
    write_block(&mut out, names);
    let tagged_at = out.len() as u32;
    out[offset_at..offset_at + 4].copy_from_slice(&tagged_at.to_le_bytes());
    out
}

const MAGIC: &[u8; 4] = b"seRS";

/// A replay file taken apart: its blocks decoded, and its tagged sections as the file stores
/// them (a Blizzard section still wrapped in its block).
#[derive(Debug, PartialEq, Eq)]
pub struct StoredReplay {
    pub header: Vec<u8>,
    pub commands: Vec<u8>,
    pub chk: Vec<u8>,
    pub names: Vec<u8>,
    pub tagged: Vec<([u8; 4], Vec<u8>)>,
}

impl StoredReplay {
    /// Reads a file of this layout, and refuses any other: an older client's replay has
    /// another id, other compression or no names block.
    pub fn read(file: &[u8]) -> Result<Self, String> {
        let mut at = 0;
        if read_block(file, &mut at, MAGIC.len())? != MAGIC {
            return Err("not a replay with the `seRS` id".into());
        }
        let tagged_at = word(file, &mut at)? as usize;
        let header = read_block(file, &mut at, HEADER_SIZE)?;
        let sized = |at: &mut usize| -> Result<Vec<u8>, String> {
            let size = read_block(file, at, 4)?;
            match u32::from_le_bytes([size[0], size[1], size[2], size[3]]) {
                0 => Ok(Vec::new()),
                n => read_block(file, at, n as usize),
            }
        };
        let commands = sized(&mut at)?;
        let chk = sized(&mut at)?;
        let names = read_block(file, &mut at, NAMES_SIZE)?;
        if at != tagged_at {
            return Err(format!(
                "the tagged sections are at {tagged_at}, not after the names block at {at}"
            ));
        }
        let mut tagged = Vec::new();
        while at < file.len() {
            let tag = bytes(file, &mut at, 4)?;
            let size = word(file, &mut at)? as usize;
            let stored = bytes(file, &mut at, size)?;
            tagged.push(([tag[0], tag[1], tag[2], tag[3]], stored.to_vec()));
        }
        Ok(Self {
            header,
            commands,
            chk,
            names,
            tagged,
        })
    }

    /// The file again. Its blocks are compressed afresh, so the bytes of a file read and
    /// written back may differ while every block decodes to the same.
    pub fn write(&self) -> Vec<u8> {
        let mut out = write_front(&self.header, &self.commands, &self.chk, &self.names);
        for (tag, stored) in &self.tagged {
            out.extend_from_slice(tag);
            out.extend_from_slice(&(stored.len() as u32).to_le_bytes());
            out.extend_from_slice(stored);
        }
        out
    }
}

fn bytes<'a>(file: &'a [u8], at: &mut usize, len: usize) -> Result<&'a [u8], String> {
    let end = at.checked_add(len).filter(|&end| end <= file.len());
    let end = end.ok_or(format!("the file ends inside the {len} bytes at {at}"))?;
    let out = &file[*at..end];
    *at = end;
    Ok(out)
}

fn word(file: &[u8], at: &mut usize) -> Result<u32, String> {
    let b = bytes(file, at, 4)?;
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// One block of `size` bytes once decoded, the inverse of [`write_block`].
fn read_block(file: &[u8], at: &mut usize, size: usize) -> Result<Vec<u8>, String> {
    let start = *at;
    let checksum = word(file, at)?;
    let chunks = word(file, at)? as usize;
    if chunks != size.div_ceil(CHUNK) {
        return Err(format!(
            "the block at {start} has {chunks} chunks, not those of {size} bytes"
        ));
    }
    let mut out = Vec::with_capacity(size);
    for _ in 0..chunks {
        let raw = (size - out.len()).min(CHUNK);
        let stored_size = word(file, at)? as usize;
        let stored = bytes(file, at, stored_size)?;
        if stored.len() == raw {
            out.extend_from_slice(stored);
            continue;
        }
        let before = out.len();
        // One byte past the chunk, so that a longer one is seen and not read whole.
        let mut z = ZlibDecoder::new(stored).take(raw as u64 + 1);
        z.read_to_end(&mut out)
            .map_err(|e| format!("the block at {start}: {e}"))?;
        if out.len() - before != raw {
            return Err(format!(
                "the block at {start} has a chunk of the wrong size"
            ));
        }
    }
    if crc32fast::hash(&out) ^ 0xffff_ffff != checksum {
        return Err(format!("the block at {start} fails its checksum"));
    }
    Ok(out)
}

/// One block (`write_compressed_block`): the checksum, the chunk count, then each chunk's
/// stored size and bytes. The checksum is CRC-32 over the whole uncompressed data with no final
/// inversion (`calculate_crc32` with flags 3). A chunk is stored compressed only
/// when that is strictly smaller: the reader takes a chunk whose stored size equals its
/// uncompressed size as raw.
pub fn write_block(out: &mut Vec<u8>, data: &[u8]) {
    assert!(!data.is_empty(), "the game refuses an empty block");
    let checksum = crc32fast::hash(data) ^ 0xffff_ffff;
    let chunks: Vec<&[u8]> = data.chunks(CHUNK).collect();
    out.extend_from_slice(&checksum.to_le_bytes());
    out.extend_from_slice(&(chunks.len() as u32).to_le_bytes());
    for chunk in chunks {
        let mut z = ZlibEncoder::new(Vec::new(), Compression::best());
        z.write_all(chunk).expect("writing to memory");
        let packed = z.finish().expect("writing to memory");
        let stored = if packed.len() < chunk.len() {
            &packed[..]
        } else {
            chunk
        };
        out.extend_from_slice(&(stored.len() as u32).to_le_bytes());
        out.extend_from_slice(stored);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_round_trips_through_its_chunks() {
        let data: Vec<u8> = (0..0x4801u32).map(|i| (i % 7) as u8).collect();
        let mut out = Vec::new();
        write_block(&mut out, &data);
        let word = |at: usize| u32::from_le_bytes(out[at..at + 4].try_into().unwrap());
        assert_eq!(word(0), crc32fast::hash(&data) ^ 0xffff_ffff);
        assert_eq!(word(4), 3);
        let mut at = 8;
        let mut back = Vec::new();
        for i in 0..3 {
            let size = word(at) as usize;
            let raw = (data.len() - i * CHUNK).min(CHUNK);
            let bytes = &out[at + 4..at + 4 + size];
            if size == raw {
                back.extend_from_slice(bytes);
            } else {
                let mut d = flate2::read::ZlibDecoder::new(bytes);
                std::io::Read::read_to_end(&mut d, &mut back).unwrap();
            }
            at += 4 + size;
        }
        assert_eq!(back, data);
        let mut at = 0;
        assert_eq!(read_block(&out, &mut at, data.len()), Ok(data));
        assert_eq!(at, out.len());
    }

    #[test]
    fn a_replay_reads_back_as_it_was_written() {
        let chk: Vec<u8> = (0..0x2345u32).map(|i| (i % 11) as u8).collect();
        let sbat = vec![7u8; 0x5d];
        let file = write_replay(&ReplayParts {
            header: &[3; HEADER_SIZE],
            commands: &[],
            chk: &chk,
            names: &[0; NAMES_SIZE],
            tagged: &[(*b"LMTS", vec![1, 2, 3]), (*b"Sbat", sbat.clone())],
        });
        let read = StoredReplay::read(&file).unwrap();
        assert_eq!(read.header, [3; HEADER_SIZE]);
        assert!(read.commands.is_empty());
        assert_eq!(read.chk, chk);
        assert_eq!(read.tagged[1], (*b"Sbat", sbat));
        assert_eq!(read.write(), file);
        assert!(StoredReplay::read(&file[..file.len() - 1]).is_err());
    }
}
