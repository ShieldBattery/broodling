//! `broodling-survey`: how fast each base of a map mines, measured by playing it.

mod args;

use std::io::{IsTerminal, Write};
use std::path::Path;
use std::process::ExitCode;

use args::{Command, ReplayArgs, Subject, SurveyArgs};
use broodling_survey::boost::Legs;
use broodling_survey::mining::{Boost, patch_rate, play};
use broodling_survey::{Field, SurveyMap, field, json, report, survey};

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

fn legs(boost: Boost) -> Legs {
    match boost {
        Boost::None => Legs::NONE,
        Boost::ReturnCargo => Legs::RETURN,
        Boost::Both => Legs::BOTH,
    }
}

fn run_replay(args: ReplayArgs) -> Result<(), String> {
    let map = load(&args.map)?;
    let bases = map.bases();
    let base = bases
        .get(args.base)
        .ok_or_else(|| format!("the map has {} bases, not {}", bases.len(), args.base + 1))?;
    let seed = 1;
    let (played, what): (Field, String) = match args.subject {
        Subject::Patch(patch, boost) => {
            if usize::from(patch) >= base.minerals.len() {
                return Err(format!("the base has {} patches", base.minerals.len()));
            }
            let field = map
                .field(base, args.race, 1, seed)
                .map_err(|e| e.to_string())?;
            let (rate, played) = patch_rate(&field, patch, legs(boost));
            let what = rate.map_or("no two deposits".to_owned(), |r| {
                format!(
                    "{:.1} frames a trip, {:.1} minerals a minute",
                    r.frames_per_trip, r.per_minute
                )
            });
            (played, what)
        }
        Subject::Workers(workers) => {
            let mut field = map
                .field(base, args.race, workers, seed)
                .map_err(|e| e.to_string())?;
            field.send_all();
            let until = field.game.frame + args.frames;
            play(&mut field, until);
            (field, format!("{workers} workers"))
        }
    };
    let replay = played.replay(&map).map_err(|e| e.to_string())?;
    let replayed = field::replay_gathers(&replay).map_err(|e| e.to_string())?;
    let played_gathers = (played.gathered(), played.gathered_gas());
    if replayed != played_gathers {
        return Err(format!(
            "the replay gathers {replayed:?} (minerals, gas) but the field gathered \
             {played_gathers:?}: it was not written"
        ));
    }
    write(&args.out, &replay)?;
    println!(
        "wrote {}: {what}, {} frames, {} minerals gathered",
        args.out.display(),
        played.game.frame,
        played_gathers.0
    );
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
