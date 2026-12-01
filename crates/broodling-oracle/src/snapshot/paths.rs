//! The path pool (`pathfinding.md` 1.2): every record, free ones included, since stale bytes are
//! observable and the pool is LIFO.

use super::Pools;
use super::layout as l;
use crate::error::DumpError;

/// The path pool as the game holds it. Parse a record with
/// `broodling_core::path::PathRecord::from_bytes`.
///
/// Slot 0 is never handed out: at game start the free list begins at slot 1 (slot 0's stale
/// header names slot 1 as its next), and in every dump the free list plus the units' paths cover
/// exactly slots 1..1024.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PathPool {
    /// All 1024 records, by slot.
    pub records: Vec<[u8; 0x80]>,
    /// `first_free_path`: the head of the free list.
    pub first_free: Option<usize>,
    /// The free list in order, following each free record's `next_path_index` (stored + 1, 0 at
    /// the tail) from `first_free`.
    pub free: Vec<usize>,
}

impl PathPool {
    /// The free-list link of a free record: the next slot, or `None` at the tail.
    fn next_free(record: &[u8; 0x80]) -> Option<usize> {
        let next = u32::from_le_bytes([record[0], record[1], record[2], record[3]]);
        (next != 0).then(|| next as usize - 1)
    }
}

pub(super) fn read(p: &Pools<'_>) -> Result<PathPool, DumpError> {
    let d = p.dump;
    let bytes = d.read(p.paths, 0, l::PATH_SIZE * l::PATH_COUNT as u32)?;
    let records: Vec<[u8; 0x80]> = bytes.as_chunks::<0x80>().0.to_vec();
    let first_free = p.paths_slot(d.u32_named("first_free_path", 0)?, "first_free_path", false)?;
    let mut free = Vec::new();
    let mut cur = first_free;
    while let Some(slot) = cur {
        if free.len() >= records.len() || slot >= records.len() {
            return Err(DumpError::ListCycle {
                what: "free paths".into(),
            });
        }
        free.push(slot);
        cur = PathPool::next_free(&records[slot]);
    }
    Ok(PathPool {
        records,
        first_free,
        free,
    })
}
