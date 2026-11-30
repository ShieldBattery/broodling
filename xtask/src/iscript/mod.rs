//! `iscript.bin` decoded into a global instruction array plus per-script entry points.
//!
//! The file starts with a `u16` pointing at the id table: `(id: u16, offset: u16)` pairs ending
//! with `(0xFFFF, 0)`. Each offset points at a script header: the magic `SCPE`, a type byte and
//! three padding bytes, then one `u16` byte offset per animation (0 for none). Instructions are
//! decoded by reachability from those entry points, following jumps and calls, each byte offset
//! at most once.

mod ops;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use ops::{Decoded, Flow, Val};

const MAGIC: &[u8; 4] = b"SCPE";

/// The animation slots, in file order; mirrors the hand-written `Animation` enum.
const ANIMATIONS: [&str; 28] = [
    "Init",
    "Death",
    "GndAttkInit",
    "AirAttkInit",
    "Unused1",
    "GndAttkRpt",
    "AirAttkRpt",
    "CastSpell",
    "GndAttkToIdle",
    "AirAttkToIdle",
    "Unused2",
    "Walking",
    "WalkingToIdle",
    "SpecialState1",
    "SpecialState2",
    "AlmostBuilt",
    "Built",
    "Landing",
    "LiftOff",
    "IsWorking",
    "WorkingToIdle",
    "WarpIn",
    "Unused3",
    "StarEditInit",
    "Disable",
    "Burrow",
    "UnBurrow",
    "Enable",
];

/// Number of animation offsets a script header holds for each type byte.
fn animation_count(kind: u8) -> Result<usize, String> {
    match kind {
        0 | 1 => Ok(2),
        2 => Ok(4),
        12 | 13 => Ok(14),
        14 | 15 => Ok(16),
        20 | 21 => Ok(22),
        23 => Ok(24),
        24 => Ok(26),
        26..=29 => Ok(28),
        _ => Err(format!("iscript.bin: unknown script type {kind}")),
    }
}

struct Script {
    id: u16,
    /// Byte offset of the script's `SCPE` header.
    header: u16,
    /// Byte offset of each animation's first instruction.
    anims: Vec<Option<u16>>,
}

fn u16_at(bytes: &[u8], at: usize) -> Result<u16, String> {
    bytes
        .get(at..at + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .ok_or_else(|| {
            format!(
                "iscript.bin: read at {at} is past the end ({})",
                bytes.len()
            )
        })
}

fn read_scripts(bytes: &[u8]) -> Result<Vec<Script>, String> {
    let mut at = usize::from(u16_at(bytes, 0)?);
    let mut scripts: Vec<Script> = Vec::new();
    loop {
        let (id, offset) = (u16_at(bytes, at)?, u16_at(bytes, at + 2)?);
        at += 4;
        if (id, offset) == (u16::MAX, 0) {
            break;
        }
        let start = usize::from(offset);
        if bytes.get(start..start + 4) != Some(MAGIC.as_slice()) {
            return Err(format!(
                "iscript.bin: id {id} offset {offset} is not a SCPE header"
            ));
        }
        if scripts.iter().any(|s| s.id == id) {
            return Err(format!("iscript.bin: duplicate id {id}"));
        }
        let kind = *bytes
            .get(start + 4)
            .ok_or("iscript.bin: truncated header")?;
        let count = animation_count(kind)?;
        if count > ANIMATIONS.len() {
            return Err(format!("iscript.bin: id {id} has {count} animations"));
        }
        let mut anims = Vec::new();
        for slot in 0..count {
            let entry = u16_at(bytes, start + 8 + 2 * slot)?;
            anims.push((entry != 0).then_some(entry));
        }
        scripts.push(Script {
            id,
            header: offset,
            anims,
        });
    }
    if scripts.is_empty() {
        return Err("iscript.bin: the id table is empty".into());
    }
    Ok(scripts)
}

/// Decodes every instruction reachable from `entries`, keyed by byte offset.
fn decode_reachable(
    bytes: &[u8],
    entries: impl IntoIterator<Item = u16>,
) -> Result<BTreeMap<usize, Decoded>, String> {
    let mut decoded: BTreeMap<usize, Decoded> = BTreeMap::new();
    let mut work: Vec<usize> = entries.into_iter().map(usize::from).collect();
    while let Some(start) = work.pop() {
        let mut at = start;
        while !decoded.contains_key(&at) {
            let ins = ops::decode(bytes, at)?;
            for val in &ins.vals {
                if let Val::Target(target) = val {
                    work.push(usize::from(*target));
                }
            }
            let (len, flow) = (ins.len, ins.op.flow);
            decoded.insert(at, ins);
            if flow != Flow::Next {
                break;
            }
            at += len;
        }
    }
    Ok(decoded)
}

/// Checks the decoded set is a consistent program.
fn verify(decoded: &BTreeMap<usize, Decoded>) -> Result<(), String> {
    let mut previous_end = 0;
    for (&at, ins) in decoded {
        if at < previous_end {
            return Err(format!(
                "iscript.bin: instruction at offset {at} overlaps the one before it (ends at \
                 {previous_end}); some jump lands inside an instruction or an operand length is wrong"
            ));
        }
        previous_end = at + ins.len;
        if ins.op.flow == Flow::Next && !decoded.contains_key(&previous_end) {
            return Err(format!(
                "iscript.bin: {} at offset {at} falls through to offset {previous_end}, which is \
                 not a decoded instruction",
                ins.op.name
            ));
        }
        for val in &ins.vals {
            if let Val::Target(target) = val
                && !decoded.contains_key(&usize::from(*target))
            {
                return Err(format!(
                    "iscript.bin: {} at offset {at} targets offset {target}, which is not an \
                     instruction",
                    ins.op.name
                ));
            }
        }
    }
    if decoded.len() > usize::from(u16::MAX) {
        return Err(format!(
            "iscript.bin: {} instructions do not fit u16 indices",
            decoded.len()
        ));
    }
    Ok(())
}

/// Statistics of a generation, for the run's summary line.
pub struct Summary {
    pub instructions: usize,
    pub scripts: usize,
    pub unreachable_bytes: usize,
}

/// Generates `iscript.rs` from the raw file.
pub fn generate(bytes: &[u8]) -> Result<(String, Summary), String> {
    let scripts = read_scripts(bytes)?;
    let entries = scripts
        .iter()
        .flat_map(|s| s.anims.iter().flatten().copied());
    let decoded = decode_reachable(bytes, entries)?;
    verify(&decoded)?;

    let index: BTreeMap<usize, usize> =
        decoded.keys().enumerate().map(|(i, &at)| (at, i)).collect();

    // Labels for jump and call targets; entry-point comments per instruction.
    let mut labels = BTreeSet::new();
    for ins in decoded.values() {
        for val in &ins.vals {
            if let Val::Target(target) = val {
                labels.insert(index[&usize::from(*target)]);
            }
        }
    }
    let mut starts: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for script in &scripts {
        for (slot, entry) in script.anims.iter().enumerate() {
            if let Some(entry) = entry {
                starts
                    .entry(index[&usize::from(*entry)])
                    .or_default()
                    .push(format!("iscript {}, {}", script.id, ANIMATIONS[slot]));
            }
        }
    }

    let mut out = crate::schema::header(
        "scripts/iscript.bin",
        "// INSTRS is every instruction reachable from a script's animation entry points, ordered\n\
         // by file offset (so fall-through is index + 1). Jump and call operands are indices into\n\
         // INSTRS; the target of each is marked `// L<index>:`. SCRIPTS lists each iscript id with\n\
         // the first instruction of each of its animations, plus the byte offset of its header.\n\
         // INSTR_OFFSETS gives each instruction's byte offset in iscript.bin (increasing, parallel\n\
         // to INSTRS). SCRIPTS_BY_HEADER lists indices into SCRIPTS ordered by header offset.\n",
    );
    out.push_str("\nuse crate::ids::{ImageId, SpriteId, WeaponId};\n");
    out.push_str("use crate::iscript::{Animation as A, Instr, Instr::*, Script, script};\n\n");
    let _ = writeln!(out, "pub static INSTRS: [Instr; {}] = [", decoded.len());
    for (i, ins) in decoded.values().enumerate() {
        if let Some(names) = starts.get(&i) {
            let _ = writeln!(out, "    // {}", names.join("; "));
        }
        if labels.contains(&i) {
            let _ = writeln!(out, "    // L{i}:");
        }
        let _ = writeln!(out, "    {},", format_instr(ins, &index));
    }
    out.push_str("];\n\n");

    let _ = writeln!(
        out,
        "pub static INSTR_OFFSETS: [u16; {}] = [",
        decoded.len()
    );
    let offsets: Vec<String> = decoded
        .keys()
        .map(|&at| u16::try_from(at).map(|v| v.to_string()))
        .collect::<Result<_, _>>()
        .map_err(|_| "iscript.bin: an instruction offset does not fit u16")?;
    for chunk in offsets.chunks(16) {
        let _ = writeln!(out, "    {},", chunk.join(", "));
    }
    out.push_str("];\n\n");

    let _ = writeln!(out, "pub static SCRIPTS:[Script; {}] = [", scripts.len());
    for script in &scripts {
        let anims: Vec<String> = script
            .anims
            .iter()
            .enumerate()
            .filter_map(|(slot, entry)| {
                entry.map(|e| format!("(A::{}, {})", ANIMATIONS[slot], index[&usize::from(e)]))
            })
            .collect();
        let _ = writeln!(
            out,
            "    script({}, {}, &[{}]),",
            script.id,
            script.header,
            anims.join(", ")
        );
    }
    out.push_str("];\n\n");

    let mut by_header: Vec<usize> = (0..scripts.len()).collect();
    by_header.sort_by_key(|&i| scripts[i].header);
    if by_header
        .windows(2)
        .any(|w| scripts[w[0]].header == scripts[w[1]].header)
    {
        return Err("iscript.bin: two scripts share a header offset".into());
    }
    let _ = writeln!(
        out,
        "pub static SCRIPTS_BY_HEADER: [u16; {}] = [",
        scripts.len()
    );
    for chunk in by_header.chunks(16) {
        let items: Vec<String> = chunk.iter().map(ToString::to_string).collect();
        let _ = writeln!(out, "    {},", items.join(", "));
    }
    out.push_str("];\n");

    let covered: usize = decoded.values().map(|d| d.len).sum();
    let summary = Summary {
        instructions: decoded.len(),
        scripts: scripts.len(),
        unreachable_bytes: bytes.len() - covered,
    };
    Ok((out, summary))
}

fn format_instr(ins: &Decoded, index: &BTreeMap<usize, usize>) -> String {
    let vals: Vec<String> = ins
        .vals
        .iter()
        .map(|v| match v {
            Val::Num(s) => s.clone(),
            Val::Target(t) => index[&usize::from(*t)].to_string(),
        })
        .collect();
    let name = ins.op.name;
    match ins.op.fields {
        [] => name.to_string(),
        [_] => format!("{name}({})", vals[0]),
        fields => {
            let parts: Vec<String> = fields
                .iter()
                .zip(&vals)
                .map(|((field, _), v)| format!("{field}: {v}"))
                .collect();
            format!("{name} {{ {} }}", parts.join(", "))
        }
    }
}
