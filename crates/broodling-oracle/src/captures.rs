//! The captures on disk: every folder under `assets/oracle` that holds a replay and dumps, either
//! directly or in a `dumps/` folder, and the dumps each one has. Captures from the 64-bit client
//! sit in `assets/oracle/x64` and are named `x64/<folder>`.
//!
//! Dumps are named `state-f<frame>-s<step>-b<n>-<boundary>` (brooddump's full dump): `frame` is
//! the game's frame counter, `step` the number of object steps run, which leads the counter by
//! two once the frame loop has started.

use broodling_core::ruleset::ClientBuild;
use std::path::{Path, PathBuf};

/// How the real game played a capture's replay (`docs/spec/live-vs-replay.md` 1), from the
/// `mode` file `tools/capture.ps1` writes: `stock` or `sb-playback`. A capture without one is
/// stock, as every capture was before the file existed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackMode {
    /// The unmodified client: `is_replay` set, `is_multiplayer` clear.
    Stock,
    /// As ShieldBattery plays a replay: `is_multiplayer` set too, with its init and dispatch.
    ShieldBattery,
}

impl PlaybackMode {
    /// The setup a replay's loader made (which plays a ShieldBattery replay as ShieldBattery
    /// does), as this mode plays it, on the 32-bit client (a 64-bit capture's run then sets
    /// [`Capture::client`]).
    pub fn apply(
        self,
        setup: broodling_core::setup::GameSetup,
    ) -> broodling_core::setup::GameSetup {
        let mut setup = match self {
            Self::Stock => setup.into_stock_playback(),
            Self::ShieldBattery => setup,
        };
        setup.client = broodling_core::ruleset::ClientBuild::Bits32;
        setup
    }

    /// How to load a replay the real game played in this mode at replay speed `speed` (the speed
    /// setting and the multiplier): malformed or not, since the game plays it, and with its
    /// trigger waits counted down as that playback counts them (`map-settings.md` 6). Stock
    /// playback counts them by the replay speed; ShieldBattery's counts them as the game was
    /// played, whatever the speed.
    pub fn load_options(self, speed: (u8, u32)) -> broodling_load::LoadOptions {
        broodling_load::LoadOptions {
            accept_malformed: true,
            replay_speed: match self {
                Self::Stock => Some(speed),
                Self::ShieldBattery => None,
            },
        }
    }

    /// The commands the real game ran when it played `loaded` in this mode: the replay's, as
    /// that playback's reader gives them. brooddump's ShieldBattery playback runs ShieldBattery's
    /// reader whatever the replay (`docs/spec/live-vs-replay.md` 4). Stock playback runs SC:R's,
    /// and for a held batch past 512 bytes ran what its static buffers held, which the loader
    /// does not follow and [`crate::stale`] does.
    pub fn commands(
        self,
        loaded: &mut broodling_load::LoadedReplay,
    ) -> Result<Vec<broodling_core::command::FrameCommands>, String> {
        let decode = |e: broodling_load::LoadError| format!("commands decode: {e}");
        match self {
            Self::ShieldBattery => loaded
                .commands_read_by(broodling_load::Reader::ShieldBattery)
                .map_err(decode),
            Self::Stock => {
                let mut batches = loaded
                    .commands_read_by(broodling_load::Reader::Stock)
                    .map_err(decode)?;
                let raw = loaded.raw_commands().map_err(decode)?;
                let users = broodling_load::UserMap::from_slots(loaded.replay.slots());
                crate::stale::as_the_stock_reader_ran(&raw, &users, &mut batches)?;
                Ok(batches)
            }
        }
    }

    /// The mode recorded in a capture folder.
    pub fn of(dir: &Path) -> Self {
        match std::fs::read_to_string(dir.join("mode")) {
            Ok(s) if s.trim() == "sb-playback" => Self::ShieldBattery,
            _ => Self::Stock,
        }
    }
}

/// One capture: a replay and the dumps taken while the real game played it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capture {
    /// The folder's name under `assets/oracle`.
    pub name: String,
    /// The folder the dump files are in.
    pub dumps: PathBuf,
    pub replay: PathBuf,
    pub mode: PlaybackMode,
    /// The replay speed the real game played at, from the `speed` file `tools/capture.ps1`
    /// writes: the speed setting and the multiplier. Under stock playback trigger waits count
    /// down by it (`map-settings.md` 6). A capture without one was taken at Fastest and 16x, as
    /// every capture was before the file existed.
    pub speed: (u8, u32),
    /// The client the real game ran: 64-bit when the folder's `arch` file says `64`, else the
    /// 32-bit client every capture before it ran.
    pub client: ClientBuild,
}

/// The client a capture folder records.
pub fn client_of(dir: &Path) -> ClientBuild {
    match std::fs::read_to_string(dir.join("arch")) {
        Ok(s) if s.trim() == "64" => ClientBuild::Bits64,
        _ => ClientBuild::Bits32,
    }
}

/// The replay speed recorded in a capture folder, or Fastest at 16x.
pub fn speed_of(dir: &Path) -> (u8, u32) {
    let parsed = std::fs::read_to_string(dir.join("speed"))
        .ok()
        .and_then(|s| {
            let mut it = s.split_whitespace().map(str::parse::<u32>);
            match (it.next(), it.next()) {
                (Some(Ok(setting)), Some(Ok(multiplier))) => {
                    Some((u8::try_from(setting).ok()?, multiplier))
                }
                _ => None,
            }
        });
    parsed.unwrap_or((6, 16))
}

/// One dump's place in the run, read from its file name.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DumpName {
    pub step: u32,
    /// `b0` init, `b1` after the object step, `b2` after the trigger step.
    pub phase: u8,
    pub frame: u32,
    pub boundary: String,
    /// The file stem, without `.csv` / `.bin`.
    pub stem: String,
}

impl DumpName {
    /// Parse `state-f000096-s000098-b1-objects` (with or without an extension).
    pub fn parse(file: &str) -> Option<Self> {
        let stem = file
            .strip_suffix(".csv")
            .or_else(|| file.strip_suffix(".bin"))
            .unwrap_or(file);
        let rest = stem.strip_prefix("state-f")?;
        let (frame, rest) = rest.split_once("-s")?;
        let (step, rest) = rest.split_once("-b")?;
        let (phase, boundary) = rest.split_once('-')?;
        Some(Self {
            step: step.parse().ok()?,
            phase: phase.parse().ok()?,
            frame: frame.parse().ok()?,
            boundary: boundary.to_string(),
            stem: stem.to_string(),
        })
    }
}

impl Capture {
    /// The setup a replay's loader made, as the real game ran it for this capture: its playback
    /// mode on its client. Every run of a discovered capture starts from this, so a 64-bit
    /// capture is never played under the 32-bit client's rules.
    pub fn setup(
        &self,
        setup: broodling_core::setup::GameSetup,
    ) -> broodling_core::setup::GameSetup {
        let mut setup = self.mode.apply(setup);
        setup.client = self.client;
        setup
    }

    /// How to load the capture's replay ([`PlaybackMode::load_options`]).
    pub fn load_options(&self) -> broodling_load::LoadOptions {
        self.mode.load_options(self.speed)
    }

    /// The dump's path stem for [`crate::Dump::load`].
    pub fn stem(&self, dump: &DumpName) -> PathBuf {
        self.dumps.join(&dump.stem)
    }

    /// Every dump with both files present, in run order (step, then phase).
    pub fn dump_names(&self) -> Vec<DumpName> {
        let mut out: Vec<DumpName> = std::fs::read_dir(&self.dumps)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().into_string().ok()?;
                name.ends_with(".csv").then_some(())?;
                let d = DumpName::parse(&name)?;
                self.dumps
                    .join(format!("{}.bin", d.stem))
                    .is_file()
                    .then_some(d)
            })
            .collect();
        out.sort();
        out
    }

    /// The dump with this name, if the capture has it.
    pub fn find(&self, step: u32, boundary: &str) -> Option<DumpName> {
        self.dump_names()
            .into_iter()
            .find(|d| d.step == step && d.boundary == boundary)
    }
}

/// The repository's capture folder (`assets/oracle`).
pub fn oracle_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/oracle")
}

impl Capture {
    /// The capture in `dir`, named by the folder, when it holds exactly one `.rep` file and dump
    /// files, either beside the replay or in `dumps/`.
    pub fn open(dir: &Path) -> Option<Self> {
        if !dir.is_dir() {
            return None;
        }
        let reps: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("rep")))
            .collect();
        let [replay] = reps.as_slice() else {
            return None;
        };
        let nested = dir.join("dumps");
        let capture = Self {
            name: dir.file_name()?.to_string_lossy().into_owned(),
            dumps: if nested.is_dir() {
                nested
            } else {
                dir.to_path_buf()
            },
            replay: replay.clone(),
            mode: PlaybackMode::of(dir),
            speed: speed_of(dir),
            client: client_of(dir),
        };
        (!capture.dump_names().is_empty()).then_some(capture)
    }
}

/// Every capture under `root` ([`Capture::open`]) and under `root/x64`, sorted by name.
pub fn discover(root: &Path) -> Vec<Capture> {
    let open_all = |dir: &Path| -> Vec<Capture> {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| Capture::open(&e.path()))
            .collect()
    };
    let mut out = open_all(root);
    out.extend(open_all(&root.join("x64")).into_iter().map(|mut c| {
        c.name = format!("x64/{}", c.name);
        c
    }));
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dump_names_parse() {
        let d = DumpName::parse("state-f000096-s000098-b2-frame_end.csv").unwrap();
        assert_eq!(
            (d.frame, d.step, d.phase, d.boundary.as_str()),
            (96, 98, 2, "frame_end")
        );
        assert_eq!(d.stem, "state-f000096-s000098-b2-frame_end");
        assert!(DumpName::parse("launcher.out").is_none());
    }

    #[test]
    fn run_order_is_step_then_phase() {
        let mut v: Vec<DumpName> = [
            "state-f000096-s000098-b2-frame_end",
            "state-f000000-s000002-b1-objects",
            "state-f000096-s000098-b1-objects",
            "state-f000000-s000000-b0-init",
        ]
        .iter()
        .map(|s| DumpName::parse(s).unwrap())
        .collect();
        v.sort();
        let order: Vec<(u32, u8)> = v.iter().map(|d| (d.step, d.phase)).collect();
        assert_eq!(order, [(0, 0), (2, 1), (98, 1), (98, 2)]);
    }
}
