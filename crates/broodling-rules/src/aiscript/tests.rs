use super::{AI, BW, Instr, OPCODE_NAMES, Program, find, program};
use crate::generated::aiscript::{AISCRIPT_DIRECTORY, BWSCRIPT_DIRECTORY};

/// The variant's name in `snake_case`, from its `Debug` form.
fn snake(i: Instr) -> String {
    let debug = format!("{i:?}");
    let name = debug.split(['(', ' ']).next().unwrap_or_default();
    let mut out = String::new();
    for (k, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() && k > 0 {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// The generator names each variant after its opcode's name, so the hand-written opcode of
/// every decoded instruction names the variant it was decoded into.
#[test]
fn every_instruction_has_its_variants_opcode() {
    for p in [&AI, &BW] {
        for &i in p.instrs {
            assert_eq!(OPCODE_NAMES[usize::from(i.opcode())], snake(i), "{i:?}");
        }
    }
}

/// Offsets increase, one per instruction, and every directory position names an instruction.
#[test]
fn positions_map_to_instructions_and_back() {
    for (p, dir) in [
        (&AI, &AISCRIPT_DIRECTORY[..]),
        (&BW, &BWSCRIPT_DIRECTORY[..]),
    ] {
        assert_eq!(p.instrs.len(), p.offsets.len());
        assert!(p.offsets.windows(2).all(|w| w[0] < w[1]));
        for &(_, pos) in dir.iter().filter(|e| e.1 != 0) {
            let i = p
                .index_at(pos)
                .expect("a directory position is an instruction");
            assert_eq!(p.offset(i).map(u32::from), Some(pos));
        }
        assert_eq!(p.index_at(u32::from(u16::MAX) + 1), None);
    }
}

/// Every jump-type operand indexes the same program.
#[test]
fn targets_stay_inside_their_program() {
    use Instr::*;
    let check = |p: &Program| {
        for &i in p.instrs {
            let targets: &[u16] = match i {
                Goto(t) | Debug(t) | GroundmapJump(t) | Call(t) | EvalHarass(t) | Multirun(t) => {
                    &[t]
                }
                RaceJump {
                    terran,
                    zerg,
                    protoss,
                } => &[terran, zerg, protoss],
                NotownsJump { target, .. }
                | Expand { target, .. }
                | RandomJump { target, .. }
                | TimeJump { target, .. }
                | RegionSize { target, .. }
                | Rush { target, .. }
                | ResourcesJump { target, .. }
                | EnemyownsJump { target, .. }
                | EnemyresourcesJump { target, .. }
                | IfDif { target, .. }
                | IfOwned { target, .. }
                | AlliesWatch { target, .. }
                | TryTownpoint { target, .. } => &[target],
                _ => &[],
            };
            assert!(targets.iter().all(|&t| p.instr(t).is_some()), "{i:?}");
        }
    };
    check(program(false));
    check(program(true));
}

/// A stock id the campaign and melee AI start is found in its file.
#[test]
fn find_takes_the_first_file_with_a_position() {
    let (bw, pos) = find(super::script_id(*b"PB3F")).expect("PB3F");
    assert!(bw);
    assert!(program(true).index_at(pos).is_some());
    let (bw, pos) = find(super::script_id(*b"TMCx")).expect("TMCx");
    assert!(!bw);
    assert!(program(false).index_at(pos).is_some());
}
