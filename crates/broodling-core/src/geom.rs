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
/// This is the game's table in the 13515 binary (64 `u32`s), which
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

/// Exact reciprocal multipliers `ceil(2^32 / d)` for `2 <= d <= 256`.
///
/// For any `n < 2^24` and `2 <= d <= 256`, `((n as u64 * RECIP[d] as u64) >> 32) as u32 == n / d`.
const RECIP: [u32; 257] = {
    let mut t = [0u32; 257];
    let mut d = 2usize;
    while d <= 256 {
        t[d] = (1u64 << 32).div_ceil(d as u64) as u32;
        d += 1;
    }
    t
};

/// The direction (0 = up, 64 = right, 128 = down, 192 = left) of the vector `(dx, dy)`.
///
/// `dy << 8` and the division are 32-bit; the division truncates toward zero and wraps for
/// `i32::MIN / -1`.
#[inline]
#[must_use]
pub fn xy_direction(dx: i32, dy: i32) -> u8 {
    if dx == 0 {
        return if dy <= 0 { 0 } else { 128 };
    }
    let dy8 = dy.wrapping_shl(8);
    let adx = dx.unsigned_abs();
    let ady8 = dy8.unsigned_abs();
    let mag = if adx.wrapping_sub(2) < 255 && ady8 < (1 << 24) {
        ((u64::from(ady8) * u64::from(RECIP[adx as usize])) >> 32) as u32
    } else if adx == 1 {
        if dy8 == i32::MIN && dx == -1 {
            return 129;
        }
        ady8
    } else {
        ady8 / adx
    };
    let idx = slope_index(mag);
    let a = if (dy8 ^ dx) < 0 { -idx } else { idx };
    let r = if dx > 0 { a + 64 } else { a + 192 };
    r as u8
}

/// The index of the first [`SLOPE_TABLE`] entry not below `mag`, at most 63.
#[inline]
fn slope_index(mag: u32) -> i32 {
    if mag < 1024 {
        i32::from(SMALL_SLOPE_INDEX[mag as usize])
    } else {
        slope_index_large(mag)
    }
}

/// [`slope_index`] for `mag >= 1024` (entries 54..=63 of [`SLOPE_TABLE`]).
fn slope_index_large(mag: u32) -> i32 {
    // Entries 0 to 53 are all below 1024; entry 63 is u32::MAX.
    54 + i32::from(mag > SLOPE_TABLE[54])
        + i32::from(mag > SLOPE_TABLE[55])
        + i32::from(mag > SLOPE_TABLE[56])
        + i32::from(mag > SLOPE_TABLE[57])
        + i32::from(mag > SLOPE_TABLE[58])
        + i32::from(mag > SLOPE_TABLE[59])
        + i32::from(mag > SLOPE_TABLE[60])
        + i32::from(mag > SLOPE_TABLE[61])
        + i32::from(mag > SLOPE_TABLE[62])
}

/// [`slope_index`] for every magnitude below 1024, which the first 54 entries of
/// [`SLOPE_TABLE`] cover: one load instead of a search for the common slopes.
const SMALL_SLOPE_INDEX: [u8; 1024] = {
    let mut t = [0u8; 1024];
    let (mut m, mut i) = (0, 0);
    while m < 1024 {
        while SLOPE_TABLE[i] < m as u32 {
            i += 1;
        }
        t[m] = i as u8;
        m += 1;
    }
    t
};

/// The approximate distance for the vector `(dx, dy)`.
///
/// Absolute values wrap, so `i32::MIN` stays `i32::MIN` (negative), and the additions wrap.
/// Shifts are arithmetic. The spec does not say what the game does there; it is not reachable
/// from real coordinates.
#[inline]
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
#[inline]
#[must_use]
pub fn velocity(direction: u8, speed: i32) -> (i32, i32) {
    let (vx, vy) = DIRECTION_VECTORS[usize::from(direction)];
    (vx.wrapping_mul(speed) >> 8, vy.wrapping_mul(speed) >> 8)
}
