//! Player and game-wide state outside the object pools: selections, hotkey groups and history
//! stamps, resources, supply and unit counters, and the trigger step's timers.
//!
//! Offsets into the game struct are the 64-bit build's as the specs give them (the struct holds
//! no pointers, so the 32-bit dumps share them). Each is validated against the Pole Star
//! captures, which is noted per field:
//! - minerals (+0x00) read 0 for the Terran after the SCV it trains and 50 elsewhere;
//!   cumulative minerals (+0x90) 50 everywhere; gas (+0x30, +0x60) 0;
//! - hotkey groups (+0xd70) hold exactly the tags the replay's Select commands name, in the
//!   history group its stamp picks;
//! - supply (+0x3054..) gives 10 used and 20 provided for the Terran (five SCVs, one Command
//!   Center) and 8 and 18 for the Protoss;
//! - the unit counters (+0x3234 all, +0x5cf4 completed) count the starting units by type;
//! - elapsed seconds (+0xe608) is the one game byte the trigger step changes, every 16 frames.

use super::Pools;
use crate::error::DumpError;

/// Game struct offsets.
mod at {
    pub const MINERALS: u32 = 0x00;
    pub const GAS: u32 = 0x30;
    pub const CUMULATIVE_GAS: u32 = 0x60;
    pub const CUMULATIVE_MINERALS: u32 = 0x90;
    pub const HOTKEYS: u32 = 0xd70;
    /// Supply provided, used and max per race, `[race][kind][player]` with 12 `u32` each.
    pub const SUPPLY: u32 = 0x3054;
    pub const ALL_BY_TYPE: u32 = 0x3234;
    pub const COMPLETED_BY_TYPE: u32 = 0x5cf4;
    pub const ELAPSED_SECONDS: u32 = 0xe608;
    pub const RESULTS: u32 = 0xe610;
}

/// Unit types the counters cover.
pub const UNIT_TYPES: usize = 228;

/// The decoded globals.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Globals {
    /// Per player 0..7, unit slots in selection order.
    pub selections: Vec<Vec<usize>>,
    /// 8 players x 18 groups x 12 tags, flat as the game stores them.
    pub hotkeys: Vec<[u32; 12]>,
    /// `selection_hotkey_last_used_frames`, 8 per player.
    pub stamps: Vec<[u16; 8]>,
    pub minerals: [u32; 12],
    pub gas: [u32; 12],
    pub cumulative_minerals: [u32; 12],
    pub cumulative_gas: [u32; 12],
    /// `[race][provided, used, max][player]`.
    pub supply: [[[u32; 12]; 3]; 3],
    /// Units of each type, `[type][player]`, all and completed.
    pub all_by_type: Vec<[u32; 12]>,
    pub completed_by_type: Vec<[u32; 12]>,
    pub elapsed_seconds: u32,
    /// Players 0..7.
    pub results: [u8; 8],
    pub trigger_execution_timer: u16,
    pub elapsed_tick_timer: u16,
    pub leaderboard_timer: u16,
}

fn words<const N: usize>(b: &[u8]) -> [u32; N] {
    core::array::from_fn(|i| {
        u32::from_le_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]])
    })
}

pub(super) fn read(p: &Pools<'_>) -> Result<Globals, DumpError> {
    let d = p.dump;
    let game = |off: u32, len: u32| d.read_named("game", off, len);
    let row12 = |off: u32| game(off, 48).map(|b| words::<12>(&b));
    let sel = d.bytes(d.only("selections")?)?;
    let mut selections = Vec::new();
    for player in 0..8 {
        let mut units = Vec::new();
        for i in 0..12 {
            let o = (player * 12 + i) * 4;
            let ptr = u32::from_le_bytes([sel[o], sel[o + 1], sel[o + 2], sel[o + 3]]);
            if let Some(s) = p.units.slot_of(ptr, "selection")? {
                units.push(s);
            }
        }
        selections.push(units);
    }
    let hot = game(at::HOTKEYS, 8 * 18 * 48)?;
    let hotkeys = hot.chunks(48).map(words::<12>).collect();
    let st = d.bytes(d.only("selection_hotkey_last_used_frames")?)?;
    let stamps = st
        .chunks(16)
        .map(|c| core::array::from_fn(|i| u16::from_le_bytes([c[i * 2], c[i * 2 + 1]])))
        .collect();
    let mut supply = [[[0; 12]; 3]; 3];
    for (r, race) in supply.iter_mut().enumerate() {
        for (k, kind) in race.iter_mut().enumerate() {
            *kind = row12(at::SUPPLY + ((r * 3 + k) * 48) as u32)?;
        }
    }
    let table = |off: u32| -> Result<Vec<[u32; 12]>, DumpError> {
        let b = game(off, (UNIT_TYPES * 48) as u32)?;
        Ok(b.chunks(48).map(words::<12>).collect())
    };
    let u16_of = |name: &str| -> Result<u16, DumpError> { d.u16_at(d.only(name)?, 0) };
    let results = game(at::RESULTS, 8)?;
    Ok(Globals {
        selections,
        hotkeys,
        stamps,
        minerals: row12(at::MINERALS)?,
        gas: row12(at::GAS)?,
        cumulative_minerals: row12(at::CUMULATIVE_MINERALS)?,
        cumulative_gas: row12(at::CUMULATIVE_GAS)?,
        supply,
        all_by_type: table(at::ALL_BY_TYPE)?,
        completed_by_type: table(at::COMPLETED_BY_TYPE)?,
        elapsed_seconds: words::<1>(&game(at::ELAPSED_SECONDS, 4)?)[0],
        results: core::array::from_fn(|i| results[i]),
        trigger_execution_timer: u16_of("trigger_execution_timer")?,
        elapsed_tick_timer: u16_of("trigger_elapsed_time_tick_timer")?,
        leaderboard_timer: u16_of("leaderboard_refresh_timer")?,
    })
}
