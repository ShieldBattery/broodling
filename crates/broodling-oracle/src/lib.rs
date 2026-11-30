//! Validation tooling: read dumps of the real game's simulation state and check the specs'
//! claims against them.
//!
//! - [`dump`] parses a brooddump full-state dump (`.csv` plus `.bin`).
//! - [`view`] reads the unit pool, the unit lists and the kernel globals out of one.
//! - [`witness`] checks the kernel spec and reports PASS, FAIL or SKIPPED per claim.
//!
//! Nothing here is part of the simulation: it is I/O and checking, kept out of the core.

pub mod dump;
pub mod error;
pub mod view;
pub mod witness;

#[cfg(test)]
mod testkit;

pub use dump::{Dump, Located, Meta, Range};
pub use error::DumpError;
pub use view::StateView;
