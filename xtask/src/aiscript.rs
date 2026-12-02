//! The AI scripts any player may run from a trigger, decoded from `scripts/aiscript.bin` and
//! `scripts/bwscript.bin` the way `start_ai_script_by_id` finds them: the first
//! `aiscript.bin` directory entry (16 bytes: id, pos, ...) with the id and a non-zero pos, else
//! the `bwscript.bin` one (8 bytes: id, pos).

use std::fmt::Write as _;

use crate::schema;

/// `ai_script_ids_without_player_type_gate`, in the table's order.
fn whitelist() -> Vec<[u8; 4]> {
    let mut ids = vec![*b"EnBk", *b"EnTr", *b"ExTr", *b"DWHe", *b"PB3F"];
    for n in b'0'..=b'7' {
        ids.push([b'+', b'V', b'i', n]);
    }
    for n in b'0'..=b'7' {
        ids.push([b'-', b'V', b'i', n]);
    }
    ids
}

fn u32_at(b: &[u8], at: usize, file: &str) -> Result<u32, String> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or_else(|| format!("{file}: read past the end at {at}"))
}

/// The pos of `id` in a directory of `stride`-byte entries starting at the offset in the file's
/// first word, ending at an id of 0 or the file's end.
fn find(b: &[u8], stride: usize, id: [u8; 4], file: &str) -> Result<Option<u32>, String> {
    let mut at = u32_at(b, 0, file)? as usize;
    while at + stride <= b.len() {
        let entry = &b[at..at + 4];
        if entry == [0; 4] {
            break;
        }
        let pos = u32_at(b, at + 4, file)?;
        if entry == id && pos != 0 {
            return Ok(Some(pos));
        }
        at += stride;
    }
    Ok(None)
}

/// The script's opcodes from `pos` through its `stop`.
fn decode(b: &[u8], pos: u32, file: &str) -> Result<Vec<String>, String> {
    let mut ops = Vec::new();
    let mut at = pos as usize;
    loop {
        let op = *b
            .get(at)
            .ok_or_else(|| format!("{file}: script runs past the end"))?;
        at += 1;
        let mut arg = || {
            let v = b.get(at).copied();
            at += 1;
            v.ok_or_else(|| format!("{file}: argument past the end"))
        };
        let text = match op {
            0x24 => "Stop".to_string(),
            0x29 => "EnterBunker".to_string(),
            0x55 => "EnterTransport".to_string(),
            0x56 => "ExitTransport".to_string(),
            0x57 => format!("SharedVisionOn({})", arg()?),
            0x58 => format!("SharedVisionOff({})", arg()?),
            0x67 => "DisruptionWeb".to_string(),
            other => {
                return Err(format!(
                    "{file}: opcode {other:#x} at {} not decoded",
                    at - 1
                ));
            }
        };
        let stop = op == 0x24;
        ops.push(text);
        if stop {
            return Ok(ops);
        }
    }
}

/// The generated module, and a one-line summary.
pub fn generate(aiscript: &[u8], bwscript: &[u8]) -> Result<(String, String), String> {
    let mut s = schema::header(
        "scripts/aiscript.bin and scripts/bwscript.bin",
        "// The scripts any player may run from a trigger, each with its opcodes up to its stop.\n",
    );
    s.push_str("\nuse crate::aiscript::{AiOp::*, AiScript};\n\n");
    let ids = whitelist();
    writeln!(s, "pub static HUMAN_SCRIPTS: [AiScript; {}] = [", ids.len()).unwrap();
    let mut from_bw = 0;
    for id in &ids {
        let name = String::from_utf8_lossy(id);
        let (pos, bw) = match find(aiscript, 16, *id, "aiscript.bin")? {
            Some(pos) => (pos, false),
            None => {
                let pos = find(bwscript, 8, *id, "bwscript.bin")?
                    .ok_or_else(|| format!("script {name} is in neither file"))?;
                from_bw += 1;
                (pos, true)
            }
        };
        let file = if bw { bwscript } else { aiscript };
        let ops = decode(file, pos, if bw { "bwscript.bin" } else { "aiscript.bin" })?;
        writeln!(
            s,
            "    // {name}\n    AiScript {{ id: {:#010x}, bwscript: {bw}, pos: {pos:#x}, ops: &[{}] }},",
            u32::from_le_bytes(*id),
            ops.join(", ")
        )
        .unwrap();
    }
    s.push_str("];\n");
    let summary = format!(
        "aiscript: {} scripts any player may run, {from_bw} from bwscript.bin",
        ids.len()
    );
    Ok((s, summary))
}
