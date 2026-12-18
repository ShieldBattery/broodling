//! Creep growth, placement and recession (creep.md 1 to 3.5): the set-up when a creep building
//! is created, one growth step, the creep a Zerg building lays when it completes, and receding
//! creep (registering tiles, the recede step, stopping it).
//!
//! Like [`crate::vision`], this works on borrowed state ([`CreepMap`]) so the game can own the
//! arrays. The synced state a creep change writes (creep.md 4.0) is:
//! - the tile id, which enters cv5 group 1 (the creep module's own "has creep" test);
//! - the creep original, the id the creep replaced, stored once;
//! - the flag word's walkable, unwalkable and creep bits, recomputed from the new id by the
//!   terrain's tile-change rule ([`crate::terrain::flags`]).
//!
//! Not modeled, because nothing synced reads them: the creep tile's subtile (the game picks it
//! with the unsynced C runtime `rand()`; every creep subtile has the same flags, so this module
//! writes [`CREEP_TILE_ID`] and every reader here tests the group), megatile bit 15, flag
//! 0x40000000 and the creep border array (all display state, creep.md 2.5).
//!
//! Deciding which tiles of a dying or canceled building recede needs the unit finder (the
//! sustain test, creep.md 3.4 step 4), so that scan is the game's (`crate::recession`); this
//! module registers the tiles it picks.

mod area;
mod recede;
#[cfg(test)]
mod tests;

pub use area::{
    CreepArea, TileRect, creep_area, in_creep_ellipse, requires_creep, spreads_creep,
    tile_has_creep,
};
pub use recede::RecedingCreep;

use crate::rng::Rng;
use crate::terrain::flags::{bit, retile};
use area::{placement_size, wide_completion_creep};
use broodling_rules::UnitId;
use broodling_tiles::Tileset;

/// The tile id this module writes for a creep tile: group 1, subtile 0. The game picks subtile
/// 0 to 12 with the unsynced C runtime generator (creep.md 2.6); in every tileset with creep
/// they share one set of flags and are low ground, and no simulation code reads which one it is.
pub const CREEP_TILE_ID: u16 = 0x10;

/// What a growth step did (`advance_unit_creep_spread`'s return value).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpreadResult {
    /// 0: nothing was placed and no occupied candidate was seen.
    Exhausted,
    /// 1: one tile was placed (and one draw made).
    Placed,
    /// 2: nothing was placed, but an eligible tile without creep in the rectangle is occupied.
    Occupied,
}

/// What [`CreepMap::initialize_unit_creep_spread`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct CreepSetup {
    /// Footprint tiles given creep (eligible ones, including any that already had it). No draws.
    pub footprint: u32,
    /// Tiles added by growth steps: one draw each.
    pub grown: u32,
}

/// The creep state of a map's tiles, all row-major, `width * height` long.
pub struct CreepMap<'a> {
    /// The per-tile flag word (`map-init.md` 2.4).
    flags: &'a mut [u32],
    /// The tile ids: creep tiles are cv5 group 1.
    tile_ids: &'a mut [u16],
    /// The id each creep tile replaced; 0 = none.
    originals: &'a mut [u16],
    width: u16,
    height: u16,
    tileset: &'static Tileset,
    /// The receding tiles, refiled when a neighbor's creep changes.
    receding: &'a mut RecedingCreep,
}

impl std::fmt::Debug for CreepMap<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CreepMap")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("tileset", &self.tileset.name)
            .finish_non_exhaustive()
    }
}

/// How one tile reads to a growth step's scan (creep.md 3.2 step 2).
#[cfg(any(test, debug_assertions))]
enum Candidate {
    /// Has creep, is not eligible, has no creep neighbor or is outside the ellipse.
    Skip,
    /// Eligible, no creep, occupied.
    Occupied,
    /// A candidate with this many creep neighbors (1 to 8).
    Neighbors(u8),
}

/// Maximum `|dx|` inside the creep ellipse for each `|dy| <= 200` (`(dy^2 << 8) + dx^2 * 100 <= 0x9C4000`).
const ELLIPSE_MAX_DX: [u16; 201] = {
    let mut t = [0u16; 201];
    let mut dy = 0usize;
    while dy <= 200 {
        let rem = (0x009c_4000u32 - (((dy * dy) as u32) << 8)) / 100;
        t[dy] = rem.isqrt() as u16;
        dy += 1;
    }
    t
};

/// Scan an outside-ellipse row segment for an eligible, occupied tile without creep: such a tile
/// makes a step that places nothing report `SpreadResult::Occupied`, as one inside the ellipse
/// does.
///
/// Tests `flags` before `tile_ids` and `next_flags` because almost no outside-ellipse tile is
/// occupied, rejecting in a single load.
#[inline]
fn row_has_occupied(
    row_tiles: &[u16],
    row_flags: &[u32],
    next_flags: Option<&[u32]>,
    start: usize,
    end: usize,
) -> bool {
    const MASK: u32 = bit::PARTIALLY_WALKABLE | bit::UNBUILDABLE | bit::OCCUPIED;
    let fl = &row_flags[start..end];
    let tiles = &row_tiles[start..end];
    if let Some(nfl) = next_flags {
        let nfl = &nfl[start..end];
        for i in 0..fl.len() {
            if fl[i] & MASK == bit::OCCUPIED
                && !tile_has_creep(tiles[i])
                && nfl[i] & bit::UNBUILDABLE == 0
            {
                return true;
            }
        }
    } else {
        for i in 0..fl.len() {
            if fl[i] & MASK == bit::OCCUPIED && !tile_has_creep(tiles[i]) {
                return true;
            }
        }
    }
    false
}

/// Creep neighbors around an interior tile `i` (all 8 surrounding tiles are on the map).
#[inline]
fn neighbor_count_interior(tile_ids: &[u16], i: usize, w: usize) -> u8 {
    u8::from(tile_has_creep(tile_ids[i - w - 1]))
        + u8::from(tile_has_creep(tile_ids[i - w]))
        + u8::from(tile_has_creep(tile_ids[i - w + 1]))
        + u8::from(tile_has_creep(tile_ids[i - 1]))
        + u8::from(tile_has_creep(tile_ids[i + 1]))
        + u8::from(tile_has_creep(tile_ids[i + w - 1]))
        + u8::from(tile_has_creep(tile_ids[i + w]))
        + u8::from(tile_has_creep(tile_ids[i + w + 1]))
}

impl<'a> CreepMap<'a> {
    /// # Panics
    /// If an array holds fewer than `width * height` entries.
    pub fn new(
        flags: &'a mut [u32],
        tile_ids: &'a mut [u16],
        originals: &'a mut [u16],
        width: u16,
        height: u16,
        tileset: &'static Tileset,
        receding: &'a mut RecedingCreep,
    ) -> Self {
        let n = usize::from(width) * usize::from(height);
        assert!(flags.len() >= n && tile_ids.len() >= n && originals.len() >= n);
        Self {
            flags,
            tile_ids,
            originals,
            width,
            height,
            tileset,
            receding,
        }
    }

    /// The index of tile `(tx, ty)`, if it is on the map.
    fn index(&self, tx: i32, ty: i32) -> Option<usize> {
        let inside =
            (0..i32::from(self.width)).contains(&tx) && (0..i32::from(self.height)).contains(&ty);
        inside.then(|| ty as usize * usize::from(self.width) + tx as usize)
    }

    /// Whether the tile has creep by its tile id (the creep module's view, creep.md 1).
    /// Off-map tiles have none.
    pub fn has_creep(&self, tx: i32, ty: i32) -> bool {
        self.index(tx, ty)
            .is_some_and(|i| tile_has_creep(self.tile_ids[i]))
    }

    /// Whether creep may be placed on the tile (`tile_supports_creep_spread`, creep.md 1): it is
    /// neither partially walkable nor unbuildable, and unless it is in the bottom row the tile
    /// below is not unbuildable. Off-map tiles are not.
    pub fn is_eligible(&self, tx: i32, ty: i32) -> bool {
        let Some(i) = self.index(tx, ty) else {
            return false;
        };
        if self.flags[i] & (bit::PARTIALLY_WALKABLE | bit::UNBUILDABLE) != 0 {
            return false;
        }
        ty + 1 == i32::from(self.height)
            || self.flags[i + usize::from(self.width)] & bit::UNBUILDABLE == 0
    }

    /// Whether the tile is under a landed building's footprint (flag 0x08000000). Off-map tiles
    /// are not.
    pub fn is_occupied(&self, tx: i32, ty: i32) -> bool {
        self.index(tx, ty)
            .is_some_and(|i| self.flags[i] & bit::OCCUPIED != 0)
    }

    /// How many of the 8 surrounding on-map tiles have creep by tile id
    /// (`count_neighboring_tiles_with_flag`).
    pub fn neighbor_count(&self, tx: i32, ty: i32) -> u8 {
        let (w, h) = (usize::from(self.width), usize::from(self.height));
        if tx > 0 && tx + 1 < w as i32 && ty > 0 && ty + 1 < h as i32 {
            let i = ty as usize * w + tx as usize;
            return neighbor_count_interior(self.tile_ids, i, w);
        }
        let mut n = 0;
        for dy in -1..=1 {
            for dx in -1..=1 {
                if (dx, dy) != (0, 0) && self.has_creep(tx + dx, ty + dy) {
                    n += 1;
                }
            }
        }
        n
    }

    /// Place creep on an on-map tile (`place_creep_tile_modifier` and the tile-change callback,
    /// creep.md 3.1): keep the current id as the original unless one is stored, write the creep
    /// id, and recompute the flags from it.
    fn place(&mut self, i: usize) {
        if self.originals[i] == 0 {
            self.originals[i] = self.tile_ids[i];
        }
        self.tile_ids[i] = CREEP_TILE_ID;
        self.flags[i] = retile(self.flags[i], self.tileset, CREEP_TILE_ID);
        self.refile_neighbors(i);
    }

    /// The tile-change callback's last step (`reveal_creep_tiles_around_position`, creep.md 3.1
    /// step 5): each receding creep neighbor, in the table's order, moves to the head of the
    /// list for its new count if the count changed. A receding flag with no entry (only from
    /// cv5 flag 0x1000 at load) is skipped here; the game's outcome there is not the engine's.
    fn refile_neighbors(&mut self, i: usize) {
        const AROUND: [(i32, i32); 8] = [
            (-1, -1),
            (0, -1),
            (1, -1),
            (-1, 0),
            (1, 0),
            (-1, 1),
            (0, 1),
            (1, 1),
        ];
        let w = usize::from(self.width);
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        for (dx, dy) in AROUND {
            let (nx, ny) = (x + dx, y + dy);
            let Some(n) = self.index(nx, ny) else {
                continue;
            };
            if !tile_has_creep(self.tile_ids[n]) || self.flags[n] & bit::CREEP_RECEDING == 0 {
                continue;
            }
            let count = self.neighbor_count(nx, ny);
            if let Some(e) = self.receding.find(nx as u8, ny as u8) {
                self.receding.refile(e, count);
            }
        }
    }

    /// `register_dcreep_entry`: the tile joins the head of the list for its creep
    /// neighbor count and is flagged receding. False when the pool is full. No draw.
    pub fn register_receding(&mut self, tx: i32, ty: i32) -> bool {
        let i = self.index(tx, ty).expect("registered tiles are on the map");
        let count = self.neighbor_count(tx, ty);
        if !self.receding.register(tx as u8, ty as u8, count) {
            return false;
        }
        self.flags[i] |= bit::CREEP_RECEDING;
        true
    }

    /// The recede step's part after its timer (`update_dcreep_lists`, creep.md 3.4):
    /// in the lowest non-empty list, the entry `rand_between(0, size - 1)` from the head (one
    /// draw, source 0x1B) loses its creep and its entry. Call it each object step; it counts its
    /// own wait.
    pub fn recede_step(&mut self, rng: &mut Rng) {
        if !self.receding.tick() {
            return;
        }
        let Some((n, size)) = self.receding.lowest() else {
            return;
        };
        let pick = rng.draw_range(0, i32::from(size) - 1);
        let (e, x, y) = self
            .receding
            .nth(n, pick as usize)
            .expect("the pick is within the list");
        let i = self
            .index(i32::from(x), i32::from(y))
            .expect("entries are on the map");
        self.receding.release(e);
        self.flags[i] &= !bit::CREEP_RECEDING;
        self.remove(i);
    }

    /// `stop_creep_disappearing_at_building` (creep.md 3.5): every receding tile of
    /// the type's area (inside the ellipse for a spreading area) keeps its creep and leaves the
    /// lists. No draw.
    pub fn stop_receding(&mut self, unit_type: UnitId, x: i32, y: i32, completed: bool) {
        let area = creep_area(unit_type, x, y, completed, self.width, self.height);
        let r = area.rect;
        for ty in r.top..=r.bottom {
            for tx in r.left..=r.right {
                let Some(i) = self.index(tx, ty) else {
                    continue;
                };
                if self.flags[i] & bit::CREEP_RECEDING == 0
                    || (area.ellipse && !in_creep_ellipse(tx, ty, x, y))
                {
                    continue;
                }
                if let Some(e) = self.receding.find(tx as u8, ty as u8) {
                    self.receding.release(e);
                    self.flags[i] &= !bit::CREEP_RECEDING;
                }
            }
        }
    }

    #[cfg(any(test, debug_assertions))]
    fn candidate(&self, tx: i32, ty: i32, area: &CreepArea, x: i32, y: i32) -> Candidate {
        let Some(i) = self.index(tx, ty) else {
            return Candidate::Skip;
        };
        if tile_has_creep(self.tile_ids[i]) || !self.is_eligible(tx, ty) {
            return Candidate::Skip;
        }
        if self.flags[i] & bit::OCCUPIED != 0 {
            return Candidate::Occupied;
        }
        if area.ellipse && !in_creep_ellipse(tx, ty, x, y) {
            return Candidate::Skip;
        }
        let n = self.neighbor_count(tx, ty);
        if n == 0 {
            return Candidate::Skip;
        }
        Candidate::Neighbors(n)
    }

    /// One growth step (`advance_unit_creep_spread`, creep.md 3.2) for a unit of `unit_type` at
    /// pixel `(x, y)`, with the type's completed area.
    ///
    /// The tiles of the area are scanned in rows, top to bottom and left to right. Of the
    /// candidates with the most creep neighbors, the one at index `(r >> 4) % count` in scan
    /// order gets creep, `r` being one draw (source 0x1A). With no candidate there is no draw.
    ///
    /// The highest-count candidates are kept in a small stack buffer so one pass suffices. Tiles
    /// of the rectangle that are off the map are skipped; the game's unclamped edge (see
    /// [`creep_area`]) differs from that only on a map under about 20 by 13 tiles, which the
    /// start marks.
    pub fn advance_unit_creep_spread(
        &mut self,
        rng: &mut Rng,
        unit_type: UnitId,
        x: i32,
        y: i32,
    ) -> SpreadResult {
        let area = creep_area(unit_type, x, y, true, self.width, self.height);
        let (w, h) = (usize::from(self.width), usize::from(self.height));
        let top = area.rect.top.max(0) as usize;
        let bottom = area.rect.bottom.min(h as i32 - 1);
        let left = area.rect.left.max(0) as usize;
        let right = area.rect.right.min(w as i32 - 1);
        if bottom < top as i32 || right < left as i32 {
            return SpreadResult::Exhausted;
        }
        let (bottom, right) = (bottom as usize, right as usize);
        let mut occupied = false;
        let (mut best, mut count) = (0u8, 0usize);
        let mut best_tiles = [0u32; 32];
        let tile_ids = &*self.tile_ids;
        let flags = &*self.flags;
        for ty in top..=bottom {
            let row = ty * w;
            let not_bottom = ty + 1 < h;
            let interior_y = ty > 0 && not_bottom;
            // Compute the exact contiguous `tx` interval inside the creep ellipse once per row via
            // `ELLIPSE_MAX_DX`, avoiding per-row `isqrt` and per-tile multiplies.
            let (el_left, el_right) = if !area.ellipse {
                (left, right)
            } else {
                let dy = (ty as i32)
                    .wrapping_mul(32)
                    .wrapping_add(16)
                    .wrapping_sub(y);
                let ady = dy.unsigned_abs();
                if ady > 200 {
                    (right + 1, left)
                } else {
                    let max_dx = i32::from(ELLIPSE_MAX_DX[ady as usize]);
                    let lo = (x + 15 - max_dx) >> 5;
                    let hi = (x - 16 + max_dx) >> 5;
                    if hi < left as i32 || lo > right as i32 {
                        (right + 1, left)
                    } else {
                        (lo.max(left as i32) as usize, hi.min(right as i32) as usize)
                    }
                }
            };
            let row_tiles = &tile_ids[row..row + w];
            let row_flags = &flags[row..row + w];
            let next_flags = not_bottom.then(|| &flags[row + w..row + 2 * w]);
            if el_left > el_right {
                if !occupied && row_has_occupied(row_tiles, row_flags, next_flags, left, right + 1)
                {
                    occupied = true;
                }
                continue;
            }
            if !occupied
                && el_left > left
                && row_has_occupied(row_tiles, row_flags, next_flags, left, el_left)
            {
                occupied = true;
            }
            let in_tiles = &row_tiles[el_left..=el_right];
            let in_flags = &row_flags[el_left..=el_right];
            let in_next = next_flags.map(|nf| &nf[el_left..=el_right]);
            for off in 0..in_tiles.len() {
                if tile_has_creep(in_tiles[off]) {
                    continue;
                }
                let f = in_flags[off];
                if f & (bit::PARTIALLY_WALKABLE | bit::UNBUILDABLE) != 0 {
                    continue;
                }
                if let Some(nf) = in_next
                    && nf[off] & bit::UNBUILDABLE != 0
                {
                    continue;
                }
                if f & bit::OCCUPIED != 0 {
                    occupied = true;
                    continue;
                }
                let tx = el_left + off;
                let i = row + tx;
                let n = if interior_y && tx > 0 && tx + 1 < w {
                    neighbor_count_interior(tile_ids, i, w)
                } else {
                    self.neighbor_count(tx as i32, ty as i32)
                };
                if n > best {
                    best = n;
                    best_tiles[0] = i as u32;
                    count = 1;
                } else if n == best && n != 0 {
                    if count < best_tiles.len() {
                        best_tiles[count] = i as u32;
                    }
                    count += 1;
                }
            }
            if !occupied
                && el_right < right
                && row_has_occupied(row_tiles, row_flags, next_flags, el_right + 1, right + 1)
            {
                occupied = true;
            }
        }
        #[cfg(debug_assertions)]
        {
            let r = area.rect;
            let (mut ref_best, mut ref_count, mut ref_occ) = (0u8, 0usize, false);
            for ty in r.top..=r.bottom {
                for tx in r.left..=r.right {
                    match self.candidate(tx, ty, &area, x, y) {
                        Candidate::Skip => {}
                        Candidate::Occupied => ref_occ = true,
                        Candidate::Neighbors(n) if n > ref_best => (ref_best, ref_count) = (n, 1),
                        Candidate::Neighbors(n) => ref_count += usize::from(n == ref_best),
                    }
                }
            }
            debug_assert_eq!((best, count, occupied), (ref_best, ref_count, ref_occ));
        }
        if count == 0 {
            return if occupied {
                SpreadResult::Occupied
            } else {
                SpreadResult::Exhausted
            };
        }
        let pick = ((u32::from(rng.draw()) >> 4) % count as u32) as usize;
        let chosen = if pick < best_tiles.len() {
            best_tiles[pick] as usize
        } else {
            let r = area.rect;
            let mut seen = 0usize;
            let mut found = 0usize;
            'scan: for ty in r.top..=r.bottom {
                for tx in r.left..=r.right {
                    let Some(i) = self.index(tx, ty) else {
                        continue;
                    };
                    if !tile_has_creep(self.tile_ids[i])
                        && self.is_eligible(tx, ty)
                        && self.flags[i] & bit::OCCUPIED == 0
                        && (!area.ellipse || in_creep_ellipse(tx, ty, x, y))
                        && self.neighbor_count(tx, ty) == best
                    {
                        if seen == pick {
                            found = i;
                            break 'scan;
                        }
                        seen += 1;
                    }
                }
            }
            found
        };
        #[cfg(debug_assertions)]
        {
            let r = area.rect;
            let mut seen = 0usize;
            let mut ref_chosen = None;
            'verify: for ty in r.top..=r.bottom {
                for tx in r.left..=r.right {
                    if let Candidate::Neighbors(n) = self.candidate(tx, ty, &area, x, y)
                        && n == best
                    {
                        if seen == pick {
                            ref_chosen = self.index(tx, ty);
                            break 'verify;
                        }
                        seen += 1;
                    }
                }
            }
            debug_assert_eq!(
                Some(chosen),
                ref_chosen,
                "creep chosen tile differs from reference scan"
            );
        }
        self.place(chosen);
        SpreadResult::Placed
    }

    /// The creep set-up of a unit at creation (`initialize_unit_creep_spread`, creep.md 3.3),
    /// for a type that spreads creep on creation or requires it; the caller decides that.
    ///
    /// 1. Every eligible tile of the footprint (`x / 32 - pw / 64`, `y / 32 - ph / 64`, `pw / 32`
    ///    by `ph / 32`) gets creep: no occupied check, no "already has creep" check, no draws.
    /// 2. Growth steps with the unit's own type while they place a tile.
    pub fn initialize_unit_creep_spread(
        &mut self,
        rng: &mut Rng,
        unit_type: UnitId,
        x: i32,
        y: i32,
    ) -> CreepSetup {
        let (pw, ph) = placement_size(unit_type);
        let (tx0, ty0) = (x / 32 - pw / 64, y / 32 - ph / 64);
        let mut setup = CreepSetup::default();
        for ty in ty0..ty0 + ph / 32 {
            for tx in tx0..tx0 + pw / 32 {
                // Off-map footprint tiles are skipped; no building reaches one.
                if self.is_eligible(tx, ty) {
                    let i = self.index(tx, ty).expect("eligible tiles are on the map");
                    self.place(i);
                    setup.footprint += 1;
                }
            }
        }
        while self.advance_unit_creep_spread(rng, unit_type, x, y) == SpreadResult::Placed {
            setup.grown += 1;
        }
        setup
    }

    /// The creep a Zerg building lays when it completes (`place_creep_spreading_unit`, creep.md
    /// 3.3 "Completion"). Returns the number of tiles given creep. No draws.
    ///
    /// A type that requires creep but does not spread it gets nothing. Otherwise the occupied
    /// flag is cleared over the footprint (`(x - pw / 2) / 32`, `(y - ph / 2) / 32`, `pw / 32` by
    /// `ph / 32`), every on-map, eligible, unoccupied tile of the creep rectangle gets creep in
    /// row order, and the footprint is marked occupied again. The rectangle is the footprint,
    /// or for the Hatchery family the footprint widened by 2 tiles each side and 1 above and
    /// below, without its four corners.
    ///
    /// This writes the occupied bit itself, since it sits in the flag word borrowed here: after
    /// the call the whole footprint is occupied, whatever it was before. A placed footprint is
    /// on the map; off-map tiles are skipped here.
    pub fn place_creep_spreading_unit(&mut self, unit_type: UnitId, x: i32, y: i32) -> u32 {
        if !spreads_creep(unit_type, true) && requires_creep(unit_type) {
            return 0;
        }
        let (pw, ph) = placement_size(unit_type);
        let foot = TileRect {
            left: (x - pw / 2) / 32,
            top: (y - ph / 2) / 32,
            right: (x - pw / 2) / 32 + pw / 32 - 1,
            bottom: (y - ph / 2) / 32 + ph / 32 - 1,
        };
        self.mark_occupied(foot, false);
        let (rect, corners) = if wide_completion_creep(unit_type) {
            let r = TileRect {
                left: foot.left - 2,
                top: foot.top - 1,
                right: foot.right + 2,
                bottom: foot.bottom + 1,
            };
            (r, false)
        } else {
            (foot, true)
        };
        let mut placed = 0;
        for ty in rect.top..=rect.bottom {
            for tx in rect.left..=rect.right {
                let corner =
                    (tx == rect.left || tx == rect.right) && (ty == rect.top || ty == rect.bottom);
                if corner && !corners {
                    continue;
                }
                let Some(i) = self.index(tx, ty) else {
                    continue;
                };
                if self.is_eligible(tx, ty) && self.flags[i] & bit::OCCUPIED == 0 {
                    self.place(i);
                    placed += 1;
                }
            }
        }
        self.mark_occupied(foot, true);
        placed
    }

    /// Remove creep from an on-map tile (`remove_creep_tile_modifier` and the tile-change
    /// callback, creep.md 3.1): a tile with no original (map creep) is left alone.
    fn remove(&mut self, i: usize) {
        let original = self.originals[i];
        if original == 0 {
            return;
        }
        self.tile_ids[i] = original;
        self.originals[i] = 0;
        self.flags[i] = retile(self.flags[i], self.tileset, original);
        self.refile_neighbors(i);
    }

    /// `place_unit_creep_area(type, x, y, return_false)`: every creep tile of the
    /// type's completed area (inside the ellipse for a spreading type) loses its creep at once,
    /// with no recession and no draw. A gas building's death uses it (creep.md 3.4).
    pub fn remove_unit_creep_area(&mut self, unit_type: UnitId, x: i32, y: i32) {
        let area = creep_area(unit_type, x, y, true, self.width, self.height);
        let r = area.rect;
        for ty in r.top..=r.bottom {
            for tx in r.left..=r.right {
                let Some(i) = self.index(tx, ty) else {
                    continue;
                };
                if tile_has_creep(self.tile_ids[i])
                    && (!area.ellipse || in_creep_ellipse(tx, ty, x, y))
                {
                    self.remove(i);
                }
            }
        }
    }

    fn mark_occupied(&mut self, r: TileRect, set: bool) {
        for ty in r.top..=r.bottom {
            for tx in r.left..=r.right {
                if let Some(i) = self.index(tx, ty) {
                    if set {
                        self.flags[i] |= bit::OCCUPIED;
                    } else {
                        self.flags[i] &= !bit::OCCUPIED;
                    }
                }
            }
        }
    }
}
