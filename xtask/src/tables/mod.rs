//! The schema of each `.dat` table, one module per file.

use crate::schema::Table;

mod flingy;
mod images;
mod orders;
mod sprites;
mod techdata;
mod units;
mod upgrades;
mod weapons;

/// Every table the generator bakes, in output order.
pub static ALL: [&Table; 8] = [
    &units::TABLE,
    &weapons::TABLE,
    &flingy::TABLE,
    &sprites::TABLE,
    &images::TABLE,
    &orders::TABLE,
    &techdata::TABLE,
    &upgrades::TABLE,
];
