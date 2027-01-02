//! Surveys a map by playing on it: a town hall and workers are put at a base, the engine plays
//! the game, and what the workers bring in is counted. Nothing here is modeled: a number is
//! what the game does with those commands on that map.
//!
//! - [`map`]: a map file read into what the engine needs.
//! - [`bases`]: where the map's bases are.
//! - [`standing`]: the map and its bases as they stand in a running game.
//! - [`field`]: one base in play: the game, its workers and patches, and the commands given.
//! - [`boost`]: the search for the commands that make a worker's trips shorter.
//! - [`setup`]: the steady paths a lone worker's trips settle into, and the one-time move
//!   that puts it on the fastest.
//! - [`best`]: the best rate a lone worker holds on a patch, and every spot to send it from.
//! - [`timed_return`]: where pressing Return Cargo on every trip gains a player something, and when.
//! - [`identity`]: what tells a base from every other, for keeping what was measured of it.
//! - [`mining`]: the measurements: each patch's trip time, and income by worker count.
//! - [`survey`]: a whole map's bases, for each race, measured in parallel.
//! - [`replay`]: one measurement written as a replay to watch.
//! - [`report`] and [`json`]: a survey as text for a mapmaker, and as JSON.

pub mod bases;
pub mod best;
pub mod boost;
pub mod field;
pub mod gas_spots;
pub mod identity;
pub mod json;
pub mod map;
pub mod mining;
pub mod replay;
pub mod report;
pub mod setup;
pub mod standing;
pub mod survey;
pub mod timed_return;

pub use field::{Action, Cast, Field, Race};
pub use map::{Base, SurveyError, SurveyMap};
pub use standing::{Placed, Standing};
pub use survey::{Options, Survey, survey};
