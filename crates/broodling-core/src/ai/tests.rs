use super::NONE;
use super::scripts::{Scripts, flag};

/// A new script heads the active list, its centre at the area's midpoints, and a slot freed by
/// a killed script hands its next script the killed flag.
#[test]
fn scripts_reuse_slots_newest_first() {
    let mut s = Scripts::default();
    let a = s.create(1, 0x10, Some([9, 9, 11, 12]), false).unwrap();
    let b = s.create(2, 0x20, None, true).unwrap();
    assert_eq!((a, b), (0, 1));
    assert_eq!(s.active().collect::<Vec<_>>(), [1, 0]);
    assert_eq!(s.pool.rec[0].center, (10, 10));
    assert_eq!(s.pool.rec[1].flags, flag::BWSCRIPT);
    s.pool.rec[1].flags |= flag::KILLABLE | flag::DEAD;
    s.free(1);
    let c = s.create(3, 0x30, None, false).unwrap();
    assert_eq!(c, 1);
    assert_eq!(s.pool.rec[1].flags, flag::KILLABLE | flag::DEAD);
    assert_eq!(s.pool.rec[1].town, NONE);
}
