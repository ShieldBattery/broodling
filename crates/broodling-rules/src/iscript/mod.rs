//! Decoded iscript: instructions and the animation entry points of each script.

mod instr;
#[cfg(test)]
mod offset_tests;
#[cfg(test)]
mod tests;

pub use instr::Instr;

use crate::generated::iscript::{INSTR_OFFSETS, SCRIPTS, SCRIPTS_BY_HEADER};

/// An animation slot of a script, in the order the game stores them.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Animation {
    Init,
    Death,
    GndAttkInit,
    AirAttkInit,
    Unused1,
    GndAttkRpt,
    AirAttkRpt,
    CastSpell,
    GndAttkToIdle,
    AirAttkToIdle,
    Unused2,
    Walking,
    WalkingToIdle,
    SpecialState1,
    SpecialState2,
    AlmostBuilt,
    Built,
    Landing,
    LiftOff,
    IsWorking,
    WorkingToIdle,
    WarpIn,
    Unused3,
    StarEditInit,
    Disable,
    Burrow,
    UnBurrow,
    Enable,
}

/// How many animation slots a script can have.
pub const ANIMATION_SLOTS: usize = 28;

/// One iscript id and the first instruction of each of its animations.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Script {
    pub id: u16,
    /// Byte offset of this script's header in `scripts/iscript.bin`.
    pub header: u16,
    /// Indexed by [`Animation`]; `None` where the script has no such animation.
    pub anims: [Option<u16>; ANIMATION_SLOTS],
    /// Bit per [`Animation`] whose header entry is 0: started, it runs from `ZERO_ENTRY`.
    pub zeros: u32,
}

/// Builds a [`Script`] from its `(animation, instruction index)` entry points.
#[must_use]
pub const fn script(id: u16, header: u16, entries: &[(Animation, u16)]) -> Script {
    let mut anims = [None; ANIMATION_SLOTS];
    let mut i = 0;
    while i < entries.len() {
        anims[entries[i].0 as usize] = Some(entries[i].1);
        i += 1;
    }
    Script {
        id,
        header,
        anims,
        zeros: 0,
    }
}

/// A [`Script`] with entries of 0 in the slots of `zeros`.
#[must_use]
pub const fn script_with_zeros(
    id: u16,
    header: u16,
    zeros: u32,
    entries: &[(Animation, u16)],
) -> Script {
    let mut s = script(id, header, entries);
    s.zeros = zeros;
    s
}

/// An index into `SCRIPTS`.
pub type ScriptIndexType = u16;

/// The index into `INSTRS` of the instruction at byte `offset` of `scripts/iscript.bin`.
///
/// `None` when no decoded instruction starts there. The game's state addresses scripts by this
/// byte offset.
#[must_use]
pub fn instr_index_at_offset(offset: u16) -> Option<u32> {
    // The generator emits instructions in file order, so the offsets are increasing.
    INSTR_OFFSETS
        .binary_search(&offset)
        .ok()
        .and_then(|i| u32::try_from(i).ok())
}

/// The index into `SCRIPTS` of the script whose header sits at byte `offset` of
/// `scripts/iscript.bin`, if any.
#[must_use]
pub fn script_by_header_offset(offset: u16) -> Option<ScriptIndexType> {
    SCRIPTS_BY_HEADER
        .binary_search_by_key(&offset, |&i| SCRIPTS[usize::from(i)].header)
        .ok()
        .map(|at| SCRIPTS_BY_HEADER[at])
}
