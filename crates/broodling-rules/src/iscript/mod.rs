//! Decoded iscript: instructions and the animation entry points of each script.

mod instr;
#[cfg(test)]
mod tests;

pub use instr::Instr;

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
    /// Indexed by [`Animation`]; `None` where the script has no such animation.
    pub anims: [Option<u16>; ANIMATION_SLOTS],
}

/// Builds a [`Script`] from its `(animation, instruction index)` entry points.
#[must_use]
pub const fn script(id: u16, entries: &[(Animation, u16)]) -> Script {
    let mut anims = [None; ANIMATION_SLOTS];
    let mut i = 0;
    while i < entries.len() {
        anims[entries[i].0 as usize] = Some(entries[i].1);
        i += 1;
    }
    Script { id, anims }
}
