//! The five requirement-program streams of `StarCraft.exe`, decoded into typed ops.
//!
//! The streams sit unencrypted in the executable's `.data` section (`docs/spec/production.md`
//! 1.2 and Appendix A). Each is a run of little-endian `u16` words: a leading 0, then records
//! `id, ops..., 0xFFFF`, then a final id of 0xFFFF. The baked form keeps the ops contiguous
//! (the upgrade stream's level jump crosses record boundaries) and drops the id words, which
//! become an index from id to first op. The 0xFF20 and 0xFF21 section "ids" stay as marker ops.

use std::fmt::Write as _;

use crate::schema::header;

/// The image base the spec's virtual addresses assume.
const IMAGE_BASE: u64 = 0x1_4000_0000;
/// `.data` of build 13515: virtual address (from the image base) and raw file pointer.
const DATA_RVA: u64 = 0xDA_9000;
const DATA_RAW: u64 = 0xDA_8400;

/// What an op's operand word names, if it has one.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Operand {
    None,
    Unit,
    Tech,
}

/// Which names resolve a stream's record ids.
#[derive(Clone, Copy)]
enum Ids {
    Units,
    Techs,
    Upgrades,
    Orders,
}

struct Stream {
    /// Upper-case prefix of the generated statics.
    name: &'static str,
    /// What the stream decides, for the generated comment.
    about: &'static str,
    va: u64,
    words: usize,
    first_words: &'static [u16],
    /// Entries of the game's offset table: ids at or above it get no entry.
    entries: u16,
    ids: Ids,
}

const STREAMS: [Stream; 5] = [
    Stream {
        name: "UNITS",
        about: "what a player may train, build or morph, by unit type",
        va: 0x1_40da_f300,
        words: 545,
        first_words: &[0, 0, 0xFF02, 0x6F, 0xFF08, 0xFF05, 0xFFFF],
        entries: 0xE4,
        ids: Ids::Units,
    },
    Stream {
        name: "UPGRADES",
        about: "what a player may upgrade, by upgrade id (with level sections)",
        va: 0x1_40da_a3c0,
        words: 419,
        first_words: &[0, 0, 0xFF02, 0x7A, 0xFF05, 0xFF07, 0xFF1F, 0xFFFF],
        entries: 0x3D,
        ids: Ids::Upgrades,
    },
    Stream {
        name: "TECH_RESEARCH",
        about: "what a player may research, by tech id",
        va: 0x1_40da_a710,
        words: 159,
        first_words: &[0, 0, 0xFF02, 0x70, 0xFF07, 0xFF05, 0xFFFF],
        entries: 0x2C,
        ids: Ids::Techs,
    },
    Stream {
        name: "TECH_USE",
        about: "what a unit may cast, by tech id",
        va: 0x1_40da_a850,
        words: 344,
        first_words: &[0, 0, 0xFF1C, 0xFF01, 0xFF0F],
        entries: 0x2C,
        ids: Ids::Techs,
    },
    Stream {
        name: "ORDERS",
        about: "what a unit may be ordered to do, by order id",
        va: 0x1_40da_ab00,
        words: 658,
        first_words: &[0, 0, 0xFF1E, 0xFFFF],
        entries: 0xBD,
        ids: Ids::Orders,
    },
];

/// Names for the ids the streams mention, each indexed by id.
pub struct RequirementNames {
    pub units: Vec<Option<String>>,
    pub techs: Vec<Option<String>>,
    pub upgrades: Vec<Option<String>>,
    pub orders: Vec<Option<String>>,
}

impl RequirementNames {
    fn name(list: &[Option<String>], id: u16) -> String {
        match list.get(usize::from(id)).and_then(Option::as_ref) {
            Some(name) => format!(" {name}"),
            None => String::new(),
        }
    }

    fn of(&self, ids: Ids, id: u16) -> String {
        Self::name(
            match ids {
                Ids::Units => &self.units,
                Ids::Techs => &self.techs,
                Ids::Upgrades => &self.upgrades,
                Ids::Orders => &self.orders,
            },
            id,
        )
    }
}

/// Counts for the run log.
pub struct Summary {
    pub per_stream: Vec<(&'static str, usize, usize, usize)>,
}

/// The `Op` variant for a word, and the kind of its operand.
fn variant(word: u16) -> Result<(&'static str, Operand), String> {
    use Operand::{None as No, Tech, Unit};
    Ok(match word {
        0xFF01 => ("Or", No),
        0xFF02 => ("CurrentUnitIs", Unit),
        0xFF03 => ("HasAny", Unit),
        0xFF04 => ("HasAddon", Unit),
        0xFF05 => ("Landed", No),
        0xFF06 => ("Lifted", No),
        0xFF07 => ("Idle", No),
        0xFF08 => ("NotConstructing", No),
        0xFF09 => ("NotResearching", No),
        0xFF0A => ("NotUpgrading", No),
        0xFF0B => ("NotScvConstructing", No),
        0xFF0C => ("NoAddon", No),
        0xFF0D => ("NoUnitLink", No),
        0xFF0E => ("HangarSpace", No),
        0xFF0F => ("CheckedTechResearched", No),
        0xFF10 => ("NoNuke", No),
        0xFF11 => ("NotBurrowed", No),
        0xFF12 => ("NotLanded", No),
        0xFF13 => ("LandedGeneric", No),
        0xFF14 => ("RightClickEligible", No),
        0xFF15 => ("CanAttack", No),
        0xFF16 => ("Worker", No),
        0xFF17 => ("FlyingBuildingType", No),
        0xFF18 => ("CanTransport", No),
        0xFF19 => ("SingleEntity", No),
        0xFF1A => ("SubunitType", No),
        0xFF1B => ("HasSpiderMines", No),
        0xFF1C => ("Hero", No),
        0xFF1D => ("HasRightClick", No),
        0xFF1E => ("AllowHallucination", No),
        0xFF1F => ("UpgradeLevelJump", No),
        0xFF20 => ("SectionLevel1", No),
        0xFF21 => ("SectionLevel2", No),
        0xFF22 => ("AlwaysFail", No),
        0xFF23 => ("Never", No),
        0xFF24 => ("BroodWar", No),
        0xFF25 => ("TechResearched", Tech),
        0xFF26 => ("Burrowed", No),
        0xFFFF => ("End", No),
        0xFF00 | 0xFF27..=0xFFFE => return Err(format!("unknown op word {word:#06x}")),
        _ => ("Has", No),
    })
}

struct Op {
    word: u16,
    operand: Option<u16>,
    /// Index of the op's first word in the raw stream.
    pos: usize,
    /// For a level jump: the resolved marker op indices.
    jump: Option<(usize, usize)>,
}

struct Record {
    id: u16,
    /// Index of the record's first op in the baked array.
    first: usize,
    /// Raw word index of the record's id.
    id_pos: usize,
    ops: Vec<Op>,
    /// The upgrade whose jump leads to this section, for the comment.
    owner: Option<u16>,
}

/// Locates `.data` in the PE image and returns the file offset of virtual address `va`.
fn file_offset(exe: &[u8], va: u64) -> Result<usize, String> {
    let u16_at = |at: usize| {
        exe.get(at..at + 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .ok_or("executable truncated")
    };
    let u32_at = |at: usize| {
        exe.get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .ok_or("executable truncated")
    };
    if exe.get(..2) != Some(b"MZ") {
        return Err("not a PE executable".into());
    }
    let pe = u32_at(0x3C)? as usize;
    if exe.get(pe..pe + 4) != Some(b"PE\0\0") {
        return Err("no PE signature".into());
    }
    let sections = usize::from(u16_at(pe + 6)?);
    let optional_size = usize::from(u16_at(pe + 20)?);
    let optional = pe + 24;
    if u16_at(optional)? != 0x20B {
        return Err("not a 64-bit executable".into());
    }
    let base = exe
        .get(optional + 24..optional + 32)
        .map(|b| u64::from_le_bytes(b.try_into().expect("eight bytes")))
        .ok_or("executable truncated")?;
    if base != IMAGE_BASE {
        return Err(format!("image base {base:#x}, expected {IMAGE_BASE:#x}"));
    }
    for i in 0..sections {
        let at = optional + optional_size + i * 40;
        if exe.get(at..at + 8) != Some(b".data\0\0\0") {
            continue;
        }
        let rva = u64::from(u32_at(at + 12)?);
        let raw_size = u64::from(u32_at(at + 16)?);
        let raw = u64::from(u32_at(at + 20)?);
        if rva != DATA_RVA || raw != DATA_RAW {
            return Err(format!(
                ".data at rva {rva:#x}, raw {raw:#x}: not build 13515 (expected {DATA_RVA:#x}, {DATA_RAW:#x})"
            ));
        }
        let within = va
            .checked_sub(base + rva)
            .filter(|&o| o < raw_size)
            .ok_or_else(|| format!("address {va:#x} outside .data"))?;
        return usize::try_from(raw + within).map_err(|e| e.to_string());
    }
    Err("no .data section".into())
}

/// Reads and validates one stream's words.
fn read_words(exe: &[u8], stream: &Stream) -> Result<Vec<u16>, String> {
    let start = file_offset(exe, stream.va)?;
    let bytes = exe
        .get(start..start + stream.words * 2)
        .ok_or_else(|| format!("{}: stream runs past the file", stream.name))?;
    let words: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_le_bytes(*b))
        .collect();
    if words.get(..stream.first_words.len()) != Some(stream.first_words) {
        return Err(format!(
            "{}: first words {:04X?}, expected {:04X?}: not build 13515",
            stream.name,
            &words[..stream.first_words.len().min(words.len())],
            stream.first_words
        ));
    }
    Ok(words)
}

/// Walks the records, consuming the stream exactly, and decodes the ops.
fn decode(stream: &Stream, words: &[u16]) -> Result<Vec<Record>, String> {
    let fail = |m: String| format!("{}: {m}", stream.name);
    let unit_limit = 0xE4;
    let tech_limit = 0x2C;
    let mut records = Vec::new();
    let mut next_op = 0;
    let mut pos = 1;
    loop {
        let id = *words.get(pos).ok_or_else(|| fail("no end marker".into()))?;
        if id == 0xFFFF {
            if pos + 1 != words.len() {
                return Err(fail(format!(
                    "end marker at word {pos} of {}: stream not consumed exactly",
                    words.len()
                )));
            }
            return Ok(records);
        }
        let section = matches!(id, 0xFF20 | 0xFF21);
        if id >= stream.entries && !section {
            return Err(fail(format!("record id {id:#x} beyond the table")));
        }
        if section && !matches!(stream.ids, Ids::Upgrades) {
            return Err(fail(format!("section {id:#x} outside the upgrade stream")));
        }
        if !section && records.iter().any(|r: &Record| r.id == id) {
            return Err(fail(format!("duplicate record id {id:#x}")));
        }
        let mut record = Record {
            id,
            first: next_op,
            id_pos: pos,
            ops: Vec::new(),
            owner: None,
        };
        if section {
            // The marker stays as the section's first op so a jump can land on it.
            record.ops.push(Op {
                word: id,
                operand: None,
                pos,
                jump: None,
            });
        }
        pos += 1;
        loop {
            let word = *words
                .get(pos)
                .ok_or_else(|| fail(format!("record {id:#x} not terminated")))?;
            let (_, kind) = variant(word).map_err(&fail)?;
            let at = pos;
            pos += 1;
            let operand = match kind {
                Operand::None if word < 0xFF00 => {
                    // A plain id is its own operand.
                    if word >= unit_limit {
                        return Err(fail(format!("unit id {word:#x} out of range")));
                    }
                    Some(word)
                }
                Operand::None => None,
                Operand::Unit | Operand::Tech => {
                    let x = *words
                        .get(pos)
                        .ok_or_else(|| fail("operand missing".into()))?;
                    let limit = if kind == Operand::Unit {
                        unit_limit
                    } else {
                        tech_limit
                    };
                    if x >= limit {
                        return Err(fail(format!(
                            "operand {x:#x} of {word:#06x} at word {at} out of range"
                        )));
                    }
                    pos += 1;
                    Some(x)
                }
            };
            record.ops.push(Op {
                word,
                operand,
                pos: at,
                jump: None,
            });
            if word == 0xFFFF {
                break;
            }
        }
        next_op += record.ops.len();
        records.push(record);
    }
}

/// Resolves each level jump to the marker ops it seeks to: the next word equal to 0xFF20 and to
/// 0xFF21 after the jump. The layout the spec describes (`ops, 0xFF1F, 0xFFFF, 0xFF20 ops...,
/// 0xFFFF, 0xFF21 ops..., 0xFFFF`) is asserted, not assumed.
fn resolve_jumps(stream: &Stream, words: &[u16], records: &mut [Record]) -> Result<(), String> {
    let fail = |m: String| format!("{}: {m}", stream.name);
    // Raw word index of each section marker, with its record's index.
    let markers: Vec<(usize, usize)> = records
        .iter()
        .enumerate()
        .filter(|(_, r)| matches!(r.id, 0xFF20 | 0xFF21))
        .map(|(i, r)| (r.id_pos, i))
        .collect();
    let mut found = Vec::new();
    for (i, record) in records.iter().enumerate() {
        for (k, op) in record.ops.iter().enumerate() {
            if op.word != 0xFF1F {
                continue;
            }
            let seek = |marker: u16| {
                let at = (op.pos + 1..words.len())
                    .find(|&w| words[w] == marker)
                    .ok_or_else(|| fail(format!("no {marker:#x} after word {}", op.pos)))?;
                markers
                    .iter()
                    .find(|&&(m, _)| m == at)
                    .map(|&(_, rec)| rec)
                    .ok_or_else(|| fail(format!("{marker:#x} at word {at} is not a section")))
            };
            let (r1, r2) = (seek(0xFF20)?, seek(0xFF21)?);
            // The sections follow the record in order, each directly after the last.
            if r1 != i + 1 || r2 != i + 2 || k + 2 != record.ops.len() {
                return Err(fail(format!(
                    "jump at word {} does not have the spec's section layout",
                    op.pos
                )));
            }
            found.push((i, k, r1, r2));
        }
    }
    for (i, k, r1, r2) in found {
        let jump = (records[r1].first, records[r2].first);
        let owner = records[i].id;
        records[r1].owner = Some(owner);
        records[r2].owner = Some(owner);
        records[i].ops[k].jump = Some(jump);
    }
    Ok(())
}

fn render(stream: &Stream, records: &[Record], names: &RequirementNames) -> Result<String, String> {
    let op_count: usize = records.iter().map(|r| r.ops.len()).sum();
    let mut out = String::new();
    let _ = writeln!(
        out,
        "// {}: {}.\n// Ops are contiguous and each record ends with `End`. A level section starts at its\n// marker op, and a jump holds the indices of those markers.",
        stream.name, stream.about
    );
    let _ = writeln!(out, "static {}_OPS: [Op; {op_count}] = [", stream.name);
    for r in records {
        let heading = if matches!(r.id, 0xFF20 | 0xFF21) {
            let level = if r.id == 0xFF20 { "1 to 2" } else { "2 to 3" };
            let owner = r.owner.ok_or("a section nobody jumps to")?;
            format!(
                "level {level} of {owner:#04x}{}",
                names.of(stream.ids, owner)
            )
        } else {
            format!("{:#04x}{}", r.id, names.of(stream.ids, r.id))
        };
        let _ = writeln!(
            out,
            "    // {heading} (ops {}..{})",
            r.first,
            r.first + r.ops.len()
        );
        for op in &r.ops {
            let (name, kind) = variant(op.word)?;
            let line = match (op.operand, op.jump) {
                (_, Some((a, b))) => format!("Op::{name} {{ level1: {a}, level2: {b} }},"),
                (Some(x), _) if kind == Operand::Tech => format!(
                    "Op::{name}(TechId({x:#04x})), // {}",
                    names.of(Ids::Techs, x).trim()
                ),
                (Some(x), _) => format!(
                    "Op::{name}(UnitId({x:#04x})), // {}",
                    names.of(Ids::Units, x).trim()
                ),
                (None, None) => format!("Op::{name},"),
            };
            let _ = writeln!(out, "    {line}");
        }
    }
    out.push_str("];\n\n");

    let _ = writeln!(
        out,
        "// Index of each id's first op: `None` where the game has no record (it refuses), `Some`\n// where it has one, even a record that is just `End` (it passes)."
    );
    let _ = writeln!(
        out,
        "static {}_STARTS: [Option<u16>; {}] = [",
        stream.name, stream.entries
    );
    for id in 0..stream.entries {
        let entry = match records.iter().find(|r| r.id == id) {
            Some(r) => format!("Some({})", r.first),
            None => "None".to_string(),
        };
        let _ = writeln!(out, "    {entry}, // {id:#04x}{}", names.of(stream.ids, id));
    }
    out.push_str("];\n\n");
    let _ = writeln!(
        out,
        "pub static {0}: Programs = Programs::new(&{0}_OPS, &{0}_STARTS);\n",
        stream.name
    );
    Ok(out)
}

/// Decodes all five streams from the executable and returns the generated module source.
pub fn generate(exe: &[u8], names: &RequirementNames) -> Result<(String, Summary), String> {
    let mut source = header(
        "the `.data` section of x86_64/StarCraft.exe (build 13515)",
        "// Requirement programs: the ops the game interprets to decide whether a player may\n// train, build, research, upgrade, use or order something. See docs/spec/production.md.\n",
    );
    source.push_str(
        "\nuse crate::ids::{TechId, UnitId};\nuse crate::requirements::{Op, Programs};\n\n",
    );
    let mut summary = Summary {
        per_stream: Vec::new(),
    };
    for stream in &STREAMS {
        let words = read_words(exe, stream)?;
        let mut records = decode(stream, &words)?;
        resolve_jumps(stream, &words, &mut records)?;
        let sections = records
            .iter()
            .filter(|r| matches!(r.id, 0xFF20 | 0xFF21))
            .count();
        summary
            .per_stream
            .push((stream.name, words.len(), records.len() - sections, sections));
        source.push_str(&render(stream, &records, names)?);
    }
    Ok((source.trim_end().to_string() + "\n", summary))
}
