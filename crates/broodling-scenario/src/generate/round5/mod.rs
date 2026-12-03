//! Round 5 of the generated scenarios (`docs/scenarios.md` 4.3), seeds 3001 to 3920: the
//! computer side, which rounds 3 and 4 reach only in short games with one computer.
//!
//! - **Melee** (3001 to 3240, `melee`): melee games with computers on bundled maps, long.
//! - **Relations** (3241 to 3400, `bases`): two to four computers with towns and alliances
//!   between them, some changing mid-game.
//! - **Towns** (3401 to 3560, `bases`): a campaign town script at a location, with units of both
//!   sides around.
//! - **Give** (3561 to 3680, `stations`): units given to a computer mid-game, or from one.
//! - **Pressure** (3681 to 3880, `stations`): a computer's units of every race under a human's
//!   attack and spells.
//! - **Passive** (3881 to 3920, `stations`): neutral and rescuable players' units walked up to and
//!   attacked.
//!
//! Each scenario's `# Frames:` line gives the frames the pilot dumps: every 500 and the last for
//! melee, every 10 to 100 and then sparser for the others.

mod bases;
mod melee;
mod stations;

use broodling_rules::aiscript;
use broodling_rules::generated::aiscript::AISCRIPT_DIRECTORY;
use std::fmt::Write as _;

/// The first round 5 seed, and how many there are.
pub const FIRST: u64 = 3001;
const COUNT: u64 = 920;

/// A round 5 seed's kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Round5 {
    Melee,
    Relations,
    Towns,
    Give,
    Pressure,
    Passive,
}

impl Round5 {
    /// The kind's name, as the scenario's `# Kind:` line and the pilot's results give it.
    pub fn name(self) -> &'static str {
        match self {
            Round5::Melee => "melee",
            Round5::Relations => "relations",
            Round5::Towns => "towns",
            Round5::Give => "give",
            Round5::Pressure => "pressure",
            Round5::Passive => "passive",
        }
    }
}

/// A seed's round 5 kind: 240 melee, 160 relations, 160 towns, 120 give, 200 pressure and 40
/// passive. None outside 3001 to 3920.
pub fn round5(seed: u64) -> Option<Round5> {
    let i = seed.checked_sub(FIRST).filter(|&i| i < COUNT)?;
    Some(match i {
        0..240 => Round5::Melee,
        240..400 => Round5::Relations,
        400..560 => Round5::Towns,
        560..680 => Round5::Give,
        680..880 => Round5::Pressure,
        _ => Round5::Passive,
    })
}

/// The scenario text for a round 5 seed.
pub(super) fn scenario(seed: u64, kind: Round5) -> String {
    match kind {
        Round5::Melee => melee::scenario(seed),
        Round5::Relations | Round5::Towns => bases::scenario(seed, kind),
        Round5::Give | Round5::Pressure | Round5::Passive => stations::scenario(seed, kind),
    }
}

/// The `# Frames:` line for a game ending at `end`: every 10 frames to 100 when `dense`, then
/// every `every`, and the last frame.
fn frames(end: u32, dense: bool, every: u32) -> String {
    let mut list: Vec<u32> = Vec::new();
    if dense {
        list.extend((1..=10).map(|k| k * 10).filter(|&f| f < end - 1));
    }
    let mut f = every;
    while f < end - 1 {
        if list.last().is_none_or(|&l| f > l) {
            list.push(f);
        }
        f += every;
    }
    list.push(end - 1);
    let text: Vec<String> = list.iter().map(u32::to_string).collect();
    format!("# Frames: {}\n", text.join(","))
}

/// The first lines: where the scenario came from, its kind and frames, map, seed and end.
fn header(out: &mut String, seed: u64, source: &str, kind: Round5, map: &str, end: u32) {
    let _ = writeln!(
        out,
        "# Generated: seed {seed} (crates/broodling-scenario/src/generate/round5/{source})."
    );
    let _ = writeln!(out, "# Kind: {}", kind.name());
    let _ = writeln!(out, "map {map}");
    let _ = writeln!(out, "seed {}", seed & 0xffff_ffff);
    let _ = writeln!(out, "end {end}");
}

/// A race's melee script for a computer of the expansion (Terran, Zerg, Protoss Expansion
/// Custom Level), by race index (0 Zerg, 1 Terran, 2 Protoss).
fn melee_script(race: usize) -> u32 {
    u32::from_le_bytes(*[b"ZMCx", b"TMCx", b"PMCx"][race])
}

/// The campaign town scripts, in `aiscript.bin`'s directory order: every id listed before the
/// melee ones that starts somewhere, the Brood War campaign's (whose code is in `bwscript.bin`)
/// among them. The first letter is the race (T, Z or P).
fn campaign_scripts() -> Vec<u32> {
    let melee = u32::from_le_bytes(*b"TMCu");
    let mut ids: Vec<u32> = Vec::new();
    for &(id, _) in AISCRIPT_DIRECTORY.iter() {
        if id == melee {
            break;
        }
        if aiscript::find(id).is_some() && !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

/// A campaign script's race index, from its first letter.
fn script_race(id: u32) -> usize {
    match id.to_le_bytes()[0] {
        b'Z' => 0,
        b'T' => 1,
        _ => 2,
    }
}

#[cfg(test)]
mod tests;
