//! The pathing regions: a partition of the map's tiles into small same-class areas, the
//! neighbor graph between them and its connected groups, plus split entries for partially
//! walkable tiles. Long paths are searched over this graph, so region ids and neighbor order are
//! observable and kept exactly as the game builds them.

mod build;
mod graph;
mod split;

use super::walk::WalkGrid;
use crate::terrain::TerrainError;

/// Region classes (the game's `walkability` word). A tile is seeded with its class and a region
/// takes the class of the tiles it grows over.
pub mod class {
    /// Walkable mid ground.
    pub const MIDDLE: u16 = 0x1ff9;
    /// Walkable high ground.
    pub const HIGH: u16 = 0x1ffa;
    /// Walkable low ground.
    pub const LOW: u16 = 0x1ffb;
    /// Unwalkable.
    pub const UNWALKABLE: u16 = 0x1ffd;
}

/// The group of the unwalkable bottom-row region (region 0), which no walkable region joins.
pub const BOTTOM_GROUP: u16 = 0x4000;

/// The most regions the game allows.
pub const MAX_REGIONS: usize = 5000;

/// A tile region entry at or above this is `SPLIT_BASE + index` into the split list.
pub const SPLIT_BASE: u16 = 0x2000;

/// A pixel rectangle, right and bottom exclusive.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i16,
    pub top: i16,
    pub right: i16,
    pub bottom: i16,
}

/// One region.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Region {
    /// One of [`class`].
    pub class: u16,
    /// Connected group: regions with the same group reach each other. [`BOTTOM_GROUP`] for
    /// region 0.
    pub group: u16,
    pub tile_count: u16,
    /// Center in 24.8 fixed point pixels: the middle of the tile at the center of the rectangle
    /// the region was first created as (before it grew or absorbed others).
    pub center: [u32; 2],
    /// Pixel bounds of the region's tiles.
    pub area: Rect,
    /// The computer AI's choke priority: how many distinct groups of unwalkable regions of 4
    /// tiles or more border it, 0 below 2 and at most 5 (`build_pathing_state`'s
    /// last pass; `computer-ai.md` 6.4).
    pub priority: u8,
    neighbors_start: u32,
    neighbor_count: u8,
    ground_neighbor_count: u8,
}

impl Region {
    pub const fn is_walkable(&self) -> bool {
        self.class != class::UNWALKABLE
    }
}

/// A partially walkable tile's entry: which region its walkable and its unwalkable minitiles
/// belong to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Split {
    /// Bit `4 * (y / 8 % 4) + x / 8 % 4` set: that minitile belongs to `unwalkable`.
    pub mask: u16,
    pub walkable: u16,
    pub unwalkable: u16,
}

/// The region graph of a map.
#[derive(Clone, Debug)]
pub struct Regions {
    width: usize,
    tiles: Vec<u16>,
    regions: Vec<Region>,
    neighbors: Vec<u16>,
    splits: Vec<Split>,
}

impl Regions {
    /// Every region, by id.
    pub fn regions(&self) -> &[Region] {
        &self.regions
    }

    /// The split entries, by index.
    pub fn splits(&self) -> &[Split] {
        &self.splits
    }

    /// The raw entry of a tile: a region id, or `SPLIT_BASE + index` for a split tile.
    ///
    /// # Panics
    /// If the tile is off the map.
    pub fn tile_entry(&self, tile_x: usize, tile_y: usize) -> u16 {
        assert!(tile_x < self.width, "tile x {tile_x} off the map");
        self.tiles[tile_y * self.width + tile_x]
    }

    /// A region's neighbors in the game's order: the walkable ones first (see
    /// [`Self::ground_neighbors`]), then the unwalkable ones.
    pub fn neighbors(&self, region: u16) -> &[u16] {
        let r = &self.regions[usize::from(region)];
        let start = r.neighbors_start as usize;
        &self.neighbors[start..start + usize::from(r.neighbor_count)]
    }

    /// The leading walkable part of [`Self::neighbors`].
    pub fn ground_neighbors(&self, region: u16) -> &[u16] {
        let r = &self.regions[usize::from(region)];
        let start = r.neighbors_start as usize;
        &self.neighbors[start..start + usize::from(r.ground_neighbor_count)]
    }

    /// How many trailing entries of [`Self::neighbors`] path searches skip: 1 if the region
    /// borders region 0 (the unreachable bottom row), which is always listed last, else 0.
    pub fn ignored_neighbors(&self, region: u16) -> u8 {
        u8::from(self.neighbors(region).last() == Some(&0))
    }

    /// The region at a pixel position. A split tile resolves by the minitile under the point.
    ///
    /// # Panics
    /// If the position is off the map.
    pub fn region_at(&self, x: u16, y: u16) -> u16 {
        let entry = self.tile_entry(usize::from(x / 32), usize::from(y / 32));
        match entry.checked_sub(SPLIT_BASE) {
            None => entry,
            Some(i) => {
                let split = &self.splits[usize::from(i)];
                let bit = ((y / 8) & 3) * 4 + ((x / 8) & 3);
                if split.mask & 1 << bit != 0 {
                    split.unwalkable
                } else {
                    split.walkable
                }
            }
        }
    }

    /// The group of the region at a pixel position.
    ///
    /// # Panics
    /// If the position is off the map.
    pub fn group_at(&self, x: u16, y: u16) -> u16 {
        self.regions[usize::from(self.region_at(x, y))].group
    }
}

/// Build the regions of a map from its per-tile flags and minitile grid.
pub(super) fn from_parts(
    width: usize,
    height: usize,
    tile_flags: &[u32],
    megatiles: &[u16],
    tileset: &broodling_tiles::Tileset,
    walk: &WalkGrid,
) -> Result<Regions, TerrainError> {
    let work = build::build(width, height, tile_flags)?;
    let mut work = graph::finish(work, walk);
    let splits = split::create(&mut work, tile_flags, megatiles, tileset, walk);
    Ok(work.into_regions(splits))
}
