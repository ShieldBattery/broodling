//! Checks against `docs/spec/production.md` Appendix A: the counts of A.1 and the decoded
//! listings of A.2, written out here by hand rather than taken from the generator.

use super::{Op, Op::*, Programs};
use crate::generated::requirements::{ORDERS, TECH_RESEARCH, TECH_USE, UNITS, UPGRADES};
use crate::ids::{TechId, UnitId};

fn u(id: u16) -> UnitId {
    UnitId(id)
}

fn is(id: u16) -> Op {
    CurrentUnitIs(u(id))
}

fn has(id: u16) -> Op {
    Has(u(id))
}

/// Number of records (not counting level sections), and of level sections.
fn records(stream: &Programs) -> (usize, usize) {
    let sections = stream
        .ops()
        .iter()
        .filter(|op| matches!(op, SectionLevel1 | SectionLevel2))
        .count();
    let ids = (0..stream.entries())
        .filter(|&id| stream.start(id).is_some())
        .count();
    (ids, sections)
}

/// A.1's word count: the leading 0, one id word and the end of each record, plus the final id.
/// Ops hold the ends and the level section markers, which stand in for their id words; ops with
/// an operand take a second word.
fn words(stream: &Programs) -> usize {
    let (ids, _) = records(stream);
    let operands = stream
        .ops()
        .iter()
        .filter(|op| {
            matches!(
                op,
                CurrentUnitIs(_) | HasAny(_) | HasAddon(_) | TechResearched(_)
            )
        })
        .count();
    2 + stream.ops().len() + ids + operands
}

#[test]
fn stream_sizes_match_the_executable() {
    for (stream, entries, words_, ids, sections) in [
        (&UNITS, 0xE4, 545, 91, 0),
        (&UPGRADES, 0x3D, 419, 51, 32),
        (&TECH_RESEARCH, 0x2C, 159, 26, 0),
        (&TECH_USE, 0x2C, 344, 33, 0),
        (&ORDERS, 0xBD, 658, 112, 0),
    ] {
        assert_eq!(stream.entries(), entries);
        assert_eq!(words(stream), words_);
        assert_eq!(records(stream), (ids, sections));
    }
}

#[test]
fn every_program_ends_where_the_index_says() {
    for stream in [&UNITS, &UPGRADES, &TECH_RESEARCH, &TECH_USE, &ORDERS] {
        for id in 0..stream.entries() {
            if stream.start(id).is_some() {
                let program = stream.program(id).expect("a record has a program");
                assert_eq!(program.last(), Some(&End));
                // No End before the last op, and no section marker inside a program.
                assert!(!program[..program.len() - 1].contains(&End));
            }
        }
        // Records tile the op array: every op belongs to a record that starts after the last.
        let mut starts: Vec<usize> = (0..stream.entries())
            .filter_map(|id| stream.start(id))
            .collect();
        starts.sort_unstable();
        assert_eq!(starts.first().copied(), Some(0));
        assert!(starts.windows(2).all(|w| w[0] < w[1]));
    }
}

#[test]
fn no_record_and_empty_record_differ() {
    // 0x04 Goliath Turret has no record: the game refuses it (error 0x17).
    assert_eq!(UNITS.start(4), None);
    assert_eq!(UNITS.program(4), None);
    // The orders 0x24 Place Add-On and 0x66 Spread Creep are records that are only their end:
    // the game runs them (the empty program passes).
    assert_eq!(ORDERS.program(0x24), Some(&[End][..]));
    assert_eq!(ORDERS.program(0x66), Some(&[End][..]));
    assert!(ORDERS.start(0x24).is_some());
    // An id past the game's table has no record either.
    assert_eq!(UNITS.start(0xE4), None);
    assert_eq!(UPGRADES.start(0x3D), None);
}

#[test]
fn unit_programs() {
    assert_eq!(
        UNITS.program(0x00),
        Some(&[is(0x6F), NotConstructing, Landed, End][..]),
        "Marine"
    );
    assert_eq!(
        UNITS.program(0x05),
        Some(&[is(0x71), Landed, NotConstructing, HasAddon(u(0x78)), End][..]),
        "Siege Tank needs a Factory with a Machine Shop"
    );
    assert_eq!(
        UNITS.program(0x22),
        Some(&[BroodWar, is(0x6F), NotConstructing, Landed, has(0x70), End][..]),
        "Medic"
    );
    assert_eq!(
        UNITS.program(0x2B),
        Some(&[is(0x23), has(0x8D), Or, HasAny(u(0x89)), End][..]),
        "Mutalisk"
    );
    assert_eq!(
        UNITS.program(0x67),
        Some(&[BroodWar, is(0x26), TechResearched(TechId(0x20)), End][..]),
        "Lurker"
    );
    assert_eq!(
        UNITS.program(0x0E),
        Some(&[is(0x6C), NoNuke, Idle, End][..]),
        "Nuclear Missile"
    );
    assert_eq!(
        UNITS.program(0x49),
        Some(&[is(0x48), Or, is(0x52), HangarSpace, End][..]),
        "Interceptor"
    );
    assert_eq!(
        UNITS.program(0x6B),
        Some(&[is(0x6A), NoAddon, Idle, has(0x70), End][..]),
        "Comsat Station"
    );
    assert_eq!(
        UNITS.program(0x8E),
        Some(
            &[
                is(0x29),
                NotBurrowed,
                has(0x83),
                Or,
                HasAny(u(0x84)),
                Or,
                HasAny(u(0x85)),
                End
            ][..]
        ),
        "Spawning Pool"
    );
    assert_eq!(
        UNITS.program(0xAA),
        Some(&[is(0x40), has(0xA7), has(0xA5), End][..]),
        "Arbiter Tribunal"
    );
}

#[test]
fn tech_programs() {
    assert_eq!(
        TECH_RESEARCH.program(0x00),
        Some(&[is(0x70), Idle, Landed, End][..]),
        "Stim Packs"
    );
    assert_eq!(
        TECH_RESEARCH.program(0x0B),
        Some(&[is(0x83), Or, is(0x84), Or, is(0x85), Idle, End][..]),
        "Burrowing"
    );
    assert_eq!(
        TECH_RESEARCH.program(0x20),
        Some(&[BroodWar, is(0x87), has(0x84), Or, has(0x85), Idle, End][..]),
        "Lurker Aspect"
    );
    assert_eq!(
        TECH_RESEARCH.program(0x1F),
        Some(&[BroodWar, is(0xA5), Idle, End][..]),
        "Maelstrom"
    );
    assert_eq!(
        TECH_RESEARCH.start(0x04),
        None,
        "Scanner Sweep is not researched"
    );
    assert_eq!(
        TECH_RESEARCH.start(0x06),
        None,
        "Defensive Matrix is not researched"
    );
    // A.1: the first words of the use and order streams.
    assert_eq!(
        TECH_USE.program(0x00).map(|p| &p[..3]),
        Some(&[Hero, Or, CheckedTechResearched][..])
    );
    assert_eq!(ORDERS.program(0x00), Some(&[AllowHallucination, End][..]));
}

#[test]
fn upgrade_programs() {
    // Terran Infantry Armor: `is 0x7A, landed, idle, jump` / `has 0x74` / `has 0x74`.
    assert_eq!(
        UPGRADES.program(0x00),
        Some(
            &[
                is(0x7A),
                Landed,
                Idle,
                UpgradeLevelJump {
                    level1: 5,
                    level2: 8
                },
                End
            ][..]
        )
    );
    let ops = UPGRADES.ops();
    assert_eq!(&ops[5..8], &[SectionLevel1, has(0x74), End]);
    assert_eq!(&ops[8..11], &[SectionLevel2, has(0x74), End]);

    // Zerg Carapace: `is 0x8B, idle, jump` / `has 0x84 | any 0x85` / `has 0x85`.
    let program = UPGRADES.program(0x03).expect("a record");
    let [a, b, UpgradeLevelJump { level1, level2 }, End] = program else {
        panic!("Zerg Carapace is two ops, a jump and an end: {program:?}");
    };
    assert_eq!([*a, *b], [is(0x8B), Idle]);
    let (l1, l2) = (usize::from(*level1), usize::from(*level2));
    assert_eq!(
        &ops[l1..l1 + 5],
        &[SectionLevel1, has(0x84), Or, HasAny(u(0x85)), End]
    );
    assert_eq!(&ops[l2..l2 + 3], &[SectionLevel2, has(0x85), End]);

    // Single level: `is B, landed, idle` for 0x10 (B 0x70); `is B, idle` for 0x1B (0x8E).
    assert_eq!(
        UPGRADES.program(0x10),
        Some(&[is(0x70), Landed, Idle, End][..])
    );
    assert_eq!(UPGRADES.program(0x1B), Some(&[is(0x8E), Idle, End][..]));
    assert_eq!(
        UPGRADES.program(0x1C),
        Some(&[is(0x8E), Idle, has(0x85), End][..])
    );
    assert_eq!(
        UPGRADES.program(0x18),
        Some(&[is(0x84), Or, is(0x85), Idle, End][..])
    );
    assert_eq!(
        UPGRADES.program(0x36),
        Some(&[BroodWar, is(0x78), Idle, has(0x7B), End][..])
    );
    assert_eq!(UPGRADES.program(0x3C), Some(&[Never, End][..]));
}

#[test]
fn level_jumps_land_on_section_boundaries() {
    let ops = UPGRADES.ops();
    let mut jumps = 0;
    for (at, op) in ops.iter().enumerate() {
        match op {
            UpgradeLevelJump { level1, level2 } => {
                jumps += 1;
                let (l1, l2) = (usize::from(*level1), usize::from(*level2));
                assert!(l1 < l2 && l2 < ops.len());
                assert_eq!(ops[l1], SectionLevel1);
                assert_eq!(ops[l2], SectionLevel2);
                // Forward seeks, and the markers start the next two records in order: the jump
                // is the last op before its End, then the level 1 section, then level 2.
                assert!(l1 > at);
                assert_eq!(ops[at + 1], End);
                assert_eq!(l1, at + 2);
                assert_eq!(ops[l2 - 1], End);
                // Each section ends before the next marker.
                assert!(ops[l1..l2].iter().filter(|o| **o == End).count() == 1);
            }
            SectionLevel1 | SectionLevel2 => {
                // Only ever the first op after an End.
                assert_eq!(ops[at - 1], End);
            }
            _ => {}
        }
    }
    assert_eq!(jumps, 16);
    // The other streams have no jumps and no sections.
    for stream in [&UNITS, &TECH_RESEARCH, &TECH_USE, &ORDERS] {
        assert!(
            stream
                .ops()
                .iter()
                .all(|op| !matches!(op, UpgradeLevelJump { .. } | SectionLevel1 | SectionLevel2))
        );
    }
}
