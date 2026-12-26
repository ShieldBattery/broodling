//! The event schema as Rust types: what `broodling events` writes, for anything that reads it.
//!
//! The schema is `proto/broodling/events/`; [`v1`] is generated from it by `cargo xtask
//! gen-event-schema`. This crate knows nothing of the engine, so a program that only reads
//! events builds none of it.
//!
//! ```no_run
//! use broodling_event_schema::{Reader, v1};
//!
//! let file = std::fs::File::open("game.events.pb")?;
//! for record in Reader::new(std::io::BufReader::new(file)) {
//!     if let Some(v1::record::Kind::Event(event)) = record?.kind
//!         && let Some(v1::event::Kind::UnitDied(died)) = event.kind
//!     {
//!         println!("{}: {:?}", event.frame, died.cause());
//!     }
//! }
//! # Ok::<(), std::io::Error>(())
//! ```

mod stream;

pub use prost;
pub use stream::{Frames, MAX_RECORD, Reader, write_record};

/// Version 1 of the schema, `broodling.events.v1`.
// Generated code: the linter has nothing to say to its generator, and the messages differ in
// size as the events do.
#[allow(clippy::all)]
pub mod v1 {
    include!("generated/v1.rs");
}

/// The schema's version, "major.minor", as a [`v1::Header`] carries it.
pub const SCHEMA_VERSION: &str = include_str!("../../../proto/VERSION").trim_ascii();

/// The schema itself, as an encoded `google.protobuf.FileDescriptorSet`, for tools that work on
/// any message by its description.
pub const FILE_DESCRIPTOR_SET: &[u8] = include_bytes!("generated/descriptor.binpb");

/// The extension of a file of records.
pub const EXTENSION: &str = "events.pb";
