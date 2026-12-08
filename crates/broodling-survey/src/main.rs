//! `broodling-survey`: how fast each base of a map mines, measured by playing it.

mod args;

use std::io::{IsTerminal, Write};
use std::path::Path;
use std::process::ExitCode;

use args::{Command, ReplayArgs, SurveyArgs};
use broodling_survey::{SurveyMap, json, replay, report, survey};

fn load(path: &Path) -> Result<SurveyMap, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    SurveyMap::from_map_file(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn write(path: &Path, contents: impl AsRef<[u8]>) -> Result<(), String> {
    std::fs::write(path, contents).map_err(|e| format!("{}: {e}", path.display()))
}

fn run_survey(args: SurveyArgs) -> Result<(), String> {
    let map = load(&args.map)?;
    let tty = std::io::stderr().is_terminal();
    let progress = |done: usize, total: usize| {
        if tty {
            let mut err = std::io::stderr().lock();
            let _ = write!(err, "\r{done}/{total} bases measured");
            if done == total {
                let _ = writeln!(err);
            }
        }
    };
    let result = survey::survey(&map, &args.options, &progress);
    if result.bases.is_empty() {
        return Err("the map has no base to survey (check --base)".to_owned());
    }
    let name = args.map.file_name().map_or_else(
        || args.map.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let text = format!("{name}\n{}", report::text(&result));
    match &args.out {
        Some(path) => write(path, text)?,
        None => print!("{text}"),
    }
    if let Some(path) = &args.json {
        write(path, json::survey(&result))?;
    }
    Ok(())
}

fn run_replay(args: ReplayArgs) -> Result<(), String> {
    let map = load(&args.map)?;
    let replayed = replay::replay(&map, args.base, args.race, &args.subject, args.frames)?;
    write(&args.out, &replayed.bytes)?;
    println!("wrote {}: {}", args.out.display(), replayed.summary());
    Ok(())
}

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let command = match args::parse(&argv) {
        Ok(Command::Help) => {
            println!("{}", args::USAGE);
            return ExitCode::SUCCESS;
        }
        Ok(c) => c,
        Err(e) => {
            eprintln!("broodling-survey: {e}\n\n{}", args::USAGE);
            return ExitCode::from(2);
        }
    };
    let result = match command {
        Command::Survey(a) => run_survey(a),
        Command::Replay(a) => run_replay(a),
        Command::Help => Ok(()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("broodling-survey: {e}");
            ExitCode::FAILURE
        }
    }
}
