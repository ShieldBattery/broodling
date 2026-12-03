//! The path pool and each unit's path and clearance rect (pathfinding spec 1.2, 1.8.3), read
//! from the dump's raw records: the snapshot does not decode them.
//!
//! Path slot identity and every byte of every record are compared, free records included,
//! because stale fields are observable (pathfinding spec 1.2) and the pool is LIFO.

use super::Comparison;
use crate::dump::Dump;
use crate::error::DumpError;
use crate::pool::Pool;
use crate::snapshot::{Snapshot, layout::Layout};
use broodling_core::Game;
use broodling_core::list::Slot;
use broodling_core::path::{PathRecord, record::POOL_SIZE};

/// Bytes per path record.
const RECORD: u32 = 0x80;

/// Compare the path pool, the free-list head and every live unit's path slot and clearance rect.
pub fn compare(
    c: &mut Comparison,
    game: &Game,
    snap: &Snapshot,
    dump: &Dump,
) -> Result<(), DumpError> {
    let range = dump.only("path_array")?;
    let bytes = dump.read(range, 0, POOL_SIZE as u32 * RECORD)?;
    let slot_of =
        |ptr: u64| (ptr != 0).then(|| ((ptr - range.start()) / u64::from(RECORD)) as usize);
    let pool = game.path_pool();
    for (i, theirs) in bytes.as_chunks::<0x80>().0.iter().enumerate() {
        let ours = pool.records()[i].to_bytes();
        let theirs = PathRecord::from_bytes(theirs).to_bytes();
        c.check(
            "path.record",
            &format!("path {i}"),
            theirs.to_vec(),
            ours.to_vec(),
        );
    }
    let head = dump.word_of("first_free_path")?;
    c.check(
        "path.free head",
        "pool",
        slot_of(head),
        pool.first_free().map(|p| p.index()),
    );
    let l = Layout::of(dump.arch())?;
    let units = Pool::locate(dump, "units", l.unit_size)?;
    for real in &snap.units {
        let rec = units.record(real.slot)?;
        let at = format!("unit {} (type {:#x})", real.slot, real.unit_id);
        let ours = &game.units[Slot::new(real.slot)];
        c.check(
            "unit.path",
            &at,
            slot_of(rec.word(l.unit_path)),
            ours.path.map(|p| p.index()),
        );
        let theirs = [0, 2, 4, 6].map(|k| rec.i16(l.unit_clearance + k));
        let r = ours.clearance;
        c.check(
            "unit.clearance",
            &at,
            theirs,
            [r.left, r.top, r.right, r.bottom],
        );
    }
    Ok(())
}
