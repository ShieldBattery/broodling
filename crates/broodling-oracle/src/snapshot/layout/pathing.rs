//! The region graph the static dump holds (`bw_dat` `Pathing` and `Region`, sizes asserted at
//! both widths): the `pathing` object and `pathing_dynamic_state`.
//!
//! `pathing` holds a u16 region count, two pointers, the 256 by 256 u16 tile entries, 25000
//! split entries of 6 bytes (mask, walkable region, unwalkable region), 5000 regions and the
//! neighbour overflow buffer. A region: class, group, tile count (u16 each), ground neighbour
//! count and neighbour count (u8), a scratch pointer, the neighbour id pointer, the centre (two
//! u32, 24.8), the area (four i16), priority and ignored neighbour count (u8), then inline storage
//! for up to 10 neighbour ids. `pathing_dynamic_state`: four edge array pointers, then four u16
//! counts and four u16 capacities; an edge is 8 bytes (i16 pos, from, to, u8 side, flags).
//!
//! The 32-bit values in [`super::X86`] equal `bw_dat`'s `offset_of!` on i686. Verified: the
//! terrain tests (`terrain/tests.rs`) decode the graph of four maps' init dumps with them and it
//! equals the engine's, region for region and edge for edge.

/// Offsets into `pathing` and its regions.
#[derive(Clone, Debug)]
pub struct PathingLayout {
    /// The size of `pathing`, which the decode checks before reading it.
    pub size: u32,
    /// `unk_split_region`: one past the last split entry in use.
    pub split_end: u32,
    /// `map_tile_regions`, `split_regions` and `regions`.
    pub tiles: u32,
    pub splits: u32,
    pub regions: u32,
    pub region_size: u32,
    /// A region's `neighbour_ids` pointer, `center`, `area` and `priority` (then the ignored
    /// neighbour count); the 8 bytes from `walkability` to `all_neighbours` lead it.
    pub region_neighbours: u32,
    pub region_center: u32,
    pub region_area: u32,
    pub region_priority: u32,
    /// `pathing_dynamic_state`'s four edge counts (u16), after the four edge array pointers; the
    /// capacities follow them.
    pub dynamic_counts: u32,
}
