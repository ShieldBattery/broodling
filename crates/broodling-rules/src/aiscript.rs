//! The AI script files (`computer-ai.md` 3): `aiscript.bin` and `bwscript.bin` as the game loads
//! them, and the lookup `start_ai_script_by_id` makes.

use crate::generated::aiscript::{AISCRIPT, AISCRIPT_DIRECTORY, BWSCRIPT, BWSCRIPT_DIRECTORY};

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

/// The bytes of one file: `bwscript.bin` when `bw`.
pub fn bytes(bw: bool) -> &'static [u8] {
    if bw { BWSCRIPT } else { AISCRIPT }
}

/// The size the game bounds-checks positions against: the file is loaded into a buffer of `(len +
/// 0x6000) & !3` bytes (`initialize_ai_scripts`). No stock script reads bytes past the file.
pub fn checked_size(bw: bool) -> u32 {
    (bytes(bw).len() as u32 + 0x6000) & !3
}
