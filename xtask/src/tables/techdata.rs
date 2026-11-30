use crate::schema::{Col, Table, Ty};

pub static TABLE: Table = Table {
    module: "techdata",
    file: "arr/techdata.dat",
    count: 44,
    cols: &[
        Col::all("mineral_cost", Ty::U16),
        Col::all("gas_cost", Ty::U16),
        Col::all("research_time", Ty::U16),
        Col::all("energy_cost", Ty::U16),
        Col::all("unknown", Ty::U32),
        Col::all("icon", Ty::U16),
        Col::all("label", Ty::U16),
        Col::all("race", Ty::U8),
        // OpenBW reads these two bytes as one u16 `flags`; neobrood as two u8 columns.
        Col::all("unused", Ty::U8),
        Col::all("brood_war", Ty::U8),
    ],
};
