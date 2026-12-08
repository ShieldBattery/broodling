//! The command line of `broodling-survey`, parsed by hand.

use std::path::PathBuf;

use broodling_survey::mining::Boost;
use broodling_survey::replay::Subject;
use broodling_survey::{Options, Race};

pub const USAGE: &str = "\
usage:
  broodling-survey <map.scx|.scm> [--race terran,protoss,zerg] [--boost none|return|both]
                   [--setup on|off] [--workers 4,9,18] [--base 1,3] [--threads N]
                   [--json <file>] [--out <file>]
  broodling-survey replay <map> --base N --race R
                   (--patch P [--boost none|return|both | --setup on] | --workers W [--frames F])
                   --out <file.rep>

The first form measures every base of the map and prints a report. Bases and patches are
numbered from 1, as in the report. --setup off leaves out the setup (each patch timed again
with the worker first moved beside it where that puts it on a faster path), which adds about
half again to a survey's time. In a replay, --setup on plays a patch's setup.";

/// A survey of a whole map.
#[derive(Debug)]
pub struct SurveyArgs {
    pub map: PathBuf,
    pub options: Options,
    pub json: Option<PathBuf>,
    pub out: Option<PathBuf>,
}

/// A replay of one base.
#[derive(Debug)]
pub struct ReplayArgs {
    pub map: PathBuf,
    /// The base's index (from 0).
    pub base: usize,
    pub race: Race,
    pub subject: Subject,
    pub frames: u32,
    pub out: PathBuf,
}

#[derive(Debug)]
pub enum Command {
    Survey(SurveyArgs),
    Replay(ReplayArgs),
    Help,
}

fn list<T>(flag: &str, value: &str, parse: impl Fn(&str) -> Option<T>) -> Result<Vec<T>, String> {
    let items: Option<Vec<T>> = value.split(',').map(|s| parse(s.trim())).collect();
    items
        .filter(|v| !v.is_empty())
        .ok_or_else(|| format!("bad value for {flag}: {value:?}"))
}

fn number(flag: &str, value: &str) -> Result<usize, String> {
    value
        .parse()
        .map_err(|_| format!("bad value for {flag}: {value:?}"))
}

fn one_based(flag: &str, value: &str) -> Result<usize, String> {
    match number(flag, value)? {
        0 => Err(format!("{flag} counts from 1, not 0")),
        n => Ok(n - 1),
    }
}

fn race(s: &str) -> Option<Race> {
    match s.to_ascii_lowercase().as_str() {
        "terran" | "t" => Some(Race::Terran),
        "protoss" | "p" => Some(Race::Protoss),
        "zerg" | "z" => Some(Race::Zerg),
        _ => None,
    }
}

fn on_off(flag: &str, value: &str) -> Result<bool, String> {
    match value {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err(format!("bad value for {flag}: {value:?} (on or off)")),
    }
}

fn boost(value: &str) -> Result<Boost, String> {
    match value {
        "none" => Ok(Boost::None),
        "return" => Ok(Boost::ReturnCargo),
        "both" => Ok(Boost::Both),
        _ => Err(format!(
            "bad value for --boost: {value:?} (none, return or both)"
        )),
    }
}

/// Splits a command line into its flags, in order, and the arguments that are not flags.
/// Flags with their values, and the other arguments.
type Split<'a> = (Vec<(&'a str, &'a str)>, Vec<&'a str>);

fn split(args: &[String]) -> Result<Split<'_>, String> {
    let (mut flags, mut rest) = (Vec::new(), Vec::new());
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a.starts_with("--") {
            let value = it.next().ok_or_else(|| format!("{a} needs a value"))?;
            if flags.iter().any(|&(f, _)| f == a) {
                return Err(format!("{a} is given twice"));
            }
            flags.push((a.as_str(), value.as_str()));
        } else {
            rest.push(a.as_str());
        }
    }
    Ok((flags, rest))
}

/// Parses the arguments after the program name.
pub fn parse(args: &[String]) -> Result<Command, String> {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        return Ok(Command::Help);
    }
    let replay = args.first().is_some_and(|a| a == "replay");
    let (flags, rest) = split(if replay { &args[1..] } else { args })?;
    let map = match rest.as_slice() {
        [map] => PathBuf::from(map),
        [] => return Err("no map given".to_owned()),
        [_, extra, ..] => return Err(format!("unexpected argument {extra:?}")),
    };
    if replay {
        parse_replay(map, &flags).map(Command::Replay)
    } else {
        parse_survey(map, &flags).map(Command::Survey)
    }
}

fn parse_survey(map: PathBuf, flags: &[(&str, &str)]) -> Result<SurveyArgs, String> {
    let mut args = SurveyArgs {
        map,
        options: Options::default(),
        json: None,
        out: None,
    };
    for &(flag, value) in flags {
        match flag {
            "--race" => args.options.races = list(flag, value, race)?,
            "--boost" => args.options.boost = boost(value)?,
            "--setup" => args.options.setup = on_off(flag, value)?,
            "--workers" => {
                let counts = list(flag, value, |s| s.parse().ok().filter(|&n| n > 0))?;
                args.options.workers = Some(counts);
            }
            "--base" => {
                let bases: Result<Vec<usize>, String> = value
                    .split(',')
                    .map(|s| one_based(flag, s.trim()))
                    .collect();
                args.options.bases = Some(bases?);
            }
            "--threads" => {
                args.options.threads = match number(flag, value)? {
                    0 => return Err("--threads needs at least 1".to_owned()),
                    n => n,
                }
            }
            "--json" => args.json = Some(value.into()),
            "--out" => args.out = Some(value.into()),
            _ => return Err(format!("unknown flag {flag}")),
        }
    }
    Ok(args)
}

fn parse_replay(map: PathBuf, flags: &[(&str, &str)]) -> Result<ReplayArgs, String> {
    let get = |name: &str| flags.iter().find(|f| f.0 == name).map(|f| f.1);
    for &(flag, _) in flags {
        let known = [
            "--base",
            "--race",
            "--patch",
            "--boost",
            "--setup",
            "--workers",
            "--frames",
            "--out",
        ];
        if !known.contains(&flag) {
            return Err(format!("unknown flag {flag}"));
        }
    }
    let need = |name: &str| get(name).ok_or_else(|| format!("replay needs {name}"));
    let base = one_based("--base", need("--base")?)?;
    let race = race(need("--race")?).ok_or("bad value for --race")?;
    let out = PathBuf::from(need("--out")?);
    let boost_flag = get("--boost").map(boost).transpose()?;
    let setup_flag = get("--setup").map(|v| on_off("--setup", v)).transpose()?;
    let subject = match (get("--patch"), get("--workers")) {
        (Some(patch), None) => {
            let patch = u16::try_from(one_based("--patch", patch)?)
                .map_err(|_| "bad value for --patch".to_owned())?;
            match (setup_flag, boost_flag) {
                (Some(true), Some(_)) => {
                    return Err("--setup on plays no commands: leave out --boost".to_owned());
                }
                (Some(true), None) => Subject::Setup(patch),
                _ => Subject::Patch(patch, boost_flag.unwrap_or(Boost::ReturnCargo)),
            }
        }
        (None, Some(workers)) => {
            if boost_flag.is_some() || setup_flag.is_some() {
                return Err("--boost and --setup go with --patch, not --workers".to_owned());
            }
            match number("--workers", workers)? {
                0 => return Err("--workers needs at least 1".to_owned()),
                n => Subject::Workers(n),
            }
        }
        _ => return Err("replay needs one of --patch or --workers".to_owned()),
    };
    let frames = match get("--frames") {
        None => 5000,
        Some(_) if !matches!(subject, Subject::Workers(_)) => {
            return Err("--frames goes with --workers".to_owned());
        }
        Some(f) => u32::try_from(number("--frames", f)?)
            .map_err(|_| "bad value for --frames".to_owned())?,
    };
    Ok(ReplayArgs {
        map,
        base,
        race,
        subject,
        frames,
        out,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> Result<Command, String> {
        let args: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        parse(&args)
    }

    fn survey(line: &str) -> SurveyArgs {
        match parsed(line).expect("parses") {
            Command::Survey(s) => s,
            other => panic!("not a survey: {other:?}"),
        }
    }

    #[test]
    fn a_survey_takes_its_options() {
        let a = survey(
            "m.scx --race zerg,t --boost both --setup off --workers 4,9 --base 1,3 --threads 2 \
             --json j.json --out o.txt",
        );
        assert_eq!(a.map, PathBuf::from("m.scx"));
        assert_eq!(a.options.races, [Race::Zerg, Race::Terran]);
        assert_eq!(a.options.boost, Boost::Both);
        assert!(!a.options.setup);
        assert_eq!(a.options.workers, Some(vec![4, 9]));
        assert_eq!(a.options.bases, Some(vec![0, 2]));
        assert_eq!(a.options.threads, 2);
        assert_eq!(a.json, Some(PathBuf::from("j.json")));
        assert_eq!(a.out, Some(PathBuf::from("o.txt")));
    }

    #[test]
    fn a_survey_defaults() {
        let a = survey("m.scm");
        assert_eq!(a.options.races, Race::ALL);
        assert_eq!(a.options.boost, Boost::ReturnCargo);
        assert!(a.options.setup);
        assert_eq!(a.options.workers, None);
        assert_eq!(a.options.bases, None);
    }

    #[test]
    fn bad_input_is_an_error() {
        for line in [
            "",
            "m.scx --nope 1",
            "m.scx --race orc",
            "m.scx --boost lots",
            "m.scx --setup yes",
            "m.scx --base 0",
            "m.scx --threads 0",
            "m.scx --workers 4,x",
            "m.scx --race",
            "m.scx --race zerg --race zerg",
            "a.scx b.scx",
        ] {
            assert!(parsed(line).is_err(), "{line:?} should not parse");
        }
    }

    #[test]
    fn a_replay_is_of_a_patch_or_workers() {
        let Ok(Command::Replay(r)) = parsed("replay m.scx --base 2 --race p --patch 3 --out o.rep")
        else {
            panic!("not a replay");
        };
        assert_eq!((r.base, r.race), (1, Race::Protoss));
        assert_eq!(r.subject, Subject::Patch(2, Boost::ReturnCargo));
        let Ok(Command::Replay(r)) =
            parsed("replay m.scx --base 1 --race z --workers 9 --frames 300 --out o.rep")
        else {
            panic!("not a replay");
        };
        assert_eq!((r.subject, r.frames), (Subject::Workers(9), 300));
        let Ok(Command::Replay(r)) =
            parsed("replay m.scx --base 1 --race z --patch 2 --setup on --out o.rep")
        else {
            panic!("not a replay");
        };
        assert_eq!(r.subject, Subject::Setup(1));
        for line in [
            "replay m.scx --base 1 --race z --out o.rep",
            "replay m.scx --base 1 --race z --patch 1 --workers 2 --out o.rep",
            "replay m.scx --base 1 --race z --workers 2 --boost both --out o.rep",
            "replay m.scx --base 1 --race z --patch 1 --frames 9 --out o.rep",
            "replay m.scx --base 1 --race z --patch 1 --setup on --boost none --out o.rep",
            "replay m.scx --base 1 --race z --patch 1 --setup on --frames 9 --out o.rep",
            "replay m.scx --base 1 --race z --workers 2 --setup on --out o.rep",
            "replay m.scx --base 1 --race z --patch 1",
            "replay m.scx --race z --patch 1 --out o.rep",
        ] {
            assert!(parsed(line).is_err(), "{line:?} should not parse");
        }
    }

    #[test]
    fn help_is_asked_for() {
        assert!(matches!(parsed("--help"), Ok(Command::Help)));
    }
}
