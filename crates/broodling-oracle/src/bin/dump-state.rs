//! `dump-state <state .bin/.csv path, stem or dump dir> [--boundary <name>]`: decode one state
//! dump into a snapshot and print it, one line per object (see `snapshot::report`).
//!
//! Given a directory, the first state dump in name order is used (the `init` one when present),
//! or the first at `--boundary` (`init`, `objects` or `frame_end`, the end of the file name; the
//! two early steps' dumps end in `objects`).

use broodling_oracle::{Dump, Snapshot};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage: dump-state <state .bin path or dump dir> [--boundary <name>]";

/// The dump stem (path without extension) to read.
fn pick_stem(path: &Path, boundary: Option<&str>) -> Result<PathBuf, String> {
    if !path.is_dir() {
        let is_dump_file = path.extension().is_some_and(|e| e == "bin" || e == "csv");
        return Ok(if is_dump_file {
            path.with_extension("")
        } else {
            path.to_path_buf()
        });
    }
    let entries = std::fs::read_dir(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut stems: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter_map(|n| n.strip_suffix(".csv").map(str::to_string))
        .filter(|s| s.starts_with("state-"))
        .filter(|s| boundary.is_none_or(|b| s.ends_with(&format!("-{b}"))))
        .collect();
    stems.sort();
    let first = stems.into_iter().next().ok_or_else(|| {
        format!(
            "{}: no state dump{}",
            path.display(),
            boundary.map_or(String::new(), |b| format!(" at boundary {b}"))
        )
    })?;
    Ok(path.join(first))
}

fn run(args: Vec<OsString>) -> Result<String, String> {
    let mut path = None;
    let mut boundary = None;
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        if arg == "--boundary" {
            let b = it.next().ok_or(USAGE)?;
            boundary = Some(b.into_string().map_err(|_| USAGE)?);
        } else if path.replace(PathBuf::from(arg)).is_some() {
            return Err(USAGE.into());
        }
    }
    let path = path.ok_or(USAGE)?;
    let stem = pick_stem(&path, boundary.as_deref())?;
    let dump = Dump::load(&stem).map_err(|e| e.to_string())?;
    let snapshot = Snapshot::read(&dump).map_err(|e| format!("{}: {e}", stem.display()))?;
    let m = dump.meta();
    Ok(format!(
        "dump {} build={} boundary={} sim_frame={} step={}\n{snapshot}",
        stem.file_name().unwrap_or_default().to_string_lossy(),
        m.build,
        m.boundary,
        m.sim_frame,
        m.step_index,
    ))
}

fn main() -> ExitCode {
    match run(std::env::args_os().skip(1).collect()) {
        Ok(report) => {
            print!("{report}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("dump-state: {e}");
            ExitCode::from(2)
        }
    }
}
