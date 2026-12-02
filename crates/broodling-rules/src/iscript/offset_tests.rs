//! Byte-offset addressing of iscript, checked against values seen in the real game.

use super::{
    Animation, Instr, Script, ScriptIndexType, instr_index_at_offset, script_by_header_offset,
};
use crate::generated::images;
use crate::generated::iscript::{INSTR_OFFSETS, INSTRS, SCRIPTS};

/// The script an image runs, by the images table's iscript id column.
fn script_of_image(image: usize) -> (ScriptIndexType, &'static Script) {
    let id = images::ISCRIPT[image];
    let at = SCRIPTS
        .iter()
        .position(|s| u32::from(s.id) == id)
        .expect("script exists");
    (u16::try_from(at).unwrap(), &SCRIPTS[at])
}

#[test]
fn instruction_offsets_are_increasing_and_parallel() {
    assert_eq!(INSTR_OFFSETS.len(), INSTRS.len());
    assert!(INSTR_OFFSETS.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn offset_lookup_round_trips() {
    for (i, &offset) in INSTR_OFFSETS.iter().enumerate() {
        assert_eq!(instr_index_at_offset(offset), Some(i as u32));
    }
    // Offset 0 is the id-table pointer, run as two no-ops by the slots past a header's count
    // whose offset is 0 (iscript spec 6.1); nothing lies past the synthetic instructions.
    assert_eq!(instr_index_at_offset(0), Some(0));
    assert_eq!(instr_index_at_offset(u16::MAX), None);
}

#[test]
fn every_animation_entry_has_an_offset() {
    for script in &SCRIPTS {
        for &first in script.anims.iter().flatten() {
            let offset = INSTR_OFFSETS[usize::from(first)];
            assert_eq!(instr_index_at_offset(offset), Some(u32::from(first)));
        }
    }
}

#[test]
fn header_lookup_round_trips() {
    for (i, script) in SCRIPTS.iter().enumerate() {
        assert_eq!(
            script_by_header_offset(script.header),
            Some(u16::try_from(i).unwrap())
        );
    }
    assert_eq!(script_by_header_offset(0), None);
    assert_eq!(script_by_header_offset(29427), None);
}

#[test]
fn headers_seen_in_the_real_game() {
    // Image 247 is the SCV, 248 its shadow, 21 an egg.
    assert_eq!(script_of_image(247).1.header, 29426);
    assert_eq!(script_by_header_offset(29426), Some(script_of_image(247).0));
    assert_eq!(script_of_image(248).1.header, 31238);
    assert_eq!(script_by_header_offset(31238), Some(script_of_image(248).0));
    assert_eq!(script_of_image(21).1.header, 15814);
    assert_eq!(script_by_header_offset(15814), Some(script_of_image(21).0));
}

#[test]
fn positions_seen_in_the_real_game() {
    let init = |image: usize| {
        let first = script_of_image(image).1.anims[Animation::Init as usize].unwrap();
        INSTR_OFFSETS[usize::from(first)]
    };
    // The SCV shadow stopped at 31252 in its Init animation, which starts before it.
    assert!(instr_index_at_offset(31252).is_some());
    assert!(init(248) <= 31252);
    assert!(instr_index_at_offset(15860).is_some());
    assert!(init(21) <= 15860);
    // Several images stop at 31164 with a wait in progress: the instruction after a `Wait`.
    let after_wait = instr_index_at_offset(31164).expect("an instruction starts at 31164");
    assert!(matches!(INSTRS[after_wait as usize - 1], Instr::Wait(_)));
}
