use super::*;
use crate::testkit::csv_and_bin;

const META: [(&str, &str); 6] = [
    ("exe_base", "fc0000"),
    ("arch", "32"),
    ("sim_frame", "7"),
    ("boundary", "objects"),
    ("step_index", "9"),
    ("build", "13515"),
];

fn dump(ranges: &[(&str, u32, Vec<u8>)]) -> Dump {
    let (csv, bin) = csv_and_bin(&META, ranges);
    Dump::parse(&csv, bin).unwrap()
}

fn sample() -> Dump {
    dump(&[
        ("a", 0x1000, vec![1, 2, 3, 4, 5, 6, 7, 8]),
        ("b", 0x1008, vec![9, 10, 11, 12]),
        ("a", 0x2000, vec![0xff, 0xff, 0x34, 0x12]),
    ])
}

#[test]
fn parses_meta_and_ranges_in_file_order() {
    let d = sample();
    assert_eq!(d.meta().exe_base, 0xfc0000);
    assert_eq!(d.meta().sim_frame, 7);
    assert_eq!(d.meta().step_index, 9);
    assert_eq!(d.meta().boundary, "objects");
    assert_eq!(d.meta().kind, None);
    let names: Vec<_> = d.ranges().iter().map(Range::name).collect();
    assert_eq!(names, ["a", "b", "a"]);
    assert_eq!(d.ranges()[2].start(), 0x2000);
    assert_eq!(d.ranges()[2].end(), 0x2004);
}

#[test]
fn repeated_names_return_every_piece() {
    let d = sample();
    assert_eq!(d.named("a").count(), 2);
    assert_eq!(d.first("a").unwrap().start(), 0x1000);
    assert!(matches!(
        d.only("a"),
        Err(DumpError::NotUnique { count: 2, .. })
    ));
    assert_eq!(d.only("b").unwrap().start(), 0x1008);
    assert!(matches!(d.only("zzz"), Err(DumpError::NoSuchRange(_))));
    assert!(matches!(d.first("zzz"), Err(DumpError::NoSuchRange(_))));
}

#[test]
fn readers_at_range_offset_are_little_endian_and_bounds_checked() {
    let d = sample();
    let a = d.first("a").unwrap();
    assert_eq!(d.u8_at(a, 7).unwrap(), 8);
    assert_eq!(d.u16_at(a, 0).unwrap(), 0x0201);
    assert_eq!(d.u32_at(a, 4).unwrap(), 0x0807_0605);
    let last = &d.ranges()[2];
    assert_eq!(d.i16_at(last, 0).unwrap(), -1);
    assert_eq!(d.u32_at(last, 0).unwrap(), 0x1234_ffff);
    assert!(matches!(d.u32_at(a, 5), Err(DumpError::OutOfRange { .. })));
    assert!(matches!(d.u8_at(a, 8), Err(DumpError::OutOfRange { .. })));
    assert!(matches!(
        d.read(a, u32::MAX, u32::MAX),
        Err(DumpError::OutOfRange { .. })
    ));
    assert_eq!(d.bytes(a).unwrap().len(), 8);
}

#[test]
fn a_range_from_another_dump_cannot_read_out_of_bounds() {
    let big = sample();
    let small = dump(&[("a", 0x1000, vec![1])]);
    let foreign = &big.ranges()[2];
    assert!(small.u8_at(foreign, 0).is_err());
}

#[test]
fn absolute_readers_find_the_range_and_may_span_touching_ranges() {
    let d = sample();
    assert_eq!(d.u8_abs(0x1003).unwrap(), 4);
    assert_eq!(d.u32_abs(0x2000).unwrap(), 0x1234_ffff);
    assert_eq!(d.i16_abs(0x2000).unwrap(), -1);
    assert_eq!(d.u16_abs(0x2002).unwrap(), 0x1234);
    // 0x1006..0x100a crosses from `a` into `b`, which starts where `a` ends.
    assert_eq!(d.read_abs(0x1006, 4).unwrap(), [7, 8, 9, 10]);
    assert_eq!(d.u32_abs(0x1006).unwrap(), 0x0a09_0807);
}

#[test]
fn absolute_reads_outside_the_ranges_are_errors() {
    let d = sample();
    for (addr, len) in [(0xfff, 1), (0x1010, 1), (0x100e, 4), (0x2004, 1), (0, 4)] {
        assert!(
            matches!(d.read_abs(addr, len), Err(DumpError::Unmapped { .. })),
            "{addr:#x}+{len}"
        );
    }
    // The top of the address space does not wrap around.
    assert!(d.u32_abs(u64::from(u32::MAX) - 1).is_err());
    assert!(d.u32_abs(u64::MAX - 1).is_err());
    // An absurd length is refused before allocating.
    assert!(d.read_abs(0x1000, u32::MAX).is_err());
}

#[test]
fn pointers_resolve_to_range_and_offset() {
    let d = sample();
    let hit = d.resolve(0x1009).unwrap();
    assert_eq!((hit.range.name(), hit.offset), ("b", 1));
    let hit = d.resolve(0x1000).unwrap();
    assert_eq!((hit.range.name(), hit.offset), ("a", 0));
    let hit = d.resolve(0x2003).unwrap();
    assert_eq!((hit.range.start(), hit.offset), (0x2000, 3));
}

#[test]
fn a_pointer_outside_every_range_is_an_error() {
    let d = sample();
    for p in [
        0,
        0xfff,
        0x1014,
        0x2004,
        0x1800,
        u64::from(u32::MAX),
        u64::MAX,
    ] {
        assert!(
            matches!(d.resolve(p), Err(DumpError::PointerOutside(q)) if q == p),
            "{p:#x}"
        );
    }
}

#[test]
fn named_object_reads_across_pieces_but_not_across_gaps_or_other_names() {
    let d = dump(&[
        ("game", 0x100, vec![1, 2, 3, 4]),
        ("game", 0x104, vec![5, 6, 7, 8]),
        ("game", 0x110, vec![9, 9, 9, 9]),
        ("other", 0x108, vec![0xaa; 4]),
    ]);
    assert_eq!(d.read_named("game", 2, 4).unwrap(), [3, 4, 5, 6]);
    assert_eq!(d.u32_named("game", 4).unwrap(), 0x0807_0605);
    // Offset 8 is the touching `other` range, 12 is a gap, 0x10 is a later piece.
    for (offset, len) in [(8, 1), (6, 4), (12, 1), (0x20, 1), (u32::MAX, 2)] {
        assert!(
            matches!(
                d.read_named("game", offset, len),
                Err(DumpError::NotInObject { .. })
            ),
            "{offset:#x}+{len}"
        );
    }
    assert_eq!(d.read_named("game", 0x10, 4).unwrap(), [9; 4]);
    assert!(matches!(
        d.read_named("nope", 0, 1),
        Err(DumpError::NoSuchRange(_))
    ));
    assert!(d.read_named("game", 0, u32::MAX).is_err());
}

#[test]
fn ranges_need_not_be_in_address_order_and_empty_ranges_are_allowed() {
    let d = dump(&[
        ("high", 0x2000, vec![2]),
        ("empty", 0x1800, vec![]),
        ("low", 0x1000, vec![1]),
    ]);
    assert_eq!(d.u8_abs(0x1000).unwrap(), 1);
    assert_eq!(d.u8_abs(0x2000).unwrap(), 2);
    assert!(d.resolve(0x1800).is_err());
    assert!(d.first("empty").unwrap().is_empty());
}

#[test]
fn metadata_values_may_contain_commas_and_repeat() {
    let csv = "exe_base,fc0000,0\narch,32,0\nsim_frame,0,0\nboundary,init,0\nstep_index,0,0\nbuild,1,0\n\
               dump,static,0\nexcluded,a, b -- why,0\nexcluded,c,0\nname,start,len\nr,10,1\n";
    let d = Dump::parse(csv, vec![5]).unwrap();
    let all: Vec<_> = d.meta_values("excluded").collect();
    assert_eq!(all, ["a, b -- why", "c"]);
    assert_eq!(d.meta_value("dump"), Some("static"));
    assert_eq!(d.meta().kind.as_deref(), Some("static"));
    assert_eq!(d.meta_value("missing"), None);
}

fn parse_err(csv: &str, bin: Vec<u8>) -> DumpError {
    Dump::parse(csv, bin).unwrap_err()
}

const HEAD: &str = "exe_base,fc0000,0\narch,32,0\nsim_frame,0,0\nboundary,init,0\nstep_index,0,0\nbuild,1,0\nname,start,len\n";

#[test]
fn truncated_or_padded_bin_is_a_size_mismatch() {
    let csv = format!("{HEAD}a,10,8\nb,20,4\n");
    assert!(matches!(
        parse_err(&csv, vec![0; 11]),
        DumpError::SizeMismatch {
            expected: 12,
            actual: 11
        }
    ));
    assert!(matches!(
        parse_err(&csv, vec![0; 13]),
        DumpError::SizeMismatch { .. }
    ));
    assert!(Dump::parse(&csv, vec![0; 12]).is_ok());
}

#[test]
fn overlapping_ranges_are_rejected_wherever_they_are_in_the_file() {
    let csv = format!("{HEAD}a,10,8\nb,14,4\n");
    assert!(matches!(
        parse_err(&csv, vec![0; 12]),
        DumpError::Overlap {
            first_start: 0x10,
            second_start: 0x14,
            ..
        }
    ));
    let csv = format!("{HEAD}a,100,10\nz,200,1\nb,108,2\n");
    assert!(matches!(
        parse_err(&csv, vec![0; 19]),
        DumpError::Overlap { .. }
    ));
    // Touching is fine.
    let csv = format!("{HEAD}a,10,8\nb,18,4\n");
    assert!(Dump::parse(&csv, vec![0; 12]).is_ok());
}

#[test]
fn bad_hex_and_bad_rows_are_errors_with_line_numbers() {
    let csv = format!("{HEAD}a,1g,4\n");
    assert!(matches!(
        parse_err(&csv, vec![0; 4]),
        DumpError::BadHex { line: 8, .. }
    ));
    let csv = format!("{HEAD}a,10,\n");
    assert!(matches!(parse_err(&csv, vec![]), DumpError::BadHex { .. }));
    let csv = format!("{HEAD}a,10\n");
    assert!(matches!(
        parse_err(&csv, vec![]),
        DumpError::BadRangeRow { line: 8, .. }
    ));
    let csv = format!("{HEAD}a,10,4,4\n");
    assert!(matches!(
        parse_err(&csv, vec![0; 4]),
        DumpError::BadRangeRow { .. }
    ));
    let csv = format!("{HEAD}a,-1,4\n");
    assert!(matches!(
        parse_err(&csv, vec![0; 4]),
        DumpError::BadHex { .. }
    ));
}

#[test]
fn ranges_beyond_32_bits_are_errors() {
    for row in ["a,100000000,1", "a,ffffffff,2", "a,10,100000000"] {
        let csv = format!("{HEAD}{row}\n");
        assert!(
            matches!(parse_err(&csv, vec![0; 4]), DumpError::RangeTooLarge { .. }),
            "{row}"
        );
    }
    // A range ending exactly at the top of the address space is fine.
    let csv = format!("{HEAD}a,ffffffff,1\n");
    let d = Dump::parse(&csv, vec![7]).unwrap();
    assert_eq!(d.u8_abs(u64::from(u32::MAX)).unwrap(), 7);
}

#[test]
fn missing_header_and_bad_metadata_are_errors() {
    assert!(matches!(
        parse_err("", vec![]),
        DumpError::MissingRangeHeader
    ));
    assert!(matches!(
        parse_err("arch,32,0\n", vec![]),
        DumpError::MissingRangeHeader
    ));
    let bad_line = "arch,32\nname,start,len\n";
    assert!(matches!(
        parse_err(bad_line, vec![]),
        DumpError::BadMetaLine { line: 1, .. }
    ));
    let bad_tail = "arch,32,1\nname,start,len\n";
    assert!(matches!(
        parse_err(bad_tail, vec![]),
        DumpError::BadMetaLine { .. }
    ));
    let no_arch = "exe_base,1,0\nname,start,len\n";
    assert!(matches!(
        parse_err(no_arch, vec![]),
        DumpError::MissingMeta("arch")
    ));
}

#[test]
fn other_word_sizes_and_bad_numbers_are_refused() {
    let with = |arch: &str, frame: &str, base: &str| {
        format!(
            "exe_base,{base},0\narch,{arch},0\nsim_frame,{frame},0\nboundary,init,0\nstep_index,0,0\nbuild,1,0\nname,start,len\n"
        )
    };
    assert!(matches!(
        parse_err(&with("16", "0", "fc0000"), vec![]),
        DumpError::UnsupportedArch(a) if a == "16"
    ));
    assert!(matches!(
        parse_err(&with("32", "x", "fc0000"), vec![]),
        DumpError::BadMeta {
            key: "sim_frame",
            ..
        }
    ));
    assert!(matches!(
        parse_err(&with("32", "0", "zz"), vec![]),
        DumpError::BadMeta {
            key: "exe_base",
            ..
        }
    ));
    assert!(Dump::parse(&with("32", "0", "0xfc0000"), vec![]).is_ok());
}

#[test]
fn load_reports_missing_files_as_errors() {
    let dir = std::env::temp_dir().join("broodling-oracle-no-such-dump");
    assert!(matches!(
        Dump::load(&dir.join("state-f0")),
        Err(DumpError::Io { .. })
    ));
}

#[test]
fn load_reads_a_csv_bin_pair_from_a_stem_with_dots() {
    let dir = std::env::temp_dir().join(format!("broodling-oracle-load-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (csv, bin) = csv_and_bin(&META, &[("a", 0x10, vec![1, 2, 3, 4])]);
    std::fs::write(dir.join("state.v1.csv"), csv).unwrap();
    std::fs::write(dir.join("state.v1.bin"), bin).unwrap();
    let d = Dump::load(&dir.join("state.v1")).unwrap();
    assert_eq!(d.u32_abs(0x10).unwrap(), 0x0403_0201);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_64_bit_dump_has_wide_addresses_and_words() {
    let meta = [
        ("exe_base", "7ff6b9ba0000"),
        ("arch", "64"),
        ("sim_frame", "0"),
        ("boundary", "init"),
        ("step_index", "0"),
        ("build", "13515"),
    ];
    let words: Vec<u8> = [0x20b_8605_0010u64, 7]
        .iter()
        .flat_map(|w| w.to_le_bytes())
        .collect();
    let ranges = [
        ("ptrs", 0x7ff6_baa1_8000u64, words),
        ("game", 0x20b_8605_0010, vec![1, 2, 3, 4, 5, 6, 7, 8]),
    ];
    let (csv, bin) = csv_and_bin(&meta, &ranges);
    let d = Dump::parse(&csv, bin).unwrap();
    assert_eq!((d.arch(), d.word()), (Arch::X64, 8));
    assert_eq!(d.meta().exe_base, 0x7ff6_b9ba_0000);
    let ptrs = d.only("ptrs").unwrap();
    let target = d.word_at(ptrs, 0).unwrap();
    assert_eq!(target, 0x20b_8605_0010);
    assert_eq!(d.word_abs(0x7ff6_baa1_8008).unwrap(), 7);
    assert_eq!(d.word_of("ptrs").unwrap(), target);
    let hit = d.resolve(target + 5).unwrap();
    assert_eq!((hit.range.name(), hit.offset), ("game", 5));
    assert_eq!(d.u32_named("game", 4).unwrap(), 0x0807_0605);
    // A range may not wrap the 64-bit address space.
    let csv = format!(
        "{}a,ffffffffffffffff,2\n",
        csv_and_bin(&meta, &[] as &[(&str, u64, Vec<u8>)]).0
    );
    assert!(matches!(
        parse_err(&csv, vec![0; 2]),
        DumpError::RangeTooLarge { .. }
    ));
}
