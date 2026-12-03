//! The replay file as the 13515 client writes it (`save_replay`) and reads it
//! (`load_replay_file_contents`): the `seRS` id, a raw offset to the tagged
//! sections, then the header, the commands, the map and the player names as compressed blocks,
//! then the tagged sections.

use flate2::Compression;
use flate2::write::ZlibEncoder;
use std::io::Write;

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
    let mut out = Vec::new();
    write_block(&mut out, b"seRS");
    // The offset of the tagged sections, a raw u32 (not a block), patched below.
    let offset_at = out.len();
    out.extend_from_slice(&[0; 4]);
    write_block(&mut out, p.header);
    write_block(&mut out, &(p.commands.len() as u32).to_le_bytes());
    // A block of size 0 is refused: an empty command stream has its size block only.
    if !p.commands.is_empty() {
        write_block(&mut out, p.commands);
    }
    write_block(&mut out, &(p.chk.len() as u32).to_le_bytes());
    write_block(&mut out, p.chk);
    write_block(&mut out, p.names);
    let tagged_at = out.len() as u32;
    out[offset_at..offset_at + 4].copy_from_slice(&tagged_at.to_le_bytes());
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
    }
}
