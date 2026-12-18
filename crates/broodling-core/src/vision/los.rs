//! Ground line-of-sight propagation on static blocking bitplanes (`vision.md` 1.6, 7).

use super::bitplanes::TileBitplanes;
use super::tables::{MAX_SIDE, Rows};
use super::{Elevation, SIGHT_TABLES};

/// Result of [`TileBitplanes::line_of_sight_classified`].
pub(super) enum Los {
    /// Every on-map tile in the sight table's full shape is reached (no blocking tile in the
    /// inner `(2*range + 1)^2` box and the origin is on the map).
    FullShape,
    /// Partially blocked or off-map reach set.
    Custom(Rows),
}

impl TileBitplanes {
    /// Build the static LOS-blocking bitplanes from `terrain_flags` (reading only height bits).
    pub fn rebuild_blocking(&mut self, terrain_flags: &[u32]) {
        let w = usize::from(self.width);
        let h = usize::from(self.height);
        for p in &mut self.block_rows {
            p.fill(0);
        }
        for p in &mut self.block_cols {
            p.fill(0);
        }
        let masks = [
            Elevation::Low.blocking(),
            Elevation::Middle.blocking(),
            Elevation::High.blocking(),
        ];
        for y in 0..h {
            let row_off = y * w;
            let rw_off = y * self.row_words;
            let cw_idx = y >> 6;
            let cw_bit = 1u64 << (y & 63);
            for x in 0..w {
                let f = terrain_flags[row_off + x];
                if f & masks[0] == 0 {
                    continue;
                }
                let r_idx = rw_off + (x >> 6);
                let r_bit = 1u64 << (x & 63);
                let c_idx = x * self.col_words + cw_idx;
                self.block_rows[0][r_idx] |= r_bit;
                self.block_cols[0][c_idx] |= cw_bit;
                if f & masks[1] != 0 {
                    self.block_rows[1][r_idx] |= r_bit;
                    self.block_cols[1][c_idx] |= cw_bit;
                    if f & masks[2] != 0 {
                        self.block_rows[2][r_idx] |= r_bit;
                        self.block_cols[2][c_idx] |= cw_bit;
                    }
                }
            }
        }
    }

    /// Compute ground line of sight of `range` from `(tx, ty)` at `elevation` using the static
    /// blocking bitplanes.
    pub(super) fn line_of_sight(
        &self,
        terrain_flags: &[u32],
        tx: i32,
        ty: i32,
        range: u32,
        elevation: Elevation,
    ) -> Rows {
        match self.line_of_sight_classified(terrain_flags, tx, ty, range, elevation) {
            Los::FullShape => {
                let shape = SIGHT_TABLES[range as usize].shape();
                let h = range as i32 + 1;
                let (w, ht) = (i32::from(self.width), i32::from(self.height));
                let (lo, hi) = ((-tx).max(-h), (w - 1 - tx).min(h));
                let cols_on = if lo > hi {
                    0
                } else {
                    (u32::MAX >> (31 - (hi - lo))) << (lo + h)
                };
                let mut rows = [0; MAX_SIDE];
                let top_y = (ty - h).max(0);
                let bot_y = (ty + h).min(ht - 1);
                for y in top_y..=bot_y {
                    let s = (y - ty + h) as usize;
                    rows[s] = shape[s] & cols_on;
                }
                rows
            }
            Los::Custom(rows) => rows,
        }
    }

    /// Compute ground line of sight of `range` from `(tx, ty)` at `elevation` using the static
    /// blocking bitplanes, returning [`Los::FullShape`] when the unblocked shape clipped to the
    /// map is exact.
    pub(super) fn line_of_sight_classified(
        &self,
        // Only read by debug_assert_eq! cross-checks.
        #[cfg_attr(not(debug_assertions), allow(unused_variables))] terrain_flags: &[u32],
        tx: i32,
        ty: i32,
        range: u32,
        elevation: Elevation,
    ) -> Los {
        let table = &SIGHT_TABLES[range as usize];
        let shape = table.shape();
        let h = range as i32 + 1;
        let (w, ht) = (i32::from(self.width), i32::from(self.height));
        let span = |lo: i32, hi: i32| -> u32 {
            let (lo, hi) = (lo.max(-h), hi.min(h));
            if lo > hi {
                0
            } else {
                (u32::MAX >> (31 - (hi - lo))) << (lo + h)
            }
        };
        let (cols_on, rows_on) = (span(-tx, w - 1 - tx), span(-ty, ht - 1 - ty));
        let elev = match elevation {
            Elevation::Low => 0,
            Elevation::Middle => 1,
            Elevation::High => 2,
        };
        let b_rows = &self.block_rows[elev];
        let b_cols = &self.block_cols[elev];
        let rw = self.row_words;
        let cw = self.col_words;

        // Precompute horizontal extraction window for the full reveal width.
        let left_x = (tx - h).max(0);
        let right_x = (tx + h).min(w - 1);
        let left_x_clip = (left_x - (tx - h)) as u32;
        let wx0 = (left_x as usize) >> 6;
        let x_bit = (left_x as u32) & 63;
        let x_spans = left_x <= right_x && x_bit + (right_x - left_x + 1) as u32 > 64;

        // Fast path: when the origin is on the map and no blocking tile exists in the inner
        // `(2*range + 1)^2` box (outermost ring `h` cannot block further propagation), every
        // on-map tile in the shape is reached because predecessors lie between a tile and the
        // origin.
        let origin_on_map = (tx as u32) < (w as u32) && (ty as u32) < (ht as u32);
        let inner_l = (tx - range as i32).max(0);
        let inner_r = (tx + range as i32).min(w - 1);
        let inner_t = (ty - range as i32).max(0);
        let inner_b = (ty + range as i32).min(ht - 1);
        if origin_on_map && inner_l <= inner_r && inner_t <= inner_b {
            let iw0 = (inner_l as usize) >> 6;
            let ibit = (inner_l as u32) & 63;
            let inx = (inner_r - inner_l + 1) as u32;
            let mut any_block = 0u64;
            if ibit + inx <= 64 {
                let imask = (u64::MAX >> (64 - inx)) << ibit;
                for y in inner_t..=inner_b {
                    any_block |= b_rows[y as usize * rw + iw0] & imask;
                }
            } else {
                let m0 = u64::MAX << ibit;
                let m1 = u64::MAX >> (64 - (ibit + inx - 64));
                for y in inner_t..=inner_b {
                    let i = y as usize * rw + iw0;
                    any_block |= (b_rows[i] & m0) | (b_rows[i + 1] & m1);
                }
            }
            if any_block == 0 {
                #[cfg(debug_assertions)]
                {
                    let mut rows = [0; MAX_SIDE];
                    let top_y = (ty - h).max(0);
                    let bot_y = (ty + h).min(ht - 1);
                    for y in top_y..=bot_y {
                        let s = (y - ty + h) as usize;
                        rows[s] = shape[s] & cols_on;
                    }
                    debug_assert_eq!(
                        rows,
                        super::line_of_sight_on_flags(
                            terrain_flags,
                            self.width,
                            self.height,
                            tx,
                            ty,
                            range,
                            elevation,
                        ),
                        "open-area line of sight differs from the walk"
                    );
                }
                return Los::FullShape;
            }
        }

        // Precompute vertical extraction window for columns.
        let top_y = (ty - h).max(0);
        let bot_y = (ty + h).min(ht - 1);
        let top_y_clip = (top_y - (ty - h)) as u32;
        let wy0 = (top_y as usize) >> 6;
        let y_bit = (top_y as u32) & 63;
        let y_spans = top_y <= bot_y && y_bit + (bot_y - top_y + 1) as u32 > 64;

        let (outward_pos, outward_neg) = (span(1, h), span(-h, -1));
        let grow = |o: u32| o | ((o << 1) & outward_pos) | ((o >> 1) & outward_neg);

        let open_row = |reached: u32, dy: i32| -> u32 {
            if reached == 0 {
                return 0;
            }
            let row_idx = (ty + dy) as usize * rw + wx0;
            let mut raw = b_rows[row_idx] >> x_bit;
            if x_spans {
                raw |= b_rows[row_idx + 1] << (64 - x_bit);
            }
            reached & !((raw as u32) << left_x_clip)
        };
        let open_column = |rows: &mut Rows, reached: u32, dx: i32, bit: usize| -> u32 {
            if reached == 0 {
                return 0;
            }
            let mut m = reached;
            while m != 0 {
                let i = m.trailing_zeros();
                m &= m - 1;
                rows[i as usize] |= 1 << bit;
            }
            let col_idx = (tx + dx) as usize * cw + wy0;
            let mut raw = b_cols[col_idx] >> y_bit;
            if y_spans {
                raw |= b_cols[col_idx + 1] << (64 - y_bit);
            }
            reached & !((raw as u32) << top_y_clip)
        };

        let row = |dy: i32| (0..ht).contains(&(ty + dy));
        let column = |dx: i32| (0..w).contains(&(tx + dx));
        let mut rows = [0; MAX_SIDE];
        let core = span(-1, 1);
        let core_row = |dy| if row(dy) { core & cols_on } else { 0 };
        let core_column = |dx| if column(dx) { core & rows_on } else { 0 };
        for dy in -1..=1 {
            rows[(dy + h) as usize] = core_row(dy);
        }
        let mut top = open_row(core_row(-1), -1);
        let mut bottom = open_row(core_row(1), 1);
        let mut scratch = [0; MAX_SIDE];
        let mut left = open_column(&mut scratch, core_column(-1), -1, 0);
        let mut right = open_column(&mut scratch, core_column(1), 1, 0);
        for k in 2..=h {
            let (ring, inner) = (span(-k, k), span(-k + 1, k - 1));
            let (near, far) = ((h - k) as usize, (h + k) as usize);
            let side_row = |o: u32, dy: i32, s: usize| {
                if row(dy) {
                    grow(o) & ring & shape[s] & cols_on
                } else {
                    0
                }
            };
            let (reach_top, reach_bottom) = (side_row(top, -k, near), side_row(bottom, k, far));
            rows[near] |= reach_top;
            rows[far] |= reach_bottom;
            top = open_row(reach_top, -k);
            bottom = open_row(reach_bottom, k);
            let side_column = |o: u32, dx: i32, s: usize| {
                if column(dx) {
                    grow(o) & inner & shape[s] & rows_on
                } else {
                    0
                }
            };
            let (reach_left, reach_right) =
                (side_column(left, -k, near), side_column(right, k, far));
            let corners = |at: usize| ((top >> at) & 1) << near | ((bottom >> at) & 1) << far;
            left = open_column(&mut rows, reach_left, -k, near) | corners(near);
            right = open_column(&mut rows, reach_right, k, far) | corners(far);
        }
        debug_assert_eq!(
            rows,
            super::line_of_sight_on_flags(
                terrain_flags,
                self.width,
                self.height,
                tx,
                ty,
                range,
                elevation,
            ),
            "bitplane line of sight differs from the walk"
        );
        Los::Custom(rows)
    }
}
