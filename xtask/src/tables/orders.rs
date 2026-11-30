use crate::schema::{Col, Table, Ty};

pub static TABLE: Table = Table {
    module: "orders",
    file: "arr/orders.dat",
    count: 189,
    cols: &[
        Col::all("label", Ty::U16),
        Col::all("use_weapon_targeting", Ty::U8),
        Col::all("unknown_2", Ty::U8),
        Col::all("unknown_3", Ty::U8),
        Col::all("unknown_4", Ty::U8),
        Col::all("unknown_5", Ty::U8),
        Col::all("interruptible", Ty::U8),
        Col::all("unknown_7", Ty::U8),
        Col::all("queueable", Ty::U8),
        Col::all("unknown_9", Ty::U8),
        Col::all("unknown_10", Ty::U8),
        Col::all("unknown_11", Ty::U8),
        Col::all("unknown_12", Ty::U8),
        Col::all("weapon", Ty::U8),
        Col::all("tech", Ty::U8),
        Col::all("animation", Ty::U8),
        Col::all("highlight", Ty::U16),
        Col::all("requirements", Ty::U16),
        Col::all("obscured_order", Ty::U8),
    ],
};
