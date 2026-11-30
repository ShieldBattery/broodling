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

    /// The limits a game played from a replay uses, given the seven counts its `LMTS` section
    /// holds.
    ///
    /// The game replaces the whole table with [`Self::EXTENDED`] when any count is outside its
    /// allowed range (`docs/subsystems.md`, pool limits). The range itself has not been read from
    /// the binary, so this accepts anything from 1 up to the extended value: both tables the game
    /// writes pass, and no replay can ask for more memory than a real game uses.
    #[must_use]
    pub const fn from_replay(recorded: Self) -> Self {
        const fn ok(value: u32, max: u32) -> bool {
            value >= 1 && value <= max
        }
        let max = Self::EXTENDED;
        if ok(recorded.images, max.images)
            && ok(recorded.sprites, max.sprites)
            && ok(recorded.lone_sprites, max.lone_sprites)
            && ok(recorded.units, max.units)
            && ok(recorded.bullets, max.bullets)
            && ok(recorded.orders, max.orders)
            && ok(recorded.fog_sprites, max.fog_sprites)
        {
            recorded
        } else {
            max
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_game_tables_pass_through() {
        assert_eq!(
            PoolLimits::from_replay(PoolLimits::LEGACY),
            PoolLimits::LEGACY
        );
        assert_eq!(
            PoolLimits::from_replay(PoolLimits::EXTENDED),
            PoolLimits::EXTENDED
        );
    }

    #[test]
    fn any_count_out_of_range_gives_the_extended_table() {
        let too_many = PoolLimits {
            units: PoolLimits::EXTENDED.units + 1,
            ..PoolLimits::LEGACY
        };
        assert_eq!(PoolLimits::from_replay(too_many), PoolLimits::EXTENDED);
        let none = PoolLimits {
            orders: 0,
            ..PoolLimits::EXTENDED
        };
        assert_eq!(PoolLimits::from_replay(none), PoolLimits::EXTENDED);
        let huge = PoolLimits {
            images: u32::MAX,
            ..PoolLimits::EXTENDED
        };
        assert_eq!(PoolLimits::from_replay(huge), PoolLimits::EXTENDED);
    }
}
