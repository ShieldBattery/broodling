//! Generates the committed seed corpus under `fuzz/seeds/<target>/`.
//!
//! Seeds come from small replays in `../../broodrep/broodrep/testdata`, fixtures broodrep itself
//! commits. Anything over `MAX_SEED_SIZE` is skipped. Other replays can be dropped into a seed
//! directory locally; only `.seed` files are tracked. `load_replay` and `start_game` get the
//! whole replay, `decode_commands` the raw command section and `read_map` the embedded CHK.
//!
//! Seed files use a `.seed` extension, as in broodrep, so they stay plain git files.
//!
//! Run with `cargo run --bin seed_gen` from `fuzz/`.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use broodrep::{Replay, ReplaySection};

const MAX_SEED_SIZE: usize = 128 * 1024;

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let sources = [root.join("../../broodrep/broodrep/testdata")];
    let seeds = root.join("seeds");
    let targets = ["load_replay", "start_game", "decode_commands", "read_map"];
    for target in targets {
        fs::create_dir_all(seeds.join(target)).expect("create seed dir");
    }

    for dir in sources {
        let Ok(entries) = fs::read_dir(&dir) else {
            println!("note: {} is missing, skipped", dir.display());
            continue;
        };
        let mut paths: Vec<PathBuf> = entries
            .map(|e| e.expect("read dir entry").path())
            .filter(|p| p.extension().is_some_and(|ext| ext == "rep"))
            .collect();
        paths.sort();
        for path in paths {
            let name = path.file_stem().expect("file stem").to_string_lossy();
            let bytes = fs::read(&path).expect("read replay");
            if bytes.len() > MAX_SEED_SIZE {
                println!("skipping {name}: {} bytes", bytes.len());
                continue;
            }
            for target in ["load_replay", "start_game"] {
                write_seed(&seeds.join(target), &format!("{name}.seed"), &bytes);
            }
            let Ok(mut replay) = Replay::new(Cursor::new(&bytes[..])) else {
                continue;
            };
            let sections = [
                (ReplaySection::Commands, "decode_commands", "commands"),
                (ReplaySection::MapData, "read_map", "chk"),
            ];
            for (section, target, suffix) in sections {
                if let Ok(Some(data)) = replay.read_raw_section(section)
                    && !data.is_empty()
                    && data.len() <= MAX_SEED_SIZE
                {
                    write_seed(&seeds.join(target), &format!("{name}.{suffix}.seed"), &data);
                }
            }
        }
    }
}

fn write_seed(dir: &Path, file: &str, data: &[u8]) {
    fs::write(dir.join(file), data).unwrap_or_else(|e| panic!("write {file}: {e}"));
}
