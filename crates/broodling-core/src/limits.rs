//! How many objects of each kind a game can hold at once.
//!
//! These are inputs to a game rather than constants: what the simulation does changes when a
//! pool is full, and a replay records the capacities it was played with in its `LMTS` section.

/// The capacity of each object pool, in the order the `LMTS` replay section stores them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolLimits {
    pub images: u32,
    pub sprites: u32,
    pub lone_sprites: u32,
    pub units: u32,
    pub bullets: u32,
    pub orders: u32,
    pub fog_sprites: u32,
}

impl PoolLimits {
    /// What StarCraft: Remastered uses for a game created with its legacy unit limit option, or
    /// one that uses EUD.
    pub const LEGACY: Self = Self {
        images: 5000,
        sprites: 2500,
        lone_sprites: 500,
        units: 1700,
        bullets: 100,
        orders: 2000,
        fog_sprites: 500,
    };

    /// What StarCraft: Remastered uses for every other game.
    pub const EXTENDED: Self = Self {
        images: 10000,
        sprites: 5000,
        lone_sprites: 1000,
        units: 3400,
        bullets: 400,
        orders: 4000,
        fog_sprites: 1000,
    };
}
