//! The AI scripts a trigger may run for any player (`ai_script_ids_without_player_type_gate`),
//!decoded from `aiscript.bin` or, for the ids it lacks, `bwscript.bin`. Every
//! other script runs only for a computer player.

/// One AI script opcode of the subset these scripts use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AiOp {
    /// 0x24 `stop`: the script ends.
    Stop,
    /// 0x29 `enter_bunker`: the owner's units in the script's area enter their nearest bunker.
    EnterBunker,
    /// 0x55 `enter_transport`: the owner's units in the area enter their nearest transport.
    EnterTransport,
    /// 0x56 `exit_transport`: the owner's transports in the area unload.
    ExitTransport,
    /// 0x57 `sharedvision_on`: the owner receives this player's vision.
    SharedVisionOn(u8),
    /// 0x58 `sharedvision_off`: the owner stops receiving it.
    SharedVisionOff(u8),
    /// 0x67 `disruption_web`: an idle Corsair of the owner with the energy webs the area's
    /// centre.
    DisruptionWeb,
}

/// A script: its four-character id as the game's little-endian `u32`, the file it comes
/// from, and its opcodes up to its `stop`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AiScript {
    pub id: u32,
    /// From `bwscript.bin` (the script's flag bit 0).
    pub bwscript: bool,
    /// The byte offset of its first opcode in its file.
    pub pos: u32,
    pub ops: &'static [AiOp],
}

/// The script a trigger running `id` starts for a human player, if any.
pub fn human_script(id: u32) -> Option<&'static AiScript> {
    crate::generated::aiscript::HUMAN_SCRIPTS
        .iter()
        .find(|s| s.id == id)
}
