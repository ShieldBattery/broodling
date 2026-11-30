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
    /// The game accepts the recorded table only if every count lies between its legacy and its
    /// extended value, inclusive; otherwise it uses [`Self::EXTENDED`] for all seven
    /// (`apply_saved_game_pool_limits`). So no replay can ask for more memory than
    /// a real game uses.
    #[must_use]
    pub const fn from_replay(recorded: Self) -> Self {
        const fn ok(value: u32, min: u32, max: u32) -> bool {
            value >= min && value <= max
        }
        let (min, max) = (Self::LEGACY, Self::EXTENDED);
        if ok(recorded.images, min.images, max.images)
            && ok(recorded.sprites, min.sprites, max.sprites)
            && ok(recorded.lone_sprites, min.lone_sprites, max.lone_sprites)
            && ok(recorded.units, min.units, max.units)
            && ok(recorded.bullets, min.bullets, max.bullets)
            && ok(recorded.orders, min.orders, max.orders)
            && ok(recorded.fog_sprites, min.fog_sprites, max.fog_sprites)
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
        let too_few = PoolLimits {
            orders: PoolLimits::LEGACY.orders - 1,
            ..PoolLimits::LEGACY
        };
        assert_eq!(PoolLimits::from_replay(too_few), PoolLimits::EXTENDED);
        let between = PoolLimits {
            units: 2000,
            ..PoolLimits::LEGACY
        };
        assert_eq!(PoolLimits::from_replay(between), between);
        let huge = PoolLimits {
            images: u32::MAX,
            ..PoolLimits::EXTENDED
        };
        assert_eq!(PoolLimits::from_replay(huge), PoolLimits::EXTENDED);
    }
}
