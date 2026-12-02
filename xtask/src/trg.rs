//! The victory trigger files under `triggers/`, baked as their records' non-empty conditions and
//! actions (`broodling_rules::trg`).

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use crate::schema;

const RECORD: usize = 2400;

fn u16_at(r: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([r[at], r[at + 1]])
}

fn u32_at(r: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([r[at], r[at + 1], r[at + 2], r[at + 3]])
}

fn record(s: &mut String, r: &[u8]) {
    s.push_str("        TrgRecord {\n            conditions: &[\n");
    for i in 0..16 {
        let b = i * 20;
        if r[b..b + 20].iter().all(|&x| x == 0) {
            continue;
        }
        let _ = writeln!(
            s,
            "                TrgCondition {{ index: {i}, location: {}, player: {}, amount: {}, \
             unit_id: {:#x}, comparison: {}, condition: {}, kind: {}, flags: {:#x}, mask: {:#x} }},",
            u32_at(r, b),
            u32_at(r, b + 4),
            u32_at(r, b + 8),
            u16_at(r, b + 12),
            r[b + 14],
            r[b + 15],
            r[b + 16],
            r[b + 17],
            u16_at(r, b + 18)
        );
    }
    s.push_str("            ],\n            actions: &[\n");
    for i in 0..64 {
        let b = 320 + i * 32;
        if r[b..b + 32].iter().all(|&x| x == 0) {
            continue;
        }
        let _ = writeln!(
            s,
            "                TrgAction {{ index: {i}, location: {}, string: {}, sound: {}, time: {}, \
             player: {}, param: {}, unit_id: {:#x}, action: {}, modifier: {}, flags: {:#x}, \
             padding: {}, mask: {:#x} }},",
            u32_at(r, b),
            u32_at(r, b + 4),
            u32_at(r, b + 8),
            u32_at(r, b + 12),
            u32_at(r, b + 16),
            u32_at(r, b + 20),
            u16_at(r, b + 24),
            r[b + 26],
            r[b + 27],
            r[b + 28],
            r[b + 29],
            u16_at(r, b + 30)
        );
    }
    let players: Vec<String> = r[2372..2399].iter().map(|p| p.to_string()).collect();
    let _ = writeln!(
        s,
        "            ],\n            flags: {:#x},\n            players: [{}],\n            \
         current_action: {},\n        }},",
        u32_at(r, 2368),
        players.join(", "),
        r[2399]
    );
}

/// Builds `trg.rs` from every `*.trg` under `triggers/`; returns the source and a summary.
pub fn generate(assets: &Path) -> Result<(String, String), String> {
    let dir = assets.join("triggers");
    let mut names: Vec<_> = fs::read_dir(&dir)
        .map_err(|e| format!("reading {}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().to_lowercase())
        .filter(|n| n.ends_with(".trg"))
        .collect();
    names.sort();
    if names.is_empty() {
        return Err(format!("no .trg files in {}", dir.display()));
    }
    let mut s = schema::header(
        "`triggers/*.trg`",
        "// The victory trigger files, each record's non-empty conditions and actions with their\n\
         // slots. See `docs/spec/game-start.md` 2.1.\n",
    );
    s.push_str("\nuse crate::trg::{TrgAction, TrgCondition, TrgFile, TrgRecord};\n\n");
    s.push_str("pub static FILES: &[TrgFile] = &[\n");
    let mut records = 0;
    for name in &names {
        let b = fs::read(dir.join(name)).map_err(|e| format!("reading {name}: {e}"))?;
        if b.is_empty() || b.len() % RECORD != 0 {
            return Err(format!("{name}: {} bytes is not whole records", b.len()));
        }
        let _ = writeln!(
            s,
            "    TrgFile {{\n        name: {name:?},\n        records: &["
        );
        for r in b.chunks(RECORD) {
            record(&mut s, r);
            records += 1;
        }
        s.push_str("        ],\n    },\n");
    }
    s.push_str("];\n");
    Ok((s, format!("trg: {} files, {records} records", names.len())))
}
