use crate::schema::{Col, Table, Ty};

pub static TABLE: Table = Table {
    module: "flingy",
    file: "arr/flingy.dat",
    count: 209,
    cols: &[
        Col::all("sprite", Ty::U16),
        Col::all("speed", Ty::U32),
        Col::all("acceleration", Ty::U16),
        Col::all("halt_distance", Ty::U32),
        Col::all("turn_radius", Ty::U8),
        Col::all("unused", Ty::U8),
        Col::all("movement_control", Ty::U8),
    ],
};
