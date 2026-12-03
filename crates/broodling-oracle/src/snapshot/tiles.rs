//! Per-tile arrays and the receding-creep (dcreep) state (`creep.md` 2).

use super::Pools;
use super::layout::{DCREEP_COUNT, DCREEP_LISTS, Layout, game as g};
use super::unsynced::Local;
use crate::dump::Dump;
use crate::error::DumpError;

/// One receding-creep entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DcreepEntry {
    /// Slot in `dcreep_state_pool`. Not observable (`creep.md` 2.2): compare by position.
    pub slot: usize,
    pub x: u8,
    pub y: u8,
    /// Creep neighbour count, which is also the index of its list.
    pub neighbours: u8,
}

/// The receding-creep lists and timers. The lookup buckets are left out: their order is never
/// observable and they only index the same entries (`creep.md` 2.2).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DcreepState {
    /// The nine lists by neighbour count, in list order.
    pub lists: [Vec<DcreepEntry>; 9],
    /// `dcreep_list_size` for the nine lists.
    pub sizes: [u16; 9],
    /// The tenth size: free entries.
    pub free_count: u16,
    /// The free list's length as walked (the count says how many it should be).
    pub free_walked: usize,
    /// `dcreep_next_update`, the recede timer.
    pub next_update: i32,
    /// `dcreep_unit_next_update`, the retry timer.
    pub unit_next_update: i32,
}

/// The tile arrays, row-major over the map.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TileState {
    pub width: u16,
    pub height: u16,
    /// `map_tile_flags`. Bit 0x4000_0000 is local: mask with
    /// [`synced_tile_flags`](super::unsynced::synced_tile_flags).
    pub flags: Vec<u32>,
    /// `tileset_indexed_map_tiles`. A creep tile's subtile is local: see
    /// [`synced_tile_id`](super::unsynced::synced_tile_id).
    pub tile_ids: Vec<u16>,
    /// `creep_original_tiles`: the id creep replaced, 0 for none.
    pub creep_originals: Vec<u16>,
    /// `vx4_map_tiles`: megatile ids as the local client draws them.
    pub megatiles: Local<Vec<u16>>,
    /// `creep_tile_borders`: border frames, display only.
    pub creep_borders: Local<Vec<u8>>,
    /// The tileset (`Game.tileset`).
    pub tileset: u16,
    pub dcreep: DcreepState,
}

fn u16s(b: &[u8]) -> Vec<u16> {
    b.as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .collect()
}

fn dcreep(d: &Dump, l: &Layout) -> Result<DcreepState, DumpError> {
    let pool = d.only("dcreep_state_pool")?;
    let entry = |slot: usize| -> Result<&[u8], DumpError> {
        d.read(pool, slot as u32 * l.dcreep_size, l.dcreep_size)
    };
    let slot_of = |ptr: u32, what: &str| -> Result<Option<usize>, DumpError> {
        if ptr == 0 {
            return Ok(None);
        }
        let delta = ptr.wrapping_sub(pool.start());
        let slot = (delta / l.dcreep_size) as usize;
        if !delta.is_multiple_of(l.dcreep_size) || slot >= DCREEP_COUNT {
            return Err(DumpError::NotInPool {
                pool: "dcreep_state_pool",
                what: what.into(),
                ptr,
            });
        }
        Ok(Some(slot))
    };
    let walk = |head: u32, what: &str| -> Result<Vec<usize>, DumpError> {
        let mut out = Vec::new();
        let mut cur = slot_of(head, what)?;
        while let Some(slot) = cur {
            if out.len() >= DCREEP_COUNT {
                return Err(DumpError::ListCycle { what: what.into() });
            }
            out.push(slot);
            let e = entry(slot)?;
            let next = l.dcreep_list_next as usize;
            cur = slot_of(
                u32::from_le_bytes([e[next], e[next + 1], e[next + 2], e[next + 3]]),
                what,
            )?;
        }
        Ok(out)
    };
    let heads = d.only("dcreep_list_begin")?;
    let sizes = d.only("dcreep_list_size")?;
    let mut lists: [Vec<DcreepEntry>; 9] = Default::default();
    for (i, list) in lists.iter_mut().enumerate() {
        let what = format!("dcreep list {i}");
        for slot in walk(d.u32_at(heads, 4 * i as u32)?, &what)? {
            let e = entry(slot)?;
            let tile = l.dcreep_tile as usize;
            list.push(DcreepEntry {
                slot,
                x: e[tile],
                y: e[tile + 1],
                neighbours: e[l.dcreep_neighbours as usize],
            });
        }
    }
    let mut all = [0u16; DCREEP_LISTS];
    for (i, size) in all.iter_mut().enumerate() {
        *size = d.u16_at(sizes, 2 * i as u32)?;
    }
    Ok(DcreepState {
        lists,
        sizes: std::array::from_fn(|i| all[i]),
        free_count: all[9],
        free_walked: walk(d.u32_at(heads, 36)?, "dcreep free list")?.len(),
        next_update: d.u32_at(d.only("dcreep_next_update")?, 0)? as i32,
        unit_next_update: d.u32_at(d.only("dcreep_unit_next_update")?, 0)? as i32,
    })
}

pub(super) fn read(p: &Pools<'_>) -> Result<TileState, DumpError> {
    let d = p.dump;
    let dims = d.read_named("game", g::MAP_TILES, 4)?;
    let (width, height) = (
        u16::from_le_bytes([dims[0], dims[1]]),
        u16::from_le_bytes([dims[2], dims[3]]),
    );
    let n = u32::from(width) * u32::from(height);
    let bytes =
        |name: &str, size: u32| -> Result<&[u8], DumpError> { d.read(d.only(name)?, 0, n * size) };
    let tileset = d.read_named("game", g::TILESET, 2)?;
    Ok(TileState {
        width,
        height,
        flags: bytes("map_tile_flags", 4)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&c| u32::from_le_bytes(c))
            .collect(),
        tile_ids: u16s(bytes("tileset_indexed_map_tiles", 2)?),
        creep_originals: u16s(bytes("creep_original_tiles", 2)?),
        megatiles: Local(u16s(bytes("vx4_map_tiles", 2)?)),
        creep_borders: Local(bytes("creep_tile_borders", 1)?.to_vec()),
        tileset: u16::from_le_bytes([tileset[0], tileset[1]]),
        dcreep: dcreep(d, p.layout)?,
    })
}
