//! The path record and its pool (spec 1.2).
//!
//! A record keeps every byte its previous owner left, because some of them are read again: the
//! dodge unit and saved speed are never reset on allocation, a single-step path does not write
//! the region word after its waypoint (read by the keep test), and only the store of a searched
//! path rewrites the route. So a record is carried whole, and freeing rewrites only the first
//! eight bytes, as the game does.

use crate::geom::Point;

/// Records in the pool.
pub const POOL_SIZE: usize = 1024;
/// 16-bit words of route data: waypoints (two words each), then region ids.
pub const ROUTE_WORDS: usize = 48;

/// One path record, field for field the game's 128-byte `Path`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PathRecord {
    /// +0x00. While free, the low and high halves of the free-list link (next index + 1, 0 at
    /// the tail).
    pub source: Point,
    /// +0x04. While free, its own index + 1 (low half) and 0.
    pub next: Point,
    /// +0x08.
    pub destination: Point,
    /// +0x0C.
    pub start_frame: u32,
    /// +0x10: the unique id of the unit being dodged.
    pub dodge_unit: u32,
    /// +0x14.
    pub saved_speed: u32,
    /// +0x18: bit 0 "move target changed".
    pub flags: u8,
    /// +0x19: movement's ScoutPath countdown.
    pub delay: u8,
    /// +0x1A.
    pub slide_direction: u8,
    /// +0x1B: region count of the full route, wrapped to a byte.
    pub total_regions: u8,
    /// +0x1C.
    pub region_count: u8,
    /// +0x1D.
    pub region_cursor: i8,
    /// +0x1E.
    pub waypoint_count: u8,
    /// +0x1F.
    pub waypoint_cursor: u8,
    /// +0x20: `waypoint_count` (x, y) pairs, then `region_count` region ids, then whatever an
    /// earlier owner left.
    pub route: [u16; ROUTE_WORDS],
}

impl PathRecord {
    /// An all-zero record.
    pub const ZERO: Self = Self {
        source: Point::new(0, 0),
        next: Point::new(0, 0),
        destination: Point::new(0, 0),
        start_frame: 0,
        dodge_unit: 0,
        saved_speed: 0,
        flags: 0,
        delay: 0,
        slide_direction: 0,
        total_regions: 0,
        region_count: 0,
        region_cursor: 0,
        waypoint_count: 0,
        waypoint_cursor: 0,
        route: [0; ROUTE_WORDS],
    };

    /// Waypoint `i` (no bounds against `waypoint_count`; `i < 24`).
    pub fn waypoint(&self, i: usize) -> Point {
        Point::new(self.route[2 * i] as i16, self.route[2 * i + 1] as i16)
    }

    pub fn set_waypoint(&mut self, i: usize, p: Point) {
        self.route[2 * i] = p.x as u16;
        self.route[2 * i + 1] = p.y as u16;
    }

    /// Region `i` of the route: the word at `waypoint_count * 2 + i`.
    pub fn region(&self, i: usize) -> u16 {
        self.route[usize::from(self.waypoint_count) * 2 + i]
    }

    /// The 16-bit word at `index` of the route data, counted from +0x20; a negative or too large
    /// index reads the record's other bytes as the game would (the keep test can ask for
    /// `waypoint_count * 2 - 1` with a region cursor of -1).
    pub fn route_word(&self, index: i32) -> u16 {
        let off = 0x20 + 2 * index;
        if (0x20..0x80).contains(&off) {
            return self.route[((off - 0x20) / 2) as usize];
        }
        let b = self.to_bytes();
        let at = off.rem_euclid(0x80) as usize;
        u16::from_le_bytes([b[at], b[(at + 1) % 0x80]])
    }

    /// The record's 128 bytes as the game stores them.
    pub fn to_bytes(&self) -> [u8; 0x80] {
        let mut b = [0u8; 0x80];
        let mut put = |at: usize, v: &[u8]| b[at..at + v.len()].copy_from_slice(v);
        for (at, p) in [(0, self.source), (4, self.next), (8, self.destination)] {
            put(at, &p.x.to_le_bytes());
            put(at + 2, &p.y.to_le_bytes());
        }
        put(0x0c, &self.start_frame.to_le_bytes());
        put(0x10, &self.dodge_unit.to_le_bytes());
        put(0x14, &self.saved_speed.to_le_bytes());
        put(
            0x18,
            &[
                self.flags,
                self.delay,
                self.slide_direction,
                self.total_regions,
                self.region_count,
                self.region_cursor as u8,
                self.waypoint_count,
                self.waypoint_cursor,
            ],
        );
        for (i, w) in self.route.iter().enumerate() {
            put(0x20 + 2 * i, &w.to_le_bytes());
        }
        b
    }

    /// A record from the game's 128 bytes.
    pub fn from_bytes(b: &[u8; 0x80]) -> Self {
        let i16_at = |at: usize| i16::from_le_bytes([b[at], b[at + 1]]);
        let u32_at = |at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
        let point = |at: usize| Point::new(i16_at(at), i16_at(at + 2));
        let mut route = [0u16; ROUTE_WORDS];
        for (i, w) in route.iter_mut().enumerate() {
            *w = i16_at(0x20 + 2 * i) as u16;
        }
        Self {
            source: point(0),
            next: point(4),
            destination: point(8),
            start_frame: u32_at(0x0c),
            dodge_unit: u32_at(0x10),
            saved_speed: u32_at(0x14),
            flags: b[0x18],
            delay: b[0x19],
            slide_direction: b[0x1a],
            total_regions: b[0x1b],
            region_count: b[0x1c],
            region_cursor: b[0x1d] as i8,
            waypoint_count: b[0x1e],
            waypoint_cursor: b[0x1f],
            route,
        }
    }

    /// The free-list link word at +0 (next index + 1, 0 at the tail).
    fn link(&self) -> u32 {
        u32::from(self.source.x as u16) | u32::from(self.source.y as u16) << 16
    }

    /// Write the eight bytes freeing writes: the link at +0 and the own index + 1 at +4.
    fn write_free_words(&mut self, link: u32, own: u32) {
        self.source = Point::new(link as u16 as i16, (link >> 16) as u16 as i16);
        self.next = Point::new(own as u16 as i16, (own >> 16) as u16 as i16);
    }
}

/// A slot of the pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PathId(u16);

impl PathId {
    pub const fn new(index: usize) -> Self {
        assert!(index < POOL_SIZE, "path index out of range");
        Self(index as u16)
    }

    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// The 1024-record pool with its LIFO free list (spec 1.2).
///
/// At game start (`initialize_path_pool`, read from the binary) every record is
/// zeroed, record `k` gets link `k + 2` and own index `k + 1`, the last link is 0, and the head is
/// record **1**: record 0 is never handed out, so 1023 records are usable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathPool {
    records: Box<[PathRecord; POOL_SIZE]>,
    /// Head of the free list.
    first_free: Option<PathId>,
}

impl Default for PathPool {
    fn default() -> Self {
        Self::new()
    }
}

impl PathPool {
    /// The pool as a game starts it.
    pub fn new() -> Self {
        let mut records = Box::new([PathRecord::ZERO; POOL_SIZE]);
        for (k, r) in records.iter_mut().enumerate() {
            let link = if k + 1 < POOL_SIZE { k as u32 + 2 } else { 0 };
            r.write_free_words(link, k as u32 + 1);
        }
        Self {
            records,
            first_free: Some(PathId(1)),
        }
    }

    /// A pool with the given records and free-list head, as decoded from a dump.
    pub fn from_parts(records: Box<[PathRecord; POOL_SIZE]>, first_free: Option<PathId>) -> Self {
        Self {
            records,
            first_free,
        }
    }

    pub fn get(&self, id: PathId) -> &PathRecord {
        &self.records[id.index()]
    }

    pub fn get_mut(&mut self, id: PathId) -> &mut PathRecord {
        &mut self.records[id.index()]
    }

    pub fn records(&self) -> &[PathRecord; POOL_SIZE] {
        &self.records
    }

    pub const fn first_free(&self) -> Option<PathId> {
        self.first_free
    }

    /// Pop the head (`allocate_path_slot`). Nothing in the record is written: every
    /// field keeps what the previous owner or the free link left.
    pub fn alloc(&mut self) -> Option<PathId> {
        let id = self.first_free?;
        let link = self.records[id.index()].link();
        self.first_free = match link {
            0 => None,
            n => Some(PathId::new(n as usize - 1)),
        };
        Some(id)
    }

    /// Push a record on the free list, writing only its first eight bytes.
    pub fn free(&mut self, id: PathId) {
        let link = self.first_free.map_or(0, |h| h.index() as u32 + 1);
        self.records[id.index()].write_free_words(link, id.index() as u32 + 1);
        self.first_free = Some(id);
    }

    /// Records on the free list, head first.
    pub fn free_count(&self) -> usize {
        let mut n = 0;
        let mut at = self.first_free;
        while let Some(id) = at {
            n += 1;
            if n > POOL_SIZE {
                break;
            }
            at = match self.records[id.index()].link() {
                0 => None,
                l => Some(PathId::new(l as usize - 1)),
            };
        }
        n
    }

    /// Reallocate a unit's path as a single step to `to` (spec 1.2 step 2 and
    /// `set_unit_direct_path` 1.10 step 5): free the current one, pop the head, and fill source,
    /// next waypoint, destination, one waypoint, counts 1/1/1, cursors 0, flags 0, delay 0. The
    /// start frame, dodge unit, saved speed, slide direction and the region word after the
    /// waypoint are left as they were. `None` on an empty pool.
    pub fn single_step(
        &mut self,
        current: Option<PathId>,
        from: Point,
        to: Point,
    ) -> Option<PathId> {
        if let Some(c) = current {
            self.free(c);
        }
        let id = self.alloc()?;
        let r = &mut self.records[id.index()];
        r.source = from;
        r.next = to;
        r.destination = to;
        r.set_waypoint(0, to);
        r.total_regions = 1;
        r.region_count = 1;
        r.waypoint_count = 1;
        r.region_cursor = 0;
        r.waypoint_cursor = 0;
        r.flags = 0;
        r.delay = 0;
        Some(id)
    }
}

impl crate::recopy::Recopy for PathPool {
    fn recopy(&mut self, src: &Self) {
        let Self {
            records,
            first_free,
        } = self;
        records.recopy(&src.records);
        first_free.clone_from(&src.first_free);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_pool_hands_out_one_up_and_never_zero() {
        let mut p = PathPool::new();
        assert_eq!(p.free_count(), POOL_SIZE - 1);
        let ids: Vec<_> = (0..POOL_SIZE - 1)
            .map(|_| p.alloc().unwrap().index())
            .collect();
        assert_eq!(ids, (1..POOL_SIZE).collect::<Vec<_>>());
        assert_eq!(p.alloc(), None);
    }

    #[test]
    fn free_is_lifo_and_writes_only_eight_bytes() {
        let mut p = PathPool::new();
        let a = p.alloc().unwrap();
        let b = p.alloc().unwrap();
        let r = p.get_mut(a);
        r.dodge_unit = 77;
        r.saved_speed = 1234;
        r.destination = Point::new(5, 6);
        r.route[7] = 99;
        let before = p.get(a).to_bytes();
        p.free(a);
        let after = p.get(a).to_bytes();
        assert_eq!(before[8..], after[8..]);
        // Link to the old head (record 3 after popping 1 and 2) and own index + 1.
        assert_eq!(u32::from_le_bytes(after[0..4].try_into().unwrap()), 4);
        assert_eq!(u32::from_le_bytes(after[4..8].try_into().unwrap()), 2);
        p.free(b);
        assert_eq!(p.alloc(), Some(b));
        assert_eq!(p.alloc(), Some(a));
        assert_eq!(p.get(a).dodge_unit, 77);
        assert_eq!(p.get(a).saved_speed, 1234);
    }

    #[test]
    fn single_step_keeps_stale_fields_and_region_word() {
        let mut p = PathPool::new();
        let a = p.alloc().unwrap();
        let r = p.get_mut(a);
        r.waypoint_count = 2;
        r.set_waypoint(1, Point::new(300, 400));
        r.dodge_unit = 9;
        r.start_frame = 50;
        r.slide_direction = 0x40;
        let s = p
            .single_step(Some(a), Point::new(1, 2), Point::new(10, 20))
            .unwrap();
        assert_eq!(s, a, "a unit that had a path gets its own slot back");
        let r = p.get(s);
        assert_eq!(
            (r.dodge_unit, r.start_frame, r.slide_direction),
            (9, 50, 0x40)
        );
        assert_eq!(r.waypoint(0), Point::new(10, 20));
        // The stale word after the one waypoint: waypoint 1's x of the previous owner.
        assert_eq!(r.region(0), 300);
        // Index -1 reads the waypoint count and cursor bytes.
        assert_eq!(r.route_word(-1), 1);
    }

    #[test]
    fn bytes_round_trip() {
        let mut r = PathRecord::ZERO;
        r.source = Point::new(-3, 7);
        r.region_cursor = -1;
        r.route[47] = 0xbeef;
        r.saved_speed = 0xdead_beef;
        assert_eq!(PathRecord::from_bytes(&r.to_bytes()), r);
        assert_eq!(r.to_bytes()[0x1d], 0xff);
        assert_eq!(r.route_word(47), 0xbeef);
        assert_eq!(r.route_word(-16), 0xfffd);
    }
}
