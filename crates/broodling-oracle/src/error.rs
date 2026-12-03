//! The one error type of the crate. Dumps come from outside, so every way a read can go wrong is
//! a value here rather than a panic.

use std::path::PathBuf;

/// Why a dump could not be read or a field could not be located in it.
#[derive(Debug, thiserror::Error)]
pub enum DumpError {
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("csv has no `name,start,len` header line")]
    MissingRangeHeader,
    #[error("csv line {line}: not a `key,value,0` metadata line: {text:?}")]
    BadMetaLine { line: usize, text: String },
    #[error("csv line {line}: not a `name,start,len` row: {text:?}")]
    BadRangeRow { line: usize, text: String },
    #[error("csv line {line}: bad hex number {text:?}")]
    BadHex { line: usize, text: String },
    #[error(
        "csv line {line}: range {name} at {start:#x}+{len:#x} is over 4 GiB or past the address space"
    )]
    RangeTooLarge {
        line: usize,
        name: String,
        start: u64,
        len: u64,
    },
    #[error("metadata key {0:?} is missing")]
    MissingMeta(&'static str),
    #[error("metadata {key:?} has a bad value {value:?}")]
    BadMeta { key: &'static str, value: String },
    #[error("dump is for a {0}-bit game; dumps are 32-bit or 64-bit")]
    UnsupportedArch(String),
    #[error("no record layout for {0:?} dumps yet")]
    NoLayout(crate::dump::Arch),
    #[error("the ranges add up to {expected} bytes but the bin file holds {actual}")]
    SizeMismatch { expected: u64, actual: u64 },
    #[error("ranges {first} ({first_start:#x}) and {second} ({second_start:#x}) overlap")]
    Overlap {
        first: String,
        first_start: u64,
        second: String,
        second_start: u64,
    },
    #[error("no range named {0:?}")]
    NoSuchRange(String),
    #[error("expected exactly one range named {name:?}, found {count}")]
    NotUnique { name: String, count: usize },
    #[error(
        "read of {len} bytes at offset {offset:#x} runs past range {name} ({range_len:#x} long)"
    )]
    OutOfRange {
        name: String,
        offset: u64,
        len: u64,
        range_len: u32,
    },
    #[error("address {addr:#x}+{len} is not covered by the dumped ranges")]
    Unmapped { addr: u64, len: u32 },
    #[error("read at offset {offset:#x}+{len} is not inside the pieces of object {name:?}")]
    NotInObject { name: String, offset: u32, len: u32 },
    #[error("pointer {0:#x} is outside every dumped range")]
    PointerOutside(u64),
    #[error("unit pool: {0}")]
    UnitPool(String),
    #[error("{what}: pointer {ptr:#x} is not the start of a unit slot")]
    NotAUnit { what: String, ptr: u64 },
    #[error("{what}: list does not terminate (cycle or longer than the pool)")]
    ListCycle { what: String },
    #[error("{pool} pool: {msg}")]
    Pool { pool: &'static str, msg: String },
    #[error("{what}: pointer {ptr:#x} is not the start of a {pool} slot")]
    NotInPool {
        pool: &'static str,
        what: String,
        ptr: u64,
    },
    #[error("sprite position decoding: {0}")]
    SpritePosition(String),
}
