//! The 64-bit captures under `assets/oracle/x64`, read only as far as the word size goes: every
//! pool's three-word header agrees with its storage at the 64-bit record sizes, the global
//! pointers resolve into their pools, and nothing decodes the records while there is no 64-bit
//! layout. Skipped when the captures are absent.

use broodling_oracle::dump::Arch;
use broodling_oracle::pool::Pool;
use broodling_oracle::snapshot::layout::Layout;
use broodling_oracle::{Dump, DumpError, Snapshot, StateView};
use std::path::{Path, PathBuf};

/// Record sizes of the 64-bit client (`bw_dat` `structs.rs`, which asserts both widths).
const POOLS: [(&str, u32); 7] = [
    ("units", 0x1e8),
    ("sprites", 0x48),
    ("images", 0x58),
    ("orders", 0x28),
    ("bullets", 0xa8),
    ("lone_sprites", 0x20),
    ("fow_sprites", 0x20),
];

/// The init dump of each 64-bit capture.
fn init_dumps() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/oracle/x64");
    let Ok(dirs) = std::fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = dirs
        .filter_map(Result::ok)
        .map(|e| e.path().join("dumps/state-f000000-s000000-b0-init"))
        .filter(|stem| stem.with_extension("csv").exists())
        .collect();
    out.sort();
    out
}

#[test]
fn sixty_four_bit_dumps_agree_with_the_word_size() {
    let stems = init_dumps();
    if stems.is_empty() {
        eprintln!("no 64-bit captures; skipped");
        return;
    }
    for stem in stems {
        let dump = Dump::load(&stem).expect("dump loads");
        let at = stem.display();
        assert_eq!((dump.arch(), dump.word()), (Arch::X64, 8), "{at}");
        let pools: Vec<Pool<'_>> = POOLS
            .iter()
            .map(|&(name, size)| {
                Pool::locate(&dump, name, size).unwrap_or_else(|e| panic!("{at}: {name}: {e}"))
            })
            .collect();
        let units = &pools[0];
        assert!(units.capacity() > 0, "{at}");
        let head = dump
            .word_of("first_active_unit")
            .expect("first_active_unit");
        assert!(
            matches!(units.slot_of(head, "first_active_unit"), Ok(Some(_))),
            "{at}: first_active_unit {head:#x}"
        );
        let lines = dump.only("sprite_hlines").expect("sprite_hlines");
        for row in 0..lines.len() / dump.word() {
            let ptr = dump.word_at(lines, row * dump.word()).unwrap();
            assert!(
                pools[1].slot_of(ptr, "sprite line").is_ok(),
                "{at}: row {row}"
            );
        }
        let paths = dump.only("path_array").expect("path_array");
        let free = dump.word_of("first_free_path").unwrap() - paths.start();
        assert!(
            free.is_multiple_of(0x80) && free < u64::from(paths.len()),
            "{at}"
        );

        assert!(matches!(
            Layout::of(dump.arch()),
            Err(DumpError::NoLayout(Arch::X64))
        ));
        assert!(matches!(StateView::new(&dump), Err(DumpError::NoLayout(_))));
        assert!(matches!(Snapshot::read(&dump), Err(DumpError::NoLayout(_))));
    }
}
