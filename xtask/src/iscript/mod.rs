//! `iscript.bin` decoded into a global instruction array plus per-script entry points.
//!
//! The file starts with a `u16` pointing at the id table: `(id: u16, offset: u16)` pairs ending
//! with `(0xFFFF, 0)`. Each offset points at a script header: the magic `SCPE`, a type byte and
//! three padding bytes, then one `u16` byte offset per animation (0 for none). Instructions are
//! decoded by reachability from those entry points, following jumps and calls, each byte offset
//! at most once.
//!
//! The game reads an animation's offset from the header even past the type's count
//! (`image_set_iscript_animation` has no bound check), so a script asked for an
//! animation it lacks runs whatever bytes that offset names, with opcodes the game does not know
//! taken as one-byte no-ops (`step_iscript`). Set Doodad State asks any unit for
//! Disable and Enable, and an Infested Terran's detonation asks every image of its sprite for
//! SpecialState1, so those slots past the count are decoded too, as are entries of 0, leniently,
//! where the path they start fits the program without overlapping it. A path that would overlap
//! it (a run through the same bytes at another alignment) is kept when, up to the first
//! instruction the program holds, it only plays frames and skips bytes, which waits nowhere: it
//! becomes a synthetic `PlayFrame` of the last frame set it played and a `Goto` to that
//! instruction, appended after the file's instructions. The rest stay absent.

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
    /// The slots past the count that the game still reads (`RAW_SLOTS`, `LATE_SLOTS`), with the
    /// raw offset each names, then the slots inside it whose entry is 0, which run the file from
    /// offset 0.
    raw: Vec<(usize, u16)>,
    /// The header's animation count.
    count: usize,
}

/// Disable and Enable: the animations Set Doodad State asks of any unit.
const RAW_SLOTS: [usize; 2] = [24, 27];
/// Slots decoded after every script's `RAW_SLOTS`, so they cannot change what those keep:
/// SpecialState1, which an Infested Terran's detonation asks of every image of its sprite.
const LATE_SLOTS: [usize; 1] = [13];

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
        let mut raw = Vec::new();
        for slot in RAW_SLOTS
            .into_iter()
            .chain(LATE_SLOTS)
            .filter(|&s| s >= count)
        {
            raw.push((slot, u16_at(bytes, start + 8 + 2 * slot)?));
        }
        raw.extend((0..count).filter(|&s| anims[s].is_none()).map(|s| (s, 0)));
        scripts.push(Script {
            id,
            header: offset,
            anims,
            raw,
            count,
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
    decode_beyond(bytes, entries, &BTreeMap::new(), false)
}

/// The instructions reachable from `entries` that `base` does not hold already; `lenient` takes
/// an unknown opcode as a one-byte no-op, as the game does.
fn decode_beyond(
    bytes: &[u8],
    entries: impl IntoIterator<Item = u16>,
    base: &BTreeMap<usize, Decoded>,
    lenient: bool,
) -> Result<BTreeMap<usize, Decoded>, String> {
    let mut decoded: BTreeMap<usize, Decoded> = BTreeMap::new();
    let mut work: Vec<usize> = entries.into_iter().map(usize::from).collect();
    while let Some(start) = work.pop() {
        let mut at = start;
        while !decoded.contains_key(&at) && !base.contains_key(&at) {
            let ins = if lenient {
                ops::decode_lenient(bytes, at)?
            } else {
                ops::decode(bytes, at)?
            };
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
    /// Raw slots past the count kept, of those read.
    pub raw_slots: (usize, usize),
}

/// Generates `iscript.rs` from the raw file.
pub fn generate(bytes: &[u8]) -> Result<(String, Summary), String> {
    let scripts = read_scripts(bytes)?;
    let entries = scripts
        .iter()
        .flat_map(|s| s.anims.iter().flatten().copied());
    let mut decoded = decode_reachable(bytes, entries)?;
    verify(&decoded)?;
    // The raw slots, each kept only if its path decodes and fits the program as it stands.
    let mut raw_kept: BTreeSet<(u16, usize)> = BTreeSet::new();
    // In phases, so a later one cannot change what an earlier one keeps: the slots past the
    // count Set Doodad State reads, then SpecialState1 past it, then the entries of 0.
    let in_phase = |phase: usize, script: &Script, slot: usize| match phase {
        0 => slot >= script.count && RAW_SLOTS.contains(&slot),
        1 => slot >= script.count && LATE_SLOTS.contains(&slot),
        _ => slot < script.count,
    };
    for (phase, script) in (0..3).flat_map(|p| scripts.iter().map(move |s| (p, s))) {
        for &(slot, entry) in script.raw.iter().filter(|r| in_phase(phase, script, r.0)) {
            let Ok(new) = decode_beyond(bytes, [entry], &decoded, true) else {
                continue;
            };
            let mut merged: BTreeMap<usize, Decoded> = new;
            for (&at, ins) in &decoded {
                merged.insert(at, ins.clone());
            }
            if verify(&merged).is_ok() {
                decoded = merged;
                raw_kept.insert((script.id, slot));
            }
        }
    }
    // The rest, as a prefix of frames played into the program where they can be.
    let mut prefixes: Vec<(u16, usize, Option<u16>, usize)> = Vec::new();
    for script in &scripts {
        for &(slot, entry) in &script.raw {
            if raw_kept.contains(&(script.id, slot)) {
                continue;
            }
            if let Some((frame, landing)) = prefix_to_program(bytes, entry, &decoded) {
                prefixes.push((script.id, slot, frame, landing));
            }
        }
    }

    let index: BTreeMap<usize, usize> =
        decoded.keys().enumerate().map(|(i, &at)| (at, i)).collect();
    // The synthetic instructions, after the file's: each prefix's first index and its code.
    let mut synthetic: Vec<String> = Vec::new();
    let mut prefix_start: BTreeMap<(u16, usize), usize> = BTreeMap::new();
    for &(id, slot, frame, landing) in &prefixes {
        prefix_start.insert((id, slot), decoded.len() + synthetic.len());
        if let Some(f) = frame {
            synthetic.push(format!("PlayFrame({f})"));
        }
        synthetic.push(format!("Goto({})", index[&landing]));
    }

    // Labels for jump and call targets; entry-point comments per instruction.
    let mut labels: BTreeSet<usize> = prefixes.iter().map(|p| index[&p.3]).collect();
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
        for &(slot, entry) in &script.raw {
            let at = if raw_kept.contains(&(script.id, slot)) {
                index[&usize::from(entry)]
            } else if let Some(&i) = prefix_start.get(&(script.id, slot)) {
                i
            } else {
                continue;
            };
            let why = if slot < script.count {
                "an entry of 0"
            } else {
                "past its header's count"
            };
            starts.entry(at).or_default().push(format!(
                "iscript {}, {} ({why})",
                script.id, ANIMATIONS[slot]
            ));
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
    out.push_str("use crate::iscript::{Animation as A, Instr, Instr::*, Script, script, script_with_zeros};\n\n");
    let total = decoded.len() + synthetic.len();
    let _ = writeln!(out, "pub static INSTRS: [Instr; {total}] = [");
    for (i, ins) in decoded.values().enumerate() {
        if let Some(names) = starts.get(&i) {
            let _ = writeln!(out, "    // {}", names.join("; "));
        }
        if labels.contains(&i) {
            let _ = writeln!(out, "    // L{i}:");
        }
        let _ = writeln!(out, "    {},", format_instr(ins, &index));
    }
    if !synthetic.is_empty() {
        out.push_str("    // Synthetic: the frames a slot past its header's count plays before the program.\n");
    }
    for (k, ins) in synthetic.iter().enumerate() {
        if let Some(names) = starts.get(&(decoded.len() + k)) {
            let _ = writeln!(out, "    // {}", names.join("; "));
        }
        let _ = writeln!(out, "    {ins},");
    }
    out.push_str("];\n\n");

    let _ = writeln!(out, "pub static INSTR_OFFSETS: [u16; {total}] = [");
    // A synthetic instruction takes an offset past the end of the file, which no image's
    // position in a game holds: none of them waits.
    let offsets: Vec<String> = decoded
        .keys()
        .copied()
        .chain((0..synthetic.len()).map(|k| bytes.len() + k))
        .map(|at| u16::try_from(at).map(|v| v.to_string()))
        .collect::<Result<_, _>>()
        .map_err(|_| "iscript.bin: an instruction offset does not fit u16")?;
    for chunk in offsets.chunks(16) {
        let _ = writeln!(out, "    {},", chunk.join(", "));
    }
    out.push_str("];\n\n");

    // An entry of 0 runs offset 0, the same path for every script: one entry, and per script the
    // mask of the slots that take it. Kept out of `anims`, which the iscript test mode reads as
    // "the script has this animation" (`update_unit_speed_iscript`).
    let mut zero_entry: Option<usize> = None;
    let mut zero_masks: Vec<u32> = Vec::new();
    for script in &scripts {
        let mut mask = 0u32;
        for &(slot, _) in script.raw.iter().filter(|r| r.0 < script.count) {
            let at = if raw_kept.contains(&(script.id, slot)) {
                index[&0]
            } else if let Some(&i) = prefix_start.get(&(script.id, slot)) {
                i
            } else {
                continue;
            };
            if *zero_entry.get_or_insert(at) != at {
                return Err("iscript.bin: entries of 0 resolve to different instructions".into());
            }
            mask |= 1 << slot;
        }
        zero_masks.push(mask);
    }
    let _ = writeln!(
        out,
        "/// The instruction an animation entry of 0 starts at (the file's offset 0, iscript.md 6.1).\n\
         pub static ZERO_ENTRY: Option<u16> = {:?};\n",
        zero_entry
    );

    let _ = writeln!(out, "pub static SCRIPTS:[Script; {}] = [", scripts.len());
    for (script, mask) in scripts.iter().zip(&zero_masks) {
        let raw = script
            .raw
            .iter()
            .filter(|r| r.0 >= script.count)
            .filter_map(|&(slot, e)| {
                if raw_kept.contains(&(script.id, slot)) {
                    Some((slot, index[&usize::from(e)]))
                } else {
                    prefix_start.get(&(script.id, slot)).map(|&i| (slot, i))
                }
            });
        let anims: Vec<String> = script
            .anims
            .iter()
            .enumerate()
            .filter_map(|(slot, entry)| entry.map(|e| (slot, index[&usize::from(e)])))
            .chain(raw)
            .map(|(slot, i)| format!("(A::{}, {i})", ANIMATIONS[slot]))
            .collect();
        if *mask == 0 {
            let _ = writeln!(
                out,
                "    script({}, {}, &[{}]),",
                script.id,
                script.header,
                anims.join(", ")
            );
        } else {
            let _ = writeln!(
                out,
                "    script_with_zeros({}, {}, {mask:#x}, &[{}]),",
                script.id,
                script.header,
                anims.join(", ")
            );
        }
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
        instructions: total,
        scripts: scripts.len(),
        unreachable_bytes: bytes.len() - covered,
        raw_slots: (
            raw_kept.len() + prefixes.len(),
            scripts.iter().map(|s| s.raw.len()).sum::<usize>(),
        ),
    };
    Ok((out, summary))
}

/// The bytes from `entry` as the game runs them up to the first instruction the program holds,
/// when they only play frames and skip: the last frame set played, if any, and that instruction's
/// offset. Nothing in such a run waits, so only its end state is seen.
fn prefix_to_program(
    bytes: &[u8],
    entry: u16,
    decoded: &BTreeMap<usize, Decoded>,
) -> Option<(Option<u16>, usize)> {
    let mut at = usize::from(entry);
    let mut frame = None;
    while at < bytes.len() {
        if decoded.contains_key(&at) {
            return Some((frame, at));
        }
        let ins = ops::decode_lenient(bytes, at).ok()?;
        match (ins.op.name, ins.vals.as_slice()) {
            ("PlayFrame", [Val::Num(v)]) => frame = Some(v.parse().ok()?),
            ("Nop", []) => {}
            _ => return None,
        }
        at += ins.len;
    }
    None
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
