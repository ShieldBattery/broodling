//! BWAPI 4.4 external-client server and multi-bot match runner over `broodling-core`.
//!
//! Exposes a BWAPI 4.4.0 (protocol version 10003) shared-memory server on top of `broodling` so
//! bots can play against one another — or against the built-in Brood War computer AI — headlessly
//! at engine speed, with optional `.rep` replay recording.
//!
//! - On Windows, unmodified C++ (`BWAPIClient`) and Java (`JBWAPI`) bots connect over Win32
//!   shared memory and named pipes.
//! - On Linux and macOS, clients built for the POSIX `mmap` + `AF_UNIX` transport connect over
//!   private shared-memory and Unix domain socket files (`docs/bwapi.md`).

pub mod commands;
pub mod map;
pub mod replay;
pub mod runner;
pub mod snapshot;
pub mod transport;
pub mod wire;

pub use map::{LoadedMap, LobbyPlayer, ResolvedMatch};
pub use runner::{
    BotLaunch, EndReason, InProcessBot, MatchConfig, MatchOutcome, PlayerSpec, PlayerSummary,
    run_external_match, run_in_process_match,
};
