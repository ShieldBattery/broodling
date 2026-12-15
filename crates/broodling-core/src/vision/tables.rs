//! The sight tables (vision.md 1.6): for each range 0 to 11, the tiles a reveal can reach, in the
//! order the game walks them, each with the one or two earlier tiles line of sight comes through.
//!
//! Built at compile time by a port of the game's generator, so nothing is computed at run time.

/// Ranges with a table: 0 to 11. A reveal with a larger range does nothing.
pub const RANGES: usize = 12;

/// The 3x3 core around the origin: the first entries of every table.
pub const CORE: usize = 9;

/// Entries in the largest table (range 11).
pub const MAX_ENTRIES: usize = 489;

/// The side of the largest mask (range 11).
pub const MAX_SIDE: usize = 2 * (RANGES - 1) + 3;

/// A reveal's tiles as rows: row `dy + r + 1`, bit `dx + r + 1` for range `r`, so the origin is
/// bit and row `r + 1`. The largest mask has [`MAX_SIDE`] rows of as many bits.
pub type Rows = [u32; MAX_SIDE];

/// A subset of one range's tiles packed: each row's run of the shape's bits, row after row,
/// from bit 0 of word 0 (the largest shape has 489 tiles).
pub type Packed = [u64; 8];

/// No predecessor.
pub const NO_PREDECESSOR: u16 = u16::MAX;

/// One tile of a reveal, relative to the origin tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub dx: i8,
    pub dy: i8,
    /// Indices of the predecessors in the same table. Both are [`NO_PREDECESSOR`] for a core
    /// entry; the second is for an entry with one predecessor.
    pub pred: [u16; 2],
}

const EMPTY: Entry = Entry {
    dx: 0,
    dy: 0,
    pred: [NO_PREDECESSOR; 2],
};

/// An entry in the form a reveal walks: its offset and two slots of a reach array whose slot 0
/// is always open and whose slot `k + 1` holds entry `k`. A core entry names slot 0 twice, an
/// entry with one predecessor names it twice, so "reached" is one OR with no special case.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    pub dx: i8,
    pub dy: i8,
    pub via: [u16; 2],
}

const NO_LINK: Link = Link {
    dx: 0,
    dy: 0,
    via: [0; 2],
};

/// The entries of one range, in walk order.
#[derive(Clone, Debug)]
pub struct SightTable {
    len: usize,
    entries: [Entry; MAX_ENTRIES],
    links: [Link; MAX_ENTRIES],
    air: Rows,
    shape: Rows,
    /// Per row: where its run starts in [`Packed`], its lowest bit and its width.
    layout: [(u16, u8, u8); MAX_SIDE],
}

impl SightTable {
    pub fn entries(&self) -> &[Entry] {
        &self.entries[..self.len]
    }

    /// The entries as [`Link`]s, same order.
    pub fn links(&self) -> &[Link] {
        &self.links[..self.len]
    }

    /// Every tile of the table, as [`Rows`]. The shape is the same transposed.
    pub const fn shape(&self) -> &Rows {
        &self.shape
    }

    /// Pack a subset of the shape's tiles.
    pub fn pack(&self, rows: &Rows) -> Packed {
        let mut p = [0; 8];
        for (&row, &(off, lo, len)) in rows.iter().zip(&self.layout) {
            if len == 0 {
                continue;
            }
            let v = u64::from(row >> lo);
            let (w, s) = (usize::from(off) / 64, usize::from(off) % 64);
            p[w] |= v << s;
            if s + usize::from(len) > 64 {
                p[w + 1] |= v >> (64 - s);
            }
        }
        p
    }

    /// The rows of a subset [`Self::pack`] packed.
    pub fn unpack(&self, p: &Packed) -> Rows {
        let mut rows = [0; MAX_SIDE];
        for (row, &(off, lo, len)) in rows.iter_mut().zip(&self.layout) {
            if len == 0 {
                continue;
            }
            let (w, s) = (usize::from(off) / 64, usize::from(off) % 64);
            let mut v = p[w] >> s;
            if s + usize::from(len) > 64 {
                v |= p[w + 1] << (64 - s);
            }
            *row = ((v & ((1 << len) - 1)) as u32) << lo;
        }
        rows
    }

    /// The tiles an air reveal covers, all but the last [`CORE`] entries, as [`Rows`].
    pub const fn air(&self) -> &Rows {
        &self.air
    }
}

/// The table of every range, index = range.
pub static SIGHT_TABLES: [SightTable; RANGES] = build_all();

/// The shape of range `r` as mask cells, `[row][column]` with the origin at `(r + 1, r + 1)`.
/// A port of the game's generator.
const fn shape(r: usize) -> [[bool; MAX_SIDE]; MAX_SIDE] {
    let mut g = [[false; MAX_SIDE]; MAX_SIDE];
    let h = (r + 1) as i32;
    let mut row = h - 1;
    while row <= h + 1 {
        let mut col = h - 1;
        while col <= h + 1 {
            g[row as usize][col as usize] = true;
            col += 1;
        }
        row += 1;
    }
    let (mut cur_x1, mut max_x1, mut cur_x2, mut max_x2) = (0, 2 * h, h, h);
    let (mut i, mut max_i) = (0, h);
    let (mut c1, mut c2, mut m, mut chg) = (0, h * h, h * (h - 1), 2 * h);
    loop {
        if cur_x1 <= max_x1 {
            mark(&mut g, cur_x2, cur_x1, max_x1);
            mark(&mut g, max_x2, cur_x1, max_x1);
        }
        if cur_x2 <= max_x2 {
            mark(&mut g, cur_x1, cur_x2, max_x2);
            mark(&mut g, max_x1, cur_x2, max_x2);
        }
        c2 += 1 - c1 - 2;
        c1 += 2;
        cur_x2 -= 1;
        max_x2 += 1;
        // The game compares unsigned; neither side goes negative for ranges 0 to 11.
        assert!(c2 >= 0 && m >= 0);
        if c2 <= m {
            max_i -= 1;
            cur_x1 += 1;
            max_x1 -= 1;
            m -= chg - 2;
            chg -= 2;
        }
        i += 1;
        if i > max_i {
            break;
        }
    }
    g
}

/// Mark `row`, columns `from..=to`.
const fn mark(g: &mut [[bool; MAX_SIDE]; MAX_SIDE], row: i32, from: i32, to: i32) {
    let mut col = from;
    while col <= to {
        g[row as usize][col as usize] = true;
        col += 1;
    }
}

const fn signum(v: i32) -> i32 {
    if v > 0 {
        1
    } else if v < 0 {
        -1
    } else {
        0
    }
}

const fn outward(v: i32) -> i32 {
    if v >= 0 { 1 } else { -1 }
}

const fn build(r: usize) -> SightTable {
    let g = shape(r);
    let h = (r + 1) as i32;
    // Entry index of each cell, for predecessor lookup.
    let mut index = [[NO_PREDECESSOR; MAX_SIDE]; MAX_SIDE];
    let mut t = SightTable {
        len: 0,
        entries: [EMPTY; MAX_ENTRIES],
        links: [NO_LINK; MAX_ENTRIES],
        air: [0; MAX_SIDE],
        shape: [0; MAX_SIDE],
        layout: [(0, 0, 0); MAX_SIDE],
    };
    push(&mut t, &g, &mut index, h, 0, 0);
    let mut k = 1;
    while k <= h {
        // Top edge left to right, right edge down, bottom edge right to left, left edge up.
        let mut x = -k + 1;
        while x <= k {
            push(&mut t, &g, &mut index, h, x, -k);
            x += 1;
        }
        let mut y = -k + 1;
        while y <= k {
            push(&mut t, &g, &mut index, h, k, y);
            y += 1;
        }
        let mut x = k - 1;
        while x >= -k {
            push(&mut t, &g, &mut index, h, x, k);
            x -= 1;
        }
        let mut y = k - 1;
        while y >= -k {
            push(&mut t, &g, &mut index, h, -k, y);
            y -= 1;
        }
        k += 1;
    }
    let mut e = 0;
    while e < t.len {
        let Entry { dx, dy, .. } = t.entries[e];
        let (row, bit) = ((dy as i32 + h) as usize, 1 << (dx as i32 + h));
        if e < t.len - CORE {
            t.air[row] |= bit;
        }
        t.shape[row] |= bit;
        assert!(
            g[(dx as i32 + h) as usize][(dy as i32 + h) as usize],
            "transposed"
        );
        e += 1;
    }
    let mut row = 0;
    let mut off = 0;
    while row < MAX_SIDE {
        let bits = t.shape[row];
        if bits != 0 {
            let (lo, len) = (bits.trailing_zeros(), bits.count_ones());
            // Each row of the shape is one run.
            assert!(bits >> lo == (1 << len) - 1);
            t.layout[row] = (off, lo as u8, len as u8);
            off += len as u16;
        }
        row += 1;
    }
    assert!(off as usize <= 64 * 8);
    t
}

/// Append `(x, y)` if it is in the shape, with its predecessors.
const fn push(
    t: &mut SightTable,
    g: &[[bool; MAX_SIDE]; MAX_SIDE],
    index: &mut [[u16; MAX_SIDE]; MAX_SIDE],
    h: i32,
    x: i32,
    y: i32,
) {
    if !g[(y + h) as usize][(x + h) as usize] {
        return;
    }
    let mut pred = [NO_PREDECESSOR; 2];
    if t.len >= CORE {
        let (px, py) = (x - signum(x), y - signum(y));
        pred[0] = index[(py + h) as usize][(px + h) as usize];
        if px.abs() != py.abs() && x != 0 && y != 0 {
            let (qx, qy) = if px.abs() <= py.abs() {
                (px + outward(x), py)
            } else {
                (px, py + outward(y))
            };
            pred[1] = index[(qy + h) as usize][(qx + h) as usize];
            assert!(pred[1] != NO_PREDECESSOR);
        }
        // Every predecessor is in the shape and earlier in the order.
        assert!(pred[0] != NO_PREDECESSOR);
    }
    index[(y + h) as usize][(x + h) as usize] = t.len as u16;
    t.entries[t.len] = Entry {
        dx: x as i8,
        dy: y as i8,
        pred,
    };
    let first = if pred[0] == NO_PREDECESSOR {
        0
    } else {
        pred[0] + 1
    };
    let second = if pred[1] == NO_PREDECESSOR {
        first
    } else {
        pred[1] + 1
    };
    t.links[t.len] = Link {
        dx: x as i8,
        dy: y as i8,
        via: [first, second],
    };
    t.len += 1;
}

const fn build_all() -> [SightTable; RANGES] {
    let mut out = [const {
        SightTable {
            len: 0,
            entries: [EMPTY; MAX_ENTRIES],
            links: [NO_LINK; MAX_ENTRIES],
            air: [0; MAX_SIDE],
            shape: [0; MAX_SIDE],
            layout: [(0, 0, 0); MAX_SIDE],
        }
    }; RANGES];
    let mut r = 0;
    while r < RANGES {
        out[r] = build(r);
        r += 1;
    }
    out
}
