//! Snapshots of a game's state: a summary per player, and on request a row per unit.

use crate::names;
use crate::record::{order_name, points, supply, unit_type};
use crate::table::{Row, Value};
use broodling_core::Game;
use broodling_core::list::Slot;
use broodling_core::unit::status;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

/// Types never counted as units: Larva, Egg, Cocoon, Lurker Egg, Interceptor, Scarab and Nuclear
/// Missile. Subunits and hallucinations are not counted either.
const NOT_COUNTED: [u16; 7] = [0x23, 0x24, 0x3b, 0x61, 0x49, 0x55, 0x0e];
/// The egg types, which count as the unit they will hatch.
const EGGS: [u16; 3] = [0x24, 0x3b, 0x61];
const LARVA: u16 = 0x23;
/// Buildings that train units from a queue: Command Center, Barracks, Factory, Starport, Nexus,
/// Robotics Facility, Gateway and Stargate.
const PRODUCERS: [u16; 8] = [0x6a, 0x6f, 0x71, 0x72, 0x9a, 0x9b, 0xa0, 0xa7];
/// The empty build queue slot.
const NO_UNIT: u16 = 0xe4;

/// One player's tallies from walking the units.
#[derive(Default)]
struct Tally {
    completed: Vec<(u16, i64)>,
    in_production: Vec<(u16, i64)>,
    workers: i64,
    workers_in_production: i64,
    army_supply: i64,
    larvae: i64,
    idle: i64,
    busy: i64,
    waiting: i64,
}

fn add(list: &mut Vec<(u16, i64)>, t: u16, n: i64) {
    match list.iter_mut().find(|(k, _)| *k == t) {
        Some((_, c)) => *c += n,
        None => list.push((t, n)),
    }
}

fn flags(t: u16) -> u32 {
    units::SPECIAL_ABILITY_FLAGS
        .get(usize::from(t))
        .copied()
        .unwrap_or(0)
}

fn tally(game: &Game, player: u8) -> Tally {
    let mut t = Tally::default();
    for list in [game.units.active, game.units.hidden] {
        for u in game.units.walk(list) {
            let r = &game.units[u];
            if r.player != player {
                continue;
            }
            let id = r.unit_id.0;
            if id == LARVA {
                t.larvae += 1;
            }
            let rf = flags(id);
            if rf & special_ability::SUBUNIT != 0 || r.status_flags & status::HALLUCINATION != 0 {
                continue;
            }
            let done = r.status_flags & status::COMPLETED != 0;
            if EGGS.contains(&id) {
                let next = r.build_queue[usize::from(r.current_build_slot) % 5];
                if next != NO_UNIT {
                    let n = if flags(next) & special_ability::TWO_UNITS_IN_ONE_EGG != 0 {
                        2
                    } else {
                        1
                    };
                    add(&mut t.in_production, next, n);
                    if flags(next) & special_ability::WORKER != 0 {
                        t.workers_in_production += n;
                    }
                }
                continue;
            }
            if NOT_COUNTED.contains(&id) {
                continue;
            }
            let worker = rf & special_ability::WORKER != 0;
            if done {
                add(&mut t.completed, id, 1);
                if worker {
                    t.workers += 1;
                } else {
                    t.army_supply += i64::from(units::SUPPLY_REQUIRED[usize::from(id)]);
                }
                if PRODUCERS.contains(&id) {
                    if r.build_queue[usize::from(r.current_build_slot) % 5] == NO_UNIT {
                        t.idle += 1;
                    } else if r.secondary_order_target.unit != Slot::NONE {
                        t.busy += 1;
                    } else {
                        t.waiting += 1;
                    }
                }
            } else {
                add(&mut t.in_production, id, 1);
                if worker {
                    t.workers_in_production += 1;
                }
            }
        }
    }
    t.completed.sort_unstable();
    t.in_production.sort_unstable();
    t
}

fn counts(list: &[(u16, i64)]) -> Value {
    Value::Counts(
        list.iter()
            .map(|&(t, n)| (name_of(&names::UNIT, usize::from(t)), n))
            .collect(),
    )
}

fn name_of(table: &[&str], i: usize) -> String {
    match table.get(i) {
        Some(n) if !n.is_empty() => names::display(n).to_string(),
        _ => format!("#{i}"),
    }
}

fn bit_names(mask: u64, table: &[&str]) -> Value {
    Value::Texts(
        (0..64usize)
            .filter(|&b| mask & (1 << b) != 0)
            .map(|b| name_of(table, b))
            .collect(),
    )
}

/// The share of the map's tiles whose bit `bit` is clear.
fn share(tiles: &[u32], bit: u32) -> Value {
    if tiles.is_empty() {
        return Value::Float(None);
    }
    let clear = tiles.iter().filter(|&&f| f & bit == 0).count();
    Value::Float(Some(clear as f64 / tiles.len() as f64))
}

/// The players a summary covers: humans and computers, and those that left.
fn summarized(kind: u8) -> bool {
    matches!(kind, 1 | 2 | 0x0a | 0x0b)
}

/// One player's summary.
pub(crate) struct Summary {
    pub(crate) player: u8,
    pub(crate) row: Row,
    /// Per unit type: completed and in production.
    pub(crate) types: Vec<(u16, i64, i64)>,
}

/// A summary per player.
pub(crate) fn summaries(game: &Game) -> Vec<Summary> {
    let pl = &game.players;
    let tiles = game.tile_flags();
    let scores = &pl.scores.rows;
    let mut out = Vec::new();
    for (p, &kind) in pl.kinds.iter().enumerate().take(8) {
        if !summarized(kind) {
            continue;
        }
        let player = p as u8;
        let race = usize::from(pl.races[p]).min(2);
        let t = tally(game, player);
        let upgrades: Vec<(String, i64)> = pl.upgrade_level[p]
            .iter()
            .enumerate()
            .filter(|&(_, &l)| l != 0)
            .map(|(u, &l)| (name_of(&names::UPGRADE, u), i64::from(l)))
            .collect();
        let techs: Vec<String> = pl.tech_researched[p]
            .iter()
            .enumerate()
            .filter(|&(_, &r)| r != 0)
            .map(|(i, _)| name_of(&names::TECH, i))
            .collect();
        use broodling_core::scores::row;
        let row = vec![
            ("player", Value::int(player)),
            ("minerals", Value::int(pl.minerals[p])),
            ("gas", Value::int(pl.gas[p])),
            ("gathered_minerals", Value::int(pl.cumulative_minerals[p])),
            ("gathered_gas", Value::int(pl.cumulative_gas[p])),
            ("supply_used", supply(pl.all.supply[race][p])),
            ("supply_provided", supply(pl.completed.supply[race][p])),
            ("supply_max", supply(pl.supply_max[race][p])),
            ("workers", Value::int(t.workers)),
            ("workers_in_production", Value::int(t.workers_in_production)),
            ("army_supply", supply(t.army_supply as i32)),
            ("larvae", Value::int(t.larvae)),
            ("production_idle", Value::int(t.idle)),
            ("production_busy", Value::int(t.busy)),
            ("production_waiting", Value::int(t.waiting)),
            ("vision", share(tiles, 1 << p)),
            ("explored", share(tiles, 1 << (p + 8))),
            ("units", counts(&t.completed)),
            ("in_production", counts(&t.in_production)),
            ("upgrades", Value::Counts(upgrades)),
            ("techs", Value::Texts(techs)),
            ("researching", bit_names(pl.researching[p], &names::TECH)),
            ("upgrading", bit_names(pl.upgrading[p], &names::UPGRADE)),
            ("kills", Value::int(scores[row::MEN_KILLED][p])),
            ("losses", Value::int(scores[row::MEN_LOST][p])),
            (
                "buildings_razed",
                Value::int(scores[row::BUILDINGS_RAZED][p]),
            ),
            ("buildings_lost", Value::int(scores[row::BUILDINGS_LOST][p])),
        ];
        let mut types: Vec<(u16, i64, i64)> =
            t.completed.iter().map(|&(id, n)| (id, n, 0)).collect();
        for &(id, n) in &t.in_production {
            match types.iter_mut().find(|e| e.0 == id) {
                Some(e) => e.2 = n,
                None => types.push((id, 0, n)),
            }
        }
        types.sort_unstable();
        out.push(Summary { player, row, types });
    }
    out
}

/// A row per unit the event log follows.
pub(crate) fn units(game: &Game) -> Vec<Row> {
    let mut out = Vec::new();
    for list in [game.units.active, game.units.hidden] {
        for u in game.units.walk(list) {
            let Some(id) = game.event_unit_id(u) else {
                continue;
            };
            let r = &game.units[u];
            let t = r.unit_id.0;
            let shields = units::SHIELD_ENABLED[usize::from(t)] != 0;
            let energy = flags(t) & special_ability::SPELLCASTER != 0;
            let target = r.order_target.unit;
            out.push(vec![
                ("unit", Value::int(id)),
                ("unit_type", unit_type(t)),
                ("player", Value::int(r.player)),
                ("x", Value::int(r.flingy.position.x)),
                ("y", Value::int(r.flingy.position.y)),
                ("hp", points(i64::from(r.flingy.hp))),
                (
                    "shields",
                    if shields {
                        points(i64::from(r.shields))
                    } else {
                        Value::Float(None)
                    },
                ),
                (
                    "energy",
                    if energy {
                        points(i64::from(r.energy))
                    } else {
                        Value::Float(None)
                    },
                ),
                ("order", Value::text(order_name(r.order.0))),
                ("order_id", Value::int(r.order.0)),
                (
                    "target",
                    Value::Int(
                        (target != Slot::NONE)
                            .then(|| game.event_unit_id(target))
                            .flatten()
                            .map(i64::from),
                    ),
                ),
                (
                    "completed",
                    Value::Bool(Some(r.status_flags & status::COMPLETED != 0)),
                ),
            ]);
        }
    }
    out
}
