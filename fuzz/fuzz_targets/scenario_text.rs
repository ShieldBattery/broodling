#![no_main]
//! The scenario description parser on arbitrary text, and for a description that parses, the
//! replay it builds on a small fixed map (which starts the engine to name its units). Allowed:
//! a parse or build error. Not allowed: a panic or a hang.

use broodling_scenario::scenario::Scenario;
use libfuzzer_sys::fuzz_target;

/// A 16 by 16 map of tile 0: enough sections for the tool and the loader.
fn base_chk() -> Vec<u8> {
    let mut chk = Vec::new();
    let mut section = |tag: &[u8; 4], data: &[u8]| {
        chk.extend_from_slice(tag);
        chk.extend_from_slice(&(data.len() as u32).to_le_bytes());
        chk.extend_from_slice(data);
    };
    section(b"VER ", &205u16.to_le_bytes());
    section(b"DIM ", &[16, 0, 16, 0]);
    section(b"ERA ", &[0, 0]);
    section(b"MTXM", &[0; 16 * 16 * 2]);
    section(b"VCOD", &[0; 1040]);
    section(b"THG2", &[]);
    section(b"UNIT", &[]);
    chk
}

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let Ok(s) = Scenario::parse(&text) else {
        return;
    };
    // A huge `end` or count is the tool's caller's business, but building must stay bounded.
    if s.units.len() > 64 || s.commands.len() > 256 || s.triggers.len() > 64 {
        return;
    }
    let _ = broodling_scenario::build(&s, &base_chk());
});
