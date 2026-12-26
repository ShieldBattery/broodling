//! The StarCraft: Brood War / Remastered simulation.
//!
//! This crate holds the game state and the function that steps it. It does no I/O and reads no
//! file containers: a replay, a map or a live game is turned into its inputs elsewhere. It decodes
//! only the records it is handed, such as command bytes and trigger records.

pub mod ai;
pub mod arena;
pub mod bullet;
pub mod cadence;
pub mod cheats;
mod cloak;
pub mod collision;
mod combat;
pub mod command;
mod construction;
pub mod creep;
mod death;
mod dormant;
pub mod events;
pub mod finder;
mod flames;
pub mod flingy;
pub mod frame;
pub mod game;
pub mod geom;
pub mod held;
pub mod import;
pub mod iscript;
pub mod limits;
pub mod list;
pub mod live;
pub mod movement;
pub mod orders;
mod ownership;
pub mod path;
pub mod placement;
pub mod players;
pub mod pool_count;
mod power;
mod production;
mod recession;
mod recopy;
mod requirements;
mod research;
pub mod resource_areas;
pub mod rng;
pub mod rules_overrides;
pub mod ruleset;
pub mod scores;
mod scratch;
pub mod select;
pub mod setup;
pub mod sprite;
pub mod start;
pub mod state_hash;
mod step;
pub mod terrain;
#[cfg(test)]
mod testkit;
mod timers;
pub mod triggers;
pub mod unit;
pub mod unit_pool;

pub use game::{Game, GameConfig, Inexact, InexactEvent};
pub mod visibility;
pub mod vision;
pub mod world;
mod zerg;
