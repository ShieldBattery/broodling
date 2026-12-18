//! Events as rows: each kind's fields under its own names, with unit types, weapons, orders,
//! techs and upgrades named, and hit points, shields and supply in the game's own units.
//!
//! Every row about a unit starts with that unit: `unit`, `unit_type`, `player`, `x`, `y`. Each
//! other unit it involves follows under its role: `target`, `target_type`, `target_player`, and
//! the same for an attacker, a caster or a killer; a builder, producer or source by id and type.

use crate::names;
use crate::table::{Row, Value};
use broodling_core::events::{
    Action, CommandEvent, CommandKind, Event, NO_UNIT, Record, Spell, UnitRef,
};

/// A unit field: its id, or missing for none.
fn unit(id: u32) -> Value {
    Value::Int((id != NO_UNIT).then_some(i64::from(id)))
}

fn name(table: &[&str], id: impl Into<usize>) -> String {
    let id = id.into();
    match table.get(id) {
        Some(n) if !n.is_empty() => names::display(n).to_string(),
        _ => format!("#{id}"),
    }
}

pub(crate) fn unit_type(id: u16) -> Value {
    Value::text(name(&names::UNIT, id))
}

pub(crate) fn tech_name(id: u8) -> Value {
    Value::text(name(&names::TECH, id))
}

pub(crate) fn upgrade_name(id: u8) -> Value {
    Value::text(name(&names::UPGRADE, id))
}

/// An order's name. orders.dat labels the move order (6) "Ignore", which reads as the opposite
/// of what it does.
pub(crate) fn order_name(id: u8) -> String {
    if id == 6 {
        "Move".to_string()
    } else {
        name(&names::ORDER, id)
    }
}

fn order(id: u8) -> [(&'static str, Value); 2] {
    [
        ("order", Value::text(order_name(id))),
        ("order_id", Value::int(id)),
    ]
}

/// A spell's name, and its weapon where it has one.
fn spell(s: Spell) -> [(&'static str, Value); 2] {
    let (spell, weapon) = match s {
        Spell::Weapon(w) => (name(&names::WEAPON, w), Some(w)),
        Spell::Tech(t) => (name(&names::TECH, t), None),
    };
    [
        ("spell", Value::text(spell)),
        ("weapon_id", Value::Int(weapon.map(i64::from))),
    ]
}

/// What an action is for: the type to be made, the tech, the upgrade or the order.
fn action_item(a: Action) -> Value {
    match a {
        Action::Build(t) | Action::Train(t) | Action::Morph(t) | Action::Land(t) => unit_type(t),
        Action::Research(t) | Action::Use(t) => tech_name(t),
        Action::Upgrade(u) => upgrade_name(u),
        Action::Order(o) => Value::text(order_name(o)),
    }
}

/// Hit points or shields in 1/256 as the game's units.
pub(crate) fn points(v: i64) -> Value {
    Value::Float(Some(v as f64 / 256.0))
}

/// Supply in the game's halves as real supply.
pub(crate) fn supply(halves: impl Into<i32>) -> Value {
    Value::Float(Some(f64::from(halves.into()) / 2.0))
}

fn player(p: Option<u8>) -> Value {
    Value::Int(p.map(i64::from))
}

/// A unit type that may be missing.
fn maybe_type(t: Option<u16>) -> Value {
    Value::Text(t.map(|t| name(&names::UNIT, t)))
}

/// The row's own unit: id, type, owner and position, all missing for none.
fn subject(u: UnitRef) -> [(&'static str, Value); 5] {
    let some = !u.is_none();
    [
        ("unit", unit(u.id)),
        ("unit_type", maybe_type(some.then_some(u.unit_type))),
        ("player", player(some.then_some(u.player))),
        ("x", Value::Int(some.then_some(i64::from(u.x)))),
        ("y", Value::Int(some.then_some(i64::from(u.y)))),
    ]
}

/// Another unit by id and type, under the names of its role.
fn party(names: [&'static str; 2], u: UnitRef) -> [(&'static str, Value); 2] {
    let some = !u.is_none();
    [
        (names[0], unit(u.id)),
        (names[1], maybe_type(some.then_some(u.unit_type))),
    ]
}

/// Another unit by id, type and owner, under the names of its role.
fn opponent(names: [&'static str; 3], u: UnitRef) -> [(&'static str, Value); 3] {
    let [id, ty] = party([names[0], names[1]], u);
    let some = !u.is_none();
    [id, ty, (names[2], player(some.then_some(u.player)))]
}

/// A row: the subject's fields, then the rest.
fn row(u: UnitRef, rest: impl IntoIterator<Item = (&'static str, Value)>) -> Row {
    let mut row: Row = subject(u).into();
    row.extend(rest);
    row
}

const TARGET: [&str; 3] = ["target", "target_type", "target_player"];

/// A death's fields after the unit: why, and the killer.
fn death(
    cause: broodling_core::events::Cause,
    killer: UnitRef,
    killer_player: Option<u8>,
) -> [(&'static str, Value); 4] {
    let [k, kt] = party(["killer", "killer_type"], killer);
    [
        ("cause", Value::text(cause.name())),
        k,
        kt,
        ("killer_player", player(killer_player)),
    ]
}

/// The kind's name and its fields, `CommandUnit` aside (the writer folds those into their
/// command).
pub(crate) fn fields(r: &Record) -> (&'static str, Row) {
    match r.event {
        Event::UnitCreated {
            unit: u,
            tag,
            source,
        } => (
            "unit_created",
            row(
                u,
                party(["source", "source_type"], source)
                    .into_iter()
                    .chain([("tag", Value::int(tag))]),
            ),
        ),
        Event::UnitStarted {
            unit: u,
            tag,
            producer,
            supply: s,
        } => (
            "unit_started",
            row(
                u,
                [("supply", supply(s))]
                    .into_iter()
                    .chain(party(["producer", "producer_type"], producer))
                    .chain([("tag", Value::int(tag))]),
            ),
        ),
        Event::UnitCompleted { unit: u } => ("unit_completed", row(u, [])),
        Event::UnitCanceled {
            unit: u,
            reverts_to,
        } => (
            "unit_canceled",
            row(u, [("reverts_to", maybe_type(reverts_to))]),
        ),
        Event::UnitMorphed { unit: u, from } => {
            ("unit_morphed", row(u, [("from", unit_type(from))]))
        }
        Event::UnitDied {
            unit: u,
            cause,
            killer,
            killer_player,
        } => ("unit_died", row(u, death(cause, killer, killer_player))),
        Event::BuildingStarted {
            unit: u,
            tag,
            builder,
            supply: s,
        } => (
            "building_started",
            row(
                u,
                [("supply", supply(s))]
                    .into_iter()
                    .chain(party(["builder", "builder_type"], builder))
                    .chain([("tag", Value::int(tag))]),
            ),
        ),
        Event::BuildingCompleted { unit: u } => ("building_completed", row(u, [])),
        Event::BuildingCanceled {
            unit: u,
            reverts_to,
        } => (
            "building_canceled",
            row(u, [("reverts_to", maybe_type(reverts_to))]),
        ),
        Event::BuildingDestroyed {
            unit: u,
            cause,
            killer,
            killer_player,
        } => (
            "building_destroyed",
            row(u, death(cause, killer, killer_player)),
        ),
        Event::OwnerChanged { unit: u, from } => {
            ("owner_changed", row(u, [("from", Value::int(from))]))
        }
        Event::Command(c) => ("command", command(&c, &[])),
        Event::CommandUnit { unit: u } => ("command_unit", vec![("unit", unit(u))]),
        Event::Refused {
            unit: u,
            action,
            target,
            at,
            phase,
            reason,
        } => {
            let (site, point) = if action.places() {
                (at, None)
            } else {
                (None, at)
            };
            let coordinate = |v: Option<i16>| Value::Int(v.map(i64::from));
            let mut row = row(
                u,
                [
                    ("action", Value::text(action.name())),
                    ("item", action_item(action)),
                    ("site_x", coordinate(site.map(|p| p.0))),
                    ("site_y", coordinate(site.map(|p| p.1))),
                ],
            );
            row.extend(opponent(TARGET, target));
            row.extend([
                ("target_x", coordinate(point.map(|p| p.0))),
                ("target_y", coordinate(point.map(|p| p.1))),
                ("phase", Value::text(phase.name())),
                ("reason", Value::text(reason.name())),
            ]);
            ("refused", row)
        }
        Event::ProductionQueued { unit: u, item } => {
            ("production_queued", row(u, [("item", unit_type(item))]))
        }
        Event::ProductionStalled {
            unit: u,
            item,
            reason,
        } => (
            "production_stalled",
            row(
                u,
                [
                    ("item", unit_type(item)),
                    ("reason", Value::text(reason.name())),
                ],
            ),
        ),
        Event::ProductionCanceled { unit: u, item } => {
            ("production_canceled", row(u, [("item", unit_type(item))]))
        }
        Event::Attack {
            unit: u,
            target,
            weapon,
        } => (
            "attack",
            row(
                u,
                opponent(TARGET, target).into_iter().chain([
                    ("weapon", Value::text(name(&names::WEAPON, weapon))),
                    ("weapon_id", Value::int(weapon)),
                ]),
            ),
        ),
        Event::Damage {
            unit: u,
            attacker,
            attacker_player,
            weapon,
            hp,
            shields,
            hp_left,
        } => (
            "damage",
            row(
                u,
                party(["attacker", "attacker_type"], attacker)
                    .into_iter()
                    .chain([
                        ("attacker_player", player(attacker_player)),
                        (
                            "weapon",
                            Value::Text(weapon.map(|w| name(&names::WEAPON, w))),
                        ),
                        ("weapon_id", Value::Int(weapon.map(i64::from))),
                        ("hp", points(i64::from(hp))),
                        ("shields", points(i64::from(shields))),
                        ("hp_left", points(i64::from(hp_left))),
                    ]),
            ),
        ),
        Event::SpellHit {
            unit: u,
            caster,
            spell: s,
        } => (
            "spell_hit",
            row(
                u,
                opponent(["caster", "caster_type", "caster_player"], caster)
                    .into_iter()
                    .chain(spell(s)),
            ),
        ),
        Event::SpellCast {
            unit: u,
            spell: s,
            order: o,
            target,
            target_x,
            target_y,
        } => (
            "spell_cast",
            row(
                u,
                spell(s)
                    .into_iter()
                    .chain(order(o))
                    .chain(opponent(TARGET, target))
                    .chain(target_point(target_x, target_y)),
            ),
        ),
        Event::StatusChanged {
            unit: u,
            status,
            on,
        } => (
            "status_changed",
            row(
                u,
                [
                    ("status", Value::text(status.name())),
                    ("on", Value::Bool(Some(on))),
                ],
            ),
        ),
        Event::OrderChanged {
            unit: u,
            order: o,
            target,
            target_x,
            target_y,
        } => (
            "order_changed",
            row(
                u,
                order(o)
                    .into_iter()
                    .chain(opponent(TARGET, target))
                    .chain(target_point(target_x, target_y)),
            ),
        ),
        Event::Research {
            unit: u,
            player: p,
            tech,
            stage,
            supply: s,
        } => (
            "research",
            owned_row(
                u,
                p,
                [
                    ("tech", tech_name(tech)),
                    ("stage", Value::text(stage.name())),
                    ("supply", supply(s)),
                ],
            ),
        ),
        Event::Upgrade {
            unit: u,
            player: p,
            upgrade,
            level,
            stage,
            supply: s,
        } => (
            "upgrade",
            owned_row(
                u,
                p,
                [
                    ("upgrade", upgrade_name(upgrade)),
                    ("level", Value::int(level)),
                    ("stage", Value::text(stage.name())),
                    ("supply", supply(s)),
                ],
            ),
        ),
        Event::ResourcesDelivered {
            unit: u,
            gas,
            amount,
        } => (
            "resources_delivered",
            row(
                u,
                [
                    (
                        "resource",
                        Value::text(if gas { "gas" } else { "minerals" }),
                    ),
                    ("amount", Value::int(amount)),
                ],
            ),
        ),
        Event::Seen { unit: u, by } => ("seen", row(u, [("by", Value::int(by))])),
        Event::VisionChanged { unit: u, seen_by } => (
            "vision_changed",
            row(
                u,
                [(
                    "seen_by",
                    Value::Ints((0..8).filter(|p| seen_by & (1 << p) != 0).collect()),
                )],
            ),
        ),
        Event::PlayerLeft { player: p } => ("player_left", vec![("player", Value::int(p))]),
        Event::PlayerResult { player: p, result } => (
            "player_result",
            vec![
                ("player", Value::int(p)),
                (
                    "result",
                    Value::text(match result {
                        0 => "playing",
                        1 => "dropped",
                        2 => "defeated",
                        _ => "victorious",
                    }),
                ),
            ],
        ),
        Event::Inexact { reason } => (
            "inexact",
            vec![("reason", Value::text(format!("{reason:?}")))],
        ),
    }
}

/// An order's or spell's point.
fn target_point(x: i16, y: i16) -> [(&'static str, Value); 2] {
    [("target_x", Value::int(x)), ("target_y", Value::int(y))]
}

/// A row whose unit may be missing but whose player is known: a research begun before the log.
fn owned_row(u: UnitRef, p: u8, rest: impl IntoIterator<Item = (&'static str, Value)>) -> Row {
    let mut row = row(u, rest);
    if let Some(field) = row.iter_mut().find(|(n, _)| *n == "player") {
        field.1 = Value::int(p);
    }
    row
}

/// A command's row, with the units it acted on.
pub(crate) fn command(c: &CommandEvent, units: &[u32]) -> Row {
    let (x, y) = c.pos.map_or((None, None), |(x, y)| (Some(x), Some(y)));
    let research = match c.kind {
        CommandKind::Research => c.value.map(|v| name(&names::TECH, v as usize)),
        CommandKind::Upgrade => c.value.map(|v| name(&names::UPGRADE, v as usize)),
        _ => None,
    };
    let mut row = vec![
        ("player", Value::int(c.player)),
        ("command", Value::text(c.kind.name())),
        (
            "units",
            Value::Ints(units.iter().map(|&u| i64::from(u)).collect()),
        ),
        ("x", Value::Int(x.map(i64::from))),
        ("y", Value::Int(y.map(i64::from))),
    ];
    row.extend(opponent(TARGET, c.target));
    row.extend([
        ("unit_type", maybe_type(c.unit_type)),
        ("order", Value::Text(c.order.map(order_name))),
        ("order_id", Value::Int(c.order.map(i64::from))),
        ("queued", Value::Bool(c.queued)),
        ("research", Value::Text(research)),
        ("value", Value::Int(c.value.map(i64::from))),
    ]);
    row
}
