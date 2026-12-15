//! Check the core's map-derived terrain (tile flags, regions, contours) against the game's, as
//! captured in a pair of init dumps.

pub mod compare;
pub mod decode;
pub mod map;

pub use compare::{FlagExclusions, Mismatches};
pub use decode::{GameRegion, GameSplit, GameTerrain};
pub use map::MapInput;

use crate::Dump;
use broodling_core::terrain::Terrain;
use std::path::Path;

/// The outcome of checking one map.
#[derive(Debug)]
pub struct TerrainCheck {
    pub tiles: Mismatches,
    pub regions: Mismatches,
    pub contours: Mismatches,
    pub exclusions: FlagExclusions,
    pub region_count: usize,
    pub split_count: usize,
    pub contour_counts: [usize; 4],
}

/// Build the terrain of the map in `replay` and compare it with the init dumps in `dump_dir`
/// (`state-f000000-s000000-b0-init` and `static-f000000-s000000-b0-init`).
pub fn check(dump_dir: &Path, replay: &Path) -> Result<TerrainCheck, String> {
    let map = MapInput::from_replay(replay)?;
    let ours = Terrain::build(&map.tiles()).map_err(|e| e.to_string())?;
    check_terrain(dump_dir, &ours)
}

/// Compare a terrain the engine built (a started game's own, `Game::terrain`) with the init
/// dumps in `dump_dir`.
pub fn check_terrain(dump_dir: &Path, ours: &Terrain) -> Result<TerrainCheck, String> {
    let state =
        Dump::load(&dump_dir.join("state-f000000-s000000-b0-init")).map_err(|e| e.to_string())?;
    let stat =
        Dump::load(&dump_dir.join("static-f000000-s000000-b0-init")).map_err(|e| e.to_string())?;
    let (w, h) = (usize::from(ours.width()), usize::from(ours.height()));
    let game = GameTerrain::decode(&state, &stat, w, h).map_err(|e| e.to_string())?;
    let creep_original = {
        let r = state
            .only("creep_original_tiles")
            .map_err(|e| e.to_string())?;
        decode::u16s(
            state
                .read(r, 0, (w * h * 2) as u32)
                .map_err(|e| e.to_string())?,
        )
    };

    let mut tiles = Mismatches::default();
    let exclusions = compare::tiles(ours, &game, &creep_original, &mut tiles);
    let mut regions = Mismatches::default();
    compare::regions(ours, &game, &mut regions);
    let mut contours = Mismatches::default();
    compare::contours(ours, &game, &mut contours);
    Ok(TerrainCheck {
        tiles,
        regions,
        contours,
        exclusions,
        region_count: game.regions.len(),
        split_count: game.splits.len(),
        contour_counts: game.contours.each_ref().map(Vec::len),
    })
}

#[cfg(all(test, feature = "captures"))]
mod tests;
