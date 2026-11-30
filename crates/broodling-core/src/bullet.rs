//! The bullet record and its storage. Bullets are only defined here; creating and stepping them
//! is a later stage.
//!
//! Bullet slot identity is not observable (kernel spec 4), but the active list's order is: it is
//! the order bullets are stepped in, and their scripts draw from the RNG. So the arena's slot
//! choice is free while the active list is a real ordered list.

use crate::arena::Arena;
use crate::flingy::{Flingy, Target};
use crate::list::{Link, List, Slot};
use broodling_rules::WeaponId;

/// One bullet (fields as the oracle's `BulletSnap`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bullet {
    pub flingy: Flingy,
    pub player: u8,
    /// Behaviour state (OpenBW `bullet_state`).
    pub state: u8,
    pub target: Target,
    pub weapon: WeaponId,
    /// The unit that fired it, or [`Slot::NONE`]. `SpriteOverlay` reads its type and player.
    pub parent: Slot,
    pub death_timer: u8,
    pub flags: u8,
    pub bounces_remaining: u8,
    pub previous_bounce_target: Slot,
    pub spread_seed: u8,
}

impl Default for Bullet {
    fn default() -> Self {
        Self {
            flingy: Flingy::default(),
            player: 0,
            state: 0,
            target: Target::default(),
            weapon: WeaponId(0),
            parent: Slot::NONE,
            death_timer: 0,
            flags: 0,
            bounces_remaining: 0,
            previous_bounce_target: Slot::NONE,
            spread_seed: 0,
        }
    }
}

/// The bullet pool and the active list.
#[derive(Clone, Debug)]
pub struct Bullets {
    pub arena: Arena<Bullet>,
    pub links: Box<[Link]>,
    /// In step order. later: creation inserts here.
    pub active: List,
}

impl Bullets {
    pub fn new(limit: u32) -> Self {
        Self {
            arena: Arena::new(limit),
            links: vec![Link::UNLINKED; limit as usize].into_boxed_slice(),
            active: List::EMPTY,
        }
    }
}
