//! The AI script files (`computer-ai.md` 3): `aiscript.bin` and `bwscript.bin` decoded into
//! instructions, and the lookup `start_ai_script_by_id` makes.
//!
//! A script's position is a byte offset into its file, as the game keeps it. Each file is a
//! [`Program`]: the instructions reachable from its entry points, ordered by offset, beside
//! their offsets, so a position maps to an instruction by search and an instruction back to its
//! position by index. The generator checked that the decode is closed and lossless
//! (`generated::aiscript`'s header).

mod instr;
#[cfg(test)]
mod tests;

pub use instr::{Instr, OPCODE_NAMES};

use crate::generated::aiscript::{
    AISCRIPT_DIRECTORY, AISCRIPT_INSTRS, AISCRIPT_OFFSETS, BWSCRIPT_DIRECTORY, BWSCRIPT_INSTRS,
    BWSCRIPT_OFFSETS,
};

/// `ai_script_ids_without_player_type_gate`: the scripts a trigger may run for a
/// player of any type. Every other script needs a computer player (or a neutral one for
/// `Rscu`).
pub const UNGATED: [[u8; 4]; 21] = [
    *b"EnBk", *b"EnTr", *b"ExTr", *b"DWHe", *b"PB3F", *b"+Vi0", *b"+Vi1", *b"+Vi2", *b"+Vi3",
    *b"+Vi4", *b"+Vi5", *b"+Vi6", *b"+Vi7", *b"-Vi0", *b"-Vi1", *b"-Vi2", *b"-Vi3", *b"-Vi4",
    *b"-Vi5", *b"-Vi6", *b"-Vi7",
];

/// A script id as the game's little-endian `u32`.
pub const fn script_id(name: [u8; 4]) -> u32 {
    u32::from_le_bytes(name)
}

/// Where a script starts: the first `aiscript.bin` entry with the id and a non-zero pos, else
/// the first such `bwscript.bin` entry. Returns `(bwscript, pos)`.
pub fn find(id: u32) -> Option<(bool, u32)> {
    let hit = |dir: &[(u32, u32)]| dir.iter().find(|&&(i, p)| i == id && p != 0).map(|e| e.1);
    hit(&AISCRIPT_DIRECTORY)
        .map(|p| (false, p))
        .or_else(|| hit(&BWSCRIPT_DIRECTORY).map(|p| (true, p)))
}

/// One file's decoded instructions and each one's byte offset, increasing.
#[derive(Debug)]
pub struct Program {
    instrs: &'static [Instr],
    offsets: &'static [u16],
}

static AI: Program = Program {
    instrs: &AISCRIPT_INSTRS,
    offsets: &AISCRIPT_OFFSETS,
};

static BW: Program = Program {
    instrs: &BWSCRIPT_INSTRS,
    offsets: &BWSCRIPT_OFFSETS,
};

/// The program of one file: `bwscript.bin` when `bw`.
pub fn program(bw: bool) -> &'static Program {
    if bw { &BW } else { &AI }
}

impl Program {
    /// The index of the instruction at byte offset `pos`, or `None` where no decoded
    /// instruction starts.
    #[must_use]
    pub fn index_at(&self, pos: u32) -> Option<u16> {
        let pos = u16::try_from(pos).ok()?;
        let i = self.offsets.binary_search(&pos).ok()?;
        u16::try_from(i).ok()
    }

    /// The instruction at an index, or `None` past the last.
    #[must_use]
    pub fn instr(&self, i: u16) -> Option<Instr> {
        self.instrs.get(usize::from(i)).copied()
    }

    /// The byte offset of the instruction at an index, or `None` past the last.
    #[must_use]
    pub fn offset(&self, i: u16) -> Option<u16> {
        self.offsets.get(usize::from(i)).copied()
    }

    /// How many instructions the program holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.instrs.len()
    }

    /// Whether the program holds no instruction.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.instrs.is_empty()
    }
}
