use crate::schema::{Col, Table, Ty};

pub static TABLE: Table = Table {
    module: "images",
    file: "arr/images.dat",
    count: 999,
    cols: &[
        Col::all("grp", Ty::U32),
        Col::all("has_directional_frames", Ty::U8),
        Col::all("clickable", Ty::U8),
        Col::all("use_full_iscript", Ty::U8),
        Col::all("always_visible", Ty::U8),
        Col::all("render_style", Ty::U8),
        Col::all("color_shift", Ty::U8),
        Col::all("iscript", Ty::U32),
        Col::all("shield_overlay", Ty::U32),
        Col::all("attack_overlay", Ty::U32),
        Col::all("damage_overlay", Ty::U32),
        Col::all("special_overlay", Ty::U32),
        Col::all("landing_dust_overlay", Ty::U32),
        Col::all("lift_off_dust_overlay", Ty::U32),
    ],
};
