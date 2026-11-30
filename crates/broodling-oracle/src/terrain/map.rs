//! The map a replay was played on, as the terrain builder's input.

use broodling_core::terrain::MapTiles;
use broodrep::{Replay, ReplaySection};
use std::path::Path;

/// A map's size, tileset and MTXM tile ids, owned.
#[derive(Clone, Debug)]
pub struct MapInput {
    pub width: u16,
    pub height: u16,
    pub tileset: u8,
    pub tiles: Vec<u16>,
}

impl MapInput {
    pub fn tiles(&self) -> MapTiles<'_> {
        MapTiles {
            width: self.width,
            height: self.height,
            tileset: self.tileset,
            tiles: &self.tiles,
        }
    }

    /// Read the map embedded in a replay file.
    pub fn from_replay(path: &Path) -> Result<Self, String> {
        let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut replay = Replay::new(std::io::BufReader::new(file))
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let chk = replay
            .read_raw_section(ReplaySection::MapData)
            .map_err(|e| format!("{}: map section: {e}", path.display()))?
            .ok_or_else(|| format!("{}: no map section", path.display()))?;
        Self::from_chk(chk)
    }

    /// Read a map from CHK bytes.
    pub fn from_chk(chk: Vec<u8>) -> Result<Self, String> {
        let chk = broodmap::chk::Chk::from_bytes(chk, None).map_err(|e| format!("chk: {e}"))?;
        let terrain = chk.terrain().map_err(|e| format!("chk terrain: {e}"))?;
        let dim = |v: usize| u16::try_from(v).map_err(|_| format!("map dimension {v}"));
        Ok(Self {
            width: dim(chk.width())?,
            height: dim(chk.height())?,
            tileset: chk.tileset() as u8,
            tiles: terrain.tiles.iter().map(|t| t.0).collect(),
        })
    }
}
