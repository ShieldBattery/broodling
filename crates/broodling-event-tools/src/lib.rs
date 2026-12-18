//! Event streams in other forms: Parquet tables for analysis ([`Dataset`]) and JSON lines for a
//! quick look ([`write_json`]).
//!
//! Both work from the schema's own description rather than from its Rust types, by one rule
//! each (`docs/events.md`), so whatever the schema gains they write without a change here.

mod json;
mod parquet;
mod stream;

pub use json::write_json;
pub use parquet::Dataset;
pub use stream::{Game, read_game};
