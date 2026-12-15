//! The AI script files, `scripts/aiscript.bin` and `scripts/bwscript.bin`, decoded into typed
//! instructions. A script's position is a byte offset into its file, and the game keeps it in
//! synced state (`computer-ai.md` 3), so each file's instructions come with their offsets; the
//! engine maps a position to an instruction and back.
//!
//! Each file's directory (16-byte entries in `aiscript.bin`, 8-byte ones in `bwscript.bin`: id,
//! pos, ...) is decoded into a table, in file order, ending where `start_ai_script_by_id`
//! stops: at an id of 0 or the file's end. Instructions are decoded by
//! reachability from every entry with a non-zero pos and from every `panic` position (which
//! names `aiscript.bin` whichever file set it), following fall-through and every jump-type
//! operand: jumps, `call`, and the positions `expand`, `multirun` and `allies_watch` start
//! scripts at. The decode fails on anything the tables could not express: code that runs off
//! the file, an instruction overlapping another, an opcode above 0x70, a unit operand of 228 or
//! more, an instruction that does not re-encode to the file's bytes, or a `return` that could
//! find the call/return slot holding anything but the position after its own `call`.

mod ops;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use ops::{Decoded, Flow, Kind, Val};

/// The decoded instructions of one file, keyed by byte offset.
type Program = BTreeMap<usize, Decoded>;

/// `expand`, `multirun` and `allies_watch`: their target starts a new script.
const SPAWNS: [u8; 3] = [0x05, 0x48, 0x6f];

fn u32_at(b: &[u8], at: usize, file: &str) -> Result<u32, String> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or_else(|| format!("{file}: read past the end at {at}"))
}

/// Every `(id, pos)` of a directory of `stride`-byte entries starting at the offset in the
/// file's first word, and that offset.
fn directory(b: &[u8], stride: usize, file: &str) -> Result<(Vec<(u32, u32)>, usize), String> {
    let start = u32_at(b, 0, file)? as usize;
    let mut at = start;
    let mut out = Vec::new();
    while at + stride <= b.len() {
        let id = u32_at(b, at, file)?;
        if id == 0 {
            break;
        }
        out.push((id, u32_at(b, at + 4, file)?));
        at += stride;
    }
    Ok((out, start))
}

/// Decodes every instruction reachable from `entries`.
fn decode_reachable(
    bytes: &[u8],
    file: &str,
    entries: impl IntoIterator<Item = usize>,
) -> Result<Program, String> {
    let mut decoded = Program::new();
    let mut work: Vec<usize> = entries.into_iter().collect();
    while let Some(start) = work.pop() {
        let mut at = start;
        while !decoded.contains_key(&at) {
            let ins = ops::decode(bytes, at, file)?;
            for v in &ins.vals {
                if let Val::Target(t) = v {
                    work.push(usize::from(*t));
                }
            }
            let (len, flow) = (ins.len, ins.op().flow);
            decoded.insert(at, ins);
            if flow == Flow::Never {
                break;
            }
            at += len;
        }
    }
    Ok(decoded)
}

/// Every `panic` position the program holds, 0 (no panic script) aside.
fn panics(prog: &Program) -> impl Iterator<Item = usize> + '_ {
    prog.values()
        .flat_map(|ins| &ins.vals)
        .filter_map(|v| match v {
            Val::AiPos(p) if *p != 0 => Some(usize::from(*p)),
            _ => None,
        })
}

/// Checks the decoded set is a consistent program that re-encodes to the file's bytes.
fn verify(prog: &Program, bytes: &[u8], file: &str) -> Result<(), String> {
    let offsets: Vec<usize> = prog.keys().copied().collect();
    let index: BTreeMap<usize, usize> =
        offsets.iter().enumerate().map(|(i, &at)| (at, i)).collect();
    // Through the index the table emits and that index's offset.
    let index_offset = |t: u16| {
        let i = *index.get(&usize::from(t))?;
        u16::try_from(offsets[i]).ok()
    };
    let mut previous_end = 0;
    for (&at, ins) in prog {
        let name = ins.op().name;
        if at < previous_end {
            return Err(format!(
                "{file}: {name} at offset {at} overlaps the instruction before it (ends at \
                 {previous_end})"
            ));
        }
        previous_end = at + ins.len;
        if ins.op().flow == Flow::Next && !prog.contains_key(&previous_end) {
            return Err(format!(
                "{file}: {name} at offset {at} falls through to {previous_end}, not an instruction"
            ));
        }
        let encoded = ops::encode(ins, index_offset)
            .ok_or_else(|| format!("{file}: {name} at offset {at} targets no instruction"))?;
        if bytes.get(at..at + ins.len) != Some(encoded.as_slice()) {
            return Err(format!(
                "{file}: {name} at offset {at} does not re-encode to the file's bytes"
            ));
        }
    }
    if prog.len() > usize::from(u16::MAX) || previous_end > usize::from(u16::MAX) {
        return Err(format!(
            "{file}: {} instructions ending at {previous_end} do not fit u16 indices and offsets",
            prog.len()
        ));
    }
    Ok(())
}

/// The instruction's jump-type operands, as byte offsets.
fn targets(ins: &Decoded) -> impl Iterator<Item = usize> + '_ {
    ins.vals.iter().filter_map(|v| match v {
        Val::Target(t) => Some(usize::from(*t)),
        _ => None,
    })
}

/// The instructions `at` may continue with: its fall-through, and its targets unless its
/// opcode is in `skip`.
fn successors(at: usize, ins: &Decoded, skip: &[u8]) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    if !skip.contains(&ins.code) {
        out.extend(targets(ins));
    }
    if ins.op().flow == Flow::Next {
        out.push(at + ins.len);
    }
    out
}

/// The call/return slot is one for every script (`computer-ai-scripts.md` 5.3), so a `return`
/// lands on the position after its own `call` only if nothing else can run in between and no
/// `return` runs without a `call`. Checks that no `return` is reachable from where a script
/// starts without passing a `call`'s target, and that the code from each `call`'s target to its
/// `return` holds no other `call` and nothing that ends the step.
fn check_calls(prog: &Program, roots: &BTreeSet<usize>, file: &str) -> Result<usize, String> {
    let mut seen: BTreeSet<usize> = BTreeSet::new();
    let mut work: Vec<usize> = roots.iter().copied().collect();
    while let Some(at) = work.pop() {
        if !seen.insert(at) {
            continue;
        }
        let ins = &prog[&at];
        if ins.code == ops::RETURN {
            return Err(format!(
                "{file}: return at offset {at} is reachable without a call"
            ));
        }
        work.extend(successors(at, ins, &[ops::CALL]));
    }
    let called: BTreeSet<usize> = prog
        .values()
        .filter(|ins| ins.code == ops::CALL)
        .flat_map(targets)
        .collect();
    for &target in &called {
        let mut seen: BTreeSet<usize> = BTreeSet::new();
        let mut work = vec![target];
        while let Some(at) = work.pop() {
            if !seen.insert(at) {
                continue;
            }
            let ins = &prog[&at];
            if ins.code == ops::RETURN {
                continue;
            }
            if ins.code == ops::CALL || ops::YIELDS.contains(&ins.code) {
                return Err(format!(
                    "{file}: {} at offset {at}, inside the call to {target}, could let the \
                     call/return slot change before the return",
                    ins.op().name
                ));
            }
            work.extend(successors(at, ins, &SPAWNS));
        }
    }
    Ok(called.len())
}

/// One script file.
struct File<'a> {
    /// The file's name, and the prefix of its tables in the generated module.
    name: &'static str,
    consts: &'static str,
    bytes: &'a [u8],
    dir: Vec<(u32, u32)>,
    dir_start: usize,
    prog: Program,
}

impl File<'_> {
    fn entries(&self) -> impl Iterator<Item = usize> + '_ {
        self.dir.iter().filter(|e| e.1 != 0).map(|e| e.1 as usize)
    }
}

fn id_name(id: u32) -> String {
    id.to_le_bytes()
        .iter()
        .map(|&c| if c.is_ascii_graphic() { c as char } else { '?' })
        .collect()
}

/// One instruction as Rust source, with the unit operand's name.
fn format_instr(
    ins: &Decoded,
    index: &BTreeMap<usize, usize>,
    units: &[Option<String>],
) -> (String, Option<String>) {
    let op = ins.op();
    let mut unit = None;
    let kept: Vec<(&str, String)> = op
        .fields
        .iter()
        .zip(&ins.vals)
        .filter_map(|(&(field, _), v)| {
            let s = match v {
                Val::Num(n, Kind::Unit) => {
                    unit = units.get(*n as usize).cloned().flatten();
                    n.to_string()
                }
                Val::Num(n, _) => n.to_string(),
                Val::Target(t) => index[&usize::from(*t)].to_string(),
                Val::AiPos(p) => p.to_string(),
                Val::Str(_) => return None,
            };
            Some((field, s))
        })
        .collect();
    let name = ops::variant(op.name);
    let s = match kept.as_slice() {
        [] => name,
        [(_, v)] => format!("{name}({v})"),
        fields => {
            let parts: Vec<String> = fields.iter().map(|(f, v)| format!("{f}: {v}")).collect();
            format!("{name} {{ {} }}", parts.join(", "))
        }
    };
    (s, unit)
}

fn emit_file(s: &mut String, f: &File<'_>, panic_at: &BTreeSet<usize>, units: &[Option<String>]) {
    let index: BTreeMap<usize, usize> = f.prog.keys().enumerate().map(|(i, &at)| (at, i)).collect();
    let mut labels: BTreeSet<usize> = BTreeSet::new();
    for ins in f.prog.values() {
        for v in &ins.vals {
            if let Val::Target(t) = v {
                labels.insert(index[&usize::from(*t)]);
            }
        }
    }
    let mut starts: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for &(id, pos) in f.dir.iter().filter(|e| e.1 != 0) {
        starts
            .entry(index[&(pos as usize)])
            .or_default()
            .push(id_name(id));
    }
    for &at in panic_at {
        starts
            .entry(index[&at])
            .or_default()
            .push("a panic position".into());
    }
    let n = f.prog.len();
    let _ = writeln!(s, "\npub static {}_INSTRS: [Instr; {n}] = [", f.consts);
    for (i, ins) in f.prog.values().enumerate() {
        if let Some(names) = starts.get(&i) {
            let _ = writeln!(s, "    // {}", names.join("; "));
        }
        if labels.contains(&i) {
            let _ = writeln!(s, "    // L{i}:");
        }
        match format_instr(ins, &index, units) {
            (text, Some(unit)) => {
                let _ = writeln!(s, "    {text}, // {unit}");
            }
            (text, None) => {
                let _ = writeln!(s, "    {text},");
            }
        }
    }
    s.push_str("];\n");
    let _ = writeln!(s, "\npub static {}_OFFSETS: [u16; {n}] = [", f.consts);
    let offsets: Vec<String> = f.prog.keys().map(ToString::to_string).collect();
    for chunk in offsets.chunks(16) {
        let _ = writeln!(s, "    {},", chunk.join(", "));
    }
    s.push_str("];\n");
    let _ = writeln!(
        s,
        "\npub static {}_DIRECTORY: [(u32, u32); {}] = [",
        f.consts,
        f.dir.len()
    );
    for &(id, pos) in &f.dir {
        let _ = writeln!(s, "    ({id:#010x}, {pos:#x}), // {}", id_name(id));
    }
    s.push_str("];\n");
}

/// The file's bytes no instruction covers, and of those the header word's and the directory's.
fn undecoded(f: &File<'_>) -> (usize, usize) {
    let covered: usize = f.prog.values().map(|d| d.len).sum();
    let tables = 4 + f.bytes.len().saturating_sub(f.dir_start);
    (f.bytes.len() - covered, tables)
}

fn load<'a>(
    name: &'static str,
    consts: &'static str,
    bytes: &'a [u8],
    stride: usize,
) -> Result<File<'a>, String> {
    let (dir, dir_start) = directory(bytes, stride, name)?;
    Ok(File {
        name,
        consts,
        bytes,
        dir,
        dir_start,
        prog: Program::new(),
    })
}

/// The generated module, and a one-line summary. `units` names each unit id.
pub fn generate(
    aiscript: &[u8],
    bwscript: &[u8],
    units: &[Option<String>],
) -> Result<(String, String), String> {
    let mut ai = load("aiscript.bin", "AISCRIPT", aiscript, 16)?;
    let mut bw = load("bwscript.bin", "BWSCRIPT", bwscript, 8)?;
    bw.prog = decode_reachable(bw.bytes, bw.name, bw.entries())?;
    // A `panic` position names aiscript.bin whichever file set it, so the positions found in
    // either file start aiscript.bin's decode until no new one turns up.
    let mut panic_at: BTreeSet<usize> = panics(&bw.prog).collect();
    loop {
        ai.prog = decode_reachable(ai.bytes, ai.name, ai.entries().chain(panic_at.clone()))?;
        let before = panic_at.len();
        panic_at.extend(panics(&ai.prog));
        if panic_at.len() == before {
            break;
        }
    }
    let mut calls = Vec::new();
    // Where a script can start: a directory entry, a spawn target, and in aiscript.bin a panic
    // position.
    for (f, panic_roots) in [(&ai, panic_at.clone()), (&bw, BTreeSet::new())] {
        verify(&f.prog, f.bytes, f.name)?;
        let mut roots: BTreeSet<usize> = f.entries().collect();
        roots.extend(panic_roots);
        for ins in f.prog.values().filter(|ins| SPAWNS.contains(&ins.code)) {
            roots.extend(targets(ins));
        }
        calls.push(check_calls(&f.prog, &roots, f.name)?);
    }

    let mut s = crate::schema::header(
        "scripts/aiscript.bin and scripts/bwscript.bin",
        "// Each AI script file decoded: *_INSTRS is every instruction reachable from a directory\n\
         // entry, a `panic` position (always in aiscript.bin) or a jump-type operand (jumps,\n\
         // `call`, and the positions `expand`, `multirun` and `allies_watch` start scripts at),\n\
         // ordered by file offset, so fall-through is index + 1. Jump-type operands are indices\n\
         // into the same file's INSTRS, the target of each marked `// L<index>:`. *_OFFSETS gives\n\
         // each instruction's byte offset in its file (increasing, parallel to *_INSTRS), the\n\
         // position a script holds. `panic` keeps its operand as an aiscript.bin offset; `debug`\n\
         // drops its string, which nothing reads. *_DIRECTORY is each file's directory of (id,\n\
         // pos) in file order.\n\
         //\n\
         // The generator verified that every instruction re-encodes to the file's bytes, that no\n\
         // reachable code runs off its file or overlaps other code, that no reachable opcode is\n\
         // above 0x70 and no reachable unit operand is 228 or more, and that a `return` is only\n\
         // reachable from a `call`'s target through code with no other `call` and nothing that\n\
         // ends the step, so the call/return slot always holds the position after that `call`.\n",
    );
    s.push_str("\nuse crate::aiscript::{Instr, Instr::*};\n");
    emit_file(&mut s, &ai, &panic_at, units);
    emit_file(&mut s, &bw, &BTreeSet::new(), units);

    let mut parts = Vec::new();
    for (f, calls) in [&ai, &bw].into_iter().zip(calls) {
        let (bytes, tables) = undecoded(f);
        let strings = f
            .prog
            .values()
            .flat_map(|ins| &ins.vals)
            .filter(|v| matches!(v, Val::Str(_)))
            .count();
        parts.push(format!(
            "{}: {} scripts, {} instructions, {calls} call targets, {strings} strings, {bytes} \
             file bytes not decoded ({tables} of them the header word and directory)",
            f.name.trim_end_matches(".bin"),
            f.entries().count(),
            f.prog.len(),
        ));
    }
    let summary = format!("{}; {} panic positions", parts.join("; "), panic_at.len());
    Ok((s, summary))
}
