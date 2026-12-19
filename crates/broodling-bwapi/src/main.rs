//! `broodling-bwapi`: run BWAPI 4.4 bots headlessly on top of `broodling`.

use std::path::PathBuf;
use std::time::Duration;

use broodling_bwapi::{
    BotLaunch, EndReason, LoadedMap, MatchConfig, PlayerSpec, run_external_match,
};
use broodling_lobby::{GameType, RaceChoice};

const USAGE: &str = "\
usage: broodling-bwapi --map <map.scx|map.scm|replay.rep> <players...> [options]

Players (each starts a new slot; following per-player options apply to it):
  --bot <race>               Add a BWAPI bot slot (zerg|terran|protoss|random)
    --name <name>            Display name in game and replay
    --force <n>              Team/force number (for tvb)
    --cmd <program>          Executable to spawn (sets SB_BWAPI_INSTANCE by default)
    --arg <arg>              Append an argument to --cmd (repeatable)
    --cwd <dir>              Working directory for --cmd
    --env <KEY=VALUE>        Extra environment variable for --cmd (repeatable)
    --shared-table           Register spawned bot in default BWAPI game table (stock clients)
    --instance <name>        Manual-attach SB_BWAPI_INSTANCE name (omit for default table)
  --computer <race>          Add a built-in Brood War computer AI slot
    --name <name>            Display name
    --force <n>              Team/force number

Match options:
  --game-type <type>         melee (default), 1v1, ffa, tvb
  --seed <u32>               Random seed (default: 1)
  --latency <frames>         Simulated command latency in frames, 1..=60 (default: 2)
  --max-frames <n>           Maximum frames before stopping (default: 86400)
  --replay <out.rep>         Save a playable SC:R replay (bot-only matches)
  --fixed-positions          Keep lobby player slots instead of shuffling start locations
  --complete-map-info        Enable BWAPI CompleteMapInformation
  --bot-logs                 Inherit spawned bots' stdout/stderr
  --connect-timeout <secs>   Startup connection timeout (default: 30)
  --frame0-timeout <secs>    Frame 0 (map analysis) timeout (default: 60)
  --frame-timeout <secs>     Per-frame timeout after frame 0 (default: 10)
  --end-timeout <secs>       MatchEnd teardown timeout (default: 5)
  --progress <frames>        Print progress every N frames, 0 to disable (default: 2400)";

fn main() {
    if let Err(err) = run() {
        eprintln!("error: {err}");
        std::process::exit(2);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return Ok(());
    }

    let mut map_path: Option<PathBuf> = None;
    let mut game_type = GameType::Melee;
    let mut seed: u32 = 1;
    let mut latency_frames: u32 = 2;
    let mut max_frames: u32 = 86_400;
    let mut replay_out: Option<PathBuf> = None;
    let mut fixed_positions = false;
    let mut complete_map_info = false;
    let mut inherit_stdio = false;
    let mut connect_timeout = Duration::from_secs(30);
    let mut frame0_timeout = Duration::from_secs(60);
    let mut frame_timeout = Duration::from_secs(10);
    let mut end_timeout = Duration::from_secs(5);
    let mut progress_interval: Option<u32> = Some(2_400);

    enum PendingPlayer {
        Bot {
            name: Option<String>,
            race: RaceChoice,
            force: u8,
            cmd: Option<PathBuf>,
            args: Vec<String>,
            cwd: Option<PathBuf>,
            env: Vec<(String, String)>,
            use_default_table: bool,
            instance: Option<String>,
        },
        Computer {
            name: Option<String>,
            race: RaceChoice,
            force: u8,
        },
    }

    let mut pending: Vec<PendingPlayer> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        let next = |i: &mut usize, name: &str| -> Result<String, String> {
            *i += 1;
            args.get(*i)
                .cloned()
                .ok_or_else(|| format!("missing value for {name}"))
        };
        match flag {
            "--map" => map_path = Some(PathBuf::from(next(&mut i, "--map")?)),
            "--bot" => {
                let race = parse_race(&next(&mut i, "--bot")?)?;
                pending.push(PendingPlayer::Bot {
                    name: None,
                    race,
                    force: 0,
                    cmd: None,
                    args: Vec::new(),
                    cwd: None,
                    env: Vec::new(),
                    use_default_table: false,
                    instance: None,
                });
            }
            "--computer" => {
                let race = parse_race(&next(&mut i, "--computer")?)?;
                pending.push(PendingPlayer::Computer {
                    name: None,
                    race,
                    force: 0,
                });
            }
            "--name" => {
                let val = next(&mut i, "--name")?;
                match pending.last_mut() {
                    Some(
                        PendingPlayer::Bot { name, .. } | PendingPlayer::Computer { name, .. },
                    ) => {
                        *name = Some(val);
                    }
                    None => return Err("--name must follow --bot or --computer".to_owned()),
                }
            }
            "--force" => {
                let val: u8 = next(&mut i, "--force")?
                    .parse()
                    .map_err(|_| "invalid --force value".to_owned())?;
                match pending.last_mut() {
                    Some(
                        PendingPlayer::Bot { force, .. } | PendingPlayer::Computer { force, .. },
                    ) => {
                        *force = val;
                    }
                    None => return Err("--force must follow --bot or --computer".to_owned()),
                }
            }
            "--cmd" => {
                let val = PathBuf::from(next(&mut i, "--cmd")?);
                match pending.last_mut() {
                    Some(PendingPlayer::Bot { cmd, .. }) => *cmd = Some(val),
                    _ => return Err("--cmd must follow --bot".to_owned()),
                }
            }
            "--arg" => {
                let val = next(&mut i, "--arg")?;
                match pending.last_mut() {
                    Some(PendingPlayer::Bot { args, .. }) => args.push(val),
                    _ => return Err("--arg must follow --bot".to_owned()),
                }
            }
            "--cwd" => {
                let val = PathBuf::from(next(&mut i, "--cwd")?);
                match pending.last_mut() {
                    Some(PendingPlayer::Bot { cwd, .. }) => *cwd = Some(val),
                    _ => return Err("--cwd must follow --bot".to_owned()),
                }
            }
            "--env" => {
                let raw = next(&mut i, "--env")?;
                let (k, v) = raw
                    .split_once('=')
                    .ok_or_else(|| format!("--env expects KEY=VALUE, got '{raw}'"))?;
                match pending.last_mut() {
                    Some(PendingPlayer::Bot { env, .. }) => env.push((k.to_owned(), v.to_owned())),
                    _ => return Err("--env must follow --bot".to_owned()),
                }
            }
            "--shared-table" => match pending.last_mut() {
                Some(PendingPlayer::Bot {
                    use_default_table, ..
                }) => *use_default_table = true,
                _ => return Err("--shared-table must follow --bot".to_owned()),
            },
            "--instance" => {
                let val = next(&mut i, "--instance")?;
                match pending.last_mut() {
                    Some(PendingPlayer::Bot { instance, .. }) => *instance = Some(val),
                    _ => return Err("--instance must follow --bot".to_owned()),
                }
            }
            "--game-type" => game_type = parse_game_type(&next(&mut i, "--game-type")?)?,
            "--seed" => {
                seed = next(&mut i, "--seed")?
                    .parse()
                    .map_err(|_| "invalid --seed".to_owned())?;
            }
            "--latency" => {
                latency_frames = next(&mut i, "--latency")?
                    .parse()
                    .map_err(|_| "invalid --latency".to_owned())?;
                if !(1..=60).contains(&latency_frames) {
                    return Err("--latency must be between 1 and 60".to_owned());
                }
            }
            "--max-frames" => {
                max_frames = next(&mut i, "--max-frames")?
                    .parse()
                    .map_err(|_| "invalid --max-frames".to_owned())?;
            }
            "--replay" => replay_out = Some(PathBuf::from(next(&mut i, "--replay")?)),
            "--fixed-positions" => fixed_positions = true,
            "--complete-map-info" => complete_map_info = true,
            "--bot-logs" => inherit_stdio = true,
            "--connect-timeout" => {
                connect_timeout =
                    parse_timeout(&next(&mut i, "--connect-timeout")?, "--connect-timeout")?;
            }
            "--frame0-timeout" => {
                frame0_timeout =
                    parse_timeout(&next(&mut i, "--frame0-timeout")?, "--frame0-timeout")?;
            }
            "--frame-timeout" => {
                frame_timeout =
                    parse_timeout(&next(&mut i, "--frame-timeout")?, "--frame-timeout")?;
            }
            "--end-timeout" => {
                end_timeout = parse_timeout(&next(&mut i, "--end-timeout")?, "--end-timeout")?;
            }
            "--progress" => {
                let n: u32 = next(&mut i, "--progress")?
                    .parse()
                    .map_err(|_| "invalid --progress".to_owned())?;
                progress_interval = (n > 0).then_some(n);
            }
            other => return Err(format!("unknown argument '{other}'\n\n{USAGE}")),
        }
        i += 1;
    }

    let map_path = map_path.ok_or_else(|| format!("--map is required\n\n{USAGE}"))?;
    if pending.is_empty() {
        return Err(format!("at least one --bot is required\n\n{USAGE}"));
    }

    let mut players: Vec<PlayerSpec> = Vec::with_capacity(pending.len());
    for (idx, p) in pending.into_iter().enumerate() {
        match p {
            PendingPlayer::Bot {
                name,
                race,
                force,
                cmd,
                args,
                cwd,
                env,
                use_default_table,
                instance,
            } => {
                let default_name = cmd
                    .as_ref()
                    .and_then(|c| c.file_stem())
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| format!("Bot {}", idx + 1));
                let launch = match cmd {
                    Some(program) => {
                        if instance.is_some() {
                            return Err("--instance cannot be combined with --cmd".to_owned());
                        }
                        BotLaunch::Spawn {
                            program,
                            args,
                            cwd,
                            env,
                            inherit_stdio,
                            use_default_table,
                        }
                    }
                    None => {
                        if !args.is_empty() || cwd.is_some() || !env.is_empty() || use_default_table
                        {
                            return Err(
                                "--arg, --cwd, --env, and --shared-table require --cmd".to_owned()
                            );
                        }
                        BotLaunch::Manual { instance }
                    }
                };
                players.push(PlayerSpec::Bot {
                    name: name.unwrap_or(default_name),
                    race,
                    force,
                    launch,
                });
            }
            PendingPlayer::Computer { name, race, force } => {
                players.push(PlayerSpec::Computer {
                    name: name.unwrap_or_else(|| format!("Computer {}", idx + 1)),
                    race,
                    force,
                });
            }
        }
    }

    let map = LoadedMap::load(&map_path)?;
    let mut cfg = MatchConfig::new(map, players);
    cfg.game_type = game_type;
    cfg.seed = seed;
    cfg.latency_frames = latency_frames.max(1);
    cfg.max_frames = max_frames;
    cfg.replay_out = replay_out.clone();
    cfg.fixed_positions = fixed_positions;
    cfg.allow_complete_map_info = complete_map_info;
    cfg.initial_complete_map_info = complete_map_info;
    cfg.connect_timeout = connect_timeout;
    cfg.frame0_timeout = frame0_timeout;
    cfg.frame_timeout = frame_timeout;
    cfg.end_timeout = end_timeout;
    cfg.progress_interval = progress_interval;

    let outcome = run_external_match(&cfg)?;
    let secs = outcome.wall_time.as_secs_f64();
    let fps = f64::from(outcome.frames) / secs.max(1e-6);
    println!(
        "match finished: {:?} after {} frames in {:.2}s ({:.0} fps, {:.1}x real-time)",
        outcome.reason,
        outcome.frames,
        secs,
        fps,
        fps / 23.81,
    );
    for p in &outcome.players {
        let status = match p.result {
            3 => "VICTORY",
            2 => "DEFEAT",
            1 => "DROPPED",
            _ => "PLAYING",
        };
        println!(
            "  slot {} {:<18} {:<7} {:<8} cmds={}/{} res={}/{} score=u:{} k:{} b:{} r:{}",
            p.game_slot,
            p.name,
            race_name(p.race),
            status,
            p.accepted_commands,
            p.rejected_commands,
            p.minerals,
            p.gas,
            p.unit_score,
            p.kill_score,
            p.building_score,
            p.razing_score,
        );
        if p.rejected_commands > 0 {
            println!(
                "    rejections={:?} max_batch={}",
                p.rejection_reasons, p.largest_command_batch
            );
        }
    }
    if let Some(path) = replay_out {
        if outcome.replay_bytes.is_some() {
            println!("replay written to {}", path.display());
        } else {
            eprintln!("note: replay recording is only supported for bot-only matches");
        }
    }
    match outcome.reason {
        EndReason::Victory | EndReason::FrameLimit => Ok(()),
        EndReason::Disconnected => Err("match ended because all bots disconnected".to_owned()),
        EndReason::Inexact(detail) => Err(format!("simulation marked inexact: {detail}")),
    }
}

fn parse_race(s: &str) -> Result<RaceChoice, String> {
    match s.to_ascii_lowercase().as_str() {
        "z" | "zerg" => Ok(RaceChoice::Zerg),
        "t" | "terran" => Ok(RaceChoice::Terran),
        "p" | "protoss" => Ok(RaceChoice::Protoss),
        "r" | "random" => Ok(RaceChoice::Random),
        other => Err(format!(
            "unknown race '{other}' (expected zerg, terran, protoss, or random)"
        )),
    }
}

fn parse_game_type(s: &str) -> Result<GameType, String> {
    match s.to_ascii_lowercase().as_str() {
        "melee" => Ok(GameType::Melee),
        "1v1" | "one-on-one" => Ok(GameType::OneOnOne),
        "ffa" => Ok(GameType::FreeForAll),
        "tvb" | "top-vs-bottom" => Ok(GameType::TopVsBottom),
        other => Err(format!(
            "unknown game type '{other}' (expected melee, 1v1, ffa, or tvb)"
        )),
    }
}

fn parse_timeout(s: &str, flag: &str) -> Result<Duration, String> {
    let secs: u64 = s.parse().map_err(|_| format!("invalid {flag}"))?;
    if secs > 86_400 {
        return Err(format!("{flag} must be at most 86400 seconds"));
    }
    Ok(Duration::from_secs(secs))
}

fn race_name(id: u8) -> &'static str {
    match id {
        0 => "Zerg",
        1 => "Terran",
        2 => "Protoss",
        _ => "Unknown",
    }
}
