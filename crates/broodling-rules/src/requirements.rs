//! The game's requirement programs: types only. The baked streams are in
//! `generated::requirements`; `docs/spec/production.md` 1.2 gives what each op does.
//!
//! A program is a run of [`Op`]s ending in [`Op::End`]. Each stream is one contiguous op array
//! plus an index from id to the id's first op, so the upgrade stream's level jumps can land on
//! another record's ops.

use crate::ids::{TechId, UnitId};

/// One op of a requirement program, in the order and with the meaning of the game's op words.
///
/// Count ops add to the group's sum, test ops add 1 or end the check; which is which differs
/// between the unit and generic interpreters and is in the spec's table.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// A plain unit id: count the player's completed units of that type.
    Has(UnitId),
    /// 0xFF01: joins the previous and next op into one group.
    Or,
    /// 0xFF02: the unit asking is of this type.
    CurrentUnitIs(UnitId),
    /// 0xFF03: count all units of this type plus the completed ones.
    HasAny(UnitId),
    /// 0xFF04: the unit has this add-on.
    HasAddon(UnitId),
    /// 0xFF05: landed (units interpreter).
    Landed,
    /// 0xFF06: lifted (generic interpreter only).
    Lifted,
    /// 0xFF07: idle.
    Idle,
    /// 0xFF08: not constructing.
    NotConstructing,
    /// 0xFF09: not researching.
    NotResearching,
    /// 0xFF0A: not upgrading.
    NotUpgrading,
    /// 0xFF0B: not an SCV constructing.
    NotScvConstructing,
    /// 0xFF0C: no add-on.
    NoAddon,
    /// 0xFF0D: no unit-specific link (generic interpreter).
    NoUnitLink,
    /// 0xFF0E: hangar space.
    HangarSpace,
    /// 0xFF0F: the checked tech is researched (generic interpreter).
    CheckedTechResearched,
    /// 0xFF10: no nuke.
    NoNuke,
    /// 0xFF11: not burrowed.
    NotBurrowed,
    /// 0xFF12: not landed (generic interpreter).
    NotLanded,
    /// 0xFF13: landed (generic interpreter).
    LandedGeneric,
    /// 0xFF14: eligible right-click action.
    RightClickEligible,
    /// 0xFF15: can attack.
    CanAttack,
    /// 0xFF16: worker.
    Worker,
    /// 0xFF17: flying building type.
    FlyingBuildingType,
    /// 0xFF18: can transport.
    CanTransport,
    /// 0xFF19: single entity.
    SingleEntity,
    /// 0xFF1A: subunit type.
    SubunitType,
    /// 0xFF1B: has spider mines.
    HasSpiderMines,
    /// 0xFF1C: hero.
    Hero,
    /// 0xFF1D: has a right-click action.
    HasRightClick,
    /// 0xFF1E: allow hallucination.
    AllowHallucination,
    /// 0xFF1F: the upgrade level jump. At level 1 execution seeks to `level1`, at level 2 to
    /// `level2`, at any other level to this op itself; in every case it adds 1 and continues
    /// with the op after the marker. Both fields index the stream's op array and name a
    /// [`Op::SectionLevel1`] / [`Op::SectionLevel2`] marker.
    UpgradeLevelJump {
        /// Index of the 0xFF20 marker.
        level1: u16,
        /// Index of the 0xFF21 marker.
        level2: u16,
    },
    /// 0xFF20: starts the level 1 to 2 section; never executed, only jumped to.
    SectionLevel1,
    /// 0xFF21: starts the level 2 to 3 section; never executed, only jumped to.
    SectionLevel2,
    /// 0xFF22: always fails with error 0x15 and result -1.
    AlwaysFail,
    /// 0xFF23: always fails with error 0x17 and result 0.
    Never,
    /// 0xFF24: Brood War is enabled.
    BroodWar,
    /// 0xFF25: this tech is researched (units interpreter).
    TechResearched(TechId),
    /// 0xFF26: burrowed.
    Burrowed,
    /// 0xFFFF: the end of the record.
    End,
}

/// One requirement stream: all ops contiguously, and where each id's program starts.
#[derive(Copy, Clone, Debug)]
pub struct Programs {
    ops: &'static [Op],
    starts: &'static [Option<u16>],
}

impl Programs {
    /// Builds the stream from its op array and per-id first-op indices.
    #[must_use]
    pub const fn new(ops: &'static [Op], starts: &'static [Option<u16>]) -> Self {
        Self { ops, starts }
    }

    /// Every op of the stream. Level jump targets index this array.
    #[must_use]
    pub const fn ops(&self) -> &'static [Op] {
        self.ops
    }

    /// The id's first op in [`Programs::ops`]. `None` means the game has no record for the id
    /// and refuses it. `Some` with an op of [`Op::End`] is a record with no ops: it passes.
    /// Ids past the game's table also have no record.
    #[must_use]
    pub fn start(&self, id: usize) -> Option<usize> {
        self.starts.get(id).copied().flatten().map(usize::from)
    }

    /// The id's own ops up to and including its [`Op::End`], without following any jump.
    #[must_use]
    pub fn program(&self, id: usize) -> Option<&'static [Op]> {
        let tail = self.ops.get(self.start(id)?..)?;
        let end = tail.iter().position(|op| *op == Op::End)?;
        Some(&tail[..=end])
    }

    /// The number of ids the game's table covers.
    #[must_use]
    pub const fn entries(&self) -> usize {
        self.starts.len()
    }
}

#[cfg(test)]
mod tests;
