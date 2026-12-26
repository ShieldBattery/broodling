//! Turns recorded event streams (`broodling events`, `docs/events.md`) into other forms.
//!
//! - `broodling-event-tools parquet <file or dir>... --out <dir>`: every game's rows in one set
//!   of Parquet tables, each row with its game's name. A folder stands for every stream under it.
//! - `broodling-event-tools json <file>`: one game's records as JSON lines, to standard output.

use broodling_event_schema::EXTENSION;
use broodling_event_tools::{Dataset, Game, read_game, write_json};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage: broodling-event-tools parquet <file or dir>... --out <dir>\n\
                     \x20      broodling-event-tools json <file>";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.split_first() {
        Some((command, rest)) if command == "parquet" => parquet(rest),
        Some((command, [file])) if command == "json" => json(Path::new(file)),
        _ => Err(USAGE.to_string()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn read(path: &Path) -> Result<Game, String> {
    let name = path.display();
    let game = File::open(path)
        .and_then(|f| read_game(BufReader::new(f)))
        .map_err(|e| format!("{name}: {e}"))?;
    if let Some(version) = &game.newer {
        eprintln!("{name}: written with schema {version}; what that added is left out");
    }
    Ok(game)
}

fn json(path: &Path) -> Result<(), String> {
    let game = read(path)?;
    let mut out = BufWriter::new(io::stdout().lock());
    match write_json(&mut out, &game).and_then(|()| out.flush()) {
        // Whatever reads the lines has seen enough.
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        result => result.map_err(|e| e.to_string()),
    }
}

/// Every stream under `dir`.
fn streams_under(dir: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            streams_under(&path, out)?;
        } else if path.to_string_lossy().ends_with(&format!(".{EXTENSION}")) {
            out.push(path);
        }
    }
    Ok(())
}

/// A game's name: its file's, without the extension.
fn game_name(path: &Path) -> String {
    let file = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    match file.strip_suffix(&format!(".{EXTENSION}")) {
        Some(name) => name.to_string(),
        None => file,
    }
}

fn parquet(args: &[String]) -> Result<(), String> {
    let (mut files, mut out) = (Vec::new(), None);
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let path = Path::new(arg);
        if arg == "--out" {
            out = Some(PathBuf::from(it.next().ok_or("--out needs a folder")?));
        } else if path.is_dir() {
            streams_under(path, &mut files).map_err(|e| format!("{arg}: {e}"))?;
        } else {
            files.push(path.to_path_buf());
        }
    }
    let out = out.ok_or(USAGE)?;
    if files.is_empty() {
        return Err(format!("no .{EXTENSION} files named"));
    }
    files.sort();
    let failed = |e: io::Error| format!("{}: {e}", out.display());
    let mut dataset = Dataset::create(&out).map_err(failed)?;
    // Games of one name in different folders each keep their rows apart.
    let mut seen = BTreeMap::<String, usize>::new();
    let mut unread = 0;
    for path in &files {
        let game = match read(path) {
            Ok(game) => game,
            Err(message) => {
                eprintln!("{message}");
                unread += 1;
                continue;
            }
        };
        let mut name = game_name(path);
        let n = seen.entry(name.clone()).or_default();
        *n += 1;
        if *n > 1 {
            name = format!("{name}-{n}");
        }
        dataset.add(&name, &game).map_err(failed)?;
    }
    dataset.finish().map_err(failed)?;
    println!("{}: {} games", out.display(), files.len() - unread);
    if unread > 0 {
        return Err(format!("{unread} files could not be read"));
    }
    Ok(())
}
