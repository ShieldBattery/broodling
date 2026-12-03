use super::*;
use crate::snapshot::layout::X86;
use crate::testkit::{Model, csv_and_bin};

#[test]
fn reads_capacity_globals_and_the_split_frame_counter() {
    let mut m = Model::fresh(8, 3);
    m.frame = 41;
    m.seed = 0xdead_beef;
    m.order_timer = 7;
    m.secondary_timer = 9;
    m.vision = 5;
    let d = m.build();
    let v = StateView::new(&d).unwrap();
    assert_eq!(v.capacity(), 8);
    assert_eq!(v.unit_count().unwrap(), 3);
    assert_eq!(v.rng_seed().unwrap(), 0xdead_beef);
    assert_eq!(v.order_timer_reset().unwrap(), 7);
    assert_eq!(v.secondary_order_timer_reset().unwrap(), 9);
    assert_eq!(v.vision_update_counter().unwrap(), 5);
    assert_eq!(v.frame_counter().unwrap(), 41);
}

#[test]
fn walks_every_list_into_slot_indices() {
    let m = Model::fresh(8, 3);
    let d = m.build();
    let v = StateView::new(&d).unwrap();
    let h = v.heads().unwrap();
    assert_eq!(v.walk(h.active, Links::Main, "active").unwrap(), [0, 6, 7]);
    assert_eq!(
        v.walk(h.free, Links::Main, "free").unwrap(),
        [5, 4, 3, 2, 1]
    );
    assert_eq!(h.last_free, Some(1));
    assert_eq!(h.hidden, None);
    assert!(v.walk(h.dying, Links::Main, "dying").unwrap().is_empty());
    assert_eq!(h.player[0], Some(0));
    assert_eq!(h.player[1], Some(7));
    assert_eq!(h.player[2], None);
    assert_eq!(v.walk(h.player[0], Links::Player, "p0").unwrap(), [0, 6]);
    assert_eq!(v.prev_along(6, Links::Main).unwrap(), Some(0));
    assert_eq!(v.prev_along(6, Links::Player).unwrap(), Some(0));
    assert_eq!(v.last_active().unwrap(), Some(7));
}

#[test]
fn reads_the_fields_of_a_slot() {
    let mut m = Model::fresh(8, 3);
    m.counter[6] = 17;
    m.player[6] = 9;
    m.subunit[6] = Some(7);
    let d = m.build();
    let v = StateView::new(&d).unwrap();
    let u = v.unit(6).unwrap();
    assert_eq!((u.prev, u.next), (Some(0), Some(7)));
    assert_eq!(u.subunit, Some(7));
    assert_eq!((u.player, u.use_counter, u.unit_id), (9, 17, 36));
    assert_eq!(u.sprite, 0x9006);
    assert_eq!(v.use_counter(6).unwrap(), 17);
    // A free slot has no sprite and counter 0.
    let free = v.unit(3).unwrap();
    assert_eq!((free.sprite, free.use_counter), (0, 0));
    assert!(v.unit(8).is_err());
    assert!(v.use_counter(usize::MAX).is_err());
}

#[test]
fn slot_of_rejects_pointers_that_are_not_record_starts() {
    let d = Model::fresh(8, 3).build();
    let v = StateView::new(&d).unwrap();
    assert_eq!(v.slot_of(0, "x").unwrap(), None);
    assert_eq!(v.slot_of(0x2000, "x").unwrap(), Some(0));
    let size = u64::from(X86.unit_size);
    assert_eq!(v.slot_of(0x2000 + 7 * size, "x").unwrap(), Some(7));
    for bad in [1, 0x1fff, 0x2004, 0x2000 + 8 * size, u64::from(u32::MAX)] {
        assert!(
            matches!(v.slot_of(bad, "x"), Err(DumpError::NotAUnit { .. })),
            "{bad:#x}"
        );
    }
}

#[test]
fn a_link_pointing_outside_the_pool_is_an_error() {
    let mut storage = vec![0u8; 2 * X86.unit_size as usize];
    storage[X86.flingy_next as usize..][..4].copy_from_slice(&0x1234_5678u32.to_le_bytes());
    let d = pool_dump([0x2000, 2, 2], storage);
    let v = StateView::new(&d).unwrap();
    assert!(matches!(
        v.unit(0),
        Err(DumpError::NotAUnit {
            ptr: 0x1234_5678,
            ..
        })
    ));
    assert!(v.unit(1).is_ok());
}

fn base_meta() -> Vec<(&'static str, &'static str)> {
    vec![
        ("exe_base", "fc0000"),
        ("arch", "32"),
        ("sim_frame", "0"),
        ("boundary", "init"),
        ("step_index", "0"),
        ("build", "1"),
    ]
}

fn pool_dump(header: [u32; 3], storage: Vec<u8>) -> Dump {
    let mut h = Vec::new();
    for v in header {
        h.extend(v.to_le_bytes());
    }
    let ranges = vec![("units", 0x1000, h), ("units", 0x2000, storage)];
    let (csv, bin) = csv_and_bin(&base_meta(), &ranges);
    Dump::parse(&csv, bin).unwrap()
}

#[test]
fn the_pool_header_is_validated() {
    let size = X86.unit_size as usize;
    assert_eq!(
        StateView::new(&pool_dump([0x2000, 2, 2], vec![0; 2 * size]))
            .unwrap()
            .capacity(),
        2
    );
    // The top bit of the capacity word is a flag.
    assert_eq!(
        StateView::new(&pool_dump([0x2000, 2, 0x8000_0002], vec![0; 2 * size]))
            .unwrap()
            .capacity(),
        2
    );
    for dump in [
        pool_dump([0x2000, 2, 3], vec![0; 2 * size]),
        pool_dump([0x2000 + 4, 2, 2], vec![0; 2 * size]),
        pool_dump([0x3000, 2, 2], vec![0; 2 * size]),
        pool_dump([0x1000, 2, 2], vec![0; 2 * size]),
    ] {
        assert!(matches!(StateView::new(&dump), Err(DumpError::UnitPool(_))));
    }
}

#[test]
fn a_dump_without_the_pool_or_globals_is_an_error() {
    let (csv, bin) = csv_and_bin(&base_meta(), &[("other", 0x10, vec![0; 4])]);
    let d = Dump::parse(&csv, bin).unwrap();
    assert!(matches!(StateView::new(&d), Err(DumpError::UnitPool(_))));

    // A valid pool but no globals.
    let d = pool_dump([0x2000, 1, 1], vec![0; X86.unit_size as usize]);
    let v = StateView::new(&d).unwrap();
    assert!(matches!(v.unit_count(), Err(DumpError::NoSuchRange(_))));
    assert!(v.heads().is_err());
    assert!(v.frame_counter().is_err());
}

#[test]
fn a_cyclic_list_is_an_error_not_a_hang() {
    let mut m = Model::fresh(8, 3);
    m.next[7] = Some(0);
    let d = m.build();
    let v = StateView::new(&d).unwrap();
    let head = v.heads().unwrap().active;
    assert!(matches!(
        v.walk(head, Links::Main, "active"),
        Err(DumpError::ListCycle { .. })
    ));
}

#[test]
fn a_game_object_without_the_frame_counter_piece_is_an_error() {
    let m = Model::fresh(8, 3);
    let d = m.build();
    // Same pieces, but ask for an offset in the gap between them.
    assert!(d.u32_named("game", 0xe4).is_err());
    assert!(d.u32_named("game", GAME_FRAME_COUNT).is_ok());
}
