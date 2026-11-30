use crate::schema::{Col, Table, Ty};

pub static TABLE: Table = Table {
    module: "upgrades",
    file: "arr/upgrades.dat",
    count: 61,
    cols: &[
        Col::all("mineral_cost_base", Ty::U16),
        Col::all("mineral_cost_factor", Ty::U16),
        Col::all("gas_cost_base", Ty::U16),
        Col::all("gas_cost_factor", Ty::U16),
        Col::all("research_time_base", Ty::U16),
        Col::all("research_time_factor", Ty::U16),
        Col::all("unknown", Ty::U16),
        Col::all("icon", Ty::U16),
        Col::all("label", Ty::U16),
        Col::all("race", Ty::U8),
        Col::all("max_level", Ty::U8),
        Col::all("brood_war", Ty::U8),
    ],
};
