//! The map sections a melee game reads, taken from raw CHK bytes.
//!
//! The rules are `docs/spec/map-init.md` 3.1 to 3.6: every section with a tag is handled, in file
//! order, and a handler that rejects one fails the whole load. Nothing is filtered here.

use broodling_core::setup::{MapDoodad, MapSetup, MapUnit};
use broodmap::Chk;

use crate::LoadError;

/// The largest `MTXM` payload the game accepts.
const MTXM_MAX_BYTES: usize = 0x20000;
/// The largest map dimension, in tiles.
const MAX_DIMENSION: u16 = 0x100;
const DOODAD_SIZE: usize = 10;
const UNIT_SIZE: usize = 0x24;

/// Decodes one 10-byte `THG2` entry.
pub fn decode_doodad(entry: &[u8; DOODAD_SIZE]) -> MapDoodad {
    MapDoodad {
        id: u16::from_le_bytes([entry[0], entry[1]]),
        x: u16::from_le_bytes([entry[2], entry[3]]),
        y: u16::from_le_bytes([entry[4], entry[5]]),
        owner: entry[6],
        unread: entry[7],
        flags: u16::from_le_bytes([entry[8], entry[9]]),
    }
}

/// Decodes one 0x24-byte `UNIT` entry.
pub fn decode_unit(entry: &[u8; UNIT_SIZE]) -> MapUnit {
    let u16_at = |at: usize| u16::from_le_bytes([entry[at], entry[at + 1]]);
    let u32_at =
        |at: usize| u32::from_le_bytes([entry[at], entry[at + 1], entry[at + 2], entry[at + 3]]);
    MapUnit {
        instance_id: u32_at(0x00),
        x: u16_at(0x04),
        y: u16_at(0x06),
        unit_id: u16_at(0x08),
        link_flags: u16_at(0x0A),
        valid_state_flags: u16_at(0x0C),
        valid_elements: u16_at(0x0E),
        owner: entry[0x10],
        hp_percent: entry[0x11],
        shield_percent: entry[0x12],
        energy_percent: entry[0x13],
        resources: u32_at(0x14),
        hangar: u16_at(0x18),
        state_flags: u16_at(0x1A),
        unused: u32_at(0x1C),
        related_instance_id: u32_at(0x20),
    }
}

/// The payloads of every section with `tag`, in file order.
///
/// `broodmap` indexes each section's offset and length. Its length is clipped to the type's
/// maximum size (`MTXM` to 0x20000), which would hide a section the game refuses, so the size is
/// re-read from the section header and only bounded by the data that is there.
pub(crate) fn sections<'a>(chk: &Chk, raw: &'a [u8], tag: &[u8; 4]) -> Vec<&'a [u8]> {
    let Some(chunks) = chk.chunks().get(tag) else {
        return Vec::new();
    };
    chunks
        .iter()
        .filter_map(|chunk| {
            let start = chunk.offset;
            let header = raw.get(start.checked_sub(4)?..start)?;
            let declared = i32::from_le_bytes(header.try_into().ok()?);
            let declared = usize::try_from(declared).ok()?;
            let end = start.checked_add(declared)?.min(raw.len());
            raw.get(start..end)
        })
        .collect()
}

fn require(chk: &Chk, raw: &[u8], tag: &'static [u8; 4]) -> Result<(), LoadError> {
    if sections(chk, raw, tag).is_empty() {
        Err(LoadError::MissingSection(
            String::from_utf8_lossy(tag).into_owned(),
        ))
    } else {
        Ok(())
    }
}

fn bad_size(tag: &'static str, size: usize, rule: &'static str) -> LoadError {
    LoadError::BadSectionSize { tag, size, rule }
}

/// Reads the melee-relevant sections of the CHK `raw`.
pub fn read_map(raw: &[u8]) -> Result<MapSetup, LoadError> {
    let chk = Chk::from_bytes(raw.to_vec(), None)?;

    // Pass 1: DIM and ERA, each exactly sized. A later section replaces an earlier one.
    require(&chk, raw, b"DIM ")?;
    require(&chk, raw, b"ERA ")?;
    let (mut width, mut height) = (0, 0);
    for data in sections(&chk, raw, b"DIM ") {
        let [w0, w1, h0, h1] = *data else {
            return Err(bad_size("DIM ", data.len(), "must be 4 bytes"));
        };
        (width, height) = (u16::from_le_bytes([w0, w1]), u16::from_le_bytes([h0, h1]));
        if width > MAX_DIMENSION || height > MAX_DIMENSION {
            return Err(LoadError::BadDimensions { width, height });
        }
    }
    let mut tileset = 0;
    for data in sections(&chk, raw, b"ERA ") {
        let [t0, t1] = *data else {
            return Err(bad_size("ERA ", data.len(), "must be 2 bytes"));
        };
        tileset = (u16::from_le_bytes([t0, t1]) & 7) as u8;
    }

    // Pass 2, in the melee table's order: MTXM, THG2, UNIT.
    require(&chk, raw, b"MTXM")?;
    // The game's tile array keeps old contents under a short section. Past every section the
    // engine cannot know the tiles: they read here as zero, flagged so that the start marks the run.
    let mut mtxm = vec![0u8; MTXM_MAX_BYTES];
    let mut written = 0;
    for data in sections(&chk, raw, b"MTXM") {
        if data.len() > MTXM_MAX_BYTES {
            return Err(bad_size("MTXM", data.len(), "above 0x20000 bytes"));
        }
        mtxm[..data.len()].copy_from_slice(data);
        written = written.max(data.len());
    }
    let tile_count = usize::from(width) * usize::from(height);
    let tiles_unwritten = written < tile_count * 2;
    let tiles = mtxm
        .as_chunks::<2>()
        .0
        .iter()
        .take(tile_count)
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();

    let mut doodads = Vec::new();
    for data in sections(&chk, raw, b"THG2") {
        let (entries, rest) = data.as_chunks::<DOODAD_SIZE>();
        if !rest.is_empty() {
            return Err(bad_size("THG2", data.len(), "not a multiple of 10 bytes"));
        }
        doodads.extend(entries.iter().map(decode_doodad));
    }

    let mut units = Vec::new();
    let mut unit_section_lengths = Vec::new();
    for data in sections(&chk, raw, b"UNIT") {
        let (entries, rest) = data.as_chunks::<UNIT_SIZE>();
        if !rest.is_empty() {
            return Err(bad_size("UNIT", data.len(), "not a multiple of 0x24 bytes"));
        }
        units.extend(entries.iter().map(decode_unit));
        unit_section_lengths.push(entries.len() as u32);
    }

    // OWNR: each slot's owner type, from which a replay's playback picks its local player
    // (`sprites.md` 8.3). The last section of at least 8 bytes is taken.
    let owners = sections(&chk, raw, b"OWNR")
        .into_iter()
        .filter_map(|data| data.first_chunk::<8>().copied())
        .next_back();

    Ok(MapSetup {
        width,
        height,
        tileset,
        tiles,
        doodads,
        units,
        unit_section_lengths,
        owners,
        tiles_unwritten,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_a_doodad_entry() {
        let entry = [0x34, 0x12, 0x78, 0x56, 0xBC, 0x9A, 0x0B, 0xEE, 0x00, 0x10];
        assert_eq!(
            decode_doodad(&entry),
            MapDoodad {
                id: 0x1234,
                x: 0x5678,
                y: 0x9ABC,
                owner: 0x0B,
                unread: 0xEE,
                flags: 0x1000,
            }
        );
    }

    #[test]
    fn decodes_a_unit_entry() {
        let mut entry = [0u8; UNIT_SIZE];
        for (i, byte) in entry.iter_mut().enumerate() {
            *byte = i as u8 + 1;
        }
        assert_eq!(
            decode_unit(&entry),
            MapUnit {
                instance_id: 0x04030201,
                x: 0x0605,
                y: 0x0807,
                unit_id: 0x0A09,
                link_flags: 0x0C0B,
                valid_state_flags: 0x0E0D,
                valid_elements: 0x100F,
                owner: 0x11,
                hp_percent: 0x12,
                shield_percent: 0x13,
                energy_percent: 0x14,
                resources: 0x18171615,
                hangar: 0x1A19,
                state_flags: 0x1C1B,
                unused: 0x201F1E1D,
                related_instance_id: 0x24232221,
            }
        );
    }

    /// Builds a CHK from `(tag, payload)` sections.
    fn chk(sections: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
        let mut out = Vec::new();
        for (tag, data) in sections {
            out.extend_from_slice(*tag);
            out.extend_from_slice(&(data.len() as i32).to_le_bytes());
            out.extend_from_slice(data);
        }
        out
    }

    type Sections = Vec<(&'static [u8; 4], Vec<u8>)>;

    fn base(dim: [u16; 2], mtxm: Vec<u8>) -> Sections {
        let mut dims = dim[0].to_le_bytes().to_vec();
        dims.extend(dim[1].to_le_bytes());
        vec![
            (b"VER ", 0xCEu16.to_le_bytes().to_vec()),
            (b"STR ", vec![0, 0]),
            (b"DIM ", dims),
            (b"ERA ", 0x0Du16.to_le_bytes().to_vec()),
            (b"MTXM", mtxm),
        ]
    }

    #[test]
    fn reads_a_small_map_and_every_duplicate_section() {
        let mut sections = base([2, 1], vec![1, 0, 2, 0, 3, 0]);
        let doodad = [1, 0, 2, 0, 3, 0, 4, 5, 6, 7];
        sections.push((b"THG2", doodad.to_vec()));
        sections.push((b"THG2", [doodad, doodad].concat()));
        sections.push((b"UNIT", vec![0; UNIT_SIZE * 2]));
        sections.push((b"UNIT", vec![0; UNIT_SIZE]));
        let map = read_map(&chk(&sections)).unwrap();
        assert_eq!((map.width, map.height, map.tileset), (2, 1, 5));
        assert_eq!(map.tiles, [1, 2]);
        assert_eq!(map.doodads.len(), 3);
        assert_eq!(map.units.len(), 3);
        assert_eq!(map.unit_section_lengths, [2, 1]);
    }

    #[test]
    fn a_later_mtxm_overlays_an_earlier_one() {
        let mut sections = base([2, 1], vec![1, 0, 2, 0]);
        sections.push((b"MTXM", vec![9, 0]));
        let map = read_map(&chk(&sections)).unwrap();
        assert_eq!(map.tiles, [9, 2]);
        assert!(!map.tiles_unwritten);
        // No section reaches the second tile: what the game holds there is unknown.
        let short = read_map(&chk(&base([2, 1], vec![1, 0, 2]))).unwrap();
        assert_eq!(
            (short.tiles.as_slice(), short.tiles_unwritten),
            (&[1, 2][..], true)
        );
    }

    #[test]
    fn rejects_bad_sizes() {
        let mut sections = base([2, 1], vec![0; 4]);
        sections.push((b"THG2", vec![0; 11]));
        assert!(matches!(
            read_map(&chk(&sections)),
            Err(LoadError::BadSectionSize { tag: "THG2", .. })
        ));

        let mut sections = base([2, 1], vec![0; 4]);
        sections.push((b"UNIT", vec![0; UNIT_SIZE + 1]));
        assert!(matches!(
            read_map(&chk(&sections)),
            Err(LoadError::BadSectionSize { tag: "UNIT", .. })
        ));

        let sections = base([2, 1], vec![0; MTXM_MAX_BYTES + 2]);
        assert!(matches!(
            read_map(&chk(&sections)),
            Err(LoadError::BadSectionSize { tag: "MTXM", .. })
        ));

        let sections = base([0x101, 1], vec![0; 4]);
        assert!(matches!(
            read_map(&chk(&sections)),
            Err(LoadError::BadDimensions { .. })
        ));
    }

    #[test]
    fn garbage_is_an_error_not_a_panic() {
        assert!(read_map(&[]).is_err());
        assert!(read_map(&[0xFF; 64]).is_err());
    }
}
