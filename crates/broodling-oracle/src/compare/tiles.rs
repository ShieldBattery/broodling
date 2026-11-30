//! Every tile: the flag word, the tile id and the creep original.

use super::Comparison;
use crate::snapshot::Snapshot;
use crate::{Dump, DumpError};
use broodling_core::Game;
use broodling_core::creep::tile_has_creep;

/// Flag bit excluded from the comparison: displayed creep, rewritten by local vision and not
/// synced after load (`map-init.md` 2.4, `creep.md` 2.5).
pub const UNSYNCED_FLAGS: u32 = 0x4000_0000;

/// The tile arrays of a state dump, row-major over the map.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DumpTiles {
    pub flags: Vec<u32>,
    pub tile_ids: Vec<u16>,
    pub creep_originals: Vec<u16>,
}

impl DumpTiles {
    /// Read `map_tile_flags`, `tileset_indexed_map_tiles` and `creep_original_tiles` for a
    /// `width` by `height` map.
    pub fn read(dump: &Dump, width: u16, height: u16) -> Result<Self, DumpError> {
        let n = usize::from(width) * usize::from(height);
        let bytes = |name: &str, size: usize| -> Result<Vec<u8>, DumpError> {
            let r = dump.only(name)?;
            Ok(dump.read(r, 0, (n * size) as u32)?.to_vec())
        };
        let u16s = |b: Vec<u8>| -> Vec<u16> {
            b.as_chunks::<2>()
                .0
                .iter()
                .map(|&c| u16::from_le_bytes(c))
                .collect()
        };
        Ok(Self {
            flags: bytes("map_tile_flags", 4)?
                .as_chunks::<4>()
                .0
                .iter()
                .map(|&c| u32::from_le_bytes(c))
                .collect(),
            tile_ids: u16s(bytes("tileset_indexed_map_tiles", 2)?),
            creep_originals: u16s(bytes("creep_original_tiles", 2)?),
        })
    }
}

pub(super) fn compare(c: &mut Comparison, g: &Game, s: &Snapshot, t: &DumpTiles) {
    let w = g.world();
    let width = usize::from(w.width());
    c.check("map size", "tiles", s.map_tiles, (w.width(), w.height()));
    let at = |i: usize| format!("tile ({}, {})", i % width, i / width);
    for (i, (&real, &ours)) in t.flags.iter().zip(w.tile_flags()).enumerate() {
        c.check(
            "tile.flags",
            &at(i),
            format!("{:#010x}", real & !UNSYNCED_FLAGS),
            format!("{:#010x}", ours & !UNSYNCED_FLAGS),
        );
    }
    for (i, (&real, &ours)) in t.tile_ids.iter().zip(w.tile_ids()).enumerate() {
        // A creep tile's subtile is picked by the unsynced C runtime generator (creep.md 2.6):
        // creep tiles compare by group.
        if tile_has_creep(real) || tile_has_creep(ours) {
            c.check("tile.id", &at(i), real & 0x7ff0, ours & 0x7ff0);
        } else {
            c.check("tile.id", &at(i), real, ours);
        }
    }
    for (i, (&real, &ours)) in t
        .creep_originals
        .iter()
        .zip(w.creep_originals())
        .enumerate()
    {
        c.check("tile.creep original", &at(i), real, ours);
    }
}
