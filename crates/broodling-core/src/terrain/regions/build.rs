//! First pass: carve the map into small rectangles of one class and grow each over its
//! same-class neighbourhood (`build_initial_pathing_regions`; OpenBW's
//! `regions_create` moves the seed differently, `pathfinding.md` 6).

use super::super::flags::bit;
use super::{MAX_REGIONS, Rect, Region, Regions, Split, class};
use crate::terrain::TerrainError;

/// A region while building.
#[derive(Clone, Debug)]
pub(super) struct Work {
    pub class: u16,
    pub tile_center: [usize; 2],
    /// Tile rectangle `[x0, y0, x1, y1)`, as created and then expanded by one on each side.
    pub tile_area: [usize; 4],
    /// Pixel bounds of the tiles, `[x0, y0, x1, y1)`.
    pub area: [i32; 4],
    pub tile_count: u32,
    pub group: u16,
    pub walkable: Vec<u16>,
    pub unwalkable: Vec<u16>,
}

impl Work {
    pub(super) const fn is_walkable(&self) -> bool {
        self.class != class::UNWALKABLE
    }
}

/// The builder's state: the tile map (region ids, or a class for tiles not yet in a region) and
/// the regions.
pub(super) struct Builder {
    pub width: usize,
    pub height: usize,
    pub tiles: Vec<u16>,
    pub regions: Vec<Work>,
}

/// Tile entries at or above this are classes of tiles not yet in a region.
const UNASSIGNED: u16 = MAX_REGIONS as u16;

pub(super) fn build(
    width: usize,
    height: usize,
    tile_flags: &[u32],
) -> Result<Builder, TerrainError> {
    let tiles = tile_flags
        .iter()
        .map(|&f| {
            if f & bit::WALKABLE == 0 {
                class::UNWALKABLE
            } else if f & bit::MIDDLE != 0 {
                class::MIDDLE
            } else if f & bit::HIGH != 0 {
                class::HIGH
            } else {
                class::LOW
            }
        })
        .collect();
    let mut b = Builder {
        width,
        height,
        tiles,
        regions: Vec::new(),
    };
    // Region 0: the bottom row, unwalkable and in a group of its own.
    let r = b.create_region([0, height - 1, width, height]);
    let (w, h) = (width as i32 * 32, height as i32 * 32);
    b.regions[r].area = [0, h - 32, w, h];
    b.regions[r].class = class::UNWALKABLE;
    b.regions[r].group = super::BOTTOM_GROUP;
    b.create_regions()?;
    Ok(b)
}

impl Builder {
    fn at(&self, x: usize, y: usize) -> u16 {
        self.tiles[y * self.width + x]
    }

    fn create_region(&mut self, area: [usize; 4]) -> usize {
        let [x0, y0, x1, y1] = area;
        let index = self.regions.len();
        let class = self.at(x0, y0);
        debug_assert!(class >= UNASSIGNED, "region created inside another");
        for y in y0..y1 {
            for x in x0..x1 {
                debug_assert!(self.at(x, y) >= UNASSIGNED, "overlapping region");
                self.tiles[y * self.width + x] = index as u16;
            }
        }
        self.regions.push(Work {
            class,
            tile_center: [(x0 + x1) / 2, (y0 + y1) / 2],
            tile_area: area,
            area: [0; 4],
            tile_count: ((x1 - x0) * (y1 - y0)) as u32,
            group: 0,
            walkable: Vec::new(),
            unwalkable: Vec::new(),
        });
        index
    }

    /// The rectangle of tiles with entry `class` grown from `(x0, y0)`: at most 8 wide and 7
    /// tall, and no more than three times as long as it is wide or the other way round.
    fn find_area(&self, x0: usize, y0: usize, class: u16) -> [usize; 4] {
        let max_x = (x0 + 8).min(self.width);
        let max_y = (y0 + 7).min(self.height);
        let (mut x1, mut y1) = (x0 + 1, y0 + 1);
        let (mut x_good, mut y_good, mut all_good) = (true, true, true);
        while (x_good || y_good) && x1 != max_x && y1 != max_y {
            if x_good && (y0..y1).any(|y| self.at(x1, y) != class) {
                x_good = false;
            }
            if y_good && (x0..x1).any(|x| self.at(x, y1) != class) {
                y_good = false;
            }
            if self.at(x1, y1) != class {
                all_good = false;
            }
            if all_good {
                if y_good {
                    y1 += 1;
                }
                if x_good {
                    x1 += 1;
                }
            } else if y_good {
                y1 += 1;
            } else if x_good {
                x1 += 1;
            }
        }
        let (mut w, mut h) = (x1 - x0, y1 - y0);
        if w > h * 3 {
            w = h * 3;
        } else if h > w * 3 {
            h = w * 3;
        }
        [x0, y0, x0 + w, y0 + h]
    }

    /// Grow region `r` over same-class tiles that touch it, two sweeps over its rectangle widened
    /// by one tile on each side. The widened rectangle is kept.
    fn expand(&mut self, r: usize) {
        let (w, h) = (self.width, self.height);
        let a = &mut self.regions[r].tile_area;
        a[0] = a[0].saturating_sub(1);
        a[1] = a[1].saturating_sub(1);
        a[2] = (a[2] + 1).min(w);
        a[3] = (a[3] + 1).min(h);
        let [x0, y0, x1, y1] = *a;
        let class = self.regions[r].class;
        let id = r as u16;
        for _ in 0..2 {
            for y in y0..y1 {
                for x in x0..x1 {
                    if self.at(x, y) != class {
                        continue;
                    }
                    let touches = (x != 0 && self.at(x - 1, y) == id)
                        || (x != w - 1 && self.at(x + 1, y) == id)
                        || (y != 0 && self.at(x, y - 1) == id)
                        || (y != h - 1 && self.at(x, y + 1) == id);
                    if touches {
                        self.tiles[y * w + x] = id;
                    }
                }
            }
        }
    }

    /// One scan of `build_initial_pathing_regions`: from the seed in row order,
    /// wrapping, at most once round the map, each unassigned tile a candidate rectangle, the scan
    /// going on from the candidate's right edge. The first largest wins. The scan stops at the
    /// 26th candidate or once the best reaches `target`, and only then moves the seed to the best
    /// rectangle's top right; a scan that comes back round to its start leaves the seed where it
    /// was.
    fn select_area(&self, seed: &mut (usize, usize), target: usize) -> Option<[usize; 4]> {
        let (w, n) = (self.width, self.width * self.height);
        let start = (seed.1 * w + seed.0) % n;
        let mut at = start;
        let (mut best, mut best_size, mut candidates) = ([0; 4], 0, 0);
        loop {
            let entry = self.tiles[at];
            if entry >= UNASSIGNED {
                let area = self.find_area(at % w, at / w, entry);
                candidates += 1;
                let size = (area[2] - area[0]) * (area[3] - area[1]);
                if best_size < size {
                    (best, best_size) = (area, size);
                }
                if best_size >= target || candidates > 25 {
                    *seed = (best[2], best[1]);
                    return Some(best);
                }
                at = at - at % w + area[2] - 1;
            }
            at = (at + 1) % n;
            if at == start {
                return (best_size > 0).then_some(best);
            }
        }
    }

    fn create_regions(&mut self) -> Result<(), TerrainError> {
        let mut seed = (0, 0);
        let mut expanded_all = false;
        let first_region = self.regions.len();
        let mut prev_size = 7 * 8;
        loop {
            let Some(area) = self.select_area(&mut seed, prev_size) else {
                return Ok(());
            };
            let size = (area[2] - area[0]) * (area[3] - area[1]);
            prev_size = size;
            if self.regions.len() >= MAX_REGIONS {
                return Err(TerrainError::TooManyRegions);
            }
            let r = self.create_region(area);
            self.expand(r);
            if size <= 6 && !expanded_all {
                expanded_all = true;
                for i in first_region..self.regions.len() {
                    self.expand(i);
                }
            }
        }
    }

    /// The finished regions with their neighbour lists flattened.
    pub(super) fn into_regions(self, splits: Vec<Split>) -> Regions {
        let mut neighbours = Vec::new();
        let regions = self
            .regions
            .iter()
            .map(|r| {
                let start = neighbours.len() as u32;
                neighbours.extend_from_slice(&r.walkable);
                neighbours.extend_from_slice(&r.unwalkable);
                let fp = |t: usize| (t as u32 * 32 + 16) << 8;
                let px = |v: i32| v as i16;
                Region {
                    class: r.class,
                    group: r.group,
                    tile_count: r.tile_count as u16,
                    center: [fp(r.tile_center[0]), fp(r.tile_center[1])],
                    area: Rect {
                        left: px(r.area[0]),
                        top: px(r.area[1]),
                        right: px(r.area[2]),
                        bottom: px(r.area[3]),
                    },
                    priority: 0,
                    neighbours_start: start,
                    neighbour_count: (r.walkable.len() + r.unwalkable.len()) as u8,
                    ground_neighbour_count: r.walkable.len() as u8,
                }
            })
            .collect();
        let mut out = Regions {
            width: self.width,
            tiles: self.tiles,
            regions,
            neighbours,
            splits,
        };
        out.set_priorities();
        out
    }
}

impl Regions {
    /// The priority pass over the finished regions: for each, the distinct groups among its
    /// unwalkable neighbours of at least 4 tiles, counted to 5; fewer than 2 count 0.
    fn set_priorities(&mut self) {
        for i in 0..self.regions.len() {
            let r = &self.regions[i];
            let start = r.neighbours_start as usize;
            let tail = &self.neighbours[start + usize::from(r.ground_neighbour_count)
                ..start + usize::from(r.neighbour_count)];
            let mut seen = [0u16; 4];
            let mut n = 0usize;
            for &nb in tail {
                let m = &self.regions[usize::from(nb)];
                if m.tile_count < 4 || seen[..n.min(4)].contains(&m.group) {
                    continue;
                }
                n += 1;
                if n >= 5 {
                    break;
                }
                seen[n - 1] = m.group;
            }
            self.regions[i].priority = if n < 2 { 0 } else { n as u8 };
        }
    }
}
