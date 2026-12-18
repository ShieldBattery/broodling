//! Batch building-placement check for the computer AI's 64 × 64 search grid.
//!
//! Computes the exact same candidate `Grid` as calling `placement_state_for_ai` on every cell in
//! `lo..hi` × `lo..hi`, by testing each map tile once, eroding by the building's tile footprint,
//! stamping pylon psi fields, and running one window-wide finder border query for unit and
//! resource-depot collisions instead of up to 4096 separate queries.

use super::grid::{Grid, SIDE};
use crate::finder::{FinderBox, Rect};
use crate::game::Game;
use crate::list::Slot;
use crate::power::in_psi_field;
use crate::setup::player_kind;
use crate::unit::status;
use broodling_rules::UnitId;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

/// Tile flags matching `construction.rs`.
const OCCUPIED: u32 = 0x0800_0000;
const CREEP: u32 = 0x0040_0000;
const ZERG_MASK: u32 = 0x2080_0000;
const OTHER_MASK: u32 = 0x20c0_0000;

const fn is_gas_building(id: u16) -> bool {
    matches!(id, 0x6e | 0x95 | 0x9d)
}

fn overlaps_tile(b: FinderBox, x: i32, y: i32) -> bool {
    b.left < x + 32 && b.right > x && b.top < y + 32 && b.bottom > y
}

/// Mask with bits `lo..hi` set (both in `0..=64`).
const fn bit_range(lo: usize, hi: usize) -> u64 {
    let w = hi.saturating_sub(lo);
    if w == 0 {
        0
    } else if w >= 64 {
        u64::MAX
    } else {
        ((1u64 << w) - 1) << lo
    }
}

impl Game {
    /// Batch equivalent of testing `placement_state_for_ai(worker, p, (tx, ty, id)) == 0` over
    /// `row in lo..hi`, `col in lo..hi` around tile center `(ctx, cty)`.
    pub(super) fn ai_placement_grid_for(
        &mut self,
        id: UnitId,
        worker: Slot,
        p: u8,
        (ctx, cty): (i32, i32),
        lo: usize,
        hi: usize,
    ) -> Grid {
        if lo >= hi || hi > SIDE {
            return Grid::EMPTY;
        }
        let [pw, ph] = units::PLACEBOX_SIZE[id.index()].map(i32::from);
        let (tw, th) = (pw / 32, ph / 32);
        let (gx0, gy0) = (ctx - 32, cty - 32);
        // Fall back to the per-tile path for gas buildings, open generation windows, unusual
        // footprints, off-range centers where i16 pixel arithmetic could wrap, or a landed
        // building as the worker (a parent relocating for its add-on), whose own tiles do not
        // count as occupied.
        let landed_worker =
            worker.is_some() && self.units[worker].status_flags & status::GROUNDED_BUILDING != 0;
        if is_gas_building(id.0)
            || landed_worker
            || self.finder.generation_window_open()
            || !(1..=8).contains(&tw)
            || !(1..=6).contains(&th)
            || !(-256..=512).contains(&gx0)
            || !(-256..=512).contains(&gy0)
        {
            return self.ai_placement_grid_slow(id, worker, p, (ctx, cty), lo, hi);
        }

        let rf = units::SPECIAL_ABILITY_FLAGS[id.index()];
        let psi = if rf & special_ability::REQUIRES_PSI != 0 {
            let m = self.ai_placement_psi_grid(p, (gx0, gy0), (pw, ph), lo, hi);
            if m.is_empty() {
                return Grid::EMPTY;
            }
            Some(m)
        } else {
            None
        };

        let (nv, ne) = if self.players.kinds.get(usize::from(p)) == Some(&player_kind::HUMAN) {
            (1u32 << p, 1u32 << (u32::from(p) + 8))
        } else {
            (0, 0)
        };
        let mut g = self.ai_placement_tile_grid(id, rf, (nv, ne), (gx0, gy0), (tw, th), lo, hi);
        if let Some(psi) = psi {
            for r in lo..hi {
                g.0[r] &= psi.0[r];
            }
        }
        if g.is_empty() {
            return Grid::EMPTY;
        }

        self.ai_placement_clear_blocking_units(&mut g, id, worker, nv, (gx0, gy0), (pw, ph));
        g
    }

    /// Reference per-cell loop used as fallback and debug cross-check.
    pub(super) fn ai_placement_grid_slow(
        &mut self,
        id: UnitId,
        worker: Slot,
        p: u8,
        (ctx, cty): (i32, i32),
        lo: usize,
        hi: usize,
    ) -> Grid {
        let mut g = Grid::EMPTY;
        for row in lo..hi {
            for col in lo..hi {
                let tx = (ctx - 32 + col as i32) as i16;
                let ty = (cty - 32 + row as i32) as i16;
                if self.placement_state_for_ai(worker, p, (tx, ty, id)) == 0 {
                    g.set(row, col);
                }
            }
        }
        g
    }

    /// Cells in `lo..hi` × `lo..hi` powered by at least one pylon of `player`.
    fn ai_placement_psi_grid(
        &self,
        player: u8,
        (gx0, gy0): (i32, i32),
        (pw, ph): (i32, i32),
        lo: usize,
        hi: usize,
    ) -> Grid {
        let mut psi = Grid::EMPTY;
        let lo_i = lo as i32;
        let hi_i = hi as i32;
        for pylon in self.pylons.list.iter(&self.pylons.links) {
            if self.units[pylon].player != player {
                continue;
            }
            let pos = self.unit_pos(pylon);
            let (px, py) = (i32::from(pos.x), i32::from(pos.y));
            let c0 = (px - 255 - pw / 2 - gx0 * 32).div_euclid(32).max(lo_i);
            let c1 = ((px + 255 - pw / 2 - gx0 * 32).div_euclid(32) + 1).min(hi_i);
            let r0 = (py - 159 - ph / 2 - gy0 * 32).div_euclid(32).max(lo_i);
            let r1 = ((py + 159 - ph / 2 - gy0 * 32).div_euclid(32) + 1).min(hi_i);
            if c0 >= c1 || r0 >= r1 {
                continue;
            }
            for row in r0..r1 {
                let y = (gy0 + row) * 32 + ph / 2;
                let mut bits = 0u64;
                for col in c0..c1 {
                    let x = (gx0 + col) * 32 + pw / 2;
                    if in_psi_field(px, py, x, y) {
                        bits |= 1u64 << col;
                    }
                }
                psi.0[row as usize] |= bits;
            }
        }
        psi
    }

    /// Cells in `lo..hi` × `lo..hi` whose `tw × th` tile footprint is in bounds and passes the
    /// tile-flag, occupied-tile and resource-depot proximity checks.
    #[allow(clippy::too_many_arguments)] // Window geometry and cached building flags.
    fn ai_placement_tile_grid(
        &mut self,
        id: UnitId,
        rf: u32,
        (nv, ne): (u32, u32),
        (gx0, gy0): (i32, i32),
        (tw, th): (i32, i32),
        lo: usize,
        hi: usize,
    ) -> Grid {
        let (mw, mh) = (
            i32::from(self.world.width()),
            i32::from(self.world.height()),
        );
        let tile_rows = hi + th as usize - 1;
        let tile_cols = hi + tw as usize - 1;
        let req_creep = rf & special_ability::REQUIRES_CREEP != 0;
        let zerg = units::STAR_EDIT_GROUP_FLAGS[id.index()] & 1 != 0;
        let terrain_mask = if zerg { ZERG_MASK } else { OTHER_MASK };
        let is_beacon = (0xc2..=0xc7).contains(&id.0);

        let mut tile_ok = [0u128; SIDE + 6];
        for (r, row_slot) in tile_ok.iter_mut().enumerate().take(tile_rows).skip(lo) {
            let ty = gy0 + r as i32;
            if !(0..mh).contains(&ty) {
                continue;
            }
            let row_off = (ty * mw) as usize;
            let c_start = lo.max((-gx0).max(0) as usize);
            let c_end = tile_cols.min((mw - gx0).max(0) as usize);
            let mut bits = 0u128;
            for c in c_start..c_end {
                let tx = gx0 + c as i32;
                let f = self.world.tile_flag(row_off + tx as usize);
                if f & ne != 0 {
                    continue;
                }
                let ok = if f & nv == 0 {
                    if req_creep {
                        f & CREEP != 0 && f & OCCUPIED == 0
                    } else {
                        let beacon = is_beacon && f & 0x8000_0000 != 0;
                        (f & terrain_mask == 0 || beacon) && f & OCCUPIED == 0
                    }
                } else {
                    true
                };
                if ok {
                    bits |= 1u128 << c;
                }
            }
            *row_slot = bits;
        }

        if rf & special_ability::RESOURCE_DEPOT != 0 {
            self.ai_placement_clear_resource_proximity(
                &mut tile_ok,
                (gx0, gy0),
                lo,
                tile_rows,
                tile_cols,
            );
        }

        // Erode tile_ok horizontally by `tw`, then vertically by `th`.
        let mut horiz = [0u64; SIDE + 6];
        for r in lo..tile_rows {
            let mut h = tile_ok[r];
            for dx in 1..tw {
                h &= tile_ok[r] >> dx;
            }
            horiz[r] = h as u64;
        }
        let col_mask = bit_range(lo, hi);
        let mut g = Grid::EMPTY;
        for r in lo..hi {
            let mut v = horiz[r];
            for dy in 1..th {
                v &= horiz[r + dy as usize];
            }
            g.0[r] = v & col_mask;
        }
        g
    }

    /// Clears tiles in `tile_ok` for which `resource_too_close(tx, ty)` is true, using a single
    /// border query over the union of all depot proximity squares in the window.
    fn ai_placement_clear_resource_proximity(
        &mut self,
        tile_ok: &mut [u128; SIDE + 6],
        (gx0, gy0): (i32, i32),
        lo: usize,
        tile_rows: usize,
        tile_cols: usize,
    ) {
        let union = Rect::new(
            ((gx0 + lo as i32) * 32 - 96) as i16,
            ((gy0 + lo as i32) * 32 - 96) as i16,
            ((gx0 + tile_cols as i32 - 1) * 32 + 128) as i16,
            ((gy0 + tile_rows as i32 - 1) * 32 + 128) as i16,
        );
        let mut found = self.query.take();
        self.finder.border_query(union, &mut found);
        for &u in &found {
            if units::SPECIAL_ABILITY_FLAGS[self.units[u].unit_id.index()]
                & special_ability::RESOURCE_CONTAINER
                == 0
            {
                continue;
            }
            let Some(fb) = self.finder.stored_box(u) else {
                continue;
            };
            // `resource_too_close(tx, ty)` queries `[tx*32 - 96, tx*32 + 128)` by
            // `[ty*32 - 96, ty*32 + 128)`.
            let ty_lo = (fb.top - 128).div_euclid(32) + 1;
            let ty_hi = (fb.bottom + 96).div_euclid(32);
            let r_lo = (ty_lo - gy0).max(lo as i32) as usize;
            let r_hi = ((ty_hi - gy0 + 1).min(tile_rows as i32)).max(0) as usize;
            if r_lo >= r_hi {
                continue;
            }
            let mut col_clear = 0u128;
            for edge in [fb.left, fb.right] {
                let tx_lo = (edge - 128).div_euclid(32) + 1;
                let tx_hi = (edge + 96).div_euclid(32);
                let c_lo = (tx_lo - gx0).max(lo as i32);
                let c_hi = (tx_hi - gx0 + 1).min(tile_cols as i32);
                if c_lo < c_hi {
                    let w = (c_hi - c_lo) as u32;
                    col_clear |= ((1u128 << w) - 1) << c_lo;
                }
            }
            if col_clear != 0 {
                for row in &mut tile_ok[r_lo..r_hi] {
                    *row &= !col_clear;
                }
            }
        }
        found.clear();
        self.query.give(found);
    }

    /// Clears cells in `g` blocked by a unit in `unit_pass` (`builder = Slot::NONE`,
    /// `include_invisible = true`, `addon = false`), using one border query over the bounding box
    /// of remaining candidates.
    fn ai_placement_clear_blocking_units(
        &mut self,
        g: &mut Grid,
        id: UnitId,
        worker: Slot,
        nv: u32,
        (gx0, gy0): (i32, i32),
        (pw, ph): (i32, i32),
    ) {
        let mut r_min = SIDE;
        let mut r_max = 0usize;
        let mut col_union = 0u64;
        for (r, &bits) in g.0.iter().enumerate() {
            if bits != 0 {
                r_min = r_min.min(r);
                r_max = r;
                col_union |= bits;
            }
        }
        if col_union == 0 {
            return;
        }
        let c_min = col_union.trailing_zeros() as usize;
        let c_max = 63 - col_union.leading_zeros() as usize;
        let [bl, bt, br, bb] = units::BOUNDS[id.index()].map(i32::from);
        let union = Rect::new(
            ((gx0 + c_min as i32) * 32 + pw / 2 - bl) as i16,
            ((gy0 + r_min as i32) * 32 + ph / 2 - bt) as i16,
            ((gx0 + c_max as i32) * 32 + pw / 2 + br) as i16,
            ((gy0 + r_max as i32) * 32 + ph / 2 + bb) as i16,
        );
        let (tw, th) = (pw / 32, ph / 32);
        let mw = i32::from(self.world.width());
        let mut found = self.query.take();
        self.finder.border_query(union, &mut found);
        for &u in &found {
            let v = &self.units[u];
            if u == worker
                || v.status_flags & (status::FLYING | status::GROUNDED_BUILDING) != 0
                || matches!(v.unit_id.0, 0xca | 0x69)
                || self.sprite_hidden(u)
            {
                continue;
            }
            let Some(fb) = self.finder.stored_box(u) else {
                continue;
            };
            // Cells whose `tw × th` footprint can overlap `fb`.
            let c0 = ((fb.left - 32 * tw).div_euclid(32) + 1 - gx0).max(c_min as i32);
            let c1 = ((fb.right - 1).div_euclid(32) + 1 - gx0).min(c_max as i32 + 1);
            let r0 = ((fb.top - 32 * th).div_euclid(32) + 1 - gy0).max(r_min as i32);
            let r1 = ((fb.bottom - 1).div_euclid(32) + 1 - gy0).min(r_max as i32 + 1);
            if c0 >= c1 || r0 >= r1 {
                continue;
            }
            let span_mask = bit_range(c0 as usize, c1 as usize);
            for row in r0 as usize..r1 as usize {
                let mut cand = g.0[row] & span_mask;
                if cand == 0 {
                    continue;
                }
                let ty = gy0 + row as i32;
                let cy = ty * 32 + ph / 2;
                let (r_t, r_b) = (cy - bt, cy + bb);
                if fb.bottom < r_t || fb.top >= r_b {
                    continue;
                }
                while cand != 0 {
                    let col = cand.trailing_zeros() as usize;
                    cand &= cand - 1;
                    let tx = gx0 + col as i32;
                    let cx = tx * 32 + pw / 2;
                    let (r_l, r_r) = (cx - bl, cx + br);
                    let in_border =
                        (fb.left >= r_l && fb.left < r_r) || (fb.right >= r_l && fb.right < r_r);
                    if !in_border {
                        continue;
                    }
                    let mut blocks = false;
                    'tiles: for dy in 0..th {
                        let y = (ty + dy) * 32;
                        if fb.top >= y + 32 || fb.bottom <= y {
                            continue;
                        }
                        let row_off = ((ty + dy) * mw) as usize;
                        for dx in 0..tw {
                            let x = (tx + dx) * 32;
                            if overlaps_tile(fb, x, y)
                                && (nv == 0
                                    || self.world.tile_flag(row_off + (tx + dx) as usize) & nv == 0)
                            {
                                blocks = true;
                                break 'tiles;
                            }
                        }
                    }
                    if blocks {
                        g.clear(row, col);
                    }
                }
            }
        }
        found.clear();
        self.query.give(found);
    }
}
