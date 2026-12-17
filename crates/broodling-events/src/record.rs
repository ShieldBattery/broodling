//! Events as rows: each kind's fields under its own names, with unit types, weapons, orders,
//! techs and upgrades named, and hit points, shields and supply in the game's own units.

use crate::names;
use crate::table::{Row, Value};
use broodling_core::events::{CommandEvent, CommandKind, Event, NO_UNIT, Record};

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

/// The kind's name and its fields, `CommandUnit` aside (the writer folds those into their
/// command).
pub(crate) fn fields(r: &Record) -> (&'static str, Row) {
    match r.event {
        Event::UnitCreated {
            unit: u,
            tag,
            unit_type: t,
            player: p,
            x,
            y,
        } => (
            "unit_created",
            vec![
                ("unit", unit(u)),
                ("unit_type", unit_type(t)),
                ("player", Value::int(p)),
                ("x", Value::int(x)),
                ("y", Value::int(y)),
                ("tag", Value::int(tag)),
            ],
        ),
        Event::UnitCompleted {
            unit: u,
            unit_type: t,
            player: p,
        } => (
            "unit_completed",
            vec![
                ("unit", unit(u)),
                ("unit_type", unit_type(t)),
                ("player", Value::int(p)),
            ],
        ),
        Event::UnitMorphed { unit: u, from, to } => (
            "unit_morphed",
            vec![
                ("unit", unit(u)),
                ("from", unit_type(from)),
                ("to", unit_type(to)),
            ],
        ),
        Event::UnitDied {
            unit: u,
            unit_type: t,
            player: p,
            x,
            y,
            killer,
            killer_player,
        } => (
            "unit_died",
            vec![
                ("unit", unit(u)),
                ("unit_type", unit_type(t)),
                ("player", Value::int(p)),
                ("x", Value::int(x)),
                ("y", Value::int(y)),
                ("killer", unit(killer)),
                ("killer_player", player(killer_player)),
            ],
        ),
        Event::OwnerChanged { unit: u, from, to } => (
            "owner_changed",
            vec![
                ("unit", unit(u)),
                ("from", Value::int(from)),
                ("to", Value::int(to)),
            ],
        ),
        Event::Command(c) => ("command", command(&c, &[])),
        Event::CommandUnit { unit: u } => ("command_unit", vec![("unit", unit(u))]),
        Event::Refused {
            unit: u,
            unit_type: t,
            phase,
            reason,
        } => (
            "refused",
            vec![
                ("unit", unit(u)),
                ("unit_type", unit_type(t)),
                (
                    "phase",
                    Value::text(match phase {
                        broodling_core::events::Phase::Command => "command",
                        broodling_core::events::Phase::Arrival => "arrival",
                    }),
                ),
                ("reason", Value::text(reason.name())),
            ],
        ),
        Event::ConstructionStarted {
            builder,
            building,
            unit_type: t,
            player: p,
            supply: s,
        } => (
            "construction_started",
            vec![
                ("builder", unit(builder)),
                ("building", unit(building)),
                ("unit_type", unit_type(t)),
                ("player", Value::int(p)),
                ("supply", supply(s)),
            ],
        ),
        Event::ProductionQueued {
            producer,
            unit_type: t,
        } => (
            "production_queued",
            vec![("producer", unit(producer)), ("unit_type", unit_type(t))],
        ),
        Event::ProductionStarted {
            producer,
            unit: u,
            unit_type: t,
            player: p,
            supply: s,
        } => (
            "production_started",
            vec![
                ("producer", unit(producer)),
                ("unit", unit(u)),
                ("unit_type", unit_type(t)),
                ("player", Value::int(p)),
                ("supply", supply(s)),
            ],
        ),
        Event::ProductionStalled {
            producer,
            unit_type: t,
        } => (
            "production_stalled",
            vec![
                ("producer", unit(producer)),
                ("unit_type", unit_type(t)),
                ("reason", Value::text("supply")),
            ],
        ),
        Event::ProductionCanceled {
            producer,
            unit_type: t,
        } => (
            "production_canceled",
            vec![("producer", unit(producer)), ("unit_type", unit_type(t))],
        ),
        Event::Attack {
            unit: u,
            target,
            weapon,
        } => (
            "attack",
            vec![
                ("unit", unit(u)),
                ("target", unit(target)),
                ("weapon", Value::text(name(&names::WEAPON, weapon))),
                ("weapon_id", Value::int(weapon)),
            ],
        ),
        Event::Damage {
            unit: u,
            attacker,
            player: p,
            weapon,
            hp,
            shields,
            hp_left,
        } => (
            "damage",
            vec![
                ("unit", unit(u)),
                ("attacker", unit(attacker)),
                ("attacker_player", player(p)),
                (
                    "weapon",
                    Value::Text(weapon.map(|w| name(&names::WEAPON, w))),
                ),
                ("weapon_id", Value::Int(weapon.map(i64::from))),
                ("hp", points(i64::from(hp))),
                ("shields", points(i64::from(shields))),
                ("hp_left", points(i64::from(hp_left))),
            ],
        ),
        Event::SpellHit {
            unit: u,
            caster,
            weapon,
        } => (
            "spell_hit",
            vec![
                ("unit", unit(u)),
                ("caster", unit(caster)),
                ("spell", Value::text(name(&names::WEAPON, weapon))),
                ("weapon_id", Value::int(weapon)),
            ],
        ),
        Event::SpellCast {
            unit: u,
            order: o,
            target,
            x,
            y,
        } => {
            let mut row = vec![("unit", unit(u))];
            row.extend(order(o));
            row.extend([
                ("target", unit(target)),
                ("x", Value::int(x)),
                ("y", Value::int(y)),
            ]);
            ("spell_cast", row)
        }
        Event::StatusChanged {
            unit: u,
            status,
            on,
        } => (
            "status_changed",
            vec![
                ("unit", unit(u)),
                ("status", Value::text(status.name())),
                ("on", Value::Bool(Some(on))),
            ],
        ),
        Event::OrderChanged {
            unit: u,
            order: o,
            target,
            x,
            y,
        } => {
            let mut row = vec![("unit", unit(u))];
            row.extend(order(o));
            row.extend([
                ("target", unit(target)),
                ("x", Value::int(x)),
                ("y", Value::int(y)),
            ]);
            ("order_changed", row)
        }
        Event::Research {
            unit: u,
            player: p,
            tech,
            stage,
            supply: s,
        } => (
            "research",
            vec![
                ("unit", unit(u)),
                ("player", Value::int(p)),
                ("tech", tech_name(tech)),
                ("stage", Value::text(stage.name())),
                ("supply", supply(s)),
            ],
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
            vec![
                ("unit", unit(u)),
                ("player", Value::int(p)),
                ("upgrade", upgrade_name(upgrade)),
                ("level", Value::int(level)),
                ("stage", Value::text(stage.name())),
                ("supply", supply(s)),
            ],
        ),
        Event::ResourcesDelivered {
            unit: u,
            player: p,
            gas,
            amount,
        } => (
            "resources_delivered",
            vec![
                ("unit", unit(u)),
                ("player", Value::int(p)),
                (
                    "resource",
                    Value::text(if gas { "gas" } else { "minerals" }),
                ),
                ("amount", Value::int(amount)),
            ],
        ),
        Event::Seen { unit: u, by } => ("seen", vec![("unit", unit(u)), ("by", Value::int(by))]),
        Event::VisionChanged { unit: u, seen_by } => (
            "vision_changed",
            vec![
                ("unit", unit(u)),
                (
                    "seen_by",
                    Value::Ints((0..8).filter(|p| seen_by & (1 << p) != 0).collect()),
                ),
            ],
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

/// A command's row, with the units it acted on.
pub(crate) fn command(c: &CommandEvent, units: &[u32]) -> Row {
    let (x, y) = c.pos.map_or((None, None), |(x, y)| (Some(x), Some(y)));
    let research = match c.kind {
        CommandKind::Research => c.value.map(|v| name(&names::TECH, v as usize)),
        CommandKind::Upgrade => c.value.map(|v| name(&names::UPGRADE, v as usize)),
        _ => None,
    };
    vec![
        ("player", Value::int(c.player)),
        ("command", Value::text(c.kind.name())),
        (
            "units",
            Value::Ints(units.iter().map(|&u| i64::from(u)).collect()),
        ),
        ("x", Value::Int(x.map(i64::from))),
        ("y", Value::Int(y.map(i64::from))),
        ("target", unit(c.target)),
        (
            "unit_type",
            Value::Text(c.unit_type.map(|t| name(&names::UNIT, t))),
        ),
        ("order", Value::Text(c.order.map(order_name))),
        ("order_id", Value::Int(c.order.map(i64::from))),
        ("queued", Value::Bool(c.queued)),
        ("research", Value::Text(research)),
        ("value", Value::Int(c.value.map(i64::from))),
    ]
}
