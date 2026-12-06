use super::*;
use proptest::prelude::*;

/// The map as spec 1.6.5 words it: an array of columns, each with its own copy of its
/// intervals, found by scanning.
struct Model {
    cols: Vec<(i32, Vec<(i32, i32)>)>,
    width: i32,
}

impl Model {
    fn new(width: i32) -> Self {
        Self {
            cols: vec![(0, Vec::new())],
            width,
        }
    }

    fn column_of(&self, x: i32) -> usize {
        self.cols.iter().rposition(|c| c.0 <= x).unwrap_or(0)
    }

    fn next_start(&self, i: usize) -> i32 {
        self.cols.get(i + 1).map_or(self.width, |c| c.0)
    }

    fn split(&mut self, i: usize, x: i32) -> bool {
        if self.cols.len() == MAX_COLUMNS {
            return false;
        }
        let iv = self.cols[i].1.clone();
        self.cols.insert(i + 1, (x, iv));
        true
    }

    fn add(&mut self, left: i32, top: i32, right: i32, bottom: i32) {
        let mut i = self.column_of(left);
        if self.cols[i].0 < left {
            if !self.split(i, left) {
                return;
            }
            i += 1;
        }
        if left > right {
            return;
        }
        while i < self.cols.len() && self.cols[i].0 <= right {
            if self.next_start(i) - 1 > right && !self.split(i, right + 1) {
                return;
            }
            let iv = &mut self.cols[i].1;
            let at = iv.iter().position(|&(_, b)| top <= b + 1);
            let insert_at = match at {
                None => Some(iv.len()),
                Some(j) => (bottom < iv[j].0 - 1 || top > iv[j].1 + 1).then_some(j),
            };
            if let Some(j) = insert_at {
                if iv.len() == MAX_INTERVALS {
                    return;
                }
                iv.insert(j, (top, bottom));
            } else {
                let j = at.unwrap();
                iv[j].0 = iv[j].0.min(top);
                iv[j].1 = iv[j].1.max(bottom);
                let mut t = 0;
                let mut n = 1;
                while n < iv.len() {
                    if iv[n].0 - 1 <= iv[t].1 {
                        iv[t].1 = iv[t].1.max(iv[n].1);
                        iv.remove(n);
                    } else {
                        t = n;
                        n += 1;
                    }
                }
            }
            i += 1;
        }
    }

    fn first_reaching(iv: &[(i32, i32)], y: i32) -> Option<(i32, i32)> {
        iv.iter().copied().find(|&(_, b)| y <= b)
    }

    fn mask(&self, x: i32, y: i32, dirs: u8) -> u8 {
        let i = self.column_of(x);
        let Some((top, bottom)) = Self::first_reaching(&self.cols[i].1, y) else {
            return dirs;
        };
        let mut keep = 0u8;
        if y <= top {
            keep |= 0x19;
        }
        if y >= bottom {
            keep |= 0x46;
        }
        if x == self.cols[i].0 {
            keep |= 0x8c;
            if i > 0
                && let Some((t, b)) = Self::first_reaching(&self.cols[i - 1].1, y)
                && t <= y
            {
                keep &= !0x80;
                if y > t {
                    keep &= !0x08;
                }
                if y < b {
                    keep &= !0x04;
                }
            }
        }
        if x == self.next_start(i) - 1 {
            keep |= 0x23;
            let right = self.cols.get(i + 1).map_or(&[][..], |c| &c.1[..]);
            if let Some((t, b)) = Self::first_reaching(right, y)
                && t <= y
            {
                keep &= !0x20;
                if y > t {
                    keep &= !0x01;
                }
                if y < b {
                    keep &= !0x02;
                }
            }
        }
        dirs & keep
    }
}

proptest! {
    /// Random areas and masks, several searches on one map, against the literal model:
    /// small coordinates so areas touch, overlap and hit both limits.
    #[test]
    fn matches_the_literal_map(
        searches in prop::collection::vec(
            prop::collection::vec(
                (any::<bool>(), -8i32..200, -8i32..200, 0i32..40, 0i32..40, any::<u8>()),
                1..300,
            ),
            1..4,
        ),
    ) {
        let width = 192;
        let mut c = Coverage::new();
        for ops in searches {
            c.reset(width);
            let mut m = Model::new(width);
            for (is_add, x, y, w, h, dirs) in ops {
                if is_add {
                    // An area's one corner is the expanded node's point, which is on the map,
                    // so its left is below the width. Some areas come in with their corners
                    // swapped, as `left > right` can.
                    let x = x.clamp(0, width - 1);
                    let (r, b) = if dirs & 1 == 0 { (x + w, y + h) } else { (x - w, y + h) };
                    c.add(x, y, r, b);
                    m.add(x, y, r, b);
                    prop_assert_eq!(c.columns(), m.cols.clone());
                } else {
                    prop_assert_eq!(c.mask(x, y, dirs), m.mask(x, y, dirs), "mask at {} {}", x, y);
                }
            }
            for x in -2..width + 2 {
                for y in [-1, 0, 7, 50, 120, 199] {
                    prop_assert_eq!(c.mask(x, y, 0xff), m.mask(x, y, 0xff));
                }
            }
        }
    }
}

#[test]
fn areas_split_columns_and_merge_intervals() {
    let mut c = Coverage::new();
    c.reset(256);
    c.add(10, 10, 20, 20);
    assert_eq!(
        c.columns(),
        vec![(0, vec![]), (10, vec![(10, 20)]), (21, vec![])]
    );
    c.add(15, 21, 30, 40);
    assert_eq!(
        c.columns(),
        vec![
            (0, vec![]),
            (10, vec![(10, 20)]),
            (15, vec![(10, 40)]),
            (21, vec![(21, 40)]),
            (31, vec![]),
        ]
    );
}

#[test]
fn split_happens_before_the_empty_check() {
    let mut c = Coverage::new();
    c.reset(256);
    c.add(50, 0, 40, 10);
    assert_eq!(c.columns(), vec![(0, vec![]), (50, vec![])]);
}

#[test]
fn full_interval_list_abandons_the_rest() {
    let mut c = Coverage::new();
    c.reset(256);
    for k in 0..10 {
        c.add(0, k * 10, 5, k * 10 + 2);
    }
    c.add(0, 200, 10, 210);
    // Column 0..=5 is full and refused it, so the column 6..=10 was never reached.
    assert_eq!(c.columns()[0].1.len(), 10);
    assert_eq!(c.columns()[1], (6, vec![]));
}

#[test]
fn column_limit_abandons_the_area() {
    let mut c = Coverage::new();
    c.reset(1024);
    for k in 0..200 {
        c.add(k * 2, 0, k * 2, 0);
    }
    assert_eq!(c.columns().len(), MAX_COLUMNS);
    // A reset after a full map starts over.
    c.reset(1024);
    assert_eq!(c.columns(), vec![(0, vec![])]);
    assert_eq!(c.mask(2000, 0, 0xff), 0xff);
}

#[test]
fn mask_keeps_only_directions_out_of_the_covered_area() {
    let mut c = Coverage::new();
    c.reset(256);
    c.add(10, 10, 20, 20);
    // Inside: nothing kept.
    assert_eq!(c.mask(15, 15, 0xff), 0);
    // Top edge, interior x: up directions kept.
    assert_eq!(c.mask(15, 10, 0xff), 0x19);
    // Top-left corner: up and left kept.
    assert_eq!(c.mask(10, 10, 0xff), 0x19 | 0x8c);
    // Uncovered column: unchanged.
    assert_eq!(c.mask(100, 15, 0xa5), 0xa5);
    // A neighboring covered column drops the directions into it.
    c.add(21, 5, 30, 25);
    assert_eq!(c.mask(20, 15, 0xff), 0x23 & !0x20 & !0x01 & !0x02);
}
