use crate::schema::{Col, Table, Ty};

/// The first sprite that is selectable; the health-bar and selection-circle columns start here.
const SELECTABLE_FIRST: usize = 130;
const SELECTABLE_LEN: usize = 517 - SELECTABLE_FIRST;

pub static TABLE: Table = Table {
    module: "sprites",
    file: "arr/sprites.dat",
    count: 517,
    cols: &[
        Col::all("image", Ty::U16),
        Col::part("health_bar", Ty::U8, SELECTABLE_FIRST, SELECTABLE_LEN),
        Col::all("unknown_0", Ty::U8),
        Col::all("visible", Ty::U8),
        Col::part("selection_circle", Ty::U8, SELECTABLE_FIRST, SELECTABLE_LEN),
        Col::part(
            "selection_circle_offset",
            Ty::U8,
            SELECTABLE_FIRST,
            SELECTABLE_LEN,
        ),
    ],
};
