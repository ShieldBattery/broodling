//! The four quadrant expansions (spec 1.6.2 pseudocode; `expand_pathfinder_northeast`,
//! `_southeast`, `_southwest`, `_northwest`), transcribed
//! step for step. Each starts from the workspace's shrunken area as a local copy; `y` and the
//! area bounds carry from a quadrant's first half to its second.
//!
//! `inner` gives an edge with the inner offsets (the spec's `e'`) and `outer` with the outer ones
//! (`e"`). The spec's `f.from' - 1 >= v` and `f.to' + 1 <= v` are written `f.from > v` and
//! `f.to < v`.

use super::expand::Workspace;

impl Workspace {
    /// `find_{south,west,east,north}_pathfinder_obstacle_edge`: the nearest edge on side `s`
    /// from `v` toward `limit` whose inner range meets `a..=b`.
    #[inline]
    pub fn find(&self, s: usize, v: i32, a: i32, b: i32, limit: i32) -> Option<usize> {
        let edges = self.side(s);
        if edges.is_empty() {
            return None;
        }
        if s == 0 || s == 3 {
            let start = if i32::from(edges[edges.len() - 1].pos) <= v {
                edges.len()
            } else {
                edges.partition_point(|e| i32::from(e.pos) <= v)
            };
            debug_assert_eq!(start, edges.partition_point(|e| i32::from(e.pos) <= v));
            for (i, &e) in edges[..start].iter().enumerate().rev() {
                if i32::from(e.pos) < limit {
                    break;
                }
                if i32::from(e.from).max(a) <= i32::from(e.to).min(b) {
                    return Some(i);
                }
            }
            None
        } else {
            let start = if i32::from(edges[0].pos) >= v {
                0
            } else {
                edges.partition_point(|e| i32::from(e.pos) < v)
            };
            debug_assert_eq!(start, edges.partition_point(|e| i32::from(e.pos) < v));
            for (offset, &e) in edges[start..].iter().enumerate() {
                if i32::from(e.pos) > limit {
                    break;
                }
                if i32::from(e.from).max(a) <= i32::from(e.to).min(b) {
                    return Some(start + offset);
                }
            }
            None
        }
    }

    pub(super) fn northeast(&mut self) {
        let (x, mut y) = (self.x, self.y);
        let [_minx, miny, mut maxx, _maxy] = self.area;
        if x < maxx {
            let xv = maxx;
            let mut yv = miny;
            let mut ey = miny;
            if let Some(n) = self.ne[1] {
                ey = self.inner(1, n).from - 1;
                yv = yv.max(ey);
            }
            let mut m = 0x3b;
            let found = self.find(0, y - 1, x, xv, yv - 1).map(|i| {
                let c = self.outer(0, i);
                yv = c.pos;
                m = pick(xv, c.to, c.flags & 0x20 != 0, 0x33, xv < c.to, 0x22, m);
                (i, c)
            });
            if self.ne[1].is_some() {
                m &= 0xfd;
                if ey < yv {
                    m &= 0xde;
                }
            }
            if yv >= y {
                m |= 0x44;
            } else {
                self.add_cardinal(1, xv, y, 0xe7);
            }
            self.add(xv, yv, m);
            if yv == miny {
                self.add_cardinal(0, x, yv, 0xdd);
            }
            if let Some((mut i, mut c)) = found {
                if xv > c.to {
                    self.add(c.to, c.pos, 0x11);
                }
                loop {
                    if c.from < x {
                        maxx = x;
                        break;
                    }
                    maxx = c.from;
                    self.add(c.from, c.pos, 0x18);
                    if i == 0 {
                        break;
                    }
                    i -= 1;
                    c = self.outer(0, i);
                    if c.pos != yv || c.to < x {
                        break;
                    }
                    if c.to <= xv {
                        self.add(c.to, c.pos, 0x11);
                    }
                }
            }
            self.record_area(x, y, xv, yv);
            y = yv;
        }
        if y > miny {
            let mut xv = maxx;
            let yv = miny;
            let mut ex = 0;
            if let Some(n) = self.ne[0] {
                ex = self.inner(0, n).to + 1;
                xv = xv.min(ex);
            }
            let mut m = 0x3b;
            let found = self.find(1, x + 1, yv, y, xv + 1).map(|i| {
                let c = self.outer(1, i);
                xv = c.pos;
                m = pick(yv, c.from, c.flags & 0x10 != 0, 0x39, yv > c.from, 0x18, m);
                (i, c)
            });
            if self.ne[0].is_some() {
                m &= 0xf7;
                if ex > xv {
                    m &= 0xde;
                }
            }
            if xv <= x {
                m |= 0x84;
            } else {
                self.add_cardinal(0, x, yv, 0xdd);
            }
            self.add(xv, yv, m);
            if xv < maxx {
                self.add(xv, y, 0x01);
            }
            if let Some((mut i, mut c)) = found {
                if yv < c.from {
                    self.add(c.pos, c.from, 0x21);
                }
                while c.to <= y {
                    self.add(c.pos, c.to, 0x22);
                    if i + 1 >= self.side(1).len() {
                        break;
                    }
                    i += 1;
                    c = self.outer(1, i);
                    if c.pos != xv || c.from > y {
                        self.add(xv, y, 0x21);
                        break;
                    }
                    if c.from >= yv {
                        self.add(c.pos, c.from, 0x21);
                    }
                }
            }
            self.record_area(x, y, xv, yv);
        }
    }

    pub(super) fn southeast(&mut self) {
        let (x, mut y) = (self.x, self.y);
        let [_minx, _miny, mut maxx, maxy] = self.area;
        if x < maxx {
            let xv = maxx;
            let mut yv = maxy;
            let mut ey = maxy;
            if let Some(n) = self.ne[1] {
                ey = self.inner(1, n).to + 1;
                yv = yv.min(ey);
            }
            let mut m = 0x67;
            if let Some(mut i) = self.find(2, y + 1, x, xv, yv + 1) {
                let mut c = self.outer(2, i);
                if x < c.from {
                    self.add(c.from, c.pos, 0x44);
                }
                yv = c.pos;
                maxx = c.from;
                while c.to < xv {
                    self.add(c.to, c.pos, 0x42);
                    if i + 1 >= self.side(2).len() {
                        break;
                    }
                    let f = self.inner(2, i + 1);
                    if f.pos - 1 != yv || f.from > xv {
                        break;
                    }
                    i += 1;
                    c = self.outer(2, i);
                    if c.from <= xv {
                        self.add(c.from, c.pos, 0x44);
                    }
                }
                m = pick(xv, c.to, c.flags & 0x20 != 0, 0x63, xv < c.to, 0x21, m);
            }
            if self.ne[1].is_some() {
                m &= 0xfe;
                if ey > yv {
                    m &= 0xdd;
                }
            }
            if yv <= y {
                m |= 0x18;
            } else {
                self.add_cardinal(1, xv, y, 0xbb);
            }
            self.add(xv, yv, m);
            if yv == maxy {
                self.add_cardinal(2, x, yv, 0xde);
            }
            self.record_area(x, y, xv, yv);
            y = yv;
        }
        if y < maxy {
            let mut xv = maxx;
            let yv = maxy;
            let mut ex = 0;
            if let Some(n) = self.ne[2] {
                ex = self.inner(2, n).to + 1;
                xv = xv.min(ex);
            }
            let mut m = 0x67;
            if let Some(mut i) = self.find(1, x + 1, y, yv, xv + 1) {
                let mut c = self.outer(1, i);
                if c.pos < maxx {
                    self.add(c.pos, y, 0x02);
                }
                if c.from > y {
                    self.add(c.pos, c.from, 0x21);
                }
                xv = c.pos;
                while c.to < yv {
                    self.add(c.pos, c.to, 0x22);
                    if i + 1 >= self.side(1).len() {
                        break;
                    }
                    let f = self.inner(1, i + 1);
                    if f.pos - 1 != xv || f.from > yv {
                        break;
                    }
                    i += 1;
                    c = self.outer(1, i);
                    if (y..=maxy).contains(&c.from) {
                        self.add(c.pos, c.from, 0x21);
                    }
                }
                m = pick(yv, c.to, c.flags & 0x20 != 0, 0x66, yv < c.to, 0x44, m);
            }
            if self.ne[2].is_some() {
                m &= 0xfb;
                if ex > xv {
                    m &= 0xbd;
                }
            }
            if xv <= x {
                m |= 0x88;
            } else {
                self.add_cardinal(2, x, yv, 0xde);
            }
            self.add(xv, yv, m);
            self.record_area(x, y, xv, yv);
        }
    }

    pub(super) fn southwest(&mut self) {
        let (x, mut y) = (self.x, self.y);
        let [mut minx, _miny, _maxx, maxy] = self.area;
        if x > minx {
            let xv = minx;
            let mut yv = maxy;
            let mut ey = maxy;
            if let Some(n) = self.ne[3] {
                ey = self.inner(3, n).to + 1;
                yv = yv.min(ey);
            }
            let mut m = 0xce;
            let found = self.find(2, y + 1, xv, x, yv + 1).map(|i| {
                let c = self.outer(2, i);
                yv = c.pos;
                m = pick(xv, c.from, c.flags & 0x10 != 0, 0xcc, xv > c.from, 0x88, m);
                (i, c)
            });
            if self.ne[3].is_some() {
                m &= 0xf7;
                if ey > yv {
                    m &= 0x7b;
                }
            }
            if yv <= y {
                m |= 0x11;
            } else {
                self.add_cardinal(3, xv, y, 0xbd);
            }
            self.add(xv, yv, m);
            if yv == maxy {
                self.add_cardinal(2, x, yv, 0x77);
            }
            if let Some((mut i, mut c)) = found {
                if xv < c.from {
                    self.add(c.from, c.pos, 0x44);
                }
                loop {
                    if c.to > x {
                        self.add(x, c.pos, 0x21);
                        minx = x;
                        break;
                    }
                    minx = c.to;
                    self.add(c.to, c.pos, 0x42);
                    if i + 1 >= self.side(2).len() {
                        break;
                    }
                    i += 1;
                    c = self.outer(2, i);
                    if c.pos != yv || c.from > x {
                        break;
                    }
                    self.add(c.from, c.pos, 0x44);
                }
            }
            self.record_area(x, y, xv, yv);
            y = yv;
        }
        if y < maxy {
            let mut xv = minx;
            let yv = maxy;
            let mut ex = 0;
            if let Some(n) = self.ne[2] {
                ex = self.inner(2, n).from - 1;
                xv = xv.max(ex);
            }
            let mut m = 0xce;
            let found = self.find(3, x - 1, y, yv, xv - 1).map(|i| {
                let c = self.outer(3, i);
                xv = c.pos;
                m = pick(yv, c.to, c.flags & 0x20 != 0, 0xc6, yv < c.to, 0x42, m);
                (i, c)
            });
            if self.ne[2].is_some() {
                m &= 0xfd;
                if ex < xv {
                    m &= 0xbb;
                }
            }
            if xv >= x {
                m |= 0x22;
            } else {
                self.add_cardinal(2, x, yv, 0x77);
            }
            self.add(xv, yv, m);
            if xv > minx {
                self.add(xv, y, 0x04);
            }
            if let Some((mut i, mut c)) = found {
                if yv > c.to {
                    self.add(c.pos, c.to, 0x84);
                }
                while c.from >= y {
                    self.add(c.pos, c.from, 0x88);
                    if i == 0 {
                        break;
                    }
                    i -= 1;
                    c = self.outer(3, i);
                    if c.pos != xv || c.to < y {
                        self.add(xv, y, 0x84);
                        break;
                    }
                    if c.to <= yv {
                        self.add(c.pos, c.to, 0x84);
                    }
                }
            }
            self.record_area(x, y, xv, yv);
        }
    }

    pub(super) fn northwest(&mut self) {
        let (x, mut y) = (self.x, self.y);
        let [mut minx, miny, _maxx, _maxy] = self.area;
        if x > minx {
            let xv = minx;
            let mut yv = miny;
            let mut ey = miny;
            if let Some(n) = self.ne[3] {
                ey = self.inner(3, n).from - 1;
                yv = yv.max(ey);
            }
            let mut m = 0x9d;
            if let Some(mut i) = self.find(0, y - 1, xv, x, yv - 1) {
                let mut c = self.outer(0, i);
                if x <= c.to {
                    self.add(x, c.pos, 0x22);
                } else {
                    self.add(c.to, c.pos, 0x11);
                }
                yv = c.pos;
                minx = c.to;
                while c.from > xv {
                    self.add(c.from, c.pos, 0x18);
                    if i == 0 {
                        break;
                    }
                    let f = self.inner(0, i - 1);
                    if f.pos + 1 != yv || f.to < xv {
                        break;
                    }
                    i -= 1;
                    c = self.outer(0, i);
                    if c.to >= xv {
                        self.add(c.to, c.pos, 0x11);
                    }
                }
                m = pick(xv, c.from, c.flags & 0x10 != 0, 0x9c, xv > c.from, 0x84, m);
            }
            if self.ne[3].is_some() {
                m &= 0xfb;
                if ey < yv {
                    m &= 0x77;
                }
            }
            if yv >= y {
                m |= 0x44;
            } else {
                self.add_cardinal(3, xv, y, 0xee);
            }
            self.add(xv, yv, m);
            if yv == miny {
                self.add_cardinal(0, x, yv, 0x7b);
            }
            self.record_area(x, y, xv, yv);
            y = yv;
        }
        if y > miny {
            let mut xv = minx;
            let yv = miny;
            let mut ex = 0;
            if let Some(n) = self.ne[0] {
                ex = self.inner(0, n).from - 1;
                xv = xv.max(ex);
            }
            let mut m = 0x9d;
            if let Some(mut i) = self.find(3, x - 1, yv, y, xv - 1) {
                let mut c = self.outer(3, i);
                if c.pos > minx {
                    self.add(c.pos, y, 0x08);
                }
                if c.to < y {
                    self.add(c.pos, c.to, 0x84);
                }
                xv = c.pos;
                while c.from > yv {
                    self.add(c.pos, c.from, 0x88);
                    if i == 0 {
                        break;
                    }
                    let f = self.inner(3, i - 1);
                    if f.pos + 1 != xv || f.to < yv {
                        break;
                    }
                    i -= 1;
                    c = self.outer(3, i);
                    if c.to >= yv {
                        self.add(c.pos, c.to, 0x84);
                    }
                }
                m = pick(yv, c.from, c.flags & 0x10 != 0, 0x99, yv > c.from, 0x11, m);
            }
            if self.ne[0].is_some() {
                m &= 0xfe;
                if ex < xv {
                    m &= 0xe7;
                }
            }
            if xv >= x {
                m |= 0x21;
            } else {
                self.add_cardinal(0, x, yv, 0x7b);
            }
            self.add(xv, yv, m);
            self.record_area(x, y, xv, yv);
        }
    }
}

/// The pseudocode's `m = a == b ? (convex ? on_convex : 0) : beyond ? on_beyond : m`.
fn pick(a: i32, b: i32, convex: bool, on_convex: i32, beyond: bool, on_beyond: i32, m: i32) -> i32 {
    if a == b {
        if convex { on_convex } else { 0 }
    } else if beyond {
        on_beyond
    } else {
        m
    }
}
