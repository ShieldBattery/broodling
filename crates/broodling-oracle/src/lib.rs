//! Validation tooling: read dumps of the real game's simulation state, check the specs' claims
//! against them, and compare the engine's state with them.
//!
//! - [`captures`] finds the captures on disk and the dumps each holds.
//! - [`dump`] parses a brooddump full-state dump (`.csv` plus `.bin`).
//! - [`view`] reads the unit pool, the unit lists and the kernel globals out of one.
//! - [`snapshot`] decodes the game's objects (units, sprites, images, bullets, orders) into a
//!   neutral snapshot with pointers turned into slot indices; `dump-state` prints it.
//! - `import` turns a snapshot into a state image the engine starts a game from.
//! - `compare` lists every difference between an engine game and a snapshot.
//! - [`witness`] checks the kernel, unit finder, vision and creep specs directly against dumps
//!   and reports PASS, FAIL or SKIPPED per claim.
//! - [`replay`] plays a capture's replay from its start and compares it at every dump.
//! - [`stale`] gives the commands a stock capture's reader ran for a held batch past 512 bytes.
//! - `conformance` imports one dump, runs the step to the next and compares.
//! - [`terrain`] compares the core's map-derived terrain with the game's init dumps.
//!
//! Nothing here is part of the simulation: it is I/O and checking, kept out of the core.

pub mod captures;
pub mod compare;
pub mod conformance;
pub mod dump;
pub mod error;
pub mod import;
pub mod pool;
pub mod replay;
pub mod snapshot;
pub mod stale;
pub mod terrain;
pub mod view;
pub mod witness;

#[cfg(test)]
mod testkit;

pub use dump::{Dump, Located, Meta, Range};
pub use error::DumpError;
pub use snapshot::Snapshot;
pub use view::StateView;
