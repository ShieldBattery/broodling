//! A fixed pool of game objects (sprites, images, orders, bullets, ...) as the dump holds it: a
//! three-word vector header (`data`, `length`, `capacity`, the last with its top bit used as a
//! flag) and the storage it points at, both in ranges of the pool's name.
//!
//! Pointers into the pool become slot indices; a non-null pointer that is not the start of a slot
//! is an error, since the game never stores one.

use crate::dump::{Dump, Range};
use crate::error::DumpError;

/// One pool located in a dump.
#[derive(Clone, Copy, Debug)]
pub struct Pool<'a> {
    dump: &'a Dump,
    name: &'static str,
    storage: &'a Range,
    stride: u32,
    capacity: usize,
}

/// A pool vector header: the one range of a pool's name that is three words long, and what it
/// holds. The storage pointer is not checked here.
#[derive(Clone, Copy, Debug)]
pub struct VectorHeader<'a> {
    pub range: &'a Range,
    pub data: u64,
    pub length: u64,
    /// With the flag bit (the word's top bit) cleared.
    pub capacity: u64,
}

impl<'a> VectorHeader<'a> {
    /// The header of the vector called `name`; `err` makes the error when there is no single
    /// one.
    pub fn find(
        dump: &'a Dump,
        name: &'a str,
        err: impl Fn(String) -> DumpError,
    ) -> Result<Self, DumpError> {
        let word = dump.word();
        let mut headers = dump.named(name).filter(|r| r.len() == 3 * word);
        let range = headers
            .next()
            .ok_or_else(|| err(format!("no {}-byte vector header", 3 * word)))?;
        if headers.next().is_some() {
            return Err(err(format!("more than one {}-byte range", 3 * word)));
        }
        let at = |i: u32| dump.word_at(range, i * word);
        let flag = 1u64 << (8 * word - 1);
        Ok(Self {
            range,
            data: at(0)?,
            length: at(1)?,
            capacity: at(2)? & !flag,
        })
    }
}

/// One record's bytes and the dump's word size. Offsets are the layout's, all below the stride,
/// so the reads cannot run past the slice.
#[derive(Clone, Copy, Debug)]
pub struct Record<'a> {
    bytes: &'a [u8],
    word: u32,
}

impl<'a> Record<'a> {
    /// `bytes` read with pointers of `word` bytes.
    pub const fn new(bytes: &'a [u8], word: u32) -> Self {
        Self { bytes, word }
    }

    fn bytes<const N: usize>(self, offset: u32) -> [u8; N] {
        let at = offset as usize;
        let mut out = [0u8; N];
        out.copy_from_slice(&self.bytes[at..at + N]);
        out
    }

    pub fn u8(self, offset: u32) -> u8 {
        self.bytes[offset as usize]
    }

    pub fn i8(self, offset: u32) -> i8 {
        i8::from_le_bytes(self.bytes(offset))
    }

    pub fn u16(self, offset: u32) -> u16 {
        u16::from_le_bytes(self.bytes(offset))
    }

    pub fn i16(self, offset: u32) -> i16 {
        i16::from_le_bytes(self.bytes(offset))
    }

    pub fn u32(self, offset: u32) -> u32 {
        u32::from_le_bytes(self.bytes(offset))
    }

    pub fn i32(self, offset: u32) -> i32 {
        i32::from_le_bytes(self.bytes(offset))
    }

    /// A pointer-sized word: 4 bytes on x86, 8 on x64.
    pub fn word(self, offset: u32) -> u64 {
        match self.word {
            4 => u64::from(self.u32(offset)),
            _ => u64::from_le_bytes(self.bytes(offset)),
        }
    }

    /// The whole record.
    pub const fn raw(self) -> &'a [u8] {
        self.bytes
    }
}

impl<'a> Pool<'a> {
    /// Find the pool called `name` whose records are `stride` bytes: the one three-word range of
    /// that name is the header, and its data pointer must be the start of another range of that
    /// name exactly `capacity` records long.
    pub fn locate(dump: &'a Dump, name: &'static str, stride: u32) -> Result<Self, DumpError> {
        let err = |msg: String| DumpError::Pool { pool: name, msg };
        let header = VectorHeader::find(dump, name, err)?;
        let (data_ptr, capacity) = (header.data, header.capacity);
        let data = dump
            .resolve(data_ptr)
            .map_err(|_| err(format!("storage pointer {data_ptr:#x} is not in the dump")))?;
        if data.offset != 0 || data.range.name() != name {
            return Err(err(format!(
                "storage pointer {data_ptr:#x} is not the start of a `{name}` range"
            )));
        }
        let needed = capacity.saturating_mul(u64::from(stride));
        if u64::from(data.range.len()) != needed {
            return Err(err(format!(
                "storage is {:#x} bytes but capacity {capacity} needs {needed:#x}",
                data.range.len()
            )));
        }
        Ok(Self {
            dump,
            name,
            storage: data.range,
            stride,
            capacity: capacity as usize,
        })
    }

    /// Number of slots.
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    /// The slot `ptr` names: `None` for null, an error for anything that is not the start of a
    /// record in the pool. `what` names the pointer in the error.
    pub fn slot_of(&self, ptr: u64, what: &str) -> Result<Option<usize>, DumpError> {
        if ptr == 0 {
            return Ok(None);
        }
        let bad = || DumpError::NotInPool {
            pool: self.name,
            what: what.to_string(),
            ptr,
        };
        let delta = ptr.checked_sub(self.storage.start()).ok_or_else(bad)?;
        let stride = u64::from(self.stride);
        let slot = usize::try_from(delta / stride).unwrap_or(usize::MAX);
        if delta % stride != 0 || slot >= self.capacity {
            return Err(bad());
        }
        Ok(Some(slot))
    }

    /// The bytes of `slot`.
    pub fn record(&self, slot: usize) -> Result<Record<'a>, DumpError> {
        let offset = u32::try_from(slot)
            .ok()
            .filter(|_| slot < self.capacity)
            .and_then(|s| s.checked_mul(self.stride))
            .ok_or_else(|| DumpError::Pool {
                pool: self.name,
                msg: format!("slot {slot} is out of range"),
            })?;
        Ok(Record {
            bytes: self.dump.read(self.storage, offset, self.stride)?,
            word: self.dump.word(),
        })
    }

    /// The slot a pointer field of `slot` names.
    pub fn link(&self, slot: usize, field: u32, what: &str) -> Result<Option<usize>, DumpError> {
        let ptr = self.record(slot)?.word(field);
        self.slot_of(ptr, &format!("{} slot {slot} {what}", self.name))
    }

    /// Follow the pointer at `next` from `head` (a pointer) to null, returning every slot. A walk
    /// longer than the pool is a cycle and an error. `what` names the list in errors.
    pub fn walk(&self, head: u64, next: u32, what: &str) -> Result<Vec<usize>, DumpError> {
        let mut out = Vec::new();
        let mut cur = self.slot_of(head, what)?;
        while let Some(slot) = cur {
            if out.len() >= self.capacity {
                return Err(DumpError::ListCycle {
                    what: what.to_string(),
                });
            }
            out.push(slot);
            cur = self.link(slot, next, what)?;
        }
        Ok(out)
    }

    /// Whether `ptr` is the start of a slot of this pool.
    pub fn holds(&self, ptr: u64) -> bool {
        let stride = u64::from(self.stride);
        ptr.checked_sub(self.storage.start()).is_some_and(|d| {
            d % stride == 0 && usize::try_from(d / stride).is_ok_and(|s| s < self.capacity)
        })
    }

    /// The slots of a doubly linked list from `first` to `last` (`next` and `prev` links), leaving
    /// out nodes that are not in this pool. A node outside the pool is an image of another pool the
    /// dump does not hold (a selection circle, `snapshot::unsynced`), so it is passed by walking
    /// forward from `first` up to it and backward from `last` down to it.
    pub fn walk_both(
        &self,
        first: u64,
        last: u64,
        next: u32,
        prev: u32,
        what: &str,
    ) -> Result<Vec<usize>, DumpError> {
        let mut out = Vec::new();
        let mut at = first;
        while at != 0 && self.holds(at) {
            if out.len() >= self.capacity {
                return Err(DumpError::ListCycle {
                    what: what.to_string(),
                });
            }
            let Some(slot) = self.slot_of(at, what)? else {
                break;
            };
            out.push(slot);
            at = self.record(slot)?.word(next);
        }
        if at == 0 || first == 0 {
            return Ok(out);
        }
        // A foreign node: take the tail from the other end.
        let mut tail = Vec::new();
        let mut at = last;
        while at != 0 && self.holds(at) {
            let Some(slot) = self.slot_of(at, what)? else {
                break;
            };
            if out.contains(&slot) || tail.len() >= self.capacity {
                break;
            }
            tail.push(slot);
            at = self.record(slot)?.word(prev);
        }
        out.extend(tail.into_iter().rev());
        Ok(out)
    }

    /// Follow a list whose head pointer is the first word of the global range `head`.
    pub fn walk_from(&self, head: &str, next: u32) -> Result<Vec<usize>, DumpError> {
        self.walk(self.dump.word_of(head)?, next, head)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::csv_and_bin;

    const fn ptr(slot: u32) -> u32 {
        0x2000 + slot * 8
    }

    /// A pool `capacity` records of 8 bytes long at 0x2000 (storage `storage_len` bytes), each
    /// `(slot, next)` of `links` written at +4, and a `head` global pointing at slot 2.
    fn dump(capacity: u32, storage_len: usize, links: &[(usize, u32)]) -> Dump {
        let mut storage = vec![0u8; storage_len];
        for &(slot, next) in links {
            storage[slot * 8 + 4..slot * 8 + 8].copy_from_slice(&next.to_le_bytes());
        }
        dump_of(capacity, storage)
    }

    fn dump_of(capacity: u32, storage: Vec<u8>) -> Dump {
        let header: Vec<u8> = [0x2000u32, 4, capacity | 0x8000_0000]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let meta = [
            ("exe_base", "fc0000"),
            ("arch", "32"),
            ("sim_frame", "0"),
            ("boundary", "init"),
            ("step_index", "0"),
            ("build", "13515"),
        ];
        let ranges = vec![
            ("head", 0x100, ptr(2).to_le_bytes().to_vec()),
            ("things", 0x1000, header),
            ("things", 0x2000, storage),
        ];
        let (csv, bin) = csv_and_bin(&meta, &ranges);
        Dump::parse(&csv, bin).unwrap()
    }

    #[test]
    fn locates_resolves_and_walks() {
        let d = dump(4, 32, &[(2, ptr(0)), (0, ptr(3))]);
        let p = Pool::locate(&d, "things", 8).unwrap();
        assert_eq!(p.capacity(), 4);
        assert_eq!(p.slot_of(0, "x").unwrap(), None);
        assert_eq!(p.slot_of(0x2018, "x").unwrap(), Some(3));
        for bad in [0x1ff8, 0x2004, 0x2020] {
            assert!(matches!(
                p.slot_of(bad, "x"),
                Err(DumpError::NotInPool { .. })
            ));
        }
        assert_eq!(p.walk_from("head", 4).unwrap(), [2, 0, 3]);
        assert_eq!(p.record(2).unwrap().word(4), u64::from(ptr(0)));
        assert!(p.record(4).is_err());
    }

    /// A list 1, 3, (foreign), 0 is read as 1, 3, 0: forward to the foreign node, backward from
    /// the last to it.
    #[test]
    fn walks_both_ways_around_a_foreign_node() {
        const FOREIGN: u32 = 0x9000;
        let mut storage = vec![0u8; 32];
        let mut link = |slot: usize, prev: u32, next: u32| {
            storage[slot * 8..slot * 8 + 4].copy_from_slice(&prev.to_le_bytes());
            storage[slot * 8 + 4..slot * 8 + 8].copy_from_slice(&next.to_le_bytes());
        };
        link(1, 0, ptr(3));
        link(3, ptr(1), FOREIGN);
        link(0, FOREIGN, 0);
        let d = dump_of(4, storage);
        let p = Pool::locate(&d, "things", 8).unwrap();
        let at = |slot| u64::from(ptr(slot));
        assert!(!p.holds(FOREIGN.into()) && p.holds(at(3)));
        assert_eq!(p.walk_both(at(1), at(0), 4, 0, "x").unwrap(), [1, 3, 0]);
        // A foreign node at the tail: the last pointer is foreign too.
        assert_eq!(
            p.walk_both(at(1), FOREIGN.into(), 4, 0, "x").unwrap(),
            [1, 3]
        );
        assert_eq!(p.walk_both(0, 0, 4, 0, "x").unwrap(), Vec::<usize>::new());
    }

    #[test]
    fn rejects_short_storage_and_looping_lists() {
        let short = dump(4, 24, &[]);
        assert!(matches!(
            Pool::locate(&short, "things", 8),
            Err(DumpError::Pool { .. })
        ));
        let looped = dump(4, 32, &[(2, ptr(0)), (0, ptr(3)), (3, ptr(2))]);
        let p = Pool::locate(&looped, "things", 8).unwrap();
        assert!(matches!(
            p.walk_from("head", 4),
            Err(DumpError::ListCycle { .. })
        ));
        let wild = dump(4, 32, &[(2, 0x2003)]);
        let p = Pool::locate(&wild, "things", 8).unwrap();
        assert!(matches!(
            p.walk_from("head", 4),
            Err(DumpError::NotInPool { .. })
        ));
    }
}
