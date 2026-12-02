//! The AI script files, `scripts/aiscript.bin` and `scripts/bwscript.bin`, embedded whole: a
//! script's position is a byte offset into its file, and the game keeps it in synced state
//! (`computer-ai.md` 3), so the interpreter runs the bytes themselves. Each file's directory
//! (16-byte entries in `aiscript.bin`, 8-byte ones in `bwscript.bin`: id, pos, ...) is decoded
//! into a table, in file order, ending where `start_ai_script_by_id` stops: at an
//! id of 0 or the file's end.

use std::fmt::Write as _;

use crate::schema;

fn u32_at(b: &[u8], at: usize, file: &str) -> Result<u32, String> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or_else(|| format!("{file}: read past the end at {at}"))
}

/// Every `(id, pos)` of a directory of `stride`-byte entries starting at the offset in the
/// file's first word.
fn directory(b: &[u8], stride: usize, file: &str) -> Result<Vec<(u32, u32)>, String> {
    let mut at = u32_at(b, 0, file)? as usize;
    let mut out = Vec::new();
    while at + stride <= b.len() {
        let id = u32_at(b, at, file)?;
        if id == 0 {
            break;
        }
        out.push((id, u32_at(b, at + 4, file)?));
        at += stride;
    }
    Ok(out)
}

/// The file as a byte string literal: printable ASCII as itself, everything else escaped.
fn literal(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 3);
    s.push_str("b\"");
    for (i, &c) in b.iter().enumerate() {
        if i > 0 && i % 96 == 0 {
            s.push_str("\\\n");
        }
        match c {
            b'"' => s.push_str("\\\""),
            b'\\' => s.push_str("\\\\"),
            // A line continuation would swallow leading spaces, so they are escaped.
            b' ' if i % 96 == 0 => s.push_str("\\x20"),
            0x20..=0x7e => s.push(c as char),
            _ => write!(s, "\\x{c:02x}").unwrap(),
        }
    }
    s.push('"');
    s
}

fn emit_file(s: &mut String, name: &str, b: &[u8], dir: &[(u32, u32)]) {
    writeln!(
        s,
        "\npub static {name}: &[u8; {}] = {};",
        b.len(),
        literal(b)
    )
    .unwrap();
    writeln!(
        s,
        "\npub static {name}_DIRECTORY: [(u32, u32); {}] = [",
        dir.len()
    )
    .unwrap();
    for (id, pos) in dir {
        let name: String = id
            .to_le_bytes()
            .iter()
            .map(|&c| if c.is_ascii_graphic() { c as char } else { '?' })
            .collect();
        writeln!(s, "    ({id:#010x}, {pos:#x}), // {name}").unwrap();
    }
    s.push_str("];\n");
}

/// The generated module, and a one-line summary.
pub fn generate(aiscript: &[u8], bwscript: &[u8]) -> Result<(String, String), String> {
    let mut s = schema::header(
        "scripts/aiscript.bin and scripts/bwscript.bin",
        "// Both AI script files whole, and each file's directory of (id, pos) in file order.\n",
    );
    let ai_dir = directory(aiscript, 16, "aiscript.bin")?;
    let bw_dir = directory(bwscript, 8, "bwscript.bin")?;
    emit_file(&mut s, "AISCRIPT", aiscript, &ai_dir);
    emit_file(&mut s, "BWSCRIPT", bwscript, &bw_dir);
    let summary = format!(
        "aiscript: {} bytes, {} scripts; bwscript: {} bytes, {} scripts",
        aiscript.len(),
        ai_dir.len(),
        bwscript.len(),
        bw_dir.len()
    );
    Ok((s, summary))
}
