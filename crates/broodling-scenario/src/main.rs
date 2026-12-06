//! `broodling-scenario <scenario> <out.rep> [maps folder]`: writes a scenario's replay. The base
//! map is read from the game's own map folder, by default that of a standard install.

use broodling_scenario::DEFAULT_MAPS;
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(input), Some(output)) = (args.first(), args.get(1)) else {
        eprintln!("usage: broodling-scenario <scenario> <out.rep> [maps folder]");
        return ExitCode::from(2);
    };
    let maps = PathBuf::from(args.get(2).map_or(DEFAULT_MAPS, String::as_str));
    match run(input, output, &maps) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{input}: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(input: &str, output: &str, maps: &std::path::Path) -> Result<(), String> {
    let text = std::fs::read_to_string(input).map_err(|e| e.to_string())?;
    let replay = broodling_scenario::build_from_text(&text, maps).map_err(|e| e.to_string())?;
    std::fs::write(output, replay).map_err(|e| format!("{output}: {e}"))
}
