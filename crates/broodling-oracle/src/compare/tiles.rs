//! Every tile: the flag word, the tile id and the creep original.

use super::Comparison;
use crate::snapshot::Snapshot;
use crate::snapshot::layout::Layout;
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
    /// The receding creep, when the dump holds it.
    pub receding: Option<DumpReceding>,
}

/// The observable dcreep state (`creep.md` 2.2) of a 32-bit dump: entries of 0x14 bytes, next
/// link at +0, tile at +0x10 and +0x11; ten list heads and ten sizes, the tenth being the free
/// list and the free count.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DumpReceding {
    /// Each list's tiles from the head.
    pub lists: Vec<Vec<(u8, u8)>>,
    pub sizes: [u16; 9],
    pub free_count: u16,
    pub recede_timer: i32,
    pub retry_timer: i32,
}

impl DumpReceding {
    fn read(dump: &Dump) -> Result<Option<Self>, DumpError> {
        if dump.named("dcreep_list_begin").next().is_none() {
            return Ok(None);
        }
        let l = Layout::of(dump.arch())?;
        let heads = dump.only("dcreep_list_begin")?;
        let sizes = dump.only("dcreep_list_size")?;
        let mut r = Self {
            recede_timer: dump.u32_at(dump.only("dcreep_next_update")?, 0)? as i32,
            retry_timer: dump.u32_at(dump.only("dcreep_unit_next_update")?, 0)? as i32,
            free_count: dump.u16_at(sizes, 18)?,
            ..Self::default()
        };
        for n in 0..9 {
            r.sizes[n] = dump.u16_at(sizes, 2 * n as u32)?;
            let mut list = Vec::new();
            let mut e = dump.word_at(heads, l.word * n as u32)?;
            // A list longer than the pool would be a broken dump.
            while e != 0 && list.len() <= 1024 {
                let tile = dump.read_abs(e + u64::from(l.dcreep_tile), 2)?;
                list.push((tile[0], tile[1]));
                e = dump.word_abs(e + u64::from(l.dcreep_list_next))?;
            }
            r.lists.push(list);
        }
        Ok(Some(r))
    }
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
            receding: DumpReceding::read(dump)?,
        })
    }
}

pub(super) fn compare(c: &mut Comparison, g: &Game, s: &Snapshot, t: &DumpTiles) {
    let w = g.world();
    if let Some(d) = &t.receding {
        let r = w.receding();
        for (n, real) in d.lists.iter().enumerate() {
            let ours: Vec<_> = r.list(n).collect();
            c.check("creep.receding list", &format!("list {n}"), real, &ours);
        }
        c.check("creep.receding sizes", "lists", d.sizes, r.sizes());
        c.check("creep.receding free", "pool", d.free_count, r.free_count());
        c.check(
            "creep.timers",
            "recede, retry",
            (d.recede_timer, d.retry_timer),
            (r.recede_timer, r.retry_timer),
        );
    }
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
