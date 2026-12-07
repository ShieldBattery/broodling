//! Surveys a map by playing on it: a town hall and workers are put at a base, the engine plays
//! the game, and what the workers bring in is counted. Nothing here is modeled: a number is
//! what the game does with those commands on that map.
//!
//! - [`map`]: a map file read into what the engine needs, and its bases.
//! - [`field`]: one base in play: the game, its workers and patches, and the commands given.
//! - [`boost`]: the search for the commands that make a worker's trips shorter.
//! - [`mining`]: the measurements: each patch's trip time, and income by worker count.

pub mod boost;
pub mod field;
pub mod map;
pub mod mining;

pub use field::{Action, Cast, Field, Race};
pub use map::{Base, SurveyError, SurveyMap};
