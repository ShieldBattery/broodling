//! Playing replays headless, for measurement and for the engine-wide checks over the games under
//! `testdata/games`: no allocation while stepping (`tests/no_alloc.rs`), determinism
//! (`tests/determinism.rs`) and the state digests (`tests/game_digests.rs`).

pub mod corpus;
pub mod count_alloc;
pub mod digests;
pub mod events;
pub mod fixes;
pub mod game_digests;
pub mod manifest;
pub mod names;
pub mod scenario_digests;
pub mod soak;
pub mod terrains;

use broodling_core::Game;
use broodling_core::command::FrameCommands;
use broodling_core::frame::ReplayCursor;
use broodling_core::setup::GameSetup;
use std::path::{Path, PathBuf};

/// A replay file and the name it goes by.
#[derive(Clone, Debug)]
pub struct ReplayFile {
    pub name: String,
    pub path: PathBuf,
}

/// The repository root.
pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Every game checked in under `testdata/games`, named by its file stem, in name order. Panics
/// if the folder is missing or holds no `.rep`: the checks over the games never pass without them.
pub fn games() -> Vec<ReplayFile> {
    let dir = game_digests::games_folder();
    let entries = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("the games folder {} cannot be read: {e}", dir.display()));
    let mut games: Vec<ReplayFile> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "rep"))
        .filter_map(|path| {
            let name = path.file_stem()?.to_string_lossy().into_owned();
            Some(ReplayFile { name, path })
        })
        .collect();
    assert!(
        !games.is_empty(),
        "the games folder {} holds no .rep file",
        dir.display()
    );
    games.sort_by(|a, b| a.name.cmp(&b.name));
    games
}

/// The games the checks play: [`games`], or the one named by `BROODLING_REPLAY`. Panics if the
/// name matches none.
pub fn games_to_check() -> Vec<ReplayFile> {
    let mut games = games();
    if let Ok(only) = std::env::var("BROODLING_REPLAY") {
        games.retain(|g| g.name == only);
        assert!(
            !games.is_empty(),
            "BROODLING_REPLAY={only} names no game under {}",
            game_digests::FOLDER
        );
    }
    games
}

/// Worker threads for the parallel commands and checks: `BROODLING_TEST_THREADS`, else one per
/// hardware thread.
pub fn workers() -> usize {
    std::env::var("BROODLING_TEST_THREADS")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|&n| n > 0)
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get()))
}

/// How far the checks play each replay: to its end in a release build, its first 2000 frames in
/// a debug one (where whole replays would take minutes) unless `BROODLING_CHECK_ALL` is set.
pub fn check_frames() -> u32 {
    if cfg!(debug_assertions) && std::env::var_os("BROODLING_CHECK_ALL").is_none() {
        2000
    } else {
        u32::MAX
    }
}

/// A replay being played: the game, its commands and where playback is.
pub struct Session {
    pub setup: GameSetup,
    pub game: Game,
    pub batches: Vec<FrameCommands>,
    /// The frames the replay holds commands for: the game ends when the counter reaches it.
    pub frames: u32,
    cursor: ReplayCursor,
}

impl Session {
    /// Load a replay and start its game, through the early steps.
    pub fn load(path: &Path) -> Result<Self, String> {
        let setup_from = |p: &Path| {
            let bytes = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
            broodling_load::game_setup_from_replay(&bytes).map_err(|e| e.to_string())
        };
        let mut loaded = setup_from(path)?;
        let batches = loaded
            .commands(loaded.setup.dispatch)
            .map_err(|e| e.to_string())?;
        Self::start(loaded.setup, batches, loaded.frames)
    }

    /// Start a game from its setup and commands, through the early steps. Its terrain is
    /// shared with every other game the process starts on the map ([`terrains`]).
    pub fn start(
        setup: GameSetup,
        batches: Vec<FrameCommands>,
        frames: u32,
    ) -> Result<Self, String> {
        let mut game = Game::start_on(&setup, terrains::shared).map_err(|e| e.to_string())?;
        game.run_early_steps();
        Ok(Self {
            setup,
            game,
            batches,
            frames,
            cursor: ReplayCursor::default(),
        })
    }

    /// Whether the replay has no frame left.
    pub fn done(&self) -> bool {
        self.game.frame >= self.frames
    }

    /// One iteration of the game loop with the replay's commands for it.
    pub fn step(&mut self) {
        let commands = self
            .cursor
            .take(&self.batches, self.game.frame)
            .unwrap_or(&[]);
        self.game.step_frame(commands);
    }

    /// [`Self::step`] in its two halves, timed: the commands and the object step, then the
    /// trigger step. Returns the number of commands and the two durations in nanoseconds.
    pub fn step_timed(&mut self) -> (usize, u64, u64) {
        let commands = self
            .cursor
            .take(&self.batches, self.game.frame)
            .unwrap_or(&[]);
        let t = std::time::Instant::now();
        self.game.step_frame_objects(commands);
        let objects = t.elapsed().as_nanos() as u64;
        let t = std::time::Instant::now();
        self.game.step_triggers();
        (commands.len(), objects, t.elapsed().as_nanos() as u64)
    }

    /// Carry on from a copy of the game: its export imported into a fresh one.
    pub fn reimport(&mut self) -> Result<(), String> {
        let image = self.game.export();
        let terrain = self.game.terrain();
        self.game = Game::import(&self.setup, terrain, &image).map_err(|e| e.to_string())?;
        Ok(())
    }
}
