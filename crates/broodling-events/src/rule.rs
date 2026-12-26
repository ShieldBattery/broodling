//! Rules over events: an event kind, and the values some of its fields must hold, with the
//! fields named as Parquet names its columns (`docs/events.md` 1):
//!
//! ```text
//! order_changed:unit_type=PROTOSS_INTERCEPTOR,PROTOSS_SCARAB
//! damage:cause=BURNING
//! command:kind=SELECT:player=0
//! seen
//! ```
//!
//! An event matches when it is of the kind and each field named holds one of the values listed
//! for it. A value is an enum value's name, with or without the part all its values share, a
//! number, `true` or `false`, or `none` for a field that is not set. The schema's descriptor
//! resolves the names once; matching reads the event as encoded, without decoding it.

use broodling_event_schema::FILE_DESCRIPTOR_SET;
use prost_reflect::{DescriptorPool, EnumDescriptor, FieldDescriptor, Kind, MessageDescriptor};
use std::sync::OnceLock;

/// The schema, decoded once.
fn pool() -> Result<&'static DescriptorPool, String> {
    static POOL: OnceLock<Result<DescriptorPool, String>> = OnceLock::new();
    POOL.get_or_init(|| DescriptorPool::decode(FILE_DESCRIPTOR_SET).map_err(|e| e.to_string()))
        .as_ref()
        .map_err(Clone::clone)
}

/// A rule, resolved against the schema.
#[derive(Clone, Debug)]
pub(crate) struct Rule {
    /// The kind's field number in `Event`.
    kind: u32,
    conditions: Vec<Condition>,
}

/// One field and the values it must hold.
#[derive(Clone, Debug)]
struct Condition {
    /// Field numbers from the kind's message down to the field.
    path: Vec<u32>,
    /// Whether the value is zigzag encoded (`sint32`, `sint64`).
    zigzag: bool,
    /// Whether the field itself can be unset; a message on the path that is not set leaves it
    /// unset either way.
    presence: bool,
    /// The values that match, `None` for unset.
    values: Vec<Option<i64>>,
}

impl Rule {
    pub fn parse(text: &str) -> Result<Self, String> {
        let event = pool()?
            .get_message_by_name("broodling.events.v1.Event")
            .ok_or("the schema has no Event")?;
        let mut parts = text.split(':');
        let name = parts.next().unwrap_or_default().trim();
        let Some(kind) = event
            .oneofs()
            .flat_map(|o| o.fields().collect::<Vec<_>>())
            .find(|f| f.name() == name)
        else {
            return Err(format!("{text}: there is no event kind {name:?}"));
        };
        let Kind::Message(message) = kind.kind() else {
            return Err(format!("{text}: {name} is not a message"));
        };
        let conditions = parts
            .map(|part| Condition::parse(&message, part).map_err(|e| format!("{text}: {e}")))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            kind: kind.number(),
            conditions,
        })
    }

    /// Whether `encoded`, an event's kind as `pb::event::Kind::encode` writes it (its field's
    /// tag and length, then the message), matches.
    pub fn matches(&self, encoded: &[u8]) -> bool {
        let Some((tag, rest)) = varint(encoded) else {
            return false;
        };
        if tag >> 3 != u64::from(self.kind) {
            return false;
        }
        let Some((len, rest)) = varint(rest) else {
            return false;
        };
        let Some(message) = usize::try_from(len).ok().and_then(|n| rest.get(..n)) else {
            return false;
        };
        self.conditions.iter().all(|c| c.matches(message))
    }
}

impl Condition {
    fn parse(message: &MessageDescriptor, part: &str) -> Result<Self, String> {
        let Some((column, values)) = part.split_once('=') else {
            return Err(format!("{part:?} is not <column>=<value>,..."));
        };
        let column = column.trim();
        let path = resolve(message, column)
            .ok_or_else(|| format!("{} has no column {column:?} to filter on", message.name()))?;
        let Some((field, outer)) = path.split_last() else {
            return Err(format!("{column:?} names no field"));
        };
        let kind = field.kind();
        let zigzag = matches!(kind, Kind::Sint32 | Kind::Sint64);
        if !(zigzag
            || matches!(
                kind,
                Kind::Int32
                    | Kind::Int64
                    | Kind::Uint32
                    | Kind::Uint64
                    | Kind::Bool
                    | Kind::Enum(_)
            ))
        {
            return Err(format!(
                "{column} is not a whole number, a truth value or an enum"
            ));
        }
        let can_be_unset = field.supports_presence() || !outer.is_empty();
        let values = values
            .split(',')
            .map(|v| value(v.trim(), &kind, can_be_unset).map_err(|e| format!("{column}: {e}")))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            path: path.iter().map(FieldDescriptor::number).collect(),
            zigzag,
            presence: field.supports_presence(),
            values,
        })
    }

    fn matches(&self, mut message: &[u8]) -> bool {
        let Some((&last, outer)) = self.path.split_last() else {
            return false;
        };
        for &number in outer {
            match field(message, number) {
                Some(Wire::Bytes(inner)) => message = inner,
                _ => return self.values.contains(&None),
            }
        }
        let value = match field(message, last) {
            Some(Wire::Varint(v)) if self.zigzag => Some(((v >> 1) as i64) ^ -((v & 1) as i64)),
            Some(Wire::Varint(v)) => Some(v as i64),
            Some(_) => return false,
            None if self.presence => None,
            // A field without presence is not written when it holds 0.
            None => Some(0),
        };
        self.values.contains(&value)
    }
}

/// The fields a Parquet column of `message` reads, outermost first: a nested message's field
/// is its name, `_`, and the inner column (`unit_type` is `unit.type`). The fields of a `oneof`
/// other than a proto3 `optional` are not columns of their own and are not found.
fn resolve(message: &MessageDescriptor, column: &str) -> Option<Vec<FieldDescriptor>> {
    for field in message.fields() {
        if field.containing_oneof().is_some_and(|o| !o.is_synthetic()) || field.is_list() {
            continue;
        }
        if field.name() == column {
            return Some(vec![field]);
        }
        let rest = column
            .strip_prefix(field.name())
            .and_then(|r| r.strip_prefix('_'));
        if let (Some(rest), Kind::Message(inner)) = (rest, field.kind())
            && let Some(mut path) = resolve(&inner, rest)
        {
            path.insert(0, field);
            return Some(path);
        }
    }
    None
}

/// The part every value of an enum starts with: `UNIT_TYPE_` for `UnitType`.
fn enum_prefix(e: &EnumDescriptor) -> String {
    let mut out = String::new();
    for (i, c) in e.name().chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            out.push('_');
        }
        out.push(c.to_ascii_uppercase());
    }
    out.push('_');
    out
}

/// A value as a field of `kind` holds it.
fn value(text: &str, kind: &Kind, can_be_unset: bool) -> Result<Option<i64>, String> {
    if text == "none" {
        return if can_be_unset {
            Ok(None)
        } else {
            Err("the field is never unset".to_string())
        };
    }
    if let Ok(n) = text.parse::<i64>() {
        return Ok(Some(n));
    }
    match kind {
        Kind::Bool => match text {
            "true" => Ok(Some(1)),
            "false" => Ok(Some(0)),
            _ => Err(format!("{text:?} is not true or false")),
        },
        Kind::Enum(e) => e
            .get_value_by_name(text)
            .or_else(|| e.get_value_by_name(&format!("{}{text}", enum_prefix(e))))
            .map(|v| Some(i64::from(v.number())))
            .ok_or_else(|| format!("{} has no value {text:?}", e.name())),
        _ => Err(format!("{text:?} is not a number")),
    }
}

/// A field's value as encoded.
enum Wire<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
    Fixed,
}

/// The varint `bytes` start with, and what follows it.
fn varint(bytes: &[u8]) -> Option<(u64, &[u8])> {
    let mut value = 0u64;
    for (i, &b) in bytes.iter().enumerate().take(10) {
        value |= u64::from(b & 0x7f) << (7 * i);
        if b & 0x80 == 0 {
            return Some((value, &bytes[i + 1..]));
        }
    }
    None
}

/// The last value of field `number` in an encoded message, if it is there.
fn field(mut message: &[u8], number: u32) -> Option<Wire<'_>> {
    let mut found = None;
    while !message.is_empty() {
        let (tag, rest) = varint(message)?;
        let (value, rest) = match tag & 7 {
            0 => {
                let (v, rest) = varint(rest)?;
                (Wire::Varint(v), rest)
            }
            1 => (Wire::Fixed, rest.get(8..)?),
            2 => {
                let (len, rest) = varint(rest)?;
                let len = usize::try_from(len).ok()?;
                (Wire::Bytes(rest.get(..len)?), rest.get(len..)?)
            }
            5 => (Wire::Fixed, rest.get(4..)?),
            _ => return None,
        };
        if tag >> 3 == u64::from(number) {
            found = Some(value);
        }
        message = rest;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use broodling_event_schema::v1 as pb;
    use pb::event::Kind as K;

    fn matches(rule: &str, kind: &K) -> bool {
        let mut bytes = Vec::new();
        kind.encode(&mut bytes);
        Rule::parse(rule).expect("parses").matches(&bytes)
    }

    fn order(unit_type: pb::UnitType, order: pb::OrderType) -> K {
        K::OrderChanged(pb::OrderChanged {
            unit: Some(pb::Unit {
                id: 4,
                r#type: unit_type.into(),
                ..pb::Unit::default()
            }),
            order: order.into(),
            ..pb::OrderChanged::default()
        })
    }

    #[test]
    fn a_rule_matches_its_kind_and_values() {
        let interceptor = order(
            pb::UnitType::ProtossInterceptor,
            pb::OrderType::InterceptorAttack,
        );
        let rule = "order_changed:unit_type=PROTOSS_INTERCEPTOR,PROTOSS_SCARAB";
        assert!(matches(rule, &interceptor));
        assert!(matches("order_changed", &interceptor));
        assert!(matches(
            "order_changed:unit_type=UNIT_TYPE_PROTOSS_INTERCEPTOR:order=INTERCEPTOR_ATTACK",
            &interceptor
        ));
        assert!(!matches("order_changed:order=GUARD", &interceptor));
        assert!(!matches("damage", &interceptor));
        assert!(!matches(
            rule,
            &order(pb::UnitType::ProtossCarrier, pb::OrderType::Guard)
        ));
    }

    #[test]
    fn unwritten_values_are_zero_or_none() {
        // A Marine (type 0) and the Die order (0) are not written at all.
        let marine = order(pb::UnitType::TerranMarine, pb::OrderType::Die);
        assert!(matches(
            "order_changed:unit_type=TERRAN_MARINE:order=0",
            &marine
        ));
        assert!(matches("order_changed:target_id=none", &marine));
        assert!(!matches("order_changed:unit_id=none", &marine));
        let burn = K::Damage(pb::Damage {
            unit: Some(pb::Unit::default()),
            cause: pb::DamageCause::Burning.into(),
            hp: 0.08,
            ..pb::Damage::default()
        });
        assert!(matches("damage:cause=BURNING:weapon=none", &burn));
        assert!(!matches("damage:cause=WEAPON", &burn));
    }

    #[test]
    fn bad_rules_say_why() {
        for (rule, says) in [
            ("ordr_changed", "no event kind"),
            ("order_changed:unit_typ=X", "no column"),
            ("order_changed:unit_type=ZERG_DRONEX", "no value"),
            ("damage:hp=3", "not a whole number"),
            ("command:units=3", "no column"),
            ("refused:action=train", "no column"),
            ("order_changed:order=none", "never unset"),
            ("order_changed:order", "is not <column>=<value>"),
        ] {
            let e = Rule::parse(rule).expect_err(rule);
            assert!(e.contains(says), "{rule}: {e}");
        }
    }
}
