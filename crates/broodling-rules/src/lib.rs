//! The game's rules tables, baked into `static` arrays at generation time.
//!
//! `generated` is written by `cargo xtask gen-rules` from the extracted `.dat` files,
//! `iscript.bin`, the AI scripts, the victory trigger files, the GRP headers and LO files, the
//! pylon field's GRP, and the executable's requirement programs. Columns hold the raw stored
//! values; meaning is added by higher layers. This crate holds only data so the large tables
//! compile once.

pub mod aiscript;
#[macro_use]
mod columns;
pub mod ids;
pub mod iscript;
pub mod lo;
pub mod pylon;
pub mod requirements;
pub mod special_ability;
pub mod trg;

// Generated tables are not rustfmt-stable; regenerate rather than format.
#[rustfmt::skip]
pub mod generated;

pub use ids::{FlingyId, ImageId, OrderId, SpriteId, TechId, UnitId, UpgradeId, WeaponId};

#[cfg(test)]
mod tests;
