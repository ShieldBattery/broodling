//! Pure arithmetic shared by movement and range computations (`docs/spec/movement.md` 5.2, 5.8).

mod table;
#[cfg(test)]
mod tests;

pub use table::DIRECTION_VECTORS;

/// A map position in pixels, as the game stores it: two signed 16-bit coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Point {
    pub x: i16,
    pub y: i16,
}

impl Point {
    pub const fn new(x: i16, y: i16) -> Self {
        Self { x, y }
    }
}

/// Thresholds on `|(dy << 8) / dx|`: entry `i` is the largest slope that still maps to index
/// `i`. The last entry is "always large enough" and is the unsigned maximum so that `|i32::MIN|`
/// still matches it.
///
/// This is the game's table in the 64-bit 13515 binary (64 `u32`s), which
/// `bw_atan_fp8` (called by `xy_direction`) binary-searches for the first entry
/// not below the magnitude.
const SLOPE_TABLE: [u32; 64] = [
    7,
    13,
    19,
    26,
    32,
    38,
    45,
    51,
    58,
    65,
    71,
    78,
    85,
    92,
    99,
    107,
    114,
    122,
    129,
    137,
    146,
    154,
    163,
    172,
    181,
    190,
    200,
    211,
    221,
    233,
    244,
    256,
    269,
    283,
    297,
    312,
    329,
    346,
    364,
    384,
    405,
    428,
    452,
    479,
    509,
    542,
    578,
    619,
    664,
    716,
    775,
    844,
    926,
    1023,
    1141,
    1287,
    1476,
    1726,
    2076,
    2600,
    3471,
    5211,
    10429,
    u32::MAX,
];

/// The direction (0 = up, 64 = right, 128 = down, 192 = left) of the vector `(dx, dy)`.
///
/// `dy << 8` and the division are 32-bit; the division truncates toward zero and wraps for
/// `i32::MIN / -1`.
#[must_use]
pub fn xy_direction(dx: i32, dy: i32) -> u8 {
    if dx == 0 {
        return if dy <= 0 { 0 } else { 128 };
    }
    let t = (dy << 8).wrapping_div(dx);
    let mag = t.unsigned_abs();
    // The last entry is u32::MAX, so a match always exists.
    let idx = SLOPE_TABLE.partition_point(|&e| e < mag).min(63) as i32;
    let a = if t < 0 { -idx } else { idx };
    let r = if dx > 0 { a + 64 } else { a + 192 };
    (r & 255) as u8
}

/// The approximate distance for the vector `(dx, dy)`.
///
/// Absolute values wrap, so `i32::MIN` stays `i32::MIN` (negative), and the additions wrap.
/// Shifts are arithmetic. The spec does not say what the game does there; it is not reachable
/// from real coordinates.
#[must_use]
pub fn approximate_distance(dx: i32, dy: i32) -> i32 {
    let (ax, ay) = (dx.wrapping_abs(), dy.wrapping_abs());
    let (big, small) = if ax >= ay { (ax, ay) } else { (ay, ax) };
    if big >> 2 >= small {
        return big;
    }
    let w = small.wrapping_add(small >> 1);
    big.wrapping_add(w >> 2)
        .wrapping_add(w >> 7)
        .wrapping_sub(big >> 6)
        .wrapping_sub(big >> 4)
}

/// The per-axis velocity for a direction and speed: `(vector * speed) >> 8`, with a wrapping
/// signed 32-bit multiply and an arithmetic shift.
#[must_use]
pub fn velocity(direction: u8, speed: i32) -> (i32, i32) {
    let (vx, vy) = DIRECTION_VECTORS[usize::from(direction)];
    (vx.wrapping_mul(speed) >> 8, vy.wrapping_mul(speed) >> 8)
}
