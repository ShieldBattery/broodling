use std::collections::HashSet;
use std::mem::size_of;

use super::{Animation, Instr, Script};
use crate::generated::iscript::{INSTRS, SCRIPTS};
use crate::ids::ImageId;

fn entry(id: u16, anim: Animation) -> usize {
    let script: &Script = SCRIPTS.iter().find(|s| s.id == id).expect("script exists");
    usize::from(script.anims[anim as usize].expect("animation exists"))
}

#[test]
fn instr_stays_small() {
    assert!(
        size_of::<Instr>() <= 8,
        "Instr grew to {}",
        size_of::<Instr>()
    );
}

#[test]
fn script_ids_are_unique() {
    let ids: HashSet<u16> = SCRIPTS.iter().map(|s| s.id).collect();
    assert_eq!(ids.len(), SCRIPTS.len());
    assert!(!SCRIPTS.is_empty());
}

#[test]
fn entry_points_are_in_range() {
    for script in &SCRIPTS {
        for target in script.anims.iter().flatten() {
            assert!(usize::from(*target) < INSTRS.len(), "iscript {}", script.id);
        }
    }
}

#[test]
fn jump_targets_are_in_range() {
    for (at, instr) in INSTRS.iter().enumerate() {
        let target = match *instr {
            Instr::Goto(t)
            | Instr::Call(t)
            | Instr::PowerupConditionalJump(t)
            | Instr::LiftOffConditionalJump(t)
            | Instr::RandomConditionalJump { target: t, .. }
            | Instr::TriggerTargetRangeConditionalJump { target: t, .. }
            | Instr::TriggerTargetArcConditionalJump { target: t, .. }
            | Instr::CurrentDirectionConditionalJump { target: t, .. } => t,
            _ => continue,
        };
        assert!(usize::from(target) < INSTRS.len(), "instruction {at}");
    }
}

#[test]
fn script_0_matches_neobrood() {
    let init = entry(0, Animation::Init);
    assert_eq!(
        INSTRS[init..init + 3],
        [
            Instr::ImageUnderlay {
                image: ImageId(1),
                x: 0,
                y: 42
            },
            Instr::PlayFrame(0),
            Instr::WaitRandom { min: 1, max: 5 },
        ]
    );
    let death = entry(0, Animation::Death);
    assert_eq!(
        INSTRS[death..death + 4],
        [
            Instr::PlaySound(776),
            Instr::ImageOverlay {
                image: ImageId(3),
                x: 0,
                y: 0
            },
            Instr::Wait(1),
            Instr::End,
        ]
    );
}

#[test]
fn script_2_matches_neobrood() {
    let init = entry(2, Animation::Init);
    assert_eq!(
        INSTRS[init..init + 5],
        [
            Instr::PlayFrame(0),
            Instr::Wait(2),
            Instr::ImageOverlay {
                image: ImageId(59),
                x: 0,
                y: 0
            },
            Instr::Wait(1),
            Instr::End,
        ]
    );
}
