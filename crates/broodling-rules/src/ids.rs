//! Typed indices into the rules tables. They carry no meaning beyond the index; higher layers
//! add names and behaviour.

macro_rules! id_type {
    ($(#[$doc:meta])* $name:ident($raw:ty)) => {
        $(#[$doc])*
        #[repr(transparent)]
        #[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(pub $raw);

        impl $name {
            /// The row of this id in its table's columns.
            #[must_use]
            pub const fn index(self) -> usize {
                self.0 as usize
            }
        }
    };
}

id_type!(
    /// A row of the `units.dat` columns.
    UnitId(u16)
);
id_type!(
    /// A row of the `weapons.dat` columns.
    WeaponId(u8)
);
id_type!(
    /// A row of the `flingy.dat` columns.
    FlingyId(u8)
);
id_type!(
    /// A row of the `sprites.dat` columns.
    SpriteId(u16)
);
id_type!(
    /// A row of the `images.dat` columns.
    ImageId(u16)
);
id_type!(
    /// A row of the `orders.dat` columns.
    OrderId(u8)
);
id_type!(
    /// A row of the `techdata.dat` columns.
    TechId(u8)
);
id_type!(
    /// A row of the `upgrades.dat` columns.
    UpgradeId(u8)
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_widens_the_raw_value() {
        assert_eq!(UnitId(227).index(), 227);
        assert_eq!(WeaponId(255).index(), 255);
        assert!(ImageId(1) < ImageId(2));
    }
}
