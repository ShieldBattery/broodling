//! The build order: what each player began to make, in order, at what supply, and when it was
//! done.
//!
//! A row is a unit beginning (trained, or a Zerg unit morph), a building or add-on started (a
//! Zerg building's next tier included), a research or an upgrade level begun, each once paid
//! for. A Zergling or Scourge row is the pair one egg makes. Interceptors and Scarabs, a
//! Carrier's and a Reaver's ammunition, are left out. `supply` is the player's used supply
//! just before the item began, the count a build order gives ("9 Pool"), `x` and `y` where it
//! began (a building's center, the building for a research), and `completed` the frame it
//! finished, empty when it never did: canceled, destroyed or still going at the end.

use crate::record::{supply, tech_name, unit_type, upgrade_name};
use crate::table::{Row, Value};
use broodling_core::events::{Event, Record, Stage, UnitRef};
use broodling_rules::generated::units;
use broodling_rules::special_ability;
use std::collections::BTreeMap;

/// Interceptor and Scarab.
const AMMUNITION: [u16; 2] = [0x49, 0x55];

/// Frames per second at the Fastest speed, which game time is counted in: 42 ms a frame.
const MS_PER_FRAME: u32 = 42;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Unit(u16),
    Tech(u8),
    /// The upgrade and the level it goes to.
    Upgrade(u8, u8),
}

impl Item {
    /// A unit makes one unit at a time in itself, and a building researches or upgrades one
    /// thing at a time: a new item of the same group ends any the unit had open.
    const fn researched(self) -> bool {
        !matches!(self, Self::Unit(_))
    }
}

#[derive(Clone, Copy, Debug)]
struct Entry {
    frame: u32,
    player: u8,
    supply: u16,
    /// The unit being made, or the building researching, where it was.
    unit: UnitRef,
    item: Item,
    completed: Option<u32>,
}

/// The build order being gathered from the event stream.
#[derive(Debug, Default)]
pub(crate) struct BuildOrder {
    entries: Vec<Entry>,
    /// The entries still in progress, by the unit their end will name.
    open: BTreeMap<u32, Vec<usize>>,
}

impl BuildOrder {
    pub(crate) fn event(&mut self, r: &Record) {
        match r.event {
            Event::UnitStarted { unit, supply, .. }
            | Event::BuildingStarted { unit, supply, .. }
                if !AMMUNITION.contains(&unit.unit_type) =>
            {
                let item = Item::Unit(unit.unit_type);
                self.begin(r.frame, unit.player, supply, unit, item);
            }
            Event::Research {
                unit,
                player,
                tech,
                stage,
                supply,
            } => self.stage(r.frame, player, supply, unit, Item::Tech(tech), stage),
            Event::Upgrade {
                unit,
                player,
                upgrade,
                level,
                stage,
                supply,
            } => {
                let item = Item::Upgrade(upgrade, level);
                self.stage(r.frame, player, supply, unit, item, stage);
            }
            Event::UnitCompleted { unit } | Event::BuildingCompleted { unit } => {
                self.end(unit.id, Item::Unit(unit.unit_type), Some(r.frame));
            }
            Event::UnitCanceled { unit, .. } | Event::BuildingCanceled { unit, .. } => {
                self.end(unit.id, Item::Unit(unit.unit_type), None);
            }
            Event::UnitDied { unit, .. } | Event::BuildingDestroyed { unit, .. } => {
                self.open.remove(&unit.id);
            }
            _ => {}
        }
    }

    fn begin(&mut self, frame: u32, player: u8, supply: u16, unit: UnitRef, item: Item) {
        let open = self.open.entry(unit.id).or_default();
        let entries = &self.entries;
        open.retain(|&i| entries[i].item.researched() != item.researched());
        open.push(self.entries.len());
        self.entries.push(Entry {
            frame,
            player,
            supply,
            unit,
            item,
            completed: None,
        });
    }

    fn stage(&mut self, frame: u32, player: u8, supply: u16, unit: UnitRef, item: Item, s: Stage) {
        match s {
            Stage::Started => self.begin(frame, player, supply, unit, item),
            Stage::Finished => self.end(unit.id, item, Some(frame)),
            Stage::Canceled => self.end(unit.id, item, None),
        }
    }

    /// `unit` finished `item`, or with no frame stopped making it.
    fn end(&mut self, unit: u32, item: Item, frame: Option<u32>) {
        let Some(open) = self.open.get_mut(&unit) else {
            return;
        };
        if let Some(k) = open.iter().position(|&i| self.entries[i].item == item) {
            self.entries[open.remove(k)].completed = frame;
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    /// The rows, in the order the items began.
    pub(crate) fn rows(&self) -> impl Iterator<Item = Row> + '_ {
        self.entries.iter().map(|e| {
            let (kind, name, level) = match e.item {
                Item::Unit(t) => (unit_kind(t), unit_type(t), None),
                Item::Tech(t) => ("research", tech_name(t), None),
                Item::Upgrade(u, l) => ("upgrade", upgrade_name(u), Some(l)),
            };
            let at = |v: i16| Value::Int((!e.unit.is_none()).then_some(i64::from(v)));
            vec![
                ("player", Value::int(e.player)),
                ("frame", Value::int(e.frame)),
                ("time", Value::text(game_time(e.frame))),
                ("supply", supply(e.supply)),
                ("kind", Value::text(kind)),
                ("name", name),
                ("level", Value::Int(level.map(i64::from))),
                (
                    "unit",
                    Value::Int((!e.unit.is_none()).then_some(i64::from(e.unit.id))),
                ),
                ("x", at(e.unit.x)),
                ("y", at(e.unit.y)),
                ("completed", Value::Int(e.completed.map(i64::from))),
            ]
        })
    }
}

fn unit_kind(t: u16) -> &'static str {
    let flags = units::SPECIAL_ABILITY_FLAGS
        .get(usize::from(t))
        .copied()
        .unwrap_or(0);
    if flags & special_ability::BUILDING != 0 {
        "building"
    } else if flags & special_ability::WORKER != 0 {
        "worker"
    } else {
        "unit"
    }
}

/// Game time at Fastest as minutes and seconds, as the game's clock shows it.
fn game_time(frame: u32) -> String {
    let seconds = u64::from(frame) * u64::from(MS_PER_FRAME) / 1000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(frame: u32, event: Event) -> Record {
        Record { frame, event }
    }

    fn field<'a>(row: &'a Row, name: &str) -> &'a Value {
        &row.iter().find(|(n, _)| *n == name).expect("a field").1
    }

    fn unit(id: u32, unit_type: u16) -> UnitRef {
        UnitRef {
            id,
            unit_type,
            player: 1,
            x: 1000,
            y: 600,
        }
    }

    fn pool(frame: u32, supply: u16) -> Record {
        record(
            frame,
            Event::BuildingStarted {
                unit: unit(5, 0x8e),
                tag: 5,
                builder: unit(5, 0x29),
                supply,
            },
        )
    }

    #[test]
    fn items_show_their_supply_and_when_they_finished() {
        let mut b = BuildOrder::default();
        b.event(&pool(100, 18));
        // The Drone came back and became a second pool, which finished.
        b.event(&pool(200, 17));
        let done = Event::BuildingCompleted {
            unit: unit(5, 0x8e),
        };
        b.event(&record(2000, done));
        let interceptor = Event::UnitStarted {
            unit: unit(9, 0x49),
            tag: 9,
            producer: unit(6, 0x48),
            supply: 20,
        };
        b.event(&record(2100, interceptor));
        let rows: Vec<Row> = b.rows().collect();
        assert_eq!(rows.len(), 2, "the Interceptor is left out");
        assert_eq!(field(&rows[0], "supply"), &Value::Float(Some(9.0)));
        assert_eq!(field(&rows[0], "completed"), &Value::Int(None));
        assert_eq!(field(&rows[1], "supply"), &Value::Float(Some(8.5)));
        assert_eq!(field(&rows[1], "kind"), &Value::text("building"));
        assert_eq!(field(&rows[1], "name"), &Value::text("Zerg Spawning Pool"));
        assert_eq!(field(&rows[1], "completed"), &Value::Int(Some(2000)));
        assert_eq!(field(&rows[1], "time"), &Value::text("0:08"));
        assert_eq!(field(&rows[1], "x"), &Value::Int(Some(1000)));
    }

    #[test]
    fn a_canceled_research_is_never_completed() {
        let mut b = BuildOrder::default();
        let research = |stage| Event::Research {
            unit: unit(3, 0x8a),
            player: 0,
            tech: 0,
            stage,
            supply: 40,
        };
        b.event(&record(10, research(Stage::Started)));
        b.event(&record(20, research(Stage::Canceled)));
        b.event(&record(30, research(Stage::Started)));
        b.event(&record(40, research(Stage::Finished)));
        let rows: Vec<Row> = b.rows().collect();
        assert_eq!(field(&rows[0], "completed"), &Value::Int(None));
        assert_eq!(field(&rows[1], "completed"), &Value::Int(Some(40)));
        assert_eq!(field(&rows[1], "kind"), &Value::text("research"));
    }
}
