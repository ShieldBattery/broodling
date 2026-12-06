//! Tiny synthetic maps for the pathfinding tests, on a test tileset like `terrain/tests.rs`.

use crate::terrain::{MapTiles, Terrain};
use broodling_tiles::Tileset;

const W: u8 = 0x01;
/// Left two minitile columns walkable.
const HALF: [u8; 16] = [W, W, 0, 0, W, W, 0, 0, W, W, 0, 0, W, W, 0, 0];
static PATTERNS: [[u8; 16]; 4] = [[0; 16], [W; 16], [W | 0x04; 16], HALF];
static MEGATILE_PATTERN: [u16; 4] = [0, 1, 2, 3];
static GROUP_MEGATILES: [[u16; 16]; 4] = [[0; 16], [1; 16], [2; 16], [3; 16]];
static GROUP_FLAGS: [u16; 4] = [0; 4];
static TEST: Tileset = Tileset {
    name: "path-test",
    group_flags: &GROUP_FLAGS,
    group_megatiles: &GROUP_MEGATILES,
    megatile_pattern: &MEGATILE_PATTERN,
    patterns: &PATTERNS,
};

/// Build a map from rows of characters: `.` low ground, `#` unwalkable, `^` high ground, `h` a
/// half-walkable tile.
pub fn map(rows: &[&str]) -> Terrain {
    let tiles: Vec<u16> = rows
        .iter()
        .flat_map(|r| {
            r.chars().map(|c| match c {
                '.' => 0x10,
                '#' => 0x00,
                '^' => 0x20,
                'h' => 0x30,
                _ => panic!("bad map char {c}"),
            })
        })
        .collect();
    let map = MapTiles {
        width: rows[0].len() as u16,
        height: rows.len() as u16,
        tileset: 0,
        tiles: &tiles,
    };
    Terrain::build_with(&map, &TEST).expect("test map builds")
}

/// An all-walkable `w` x `h` map.
pub fn open(w: usize, h: usize) -> Terrain {
    let row = ".".repeat(w);
    let rows: Vec<&str> = (0..h).map(|_| row.as_str()).collect();
    map(&rows)
}

use super::{Axis, Extents, Units};
use crate::finder::{FinderBox, Rect};
use crate::geom::Point;
use crate::list::Slot;

/// A plain [`Units`] model: units with boxes, the finder arrays built sorted (equal coordinates
/// in unit order), every unit blocking.
#[derive(Clone, Debug, Default)]
pub struct TestUnits {
    pub boxes: Vec<FinderBox>,
    pub extents: Vec<Extents>,
    /// Units that block nothing: [`Units::blocks_pathing`] rejects them and every query skips them.
    pub passive: Vec<Slot>,
    pub beacons: Vec<Slot>,
    /// Per unit, what [`Units::blocker_state`] answers (default: idle, can move).
    pub states: Vec<crate::path::legal::BlockerState>,
    x: Vec<(Slot, i32, bool)>,
    y: Vec<(Slot, i32, bool)>,
    idx: Vec<[u32; 4]>,
}

impl TestUnits {
    /// Units of the given extents at the given points.
    pub fn at(units: &[(Point, Extents)]) -> Self {
        let mut t = Self {
            boxes: units.iter().map(|&(p, e)| e.box_at(p)).collect(),
            extents: units.iter().map(|&(_, e)| e).collect(),
            states: vec![crate::path::legal::BlockerState::IDLE; units.len()],
            ..Self::default()
        };
        t.rebuild();
        t
    }

    pub fn rebuild(&mut self) {
        let n = self.boxes.len();
        let mut x: Vec<(i32, usize, usize)> = Vec::new();
        let mut y: Vec<(i32, usize, usize)> = Vec::new();
        for (i, b) in self.boxes.iter().enumerate() {
            x.push((b.left, i, 0));
            x.push((b.right, i, 1));
            y.push((b.top, i, 2));
            y.push((b.bottom, i, 3));
        }
        x.sort_by_key(|&(c, i, k)| (c, i, k));
        y.sort_by_key(|&(c, i, k)| (c, i, k));
        self.idx = vec![[0; 4]; n];
        for (j, &(_, i, k)) in x.iter().enumerate() {
            self.idx[i][k] = j as u32;
        }
        for (j, &(_, i, k)) in y.iter().enumerate() {
            self.idx[i][k] = j as u32;
        }
        self.x = x
            .iter()
            .map(|&(c, i, k)| (Slot::new(i), c, k % 2 == 1))
            .collect();
        self.y = y
            .iter()
            .map(|&(c, i, k)| (Slot::new(i), c, k % 2 == 1))
            .collect();
    }

    fn active(&self, u: Slot) -> bool {
        !self.passive.contains(&u)
    }
}

impl Units for TestUnits {
    fn finder_len(&self, axis: Axis) -> usize {
        match axis {
            Axis::X => self.x.len(),
            Axis::Y => self.y.len(),
        }
    }
    fn finder_entry(&self, axis: Axis, index: usize) -> (Slot, i32, bool) {
        match axis {
            Axis::X => self.x[index],
            Axis::Y => self.y[index],
        }
    }
    fn finder_indices(&self, unit: Slot) -> [u32; 4] {
        self.idx[unit.index()]
    }
    fn finder_box(&self, unit: Slot) -> FinderBox {
        self.boxes[unit.index()]
    }
    fn collision_rect(&self, unit: Slot) -> FinderBox {
        self.boxes[unit.index()]
    }
    fn blocks_pathing(&self, candidate: Slot) -> bool {
        self.active(candidate)
    }
    fn collision_candidate(&mut self, at: Point) -> Option<Slot> {
        let (x, y) = (i32::from(at.x), i32::from(at.y));
        (0..self.boxes.len()).map(Slot::new).find(|&u| {
            let b = self.boxes[u.index()];
            self.active(u) && b.left <= x && x <= b.right && b.top <= y && y <= b.bottom
        })
    }
    fn is_beacon(&self, unit: Slot) -> bool {
        self.beacons.contains(&unit)
    }
    fn area_blockers(&mut self, r: Rect, f: &mut dyn FnMut(Slot, FinderBox, Extents)) {
        for (i, b) in self.boxes.iter().enumerate() {
            let u = Slot::new(i);
            if self.active(u) && overlaps(b, r) {
                f(u, *b, self.extents[i]);
            }
        }
    }
    fn blocker_state(&self, unit: Slot) -> crate::path::legal::BlockerState {
        self.states[unit.index()]
    }
    fn pathing_overlaps(&mut self, r: Rect, f: &mut dyn FnMut(Slot, FinderBox)) {
        for (i, b) in self.boxes.iter().enumerate() {
            let u = Slot::new(i);
            if self.active(u) && overlaps(b, r) {
                f(u, *b);
            }
        }
    }
}

fn overlaps(b: &FinderBox, r: Rect) -> bool {
    b.left <= i32::from(r.right)
        && b.right >= i32::from(r.left)
        && b.top <= i32::from(r.bottom)
        && b.bottom >= i32::from(r.top)
}
