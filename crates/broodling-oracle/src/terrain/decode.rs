//! Decode the game's terrain state out of an init dump pair: the tile flags and tile arrays from
//! the state dump, the region graph (`pathing`) and the contour arrays
//! (`pathing_dynamic_state`, `pathing_dynamic_state_edges_N`) from the static dump.
//!
//! Offsets: [`PathingLayout`], the dump's own.

use crate::snapshot::layout::{Layout, PathingLayout};
use crate::{Dump, DumpError};
use broodling_core::terrain::{Contour, Rect};

/// Split entries `pathing` has room for.
pub const SPLIT_CAPACITY: u32 = 25000;

/// One region as the game stores it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameRegion {
    pub class: u16,
    pub group: u16,
    pub tile_count: u16,
    pub ground_neighbours: u8,
    pub center: [u32; 2],
    pub area: Rect,
    pub priority: u8,
    pub ignored_neighbours: u8,
    pub neighbours: Vec<u16>,
}

/// A split entry as the game stores it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameSplit {
    pub mask: u16,
    pub walkable: u16,
    pub unwalkable: u16,
}

/// The game's terrain state for a `width` x `height` map.
#[derive(Clone, Debug)]
pub struct GameTerrain {
    pub width: usize,
    pub height: usize,
    pub tile_flags: Vec<u32>,
    /// `vx4_map_tiles`: the megatile id per tile.
    pub megatiles: Vec<u16>,
    /// `tileset_indexed_map_tiles`: the MTXM tile ids as loaded.
    pub tile_ids: Vec<u16>,
    /// Tile entries, row-major over the map (the game's array is 256 wide).
    pub tile_regions: Vec<u16>,
    /// Non-zero tile entries outside the map in the 256x256 array.
    pub stray_tile_entries: usize,
    pub regions: Vec<GameRegion>,
    pub splits: Vec<GameSplit>,
    pub contours: [Vec<Contour>; 4],
    /// The edge array capacities.
    pub contour_capacity: [u16; 4],
}

fn bad(msg: String) -> DumpError {
    DumpError::Pool {
        pool: "pathing",
        msg,
    }
}

/// `count` little-endian u16 / u32 values from the start of a named range.
fn words<const N: usize, T>(
    dump: &Dump,
    name: &str,
    count: usize,
    f: fn([u8; N]) -> T,
) -> Result<Vec<T>, DumpError> {
    let range = dump.only(name)?;
    let bytes = dump.read(range, 0, (count * N) as u32)?;
    Ok(bytes.as_chunks::<N>().0.iter().map(|&c| f(c)).collect())
}

/// Little-endian u16 values.
pub fn u16s(bytes: &[u8]) -> Vec<u16> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .collect()
}

impl GameTerrain {
    /// Decode from the init state dump and the init static dump of a map of the given size.
    pub fn decode(
        state: &Dump,
        stat: &Dump,
        width: usize,
        height: usize,
    ) -> Result<Self, DumpError> {
        let n = width * height;
        let tile_flags = words(state, "map_tile_flags", n, u32::from_le_bytes)?;
        let megatiles = words(state, "vx4_map_tiles", n, u16::from_le_bytes)?;
        let tile_ids = words(state, "tileset_indexed_map_tiles", n, u16::from_le_bytes)?;

        let l = &Layout::of(stat.arch())?.pathing;
        let p = stat.only("pathing")?;
        if p.len() != l.size {
            return Err(bad(format!(
                "pathing is {:#x} bytes, expected {:#x}",
                p.len(),
                l.size
            )));
        }
        let region_count = u32::from(stat.u16_at(p, 0)?);
        if region_count > 5000 {
            return Err(bad(format!("region count {region_count}")));
        }
        let split_end = stat.word_at(p, l.split_end)?;
        let split_offset = split_end
            .wrapping_sub(p.start())
            .wrapping_sub(u64::from(l.splits));
        if split_offset % 6 != 0 || split_offset / 6 > u64::from(SPLIT_CAPACITY) {
            return Err(bad(format!(
                "split end pointer {split_end:#x} is not an entry boundary"
            )));
        }
        // At most `SPLIT_CAPACITY`.
        let split_count = (split_offset / 6) as u32;

        let mut tile_regions = Vec::with_capacity(n);
        let mut stray_tile_entries = 0;
        for y in 0..256 {
            for x in 0..256 {
                let v = stat.u16_at(p, l.tiles + 2 * (y * 256 + x))?;
                if (x as usize) < width && (y as usize) < height {
                    tile_regions.push(v);
                } else if v != 0 {
                    stray_tile_entries += 1;
                }
            }
        }

        let splits = (0..split_count)
            .map(|i| {
                let o = l.splits + 6 * i;
                Ok(GameSplit {
                    mask: stat.u16_at(p, o)?,
                    walkable: stat.u16_at(p, o + 2)?,
                    unwalkable: stat.u16_at(p, o + 4)?,
                })
            })
            .collect::<Result<Vec<_>, DumpError>>()?;

        let regions = (0..region_count)
            .map(|i| decode_region(stat, l, p, i))
            .collect::<Result<Vec<_>, DumpError>>()?;

        let d = stat.only("pathing_dynamic_state")?;
        let mut contours: [Vec<Contour>; 4] = Default::default();
        let mut contour_capacity = [0u16; 4];
        for (side, list) in contours.iter_mut().enumerate() {
            let s = side as u32;
            let ptr = stat.word_at(d, stat.word() * s)?;
            let count = stat.u16_at(d, l.dynamic_counts + 2 * s)?;
            contour_capacity[side] = stat.u16_at(d, l.dynamic_counts + 8 + 2 * s)?;
            let bytes = stat.read_abs(ptr, u32::from(count) * 8)?;
            *list = bytes
                .as_chunks::<8>()
                .0
                .iter()
                .map(|e| Contour {
                    pos: i16::from_le_bytes([e[0], e[1]]),
                    from: i16::from_le_bytes([e[2], e[3]]),
                    to: i16::from_le_bytes([e[4], e[5]]),
                    side: e[6],
                    flags: e[7],
                })
                .collect();
        }

        Ok(Self {
            width,
            height,
            tile_flags,
            megatiles,
            tile_ids,
            tile_regions,
            stray_tile_entries,
            regions,
            splits,
            contours,
            contour_capacity,
        })
    }
}

fn decode_region(
    stat: &Dump,
    l: &PathingLayout,
    p: &crate::Range,
    i: u32,
) -> Result<GameRegion, DumpError> {
    let o = l.regions + l.region_size * i;
    let count = stat.u8_at(p, o + 7)?;
    let ptr = stat.word_at(p, o + l.region_neighbours)?;
    let neighbours = if count == 0 {
        Vec::new()
    } else {
        u16s(&stat.read_abs(ptr, 2 * u32::from(count))?)
    };
    Ok(GameRegion {
        class: stat.u16_at(p, o)?,
        group: stat.u16_at(p, o + 2)?,
        tile_count: stat.u16_at(p, o + 4)?,
        ground_neighbours: stat.u8_at(p, o + 6)?,
        center: [
            stat.u32_at(p, o + l.region_center)?,
            stat.u32_at(p, o + l.region_center + 4)?,
        ],
        area: Rect {
            left: stat.i16_at(p, o + l.region_area)?,
            top: stat.i16_at(p, o + l.region_area + 2)?,
            right: stat.i16_at(p, o + l.region_area + 4)?,
            bottom: stat.i16_at(p, o + l.region_area + 6)?,
        },
        priority: stat.u8_at(p, o + l.region_priority)?,
        ignored_neighbours: stat.u8_at(p, o + l.region_priority + 1)?,
        neighbours,
    })
}
