//! Snapshots of a game's state: a summary per player, and on request every unit's state.

use crate::convert::{points, supply};
use crate::filter::NEUTRAL;
use broodling_core::Game;
use broodling_core::list::Slot;
use broodling_core::unit::status;
use broodling_event_schema::v1 as pb;
use broodling_rules::generated::units;
use broodling_rules::special_ability;
use std::collections::BTreeMap;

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
    /// Completed and in production, by type.
    units: BTreeMap<u16, (u32, u32)>,
    workers: u32,
    workers_in_production: u32,
    /// In halves.
    army_supply: i32,
    larvae: u32,
    idle: u32,
    busy: u32,
    waiting: u32,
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
                    t.units.entry(next).or_default().1 += n;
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
                t.units.entry(id).or_default().0 += 1;
                if worker {
                    t.workers += 1;
                } else {
                    t.army_supply += i32::from(units::SUPPLY_REQUIRED[usize::from(id)]);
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
                t.units.entry(id).or_default().1 += 1;
                if worker {
                    t.workers_in_production += 1;
                }
            }
        }
    }
    t
}

/// The ids whose bit is set in `mask`.
fn bits(mask: u64) -> Vec<i32> {
    (0..64).filter(|&b| mask & (1 << b) != 0).collect()
}

/// `tiles` of the map's `total` tiles, as a share.
fn share(tiles: u32, total: u32) -> f32 {
    if total == 0 {
        return 0.0;
    }
    (f64::from(tiles) / f64::from(total)) as f32
}

/// The players a summary covers: humans and computers, and those that left (kinds 0x0a and
/// 0x0b) unless `departed` leaves them out.
const fn summarized(kind: u8, departed: bool) -> bool {
    match kind {
        1 | 2 => true,
        0x0a | 0x0b => !departed,
        _ => false,
    }
}

/// A summary per player; with `departed`, none for a player who left.
pub(crate) fn summaries(
    game: &Game,
    departed: bool,
) -> impl Iterator<Item = pb::PlayerSummary> + '_ {
    let vision = game.vision_tiles();
    (0..8)
        .filter(move |&p| summarized(game.players.kinds[usize::from(p)], departed))
        .map(move |p| summary(game, p, vision))
}

fn summary(game: &Game, player: u8, vision: ([u32; 8], [u32; 8], u32)) -> pb::PlayerSummary {
    use broodling_core::scores::row;
    let (pl, p) = (&game.players, usize::from(player));
    let race = usize::from(pl.races[p]).min(2);
    let (seen, explored, total) = vision;
    let score = |row: usize| pl.scores.rows[row][p];
    let t = tally(game, player);
    pb::PlayerSummary {
        frame: game.frame,
        player: u32::from(player),
        minerals: pl.minerals[p],
        gas: pl.gas[p],
        gathered_minerals: pl.cumulative_minerals[p],
        gathered_gas: pl.cumulative_gas[p],
        supply_used: supply(pl.all.supply[race][p]),
        supply_provided: supply(pl.completed.supply[race][p]),
        supply_max: supply(pl.supply_max[race][p]),
        workers: t.workers,
        workers_in_production: t.workers_in_production,
        army_supply: supply(t.army_supply),
        larvae: t.larvae,
        production_idle: t.idle,
        production_busy: t.busy,
        production_waiting: t.waiting,
        vision: share(seen[p], total),
        explored: share(explored[p], total),
        units: t
            .units
            .iter()
            .map(|(&id, &(completed, in_production))| pb::UnitCount {
                r#type: i32::from(id),
                completed,
                in_production,
            })
            .collect(),
        upgrades: (0..)
            .zip(&pl.upgrade_level[p])
            .filter(|&(_, &level)| level != 0)
            .map(|(upgrade, &level)| pb::UpgradeLevel {
                upgrade,
                level: u32::from(level),
            })
            .collect(),
        techs: (0..)
            .zip(&pl.tech_researched[p])
            .filter(|&(_, &researched)| researched != 0)
            .map(|(tech, _)| tech)
            .collect(),
        researching: bits(pl.researching[p]),
        upgrading: bits(pl.upgrading[p]),
        kills: score(row::MEN_KILLED),
        losses: score(row::MEN_LOST),
        buildings_razed: score(row::BUILDINGS_RAZED),
        buildings_lost: score(row::BUILDINGS_LOST),
    }
}

/// The state of each unit the event log follows; with `neutral`, none of the neutral player's.
pub(crate) fn units(game: &Game, neutral: bool) -> impl Iterator<Item = pb::UnitState> + '_ {
    [game.units.active, game.units.hidden]
        .into_iter()
        .flat_map(|list| game.units.walk(list))
        .filter_map(move |u| {
            let r = &game.units[u];
            if neutral && r.player == NEUTRAL {
                return None;
            }
            let id = game.event_unit_id(u)?;
            let t = r.unit_id.0;
            let shields = units::SHIELD_ENABLED[usize::from(t)] != 0;
            let energy = flags(t) & special_ability::SPELLCASTER != 0;
            let target = r.order_target.unit;
            Some(pb::UnitState {
                frame: game.frame,
                unit: Some(pb::Unit {
                    id,
                    r#type: i32::from(t),
                    player: u32::from(r.player),
                    x: i32::from(r.flingy.position.x),
                    y: i32::from(r.flingy.position.y),
                    parent: game.event_unit_id(r.hangar_parent),
                }),
                hp: points(r.flingy.hp),
                shields: shields.then(|| points(r.shields)),
                energy: energy.then(|| points(i32::from(r.energy))),
                order: i32::from(r.order.0),
                target: (target != Slot::NONE)
                    .then(|| game.event_unit_id(target))
                    .flatten(),
                completed: r.status_flags & status::COMPLETED != 0,
            })
        })
}
