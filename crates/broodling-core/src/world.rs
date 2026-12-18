//! The map as a game holds it: the shared, immutable terrain of the map plus the per-game tile
//! state that units, vision and creep change (`map-init.md` 2.2 to 2.6, 7).
//!
//! The terrain (regions, contours, megatiles, the map-load flags) is a pure function of the map
//! and is shared between games. Each game owns its own copy of the per-tile state the simulation
//! writes: the flag word (creep and the occupied bit in its high half), the vision bitplanes
//! (the game's low half of that word), the tile ids (creep rewrites them) and the creep
//! originals.

use crate::terrain::Terrain;
use crate::terrain::flags::bit;
use crate::vision::{TileBitplanes, VISION_BITS};
use broodling_tiles::minitile;
use std::sync::Arc;

/// The map a game is played on.
#[derive(Clone, Debug)]
pub struct World {
    /// `None` only for games made with `Game::new`, which have no map: every terrain query
    /// then reports the run inexact.
    terrain: Option<Arc<Terrain>>,
    width: u16,
    height: u16,
    /// The terrain flag word of every tile, row-major (high 16 bits; low 16 vision bits live in
    /// `vision`).
    pub(crate) flags: Box<[u32]>,
    /// Per-player tile visibility and exploration bitplanes.
    pub(crate) vision: TileBitplanes,
    /// The tile id of every tile.
    pub(crate) tile_ids: Box<[u16]>,
    /// The id each creep tile replaced; 0 for none (`creep.md` 2.1).
    pub(crate) creep_originals: Box<[u16]>,
    /// The receding creep tiles and the recede timers (`creep.md` 2.2).
    pub(crate) receding: crate::creep::RecedingCreep,
}

impl World {
    /// A map with no terrain: every tile unseen and unexplored, terrain bits clear.
    pub fn blank(width: u16, height: u16) -> Self {
        let n = usize::from(width) * usize::from(height);
        Self {
            terrain: None,
            width,
            height,
            flags: vec![0; n].into_boxed_slice(),
            vision: TileBitplanes::new(width, height),
            tile_ids: vec![0; n].into_boxed_slice(),
            creep_originals: vec![0; n].into_boxed_slice(),
            receding: crate::creep::RecedingCreep::default(),
        }
    }

    /// The state right after the map's `MTXM` (`map-init.md` 2.3, 2.4): the terrain's flags with
    /// every tile unseen and unexplored by every player, its tile ids, no creep originals.
    pub fn new(terrain: Arc<Terrain>) -> Self {
        let flags: Box<[u32]> = terrain
            .tile_flags()
            .iter()
            .map(|&f| f & !VISION_BITS)
            .collect();
        let tile_ids = terrain.tile_ids().into();
        let n = terrain.tile_ids().len();
        let (width, height) = (terrain.width(), terrain.height());
        let mut vision = TileBitplanes::new(width, height);
        vision.rebuild_blocking(&flags);
        Self {
            width,
            height,
            terrain: Some(terrain),
            flags,
            vision,
            tile_ids,
            creep_originals: vec![0; n].into_boxed_slice(),
            receding: crate::creep::RecedingCreep::default(),
        }
    }

    /// The receding creep (`creep.md` 2.2).
    pub const fn receding(&self) -> &crate::creep::RecedingCreep {
        &self.receding
    }

    pub const fn width(&self) -> u16 {
        self.width
    }

    pub const fn height(&self) -> u16 {
        self.height
    }

    pub fn terrain(&self) -> Option<&Terrain> {
        self.terrain.as_deref()
    }

    /// The shared terrain itself, so a caller can hold it while mutating the game.
    pub(crate) fn terrain_arc(&self) -> Option<Arc<Terrain>> {
        self.terrain.clone()
    }

    /// The full flag word of every tile (terrain high half plus vision low half), row-major.
    pub fn tile_flags(&self) -> Vec<u32> {
        self.vision.combine_flags(&self.flags)
    }

    /// The full flag word (terrain high half plus vision low half) of tile `i`.
    #[inline]
    pub fn tile_flag(&self, i: usize) -> u32 {
        (self.flags[i] & !VISION_BITS) | self.vision.tile_word(i)
    }

    /// The full flag word of tile `i`, or `None` if out of bounds.
    #[inline]
    pub fn tile_flag_checked(&self, i: usize) -> Option<u32> {
        self.flags
            .get(i)
            .map(|&f| (f & !VISION_BITS) | self.vision.tile_word(i))
    }

    /// Replace both terrain flags and tile vision bitplanes from full SC:R `map_tile_flags`
    /// words (used on state import).
    pub(crate) fn import_flags(&mut self, flags: &[u32]) {
        self.flags = flags.iter().map(|&f| f & !VISION_BITS).collect();
        self.vision.load_from_flags(flags);
    }

    /// The tile id of every tile, row-major.
    pub fn tile_ids(&self) -> &[u16] {
        &self.tile_ids
    }

    /// The creep original of every tile, row-major; 0 for none.
    pub fn creep_originals(&self) -> &[u16] {
        &self.creep_originals
    }

    /// The index of the tile holding pixel `(x, y)`, if it is on the map.
    pub fn tile_at(&self, x: i32, y: i32) -> Option<usize> {
        let (tx, ty) = (x / 32, y / 32);
        let inside = x >= 0
            && y >= 0
            && (0..i32::from(self.width)).contains(&tx)
            && (0..i32::from(self.height)).contains(&ty);
        inside.then(|| ty as usize * usize::from(self.width) + tx as usize)
    }

    /// `is_walkable_position` (placement.md 1.1 step 2) on the game's flags: creep is walkable, a
    /// partially walkable tile answers by the minitile under the point, any other tile by its
    /// walkable flag. `None` without terrain (the minitile is unknown); an off-map point is not
    /// walkable.
    pub fn point_walkable(&self, x: i32, y: i32) -> Option<bool> {
        let Some(i) = self.tile_at(x, y) else {
            return Some(false);
        };
        let f = self.flags[i];
        if f & bit::CREEP != 0 {
            return Some(true);
        }
        if f & bit::PARTIALLY_WALKABLE == 0 {
            return Some(f & bit::WALKABLE != 0);
        }
        let terrain = self.terrain()?;
        let megatile = terrain.megatiles()[i] & !crate::terrain::flags::CREEP_ID_BIT;
        let minis = terrain.tileset().megatile_minitiles(megatile);
        let m = ((y / 8) & 3) as usize * 4 + ((x / 8) & 3) as usize;
        Some(minis[m] & minitile::WALKABLE != 0)
    }
}

impl crate::recopy::Recopy for World {
    fn recopy(&mut self, src: &Self) {
        let Self {
            terrain,
            width,
            height,
            flags,
            vision,
            tile_ids,
            creep_originals,
            receding,
        } = self;
        // Shared and immutable: the same map's terrain.
        terrain.clone_from(&src.terrain);
        width.clone_from(&src.width);
        height.clone_from(&src.height);
        flags.recopy(&src.flags);
        vision.recopy(&src.vision);
        tile_ids.recopy(&src.tile_ids);
        creep_originals.recopy(&src.creep_originals);
        receding.recopy(&src.receding);
    }
}
