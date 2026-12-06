//! Map-derived terrain: per-tile flags, the pathing regions and the terrain contours. All of it is
//! a pure function of the map's tiles, built once when a game starts; queries afterwards do not
//! allocate.

mod contour_chunks;
mod contours;
pub mod flags;
pub mod regions;
mod walk;

#[cfg(test)]
mod tests;

pub use contour_chunks::ChunkEntry;
pub use contours::{Contour, Contours};
pub use regions::{Rect, Region, Regions, Split};

use broodling_tiles::{TILESETS, Tileset, minitile};

/// The map input: the MTXM tile ids of a `width` x `height` (in tiles) map.
#[derive(Clone, Copy, Debug)]
pub struct MapTiles<'a> {
    pub width: u16,
    pub height: u16,
    /// Tileset index, 0 (badlands) to 7 (twilight).
    pub tileset: u8,
    /// Row-major tile ids, `width * height` of them.
    pub tiles: &'a [u16],
}

/// Why a map's terrain could not be built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerrainError {
    /// Width or height is 0 or above 256.
    BadDimensions,
    /// The tileset index is not 0 to 7.
    BadTileset,
    /// `tiles` does not hold `width * height` ids.
    TileCount,
    /// The map needs more than 5000 regions; the game refuses such maps.
    TooManyRegions,
}

impl std::fmt::Display for TerrainError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::BadDimensions => "map width or height is 0 or above 256",
            Self::BadTileset => "tileset index is not 0 to 7",
            Self::TileCount => "tile id count does not match the map size",
            Self::TooManyRegions => "the map needs more than 5000 regions",
        })
    }
}

impl std::error::Error for TerrainError {}

/// A map's terrain.
#[derive(Clone)]
pub struct Terrain {
    width: u16,
    height: u16,
    tileset: &'static Tileset,
    tile_ids: Vec<u16>,
    flags: Vec<u32>,
    megatiles: Vec<u16>,
    regions: Regions,
    contours: Contours,
}

impl std::fmt::Debug for Terrain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Terrain")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("tileset", &self.tileset.name)
            .field("regions", &self.regions.regions().len())
            .finish_non_exhaustive()
    }
}

impl Terrain {
    /// Build the terrain of a map with one of the game's tilesets.
    pub fn build(map: &MapTiles<'_>) -> Result<Self, TerrainError> {
        let tileset = TILESETS
            .get(usize::from(map.tileset))
            .ok_or(TerrainError::BadTileset)?;
        Self::build_with(map, tileset)
    }

    /// Build with an explicit tileset (`map.tileset` is ignored).
    pub fn build_with(map: &MapTiles<'_>, tileset: &'static Tileset) -> Result<Self, TerrainError> {
        let (w, h) = (usize::from(map.width), usize::from(map.height));
        if !(1..=256).contains(&w) || !(1..=256).contains(&h) {
            return Err(TerrainError::BadDimensions);
        }
        if map.tiles.len() != w * h {
            return Err(TerrainError::TileCount);
        }
        let n = w * h;
        let (mut tile_ids, mut megatiles, mut tile_flags) = (
            Vec::with_capacity(n),
            Vec::with_capacity(n),
            Vec::with_capacity(n),
        );
        for &id in map.tiles {
            let (id, megatile, f) = flags::tile(tileset, id);
            tile_ids.push(id);
            megatiles.push(megatile);
            tile_flags.push(f);
        }
        flags::blank_bottom_strip(&mut tile_flags, w, h);
        let mut walk = walk::WalkGrid::new(w, h, &megatiles, tileset);
        let regions = regions::from_parts(w, h, &tile_flags, &megatiles, tileset, &walk)?;
        let contours = Contours::build(&mut walk);
        Ok(Self {
            width: map.width,
            height: map.height,
            tileset,
            tile_ids,
            flags: tile_flags,
            megatiles,
            regions,
            contours,
        })
    }

    /// Width in tiles.
    pub const fn width(&self) -> u16 {
        self.width
    }

    /// Height in tiles.
    pub const fn height(&self) -> u16 {
        self.height
    }

    /// The flags of every tile, row-major. Only the high half (the terrain bits) is set; the game
    /// starts the low (vision) half at 0xffff, which the vision subsystem owns.
    pub fn tile_flags(&self) -> &[u32] {
        &self.flags
    }

    /// The tile id of every tile as the game stores it: the MTXM id, with an out-of-range group
    /// replaced by 0x20.
    pub fn tile_ids(&self) -> &[u16] {
        &self.tile_ids
    }

    /// The megatile id of every tile, row-major, with bit 15 set on a tile that started with
    /// creep.
    pub fn megatiles(&self) -> &[u16] {
        &self.megatiles
    }

    /// The tileset the map uses.
    pub const fn tileset(&self) -> &'static Tileset {
        self.tileset
    }

    pub const fn regions(&self) -> &Regions {
        &self.regions
    }

    pub const fn contours(&self) -> &Contours {
        &self.contours
    }

    fn tile_index(&self, x: u16, y: u16) -> usize {
        usize::from(y / 32) * usize::from(self.width) + usize::from(x / 32)
    }

    /// Whether the pixel `(x, y)` is walkable (placement.md 1.1 step 2): creep is walkable, a
    /// partially walkable tile answers by the minitile under the point, any other tile by its
    /// walkable flag.
    ///
    /// # Panics
    /// If the position is off the map.
    pub fn is_walkable(&self, x: u16, y: u16) -> bool {
        let i = self.tile_index(x, y);
        let f = self.flags[i];
        if f & flags::bit::CREEP != 0 {
            true
        } else if f & flags::bit::PARTIALLY_WALKABLE != 0 {
            let minis = self
                .tileset
                .megatile_minitiles(self.megatiles[i] & !flags::CREEP_ID_BIT);
            let m = usize::from((y / 8) & 3) * 4 + usize::from((x / 8) & 3);
            minis[m] & minitile::WALKABLE != 0
        } else {
            f & flags::bit::WALKABLE != 0
        }
    }
}
