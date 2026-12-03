//! A parsed full-state dump: a `.csv` describing named memory ranges and the `.bin` holding their
//! bytes back to back (see the "Full-state dump" section of brooddump's `CLAUDE.md`).
//!
//! Addresses in a dump are those of the dumped process, 32-bit or 64-bit ([`Arch`]), held as
//! `u64`. A range is a window onto them; pointers inside the bytes, a word each, are resolved by
//! finding the range that contains them. Range names may repeat (the `game` object is dumped in
//! pieces), so lookup by name returns every piece.
//!
//! Every accessor returns an error rather than panicking: the files come from outside.

use crate::error::DumpError;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

#[cfg(test)]
mod tests;

/// One named memory range of the dump.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Range {
    index: usize,
    name: String,
    start: u64,
    len: u32,
    bin_offset: usize,
}

impl Range {
    /// The range's name; several ranges may share one.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Address of the first byte in the dumped process.
    pub const fn start(&self) -> u64 {
        self.start
    }

    /// Length in bytes.
    pub const fn len(&self) -> u32 {
        self.len
    }

    /// True for a zero-length range.
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// One past the last address. Parsing rejects a range that would wrap the address space.
    pub const fn end(&self) -> u64 {
        self.start + self.len as u64
    }
}

/// A pointer resolved to the range holding it and the offset inside that range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Located<'a> {
    pub range: &'a Range,
    pub offset: u32,
}

/// The word size of the dumped process, from the `arch` metadata. It sets how wide a pointer is
/// and picks the record layouts (`snapshot::layout::Layout::of`, which has none for
/// [`Arch::X64`] yet, so nothing decodes a 64-bit dump's records).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arch {
    /// The 32-bit client: `arch,32`.
    X86,
    /// The 64-bit client: `arch,64`.
    X64,
}

impl Arch {
    /// Bytes in a pointer.
    pub const fn word(self) -> u32 {
        match self {
            Self::X86 => 4,
            Self::X64 => 8,
        }
    }
}

/// The leading `key,value,0` metadata every dump carries, parsed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meta {
    pub arch: Arch,
    /// Load address of the executable in the dumped process.
    pub exe_base: u64,
    /// `Game.frame_count` when the dump was taken.
    pub sim_frame: u32,
    /// Completed `step_objects` calls this game.
    pub step_index: u32,
    /// `init`, `early1`, `early2`, `objects` or `frame_end` (the `bN-` prefix of file names is
    /// not part of it).
    pub boundary: String,
    pub build: String,
    /// `state` or `static`, if the dump says.
    pub kind: Option<String>,
}

/// A dump: metadata, ordered ranges and their bytes.
#[derive(Clone, Debug)]
pub struct Dump {
    meta_lines: Vec<(String, String)>,
    meta: Meta,
    ranges: Vec<Range>,
    /// Indices into `ranges` of the non-empty ranges, sorted by start address.
    by_start: Vec<usize>,
    data: Vec<u8>,
}

fn parse_hex(text: &str, line: usize) -> Result<u64, DumpError> {
    let t = text.trim();
    let digits = t
        .strip_prefix("0x")
        .or_else(|| t.strip_prefix("0X"))
        .unwrap_or(t);
    u64::from_str_radix(digits, 16).map_err(|_| DumpError::BadHex {
        line,
        text: text.to_string(),
    })
}

impl Dump {
    /// Read `<stem>.csv` and `<stem>.bin`. `stem` is the path without the extension.
    pub fn load(stem: &Path) -> Result<Self, DumpError> {
        let with_ext = |ext: &str| {
            let mut s = OsString::from(stem);
            s.push(ext);
            PathBuf::from(s)
        };
        let csv_path = with_ext(".csv");
        let bin_path = with_ext(".bin");
        let csv = std::fs::read_to_string(&csv_path).map_err(|source| DumpError::Io {
            path: csv_path,
            source,
        })?;
        let bin = std::fs::read(&bin_path).map_err(|source| DumpError::Io {
            path: bin_path,
            source,
        })?;
        Self::parse(&csv, bin)
    }

    /// Parse csv text and the bin bytes.
    ///
    /// The ranges must add up to exactly the length of `bin` and must not overlap each other.
    /// They need not be in address order.
    pub fn parse(csv: &str, bin: Vec<u8>) -> Result<Self, DumpError> {
        let mut meta_lines = Vec::new();
        let mut lines = csv.lines().enumerate();
        loop {
            let (i, line) = lines.next().ok_or(DumpError::MissingRangeHeader)?;
            let line_no = i + 1;
            if line.trim() == "name,start,len" {
                break;
            }
            if line.trim().is_empty() {
                continue;
            }
            // Values may themselves hold commas, so split the key off the front and the
            // trailing `0` off the back.
            let bad = || DumpError::BadMetaLine {
                line: line_no,
                text: line.to_string(),
            };
            let (key, rest) = line.split_once(',').ok_or_else(bad)?;
            let (value, zero) = rest.rsplit_once(',').ok_or_else(bad)?;
            if zero.trim() != "0" {
                return Err(bad());
            }
            meta_lines.push((key.to_string(), value.to_string()));
        }

        let meta = parse_meta(&meta_lines)?;
        // One past the highest address of the dumped process.
        let space = match meta.arch {
            Arch::X86 => Some(1u64 << 32),
            Arch::X64 => None,
        };
        let mut ranges = Vec::new();
        let mut bin_offset = 0u64;
        for (i, line) in lines {
            let line_no = i + 1;
            if line.trim().is_empty() {
                continue;
            }
            let parts: Vec<&str> = line.split(',').collect();
            let [name, start, len] = parts[..] else {
                return Err(DumpError::BadRangeRow {
                    line: line_no,
                    text: line.to_string(),
                });
            };
            let start = parse_hex(start, line_no)?;
            let len = parse_hex(len, line_no)?;
            let too_large = || DumpError::RangeTooLarge {
                line: line_no,
                name: name.to_string(),
                start,
                len,
            };
            let len32 = u32::try_from(len).map_err(|_| too_large())?;
            let end = start.checked_add(len).ok_or_else(too_large)?;
            if space.is_some_and(|top| end > top) {
                return Err(too_large());
            }
            ranges.push(Range {
                index: ranges.len(),
                name: name.to_string(),
                start,
                len: len32,
                bin_offset: usize::try_from(bin_offset).map_err(|_| too_large())?,
            });
            bin_offset += len;
        }
        if bin_offset != bin.len() as u64 {
            return Err(DumpError::SizeMismatch {
                expected: bin_offset,
                actual: bin.len() as u64,
            });
        }

        let mut by_start: Vec<usize> = ranges
            .iter()
            .filter(|r| !r.is_empty())
            .map(|r| r.index)
            .collect();
        by_start.sort_by_key(|&i| ranges[i].start);
        for pair in by_start.windows(2) {
            let (a, b) = (&ranges[pair[0]], &ranges[pair[1]]);
            if a.end() > b.start {
                return Err(DumpError::Overlap {
                    first: a.name.clone(),
                    first_start: a.start,
                    second: b.name.clone(),
                    second_start: b.start,
                });
            }
        }

        Ok(Self {
            meta_lines,
            meta,
            ranges,
            by_start,
            data: bin,
        })
    }

    /// The parsed metadata.
    pub const fn meta(&self) -> &Meta {
        &self.meta
    }

    /// The first metadata value for `key`, as written.
    pub fn meta_value(&self, key: &str) -> Option<&str> {
        self.meta_lines
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// Every metadata value for `key`, in file order (`excluded`, `omitted` and `fs_*` repeat).
    pub fn meta_values<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a str> {
        self.meta_lines
            .iter()
            .filter(move |(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// Every range, in file order.
    pub fn ranges(&self) -> &[Range] {
        &self.ranges
    }

    /// Every range called `name`, in file order.
    pub fn named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Range> {
        self.ranges.iter().filter(move |r| r.name == name)
    }

    /// The first range called `name`.
    pub fn first(&self, name: &str) -> Result<&Range, DumpError> {
        self.ranges
            .iter()
            .find(|r| r.name == name)
            .ok_or_else(|| DumpError::NoSuchRange(name.to_string()))
    }

    /// The only range called `name`; an error if there are none or several.
    pub fn only(&self, name: &str) -> Result<&Range, DumpError> {
        let mut it = self.ranges.iter().filter(|r| r.name == name);
        match (it.next(), it.next()) {
            (Some(r), None) => Ok(r),
            (None, _) => Err(DumpError::NoSuchRange(name.to_string())),
            (Some(_), Some(_)) => Err(DumpError::NotUnique {
                name: name.to_string(),
                count: self.ranges.iter().filter(|r| r.name == name).count(),
            }),
        }
    }

    /// The range's whole contents.
    pub fn bytes(&self, range: &Range) -> Result<&[u8], DumpError> {
        self.read(range, 0, range.len)
    }

    /// `len` bytes at `offset` inside `range`.
    pub fn read(&self, range: &Range, offset: u32, len: u32) -> Result<&[u8], DumpError> {
        let out_of_range = || DumpError::OutOfRange {
            name: range.name.clone(),
            offset: u64::from(offset),
            len: u64::from(len),
            range_len: range.len,
        };
        // Use this dump's own entry, so a range taken from another dump cannot read wrongly.
        let own = self.ranges.get(range.index).ok_or_else(out_of_range)?;
        if u64::from(offset) + u64::from(len) > u64::from(own.len) {
            return Err(out_of_range());
        }
        let begin = own.bin_offset + offset as usize;
        self.data
            .get(begin..begin + len as usize)
            .ok_or_else(out_of_range)
    }

    fn array_at<const N: usize>(&self, range: &Range, offset: u32) -> Result<[u8; N], DumpError> {
        let bytes = self.read(range, offset, N as u32)?;
        let mut out = [0u8; N];
        out.copy_from_slice(bytes);
        Ok(out)
    }

    /// A byte at `(range, offset)`.
    pub fn u8_at(&self, range: &Range, offset: u32) -> Result<u8, DumpError> {
        Ok(self.array_at::<1>(range, offset)?[0])
    }

    /// A little-endian `u16` at `(range, offset)`.
    pub fn u16_at(&self, range: &Range, offset: u32) -> Result<u16, DumpError> {
        Ok(u16::from_le_bytes(self.array_at(range, offset)?))
    }

    /// A little-endian `i16` at `(range, offset)`.
    pub fn i16_at(&self, range: &Range, offset: u32) -> Result<i16, DumpError> {
        Ok(i16::from_le_bytes(self.array_at(range, offset)?))
    }

    /// A little-endian `u32` at `(range, offset)`.
    pub fn u32_at(&self, range: &Range, offset: u32) -> Result<u32, DumpError> {
        Ok(u32::from_le_bytes(self.array_at(range, offset)?))
    }

    /// The process's word size.
    pub const fn arch(&self) -> Arch {
        self.meta.arch
    }

    /// Bytes in a pointer of the dumped process.
    pub const fn word(&self) -> u32 {
        self.meta.arch.word()
    }

    /// A pointer-sized little-endian word at `(range, offset)`: 4 bytes on x86, 8 on x64.
    pub fn word_at(&self, range: &Range, offset: u32) -> Result<u64, DumpError> {
        Ok(match self.arch() {
            Arch::X86 => u64::from(self.u32_at(range, offset)?),
            Arch::X64 => u64::from_le_bytes(self.array_at(range, offset)?),
        })
    }

    /// The range containing `addr`.
    fn range_containing(&self, addr: u64) -> Option<&Range> {
        let after = self
            .by_start
            .partition_point(|&i| self.ranges[i].start <= addr);
        let range = &self.ranges[*self.by_start.get(after.checked_sub(1)?)?];
        (addr < range.end()).then_some(range)
    }

    /// Resolve a pointer to the range holding it. A null or wild pointer is an error.
    pub fn resolve(&self, ptr: u64) -> Result<Located<'_>, DumpError> {
        let range = self
            .range_containing(ptr)
            .ok_or(DumpError::PointerOutside(ptr))?;
        Ok(Located {
            range,
            // Below the range's u32 length.
            offset: (ptr - range.start) as u32,
        })
    }

    /// Copy the bytes at `addr..addr + out.len()`, which may span ranges that touch. With
    /// `only` set, every byte must come from a range of that name.
    fn copy_abs(&self, addr: u64, out: &mut [u8], only: Option<&str>) -> Result<(), DumpError> {
        let len = out.len() as u32;
        let unmapped = || DumpError::Unmapped { addr, len };
        let mut done = 0usize;
        while done < out.len() {
            let cur = addr.checked_add(done as u64).ok_or_else(unmapped)?;
            let range = self.range_containing(cur).ok_or_else(unmapped)?;
            if only.is_some_and(|name| range.name != name) {
                return Err(unmapped());
            }
            // Below the range's u32 length.
            let offset = (cur - range.start) as u32;
            let n = (out.len() - done).min((range.len - offset) as usize);
            out[done..done + n].copy_from_slice(self.read(range, offset, n as u32)?);
            done += n;
        }
        Ok(())
    }

    /// `len` bytes at an absolute address. The bytes may span touching ranges.
    pub fn read_abs(&self, addr: u64, len: u32) -> Result<Vec<u8>, DumpError> {
        if len as usize > self.data.len() {
            return Err(DumpError::Unmapped { addr, len });
        }
        let mut out = vec![0; len as usize];
        self.copy_abs(addr, &mut out, None)?;
        Ok(out)
    }

    fn array_abs<const N: usize>(&self, addr: u64) -> Result<[u8; N], DumpError> {
        let mut out = [0u8; N];
        self.copy_abs(addr, &mut out, None)?;
        Ok(out)
    }

    /// A byte at an absolute address.
    pub fn u8_abs(&self, addr: u64) -> Result<u8, DumpError> {
        Ok(self.array_abs::<1>(addr)?[0])
    }

    /// A little-endian `u16` at an absolute address.
    pub fn u16_abs(&self, addr: u64) -> Result<u16, DumpError> {
        Ok(u16::from_le_bytes(self.array_abs(addr)?))
    }

    /// A little-endian `i16` at an absolute address.
    pub fn i16_abs(&self, addr: u64) -> Result<i16, DumpError> {
        Ok(i16::from_le_bytes(self.array_abs(addr)?))
    }

    /// A little-endian `u32` at an absolute address.
    pub fn u32_abs(&self, addr: u64) -> Result<u32, DumpError> {
        Ok(u32::from_le_bytes(self.array_abs(addr)?))
    }

    /// A pointer-sized little-endian word at an absolute address.
    pub fn word_abs(&self, addr: u64) -> Result<u64, DumpError> {
        Ok(match self.arch() {
            Arch::X86 => u64::from(self.u32_abs(addr)?),
            Arch::X64 => u64::from_le_bytes(self.array_abs(addr)?),
        })
    }

    /// Bytes of an object that was dumped in same-named pieces, addressed by their offset from
    /// the lowest piece's start (so an offset into the object as the game lays it out). Every
    /// byte must lie in a piece of that name: a gap between pieces is an error.
    pub fn read_named(&self, name: &str, offset: u32, len: u32) -> Result<Vec<u8>, DumpError> {
        let base = self
            .ranges
            .iter()
            .filter(|r| r.name == name)
            .map(Range::start)
            .min()
            .ok_or_else(|| DumpError::NoSuchRange(name.to_string()))?;
        let not_in_object = || DumpError::NotInObject {
            name: name.to_string(),
            offset,
            len,
        };
        let addr = base
            .checked_add(u64::from(offset))
            .ok_or_else(not_in_object)?;
        if len as usize > self.data.len() {
            return Err(not_in_object());
        }
        let mut out = vec![0; len as usize];
        self.copy_abs(addr, &mut out, Some(name))
            .map_err(|_| not_in_object())?;
        Ok(out)
    }

    /// A little-endian `u32` at `offset` in the named, possibly split, object.
    pub fn u32_named(&self, name: &str, offset: u32) -> Result<u32, DumpError> {
        let bytes = self.read_named(name, offset, 4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    /// The first pointer-sized word of the global range `name`: a global pointer.
    pub fn word_of(&self, name: &str) -> Result<u64, DumpError> {
        self.word_at(self.only(name)?, 0)
    }
}

fn parse_meta(lines: &[(String, String)]) -> Result<Meta, DumpError> {
    let get = |key: &'static str| {
        lines
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.trim())
            .ok_or(DumpError::MissingMeta(key))
    };
    let bad = |key: &'static str, value: &str| DumpError::BadMeta {
        key,
        value: value.to_string(),
    };
    let arch = match get("arch")? {
        "32" => Arch::X86,
        "64" => Arch::X64,
        other => return Err(DumpError::UnsupportedArch(other.to_string())),
    };
    let exe_base = get("exe_base")?;
    let exe_base = u64::from_str_radix(exe_base.trim_start_matches("0x"), 16)
        .map_err(|_| bad("exe_base", exe_base))?;
    let number = |key: &'static str| {
        let v = get(key)?;
        v.parse::<u32>().map_err(|_| bad(key, v))
    };
    Ok(Meta {
        arch,
        exe_base,
        sim_frame: number("sim_frame")?,
        step_index: number("step_index")?,
        boundary: get("boundary")?.to_string(),
        build: get("build")?.to_string(),
        kind: get("dump").ok().map(str::to_string),
    })
}
