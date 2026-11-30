//! Per-tile flags: the `u32` the game keeps per map tile, derived from the tileset at map load.
//!
//! The low 16 bits are vision (bits 0-7: not visible to player n, bits 8-15: not explored by
//! player n) and belong to the vision subsystem; the map load only writes the high half. Bit
//! values are the game's, so specs can quote them.

use broodling_tiles::{Tileset, minitile};

/// Tile flag bits (the game's values in the full `u32` word).
pub mod bit {
    /// More than 12 of the 16 minitiles are walkable.
    pub const WALKABLE: u32 = 0x0001_0000;
    /// 12 or fewer of the 16 minitiles are walkable.
    pub const UNWALKABLE: u32 = 0x0004_0000;
    /// Ground units here get cover (doodad flag from the cv5 group).
    pub const COVER: u32 = 0x0010_0000;
    /// Creep. From the cv5 group at load; written by creep spread later.
    pub const CREEP: u32 = 0x0040_0000;
    /// Buildings cannot be placed (cv5 group, and the bottom-row strip).
    pub const UNBUILDABLE: u32 = 0x0080_0000;
    /// At least one minitile blocks line of sight (vf4 0x08). OpenBW calls it `very_high`.
    pub const BLOCKS_VIEW: u32 = 0x0100_0000;
    /// Mid ground: fewer than 12 high minitiles but 12 or more mid or high ones.
    pub const MIDDLE: u32 = 0x0200_0000;
    /// High ground: 12 or more high minitiles.
    pub const HIGH: u32 = 0x0400_0000;
    /// A landed building's footprint covers the tile (placement 1.8, not written here).
    pub const OCCUPIED: u32 = 0x0800_0000;
    /// Creep is receding (creep spread; also some cv5 groups carry the bit).
    pub const CREEP_RECEDING: u32 = 0x1000_0000;
    /// Between 1 and 15 of the 16 minitiles are walkable.
    pub const PARTIALLY_WALKABLE: u32 = 0x2000_0000;
}

/// cv5 group flag bits the megatile-derived flags replace. The rest of the group word is copied
/// into the high half unchanged.
const CV5_REPLACED: u16 = 0x2705;

/// Tiles of the bottom strip the game blanks: these bits are cleared and `UNBUILDABLE` set.
const STRIP_CLEARED: u32 = bit::WALKABLE | bit::CREEP | bit::PARTIALLY_WALKABLE;

/// The megatile-derived half of the flags (already shifted into the high half).
pub(super) fn megatile_flags(minitiles: &[u8; 16]) -> u32 {
    let count = |mask: u8| minitiles.iter().filter(|&&m| m & mask != 0).count();
    let walkable = count(minitile::WALKABLE);
    let mid = count(minitile::MID);
    let high = count(minitile::HIGH);
    let mut flags = if walkable > 12 {
        bit::WALKABLE
    } else {
        bit::UNWALKABLE
    };
    if walkable != 0 && walkable != 16 {
        flags |= bit::PARTIALLY_WALKABLE;
    }
    if high < 12 && mid + high >= 12 {
        flags |= bit::MIDDLE;
    }
    if high >= 12 {
        flags |= bit::HIGH;
    }
    if count(minitile::BLOCKS_VIEW) != 0 {
        flags |= bit::BLOCKS_VIEW;
    }
    flags
}

/// Tile id and megatile bit 15: the tile starts with creep.
pub const CREEP_ID_BIT: u16 = 0x8000;

/// The tile id a group past the end of the tileset is replaced with (group 2, subtile 0).
const BAD_GROUP_ID: u16 = 0x20;

/// One MTXM tile id's (tile id as stored, megatile id, flags). The megatile id carries the
/// creep bit 15; mask it off for minitile lookups.
///
/// Read from the binary (`convert_tileset_tiles_to_megatiles_and_flags`, map-init.md 2.3). The
/// creep bit and the bad-group substitution differ from OpenBW and are not exercised by the
/// captured maps.
pub(super) fn tile(tileset: &Tileset, tile_id: u16) -> (u16, u16, u32) {
    let mut id = tile_id;
    if usize::from(id >> 4 & 0x7ff) >= tileset.group_flags.len() {
        id = BAD_GROUP_ID;
    }
    let (group, subtile) = (usize::from(id >> 4 & 0x7ff), usize::from(id & 0xf));
    let mut megatile = tileset.group_megatiles[group][subtile];
    let cv5 = tileset.group_flags[group] & !CV5_REPLACED;
    let mut flags = megatile_flags(tileset.megatile_minitiles(megatile)) | u32::from(cv5) << 16;
    if id & CREEP_ID_BIT != 0 {
        megatile |= CREEP_ID_BIT;
        flags |= bit::CREEP;
    }
    (id, megatile, flags)
}

/// The bits a tile change recomputes from the new tile id.
pub(crate) const RETILED: u32 = bit::WALKABLE | bit::UNWALKABLE | bit::CREEP;

/// A tile's flags after its tile id changes to `id` in play (`update_map_tile_visibility`,
/// creep.md 3.1 steps 2 to 4): walkable, unwalkable and creep follow the new id's megatile and
/// cv5 group; nothing else changes. Unlike the load in [`tile`], tile-id bit 15 adds no creep and
/// partially walkable is not recomputed.
///
/// # Panics
/// If the id's group is not in the tileset. Every id the game stores is (load substitutes bad
/// groups, and creep writes group 1).
pub(crate) fn retile(flags: u32, tileset: &Tileset, id: u16) -> u32 {
    let (group, subtile) = (usize::from(id >> 4 & 0x7ff), usize::from(id & 0xf));
    let megatile = tileset.group_megatiles[group][subtile] & !CREEP_ID_BIT;
    let cv5 = tileset.group_flags[group] & 0xfffa;
    let new = megatile_flags(tileset.megatile_minitiles(megatile)) | u32::from(cv5) << 16;
    let mut out = (flags & !RETILED) | (new & RETILED);
    if out & bit::WALKABLE != 0 {
        out &= !bit::UNWALKABLE;
    }
    if out & RETILED == 0 {
        out |= bit::UNWALKABLE;
    }
    out
}

/// Blank the bottom strip: the five tiles at each end of the second-to-last row and the whole
/// last row (the area the original game's console covered).
pub(super) fn blank_bottom_strip(flags: &mut [u32], width: usize, height: usize) {
    let mut blank = |x: usize, y: usize| {
        let f = &mut flags[y * width + x];
        *f = (*f & !STRIP_CLEARED) | bit::UNBUILDABLE;
    };
    if height >= 2 {
        let y = height - 2;
        for x in (0..5.min(width)).chain(width.saturating_sub(5)..width) {
            blank(x, y);
        }
    }
    for x in 0..width {
        blank(x, height - 1);
    }
}
