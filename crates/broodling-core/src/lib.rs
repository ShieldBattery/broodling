//! The StarCraft: Brood War / Remastered simulation.
//!
//! This crate holds the game state and the function that steps it. It does no I/O and knows
//! nothing about file formats: a replay or a live game is turned into its inputs elsewhere.

pub mod cadence;
pub mod finder;
pub mod geom;
pub mod limits;
pub mod list;
pub mod pool_count;
pub mod rng;
pub mod ruleset;
pub mod setup;
pub mod terrain;
pub mod unit_pool;
pub mod vision;
