//! The pylon power field (`docs/spec/construction.md` 1.1.4): which buildings a pylon powers.
//! The mask itself is baked from the game's `Juice01.grp` into `generated::pylon`.

use crate::generated::pylon::{COLS, HH, HW, MASK, ROWS};

/// Half the field's width in pixels: a building at `|dx| >= HALF_WIDTH` is never powered.
pub const HALF_WIDTH: i32 = HW;
/// Half the field's height in pixels.
pub const HALF_HEIGHT: i32 = HH;
/// Mask columns (`2 * HALF_WIDTH / 32`).
pub const MASK_COLS: usize = COLS;
/// Mask rows (`2 * HALF_HEIGHT / 32`).
pub const MASK_ROWS: usize = ROWS;

/// Whether a pylon powers a building whose center is `(dx, dy)` pixels from the pylon's
/// (building minus pylon). Ownership and the pylon's own state are the caller's business.
pub fn powered(dx: i32, dy: i32) -> bool {
    if dx.abs() >= HW || dy.abs() >= HH {
        return false;
    }
    // Both sums are in 0 < _ < 2 * H here, so the division is a plain floor.
    let col = ((HW + dx) / 32) as usize;
    let row = ((HH + dy) / 32) as usize;
    MASK[row][col]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// OpenBW's `psi_field_mask` (`bwgame.h`), indexed `[|dy|][|dx|]` quadrant cells.
    const OPENBW: [[bool; 8]; 5] = {
        const fn row(v: [u8; 8]) -> [bool; 8] {
            let mut r = [false; 8];
            let mut i = 0;
            while i < 8 {
                r[i] = v[i] != 0;
                i += 1;
            }
            r
        }
        [
            row([1, 1, 1, 1, 1, 1, 1, 1]),
            row([1, 1, 1, 1, 1, 1, 1, 1]),
            row([1, 1, 1, 1, 1, 1, 1, 0]),
            row([1, 1, 1, 1, 1, 1, 0, 0]),
            row([1, 1, 1, 0, 0, 0, 0, 0]),
        ]
    };

    /// OpenBW's `is_in_psionic_matrix_range`, transcribed.
    fn openbw(dx: i32, dy: i32) -> bool {
        let (mut x, mut y) = (dx.unsigned_abs(), dy.unsigned_abs());
        if x >= 256 || y >= 160 {
            return false;
        }
        if dx < 0 {
            x -= 1;
        }
        if dy < 0 {
            y -= 1;
        }
        OPENBW[(y / 32) as usize][(x / 32) as usize]
    }

    #[test]
    fn dimensions() {
        assert_eq!((HALF_WIDTH, HALF_HEIGHT), (256, 160));
        assert_eq!((MASK_COLS, MASK_ROWS), (16, 10));
    }

    #[test]
    fn mirrored_both_ways() {
        for row in 0..ROWS {
            for col in 0..COLS {
                assert_eq!(MASK[row][col], MASK[row][COLS - 1 - col]);
                assert_eq!(MASK[row][col], MASK[ROWS - 1 - row][col]);
            }
        }
    }

    #[test]
    fn shape() {
        assert!(powered(0, 0));
        assert!(powered(255, 0) && powered(-255, 0));
        assert!(powered(0, 159) && powered(0, -159));
        assert!(!powered(256, 0) && !powered(-256, 0));
        assert!(!powered(0, 160) && !powered(0, -160));
        // The corners are cut off.
        assert!(!powered(255, 159) && !powered(-255, -159));
        // The bottom row is powered only near the center.
        assert!(powered(95, 159) && !powered(96, 159));
        assert!(powered(-96, -159) && !powered(-97, -159));
    }

    #[test]
    fn matches_openbw() {
        let mut differ = Vec::new();
        for dy in -170..=170 {
            for dx in -270..=270 {
                if powered(dx, dy) != openbw(dx, dy) {
                    differ.push((dx, dy));
                }
            }
        }
        assert!(
            differ.is_empty(),
            "{} offsets differ: {differ:?}",
            differ.len()
        );
    }
}
