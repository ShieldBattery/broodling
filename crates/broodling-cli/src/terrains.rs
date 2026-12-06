//! Terrain shared by every game this process starts on the same map: built on the map's first
//! game and kept for the rest of the process. A corpus holds a few hundred distinct maps over
//! thousands of replays, and a terrain depends on the map's tiles alone.

use broodling_core::terrain::{MapTiles, Terrain, TerrainError};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// What a terrain is built from.
type Key = (u8, u16, u16, Vec<u16>);

static BUILT: Mutex<BTreeMap<Key, Arc<Terrain>>> = Mutex::new(BTreeMap::new());

/// The terrain of `tiles`, built once per process. A map whose terrain cannot be built is not
/// kept, so each of its games gets the error.
pub fn shared(tiles: &MapTiles<'_>) -> Result<Arc<Terrain>, TerrainError> {
    let key = (
        tiles.tileset,
        tiles.width,
        tiles.height,
        tiles.tiles.to_vec(),
    );
    if let Some(t) = BUILT.lock().ok().and_then(|m| m.get(&key).cloned()) {
        return Ok(t);
    }
    // Built outside the lock, so that threads starting games on other maps do not wait; two
    // threads on one new map may both build it, and either copy serves.
    let built = Arc::new(Terrain::build(tiles)?);
    if let Ok(mut m) = BUILT.lock() {
        return Ok(m.entry(key).or_insert(built).clone());
    }
    Ok(built)
}
