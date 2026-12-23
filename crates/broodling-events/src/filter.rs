//! What a stream leaves out. A filter is one of the names below, or a rule over the events
//! (`rule.rs`): an event kind, and values its fields must hold, as Parquet names the columns.
//! A named filter is a rule too where a rule can say it; the others the writer applies in code.
//! The header lists the filters a stream applied, as they were given.

use crate::rule::Rule;
use broodling_event_schema::v1 as pb;

/// The neutral player, who owns the map's resources and critters and a departed player's units.
pub(crate) const NEUTRAL: u8 = 11;

/// What a named filter is.
#[derive(Clone, Copy, Debug)]
enum Named {
    Rule(&'static str),
    /// The neutral player's units: no unit state, and no event for their creation.
    NeutralUnits,
    /// No summary of a player after they left.
    DepartedPlayers,
}

/// Every filter known by name.
const NAMED: [(&str, Named); 6] = [
    ("neutral-units", Named::NeutralUnits),
    ("departed-players", Named::DepartedPlayers),
    (
        "selections",
        Named::Rule(
            "command:kind=SELECT,SELECT_ADD,SELECT_REMOVE,HOTKEY_ASSIGN,HOTKEY_RECALL,\
             HOTKEY_ADD,HOTKEY_OTHER",
        ),
    ),
    (
        "zerg-lifecycle-orders",
        Named::Rule("order_changed:order=LARVA,UNIT_MORPH,ZERG_BIRTH"),
    ),
    (
        "interceptor-scarab-orders",
        Named::Rule("order_changed:unit_type=PROTOSS_INTERCEPTOR,PROTOSS_SCARAB"),
    ),
    ("burning", Named::Rule("damage:cause=BURNING")),
];

/// What `broodling events` leaves out unless told to keep it.
pub const DEFAULTS: [&str; 6] = [
    "neutral-units",
    "departed-players",
    "selections",
    "zerg-lifecycle-orders",
    "interceptor-scarab-orders",
    "burning",
];

/// Every filter known by name, with its rule where it is one.
pub fn named() -> impl Iterator<Item = (&'static str, Option<&'static str>)> {
    NAMED.iter().map(|&(name, what)| {
        let rule = match what {
            Named::Rule(rule) => Some(rule),
            _ => None,
        };
        (name, rule)
    })
}

/// Whether `text` names a filter or is a rule, and why not if neither.
pub fn check(text: &str) -> Result<(), String> {
    Filters::parse([text]).map(|_| ())
}

/// The filters a stream applies.
#[derive(Clone, Debug, Default)]
pub(crate) struct Filters {
    pub neutral_units: bool,
    pub departed_players: bool,
    rules: Vec<Rule>,
}

impl Filters {
    /// The filters `texts` name or state.
    pub fn parse<'a>(texts: impl IntoIterator<Item = &'a str>) -> Result<Self, String> {
        let mut filters = Self::default();
        for text in texts {
            let text = text.trim();
            match NAMED.iter().find(|(name, _)| *name == text) {
                Some((_, Named::NeutralUnits)) => filters.neutral_units = true,
                Some((_, Named::DepartedPlayers)) => filters.departed_players = true,
                Some((_, Named::Rule(rule))) => filters.rules.push(Rule::parse(rule)?),
                None => filters.rules.push(Rule::parse(text).map_err(|e| {
                    let names: Vec<&str> = NAMED.iter().map(|(n, _)| *n).collect();
                    format!("{e} (the named filters are {})", names.join(", "))
                })?),
            }
        }
        Ok(filters)
    }

    /// Whether the stream keeps an event of `kind`. `scratch` holds it encoded for the rules.
    pub fn keeps(&self, kind: &pb::event::Kind, scratch: &mut Vec<u8>) -> bool {
        if self.neutral_units
            && let pb::event::Kind::UnitCreated(c) = kind
            && c.unit
                .as_ref()
                .is_some_and(|u| u.player == u32::from(NEUTRAL))
        {
            return false;
        }
        if self.rules.is_empty() {
            return true;
        }
        scratch.clear();
        kind.encode(scratch);
        !self.rules.iter().any(|r| r.matches(scratch))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_named_filter_parses_and_the_defaults_are_named() {
        for (name, _) in named() {
            Filters::parse([name]).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        for name in DEFAULTS {
            assert!(named().any(|(n, _)| n == name), "{name}");
        }
        let all = Filters::parse(DEFAULTS).expect("the defaults parse");
        assert!(all.neutral_units && all.departed_players);
        assert_eq!(all.rules.len(), 4);
    }

    #[test]
    fn an_unknown_name_lists_the_named_filters() {
        let e = check("minerals").expect_err("not a filter");
        assert!(
            e.contains("no event kind") && e.contains("neutral-units"),
            "{e}"
        );
        assert!(check("seen").is_ok());
    }
}
