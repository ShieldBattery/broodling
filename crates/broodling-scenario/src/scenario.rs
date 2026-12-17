//! The scenario description: a line-based text file, `#` starting a comment.
//!
//! ```text
//! map (2)Boxer.scm            # base terrain: a map bundled with the game
//! seed 0x5eed                 # the game's random seed
//! name a game #X3             # the game's name, to the line's end: this line takes no comment
//! end 1400                    # the replay's last frame
//! cheats                      # the game template allows cheat codes (command 0x12)
//! mapunits                    # the map's own units and start locations, before the scenario's
//! shieldbattery logic=3       # an `Sbat` section: ShieldBattery playback, and its shared control
//! player 0 terran             # a human player; every other slot is empty
//! player 1 zerg computer      # a computer player
//! player 2 zerg force=2       # a player of force 2 (1 to 4; force 1 when not given)
//! player 3 protoss neutral    # a neutral slot (type 7; `rescuable` for type 3)
//! force 2 allied victory      # force 2's flags: random, allied, victory, vision
//! tech 0 0x01                 # player 0 has Lockdown researched
//! upgrade 0 0x05 1            # player 0 starts with level 1 of upgrade 5
//! settings 0x0e minerals=0 gas=0 time=1   # a unit type's own costs (UNIx), the rest as units.dat
//! unit ghost 0x01 0 1000 1000 energy=100   # name, type, owner, x, y, properties
//! grid wall 0xb0 11 656 96 64 32 5 2   # name, type, owner, x, y, dx, dy, columns, rows
//! at 4 0 select ghost         # at frame 4, player 0 selects
//! at 5 0 selectadd dropship   # adds to its selection (`selectremove` takes away)
//! at 6 0 order 0x73 dropship  # targeted order 0x73 on a named unit
//! at 9 0 order 0x06 1200 1000 queued   # or at a point
//! at 11 0 rightclick 300 250  # a right click on a unit or at a point
//! at 12 0 raw 13 01 00        # any other command, as bytes after the user byte
//! props 1 hp=50 hallucinated  # UPRP record 1 (of 64), for Create Unit with Properties (action 11)
//! trigsplit 2                 # the triggers in two TRIG sections, the second from trigger 2
//! section TRIG 00 01 02       # a raw CHK section, after all the others (name padded to 4)
//! ```
//!
//! Locations and triggers are `crate::triggers`'s.
//!
//! Unit properties are those of a map's `UNIT` entry: `hp=`, `shields=` and `energy=` in
//! percent, `resources=`, `hangar=`, and the state flags `cloaked`, `burrowed`, `lifted`,
//! `hallucinated` and `invincible`; and `link=<name>`, which pairs a Nydus Canal with its exit or
//! a Terran building with its add-on, as a map does.

use crate::chk::{TECHS, UNIT_TYPES, UPGRADES};
use crate::triggers::{LocationSpec, TriggerSpec, fields};

/// An id the tables have a row for: a `settings` unit past the table would index past
/// `units.dat`.
fn below<T: Into<usize> + Copy>(v: T, n: usize, what: &str) -> Result<(), String> {
    if v.into() < n {
        Ok(())
    } else {
        Err(format!("{what} {} is past the table's {n}", v.into()))
    }
}

/// A player of the map's 12 slots.
fn player(w: &str) -> Result<u8, String> {
    let p: u8 = number(w)?;
    below(p, 12, "player")?;
    Ok(p)
}

/// The most units a `grid` line may make: the extended unit limit.
const MAX_GRID: u32 = 3400;

/// The pools a `limits` line names, in `LMTS` order.
pub const LIMIT_POOLS: [&str; 7] = [
    "images", "sprites", "lone", "units", "bullets", "orders", "fog",
];

/// A parsed scenario.
#[derive(Clone, Debug, Default)]
pub struct Scenario {
    pub map: String,
    pub seed: u32,
    /// The game's name in the header (`name`), at most 23 bytes; the tool's own when not given.
    /// A `#X1` to `#X5` tag in it is the speed SC:R's lobby played the game at
    /// (`map-settings.md` 6).
    pub name: Option<String>,
    /// The game template allows cheat codes (`cheats`).
    pub cheats: bool,
    /// The replay records no pool limits (`limits legacy`), so the game plays it on the legacy
    /// pools.
    pub legacy_limits: bool,
    /// Pool limits set by `limits <pool>=<n>`, in `LMTS` order (images, sprites, lone sprites,
    /// units, bullets, orders, fog sprites); a pool without one keeps the extended limit.
    pub limits: [Option<u32>; 7],
    /// The map's own `UNIT` entries are kept, ahead of the scenario's (`mapunits`).
    pub map_units: bool,
    /// The triggers written as two `TRIG` sections, the second from this trigger (`trigsplit`).
    pub trig_split: Option<usize>,
    /// Raw `CHK` sections written after the tool's own, in order (`section`).
    pub sections: Vec<([u8; 4], Vec<u8>)>,
    pub end: u32,
    /// Each player and its race (0 Zerg, 1 Terran, 2 Protoss).
    pub players: Vec<(u8, u8)>,
    /// The players among them that are computers.
    pub computers: Vec<u8>,
    /// (player, slot type) for the players neither human nor computer: rescuable (3) or
    /// neutral (7). They give no commands.
    pub passive: Vec<(u8, u8)>,
    /// (player, force 1 to 4) for the players not in force 1.
    pub forces: Vec<(u8, u8)>,
    /// Each force's `FORC` flags: random start (1), allied (2), allied victory (4), shared
    /// vision (8).
    pub force_flags: [u8; 4],
    /// (player, tech) researched.
    pub techs: Vec<(u8, u8)>,
    /// (player, upgrade, starting level).
    pub upgrades: Vec<(u8, u8, u8)>,
    /// Unit types given their own settings: minerals, gas, build time.
    pub settings: Vec<UnitSettings>,
    pub units: Vec<UnitSpec>,
    /// `UPRP` records by number (1 to 64), each the properties of a `unit` line.
    pub props: Vec<(u8, UnitSpec)>,
    pub commands: Vec<CommandSpec>,
    pub locations: Vec<LocationSpec>,
    pub triggers: Vec<TriggerSpec>,
    /// A game template other than Use Map Settings (`template`).
    pub template: Option<Template>,
    /// An `Sbat` section's game logic version and disabled fixes (`shieldbattery`): the replay
    /// plays as ShieldBattery plays it, and a template with teams as shared control.
    pub shieldbattery: Option<(u16, u32)>,
    /// Whether the last `trigger` is still open for `if` and `do` lines.
    pub(crate) open: bool,
}

/// The header's game template for a game that does not use the map's settings
/// (`game-start.md` 2.1): `template <game type> [subtype=] [value=] [victory=] [resources=]
/// [units=] [minerals=] [teams=]`. `value` is the u32 at +4 (Greed's and Slaughter's target).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Template {
    pub game_type: u16,
    pub sub_type: u16,
    pub value: u32,
    pub victory: u8,
    pub resources: u8,
    pub starting_units: u8,
    pub minerals: u32,
    pub teams: u8,
}

/// A unit type's costs and build time in the map's `UNIx`, overriding units.dat.
#[derive(Clone, Copy, Debug)]
pub struct UnitSettings {
    pub unit_type: u16,
    pub minerals: Option<u16>,
    pub gas: Option<u16>,
    pub time: Option<u16>,
}

#[derive(Clone, Debug, Default)]
pub struct UnitSpec {
    pub name: String,
    pub unit_type: u16,
    pub owner: u8,
    pub x: u16,
    pub y: u16,
    /// `UNIT`'s valid-elements mask and values.
    pub elements: u16,
    pub hp: u8,
    pub shields: u8,
    pub energy: u8,
    pub resources: u32,
    pub hangar: u16,
    /// `UNIT`'s state flags (each also marked valid).
    pub state: u16,
    /// The unit this one is paired with (`UNIT`'s related instance).
    pub link: Option<String>,
}

#[derive(Clone, Debug)]
pub struct CommandSpec {
    pub frame: u32,
    pub player: u8,
    pub what: Command,
}

#[derive(Clone, Debug)]
pub enum Command {
    Select(Vec<String>),
    /// Shift-select: the units added to the selection (0x64), or taken from it (0x65).
    SelectAdd(Vec<String>),
    SelectRemove(Vec<String>),
    /// A targeted order on a named unit or at a point, queued or not; with no order, a right
    /// click.
    Order {
        order: Option<u8>,
        target: Target,
        queued: bool,
    },
    Raw(Vec<u8>),
}

#[derive(Clone, Debug)]
pub enum Target {
    Unit(String),
    Point(u16, u16),
}

/// A line that could not be read.
#[derive(Debug)]
pub struct ParseError {
    pub line: usize,
    pub message: String,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ParseError {}

/// A number in decimal or with `0x`.
pub(crate) fn number<T: TryFrom<u64>>(s: &str) -> Result<T, String> {
    let v = match s.strip_prefix("0x") {
        Some(h) => u64::from_str_radix(h, 16),
        None => s.parse(),
    }
    .map_err(|_| format!("`{s}` is not a number"))?;
    T::try_from(v).map_err(|_| format!("`{s}` is out of range"))
}

fn race(s: &str) -> Result<u8, String> {
    match s {
        "zerg" => Ok(0),
        "terran" => Ok(1),
        "protoss" => Ok(2),
        _ => Err(format!("`{s}` is not a race")),
    }
}

impl Scenario {
    /// Whether player `p` is one of the scenario's humans: a player neither computer nor
    /// passive.
    pub fn human(&self, p: u8) -> bool {
        self.players.iter().any(|&(q, _)| q == p)
            && !self.computers.contains(&p)
            && !self.passive.iter().any(|&(q, _)| q == p)
    }

    pub fn parse(text: &str) -> Result<Self, ParseError> {
        let mut s = Scenario::default();
        for (i, line) in text.lines().enumerate() {
            // A name may hold a `#`, so its line has no comment.
            let line = match line.split_whitespace().next() == Some("name") {
                true => line.trim(),
                false => line.split('#').next().unwrap_or("").trim(),
            };
            if line.is_empty() {
                continue;
            }
            s.line(line).map_err(|message| ParseError {
                line: i + 1,
                message,
            })?;
        }
        for u in &s.units {
            if let Some(l) = &u.link
                && !s.units.iter().any(|o| &o.name == l)
            {
                return Err(ParseError {
                    line: 0,
                    message: format!("unit `{}` links to no unit `{l}`", u.name),
                });
            }
        }
        if s.open {
            return Err(ParseError {
                line: 0,
                message: "a trigger has no `end`".into(),
            });
        }
        if s.map.is_empty() || s.end == 0 || s.players.is_empty() {
            return Err(ParseError {
                line: 0,
                message: "a scenario needs `map`, `end` and a `player`".into(),
            });
        }
        Ok(s)
    }

    fn line(&mut self, line: &str) -> Result<(), String> {
        let words: Vec<&str> = line.split_whitespace().collect();
        let arg = |i: usize| -> Result<&str, String> {
            words.get(i).copied().ok_or_else(|| "too few words".into())
        };
        match words[0] {
            "map" => self.map = line["map".len()..].trim().to_string(),
            "seed" => self.seed = number(arg(1)?)?,
            "name" => {
                let name = line["name".len()..].trim();
                if name.is_empty() || name.len() > 23 || !name.is_ascii() {
                    return Err("a name is 1 to 23 ASCII characters".into());
                }
                self.name = Some(name.to_string());
            }
            "cheats" => self.cheats = true,
            "limits" => {
                for w in &words[1..] {
                    let pool = |name: &str| LIMIT_POOLS.iter().position(|&p| p == name);
                    match w.split_once('=') {
                        None if *w == "legacy" => self.legacy_limits = true,
                        Some((name, v)) if pool(name).is_some() => {
                            self.limits[pool(name).unwrap_or(0)] = Some(number(v)?);
                        }
                        _ => return Err(format!("unknown limits field `{w}`")),
                    }
                }
            }
            "mapunits" => self.map_units = true,
            "trigsplit" => self.trig_split = Some(number(arg(1)?)?),
            "section" => {
                let name = arg(1)?.as_bytes();
                if name.is_empty() || name.len() > 4 {
                    return Err("section: a name of 1 to 4 characters".into());
                }
                let mut tag = *b"    ";
                tag[..name.len()].copy_from_slice(name);
                let data = words[2..]
                    .iter()
                    .map(|b| {
                        u8::from_str_radix(b, 16).map_err(|_| format!("`{b}` is not a hex byte"))
                    })
                    .collect::<Result<_, _>>()?;
                self.sections.push((tag, data));
            }
            "shieldbattery" => {
                let (mut logic, mut disabled) = (3, 0);
                for w in &words[1..] {
                    match w.split_once('=') {
                        Some(("logic", v)) => logic = number(v)?,
                        Some(("disabled", v)) => disabled = number(v)?,
                        _ => return Err(format!("unknown shieldbattery field `{w}`")),
                    }
                }
                self.shieldbattery = Some((logic, disabled));
            }
            "template" => {
                let mut t = Template {
                    game_type: number(arg(1)?)?,
                    ..Template::default()
                };
                for w in &words[2..] {
                    match w.split_once('=') {
                        Some(("subtype", v)) => t.sub_type = number(v)?,
                        Some(("value", v)) => t.value = number(v)?,
                        Some(("victory", v)) => t.victory = number(v)?,
                        Some(("resources", v)) => t.resources = number(v)?,
                        Some(("units", v)) => t.starting_units = number(v)?,
                        Some(("minerals", v)) => t.minerals = number(v)?,
                        Some(("teams", v)) => t.teams = number(v)?,
                        _ => return Err(format!("unknown template field `{w}`")),
                    }
                }
                self.template = Some(t);
            }
            // `end` alone closes a trigger; with a frame it is the replay's last frame.
            "end" if words.len() > 1 => self.end = number(arg(1)?)?,
            "player" => {
                let p: u8 = number(arg(1)?)?;
                if p >= 8 {
                    return Err("a player is 0 to 7".into());
                }
                self.players.push((p, race(arg(2)?)?));
                let kinds = ["computer", "neutral", "rescuable"];
                if words.iter().filter(|w| kinds.contains(w)).count() > 1 {
                    return Err("a player is one of computer, neutral and rescuable".into());
                }
                for w in words.iter().skip(3) {
                    match w.split_once('=') {
                        None if *w == "computer" => self.computers.push(p),
                        None if *w == "neutral" => self.passive.push((p, 7)),
                        None if *w == "rescuable" => self.passive.push((p, 3)),
                        Some(("force", v)) => {
                            let f: u8 = number(v)?;
                            if !(1..=4).contains(&f) {
                                return Err("a force is 1 to 4".into());
                            }
                            self.forces.push((p, f));
                        }
                        _ => {
                            return Err(format!(
                                "`{w}` is not `computer`, `neutral`, `rescuable` or `force=`"
                            ));
                        }
                    }
                }
            }
            "force" => {
                let f: u8 = number(arg(1)?)?;
                if !(1..=4).contains(&f) {
                    return Err("a force is 1 to 4".into());
                }
                let mut flags = 0;
                for w in &words[2..] {
                    flags |= match *w {
                        "random" => 1,
                        "allied" => 2,
                        "victory" => 4,
                        "vision" => 8,
                        _ => return Err(format!("unknown force flag `{w}`")),
                    };
                }
                self.force_flags[usize::from(f - 1)] = flags;
            }
            "tech" => {
                let t = (player(arg(1)?)?, number(arg(2)?)?);
                below(t.1, TECHS, "tech")?;
                self.techs.push(t);
            }
            "upgrade" => {
                let u = (player(arg(1)?)?, number(arg(2)?)?, number(arg(3)?)?);
                below(u.1, UPGRADES, "upgrade")?;
                self.upgrades.push(u);
            }
            "unit" => self.units.push(unit(&words)?),
            "props" => {
                let n: u8 = number(words.get(1).ok_or("props: a record number, properties")?)?;
                if !(1..=64).contains(&n) {
                    return Err(format!("props {n}: records are 1 to 64"));
                }
                let mut u = UnitSpec::default();
                properties(&mut u, &words[2..])?;
                self.props.push((n, u));
            }
            "location" => {
                if words.len() != 6 {
                    return Err("location: name, left, top, right, bottom".into());
                }
                let r = [
                    number(words[2])?,
                    number(words[3])?,
                    number(words[4])?,
                    number(words[5])?,
                ];
                self.locations.push(LocationSpec {
                    name: words[1].to_string(),
                    rect: r,
                });
            }
            "trigger" => {
                if self.open {
                    return Err("a trigger inside a trigger".into());
                }
                // The owner bytes a `TRIG` record has: players, Current Player (which the game
                // gives to no one), All Players and the forces.
                let owner = match arg(1)? {
                    "all" => 17,
                    "current" => 13,
                    "force1" => 18,
                    "force2" => 19,
                    "force3" => 20,
                    "force4" => 21,
                    p => number::<u8>(p)
                        .ok()
                        .filter(|&p| p < 8)
                        .ok_or("trigger: a player 0 to 7, all, current, or force1 to force4")?,
                };
                self.triggers.push(TriggerSpec {
                    owner,
                    ..Default::default()
                });
                self.open = true;
            }
            "if" | "do" | "end" if !self.open => {
                return Err(format!("`{}` outside a trigger", words[0]));
            }
            "if" | "do" => {
                let id = number(arg(1)?)?;
                let f = fields(&words[2..])?;
                let t = self.triggers.last_mut().expect("an open trigger");
                if words[0] == "if" {
                    t.conditions.push((id, f));
                } else {
                    t.actions.push((id, f));
                }
            }
            "end" => self.open = false,
            "settings" => {
                let mut u = UnitSettings {
                    unit_type: number(arg(1)?)?,
                    minerals: None,
                    gas: None,
                    time: None,
                };
                for w in &words[2..] {
                    match w.split_once('=') {
                        Some(("minerals", v)) => u.minerals = Some(number(v)?),
                        Some(("gas", v)) => u.gas = Some(number(v)?),
                        Some(("time", v)) => u.time = Some(number(v)?),
                        _ => return Err(format!("unknown setting `{w}`")),
                    }
                }
                below(u.unit_type, UNIT_TYPES, "unit type")?;
                self.settings.push(u);
            }
            "grid" => {
                // Units in rows and columns from (x, y), named name1, name2, ... in row order.
                if words.len() != 10 {
                    return Err("grid: name, type, owner, x, y, dx, dy, columns, rows".into());
                }
                let n: Vec<u16> = words[4..]
                    .iter()
                    .map(|w| number(w))
                    .collect::<Result<_, _>>()?;
                if u32::from(n[4]) * u32::from(n[5]) > MAX_GRID {
                    return Err(format!("grid: more than {MAX_GRID} units"));
                }
                // A coordinate past 65535 is no position on any map.
                let at = |start: u16, step: u16, k: u16| {
                    step.checked_mul(k)
                        .and_then(|d| start.checked_add(d))
                        .ok_or_else(|| "grid: a position past 65535".to_string())
                };
                for row in 0..n[5] {
                    for col in 0..n[4] {
                        let i = u32::from(row) * u32::from(n[4]) + u32::from(col) + 1;
                        self.units.push(UnitSpec {
                            name: format!("{}{i}", words[1]),
                            unit_type: number(words[2])?,
                            owner: number(words[3])?,
                            x: at(n[0], n[2], col)?,
                            y: at(n[1], n[3], row)?,
                            ..Default::default()
                        });
                    }
                }
            }
            "at" => self.commands.push(command(&words)?),
            w => return Err(format!("unknown keyword `{w}`")),
        }
        Ok(())
    }
}

fn unit(words: &[&str]) -> Result<UnitSpec, String> {
    if words.len() < 6 {
        return Err("unit: name, type, owner, x, y".into());
    }
    let mut u = UnitSpec {
        name: words[1].to_string(),
        unit_type: number(words[2])?,
        owner: number(words[3])?,
        x: number(words[4])?,
        y: number(words[5])?,
        ..Default::default()
    };
    properties(&mut u, &words[6..])?;
    Ok(u)
}

/// A `unit` line's property words, into `u`.
fn properties(u: &mut UnitSpec, words: &[&str]) -> Result<(), String> {
    for w in words {
        match w.split_once('=') {
            Some(("hp", v)) => (u.elements, u.hp) = (u.elements | 0x2, number(v)?),
            Some(("shields", v)) => (u.elements, u.shields) = (u.elements | 0x4, number(v)?),
            Some(("energy", v)) => (u.elements, u.energy) = (u.elements | 0x8, number(v)?),
            Some(("resources", v)) => {
                (u.elements, u.resources) = (u.elements | 0x10, number(v)?);
            }
            Some(("hangar", v)) => (u.elements, u.hangar) = (u.elements | 0x20, number(v)?),
            Some(("link", v)) => u.link = Some(v.to_string()),
            None => {
                u.state |= match *w {
                    "cloaked" => 0x1,
                    "burrowed" => 0x2,
                    "lifted" => 0x4,
                    "hallucinated" => 0x8,
                    "invincible" => 0x10,
                    _ => return Err(format!("unknown unit property `{w}`")),
                }
            }
            Some((k, _)) => return Err(format!("unknown unit property `{k}`")),
        }
    }
    Ok(())
}

/// A command's target, a unit name or x y, and whether `queued` follows.
fn target(words: &[&str]) -> Result<(Target, bool), String> {
    let queued = words.last() == Some(&"queued");
    let target = match words {
        [name] | [name, _] if number::<u16>(name).is_err() => Target::Unit(name.to_string()),
        [x, y, ..] => Target::Point(number(x)?, number(y)?),
        _ => return Err("a target: a unit name or x y".into()),
    };
    Ok((target, queued))
}

fn command(words: &[&str]) -> Result<CommandSpec, String> {
    if words.len() < 4 {
        return Err("at: frame, player, command".into());
    }
    let frame = number(words[1])?;
    let player = number(words[2])?;
    let rest = &words[4..];
    let what = match words[3] {
        "select" => Command::Select(rest.iter().map(|s| s.to_string()).collect()),
        "selectadd" => Command::SelectAdd(rest.iter().map(|s| s.to_string()).collect()),
        "selectremove" => Command::SelectRemove(rest.iter().map(|s| s.to_string()).collect()),
        "order" => {
            let order = number(rest.first().ok_or("order: id and target")?)?;
            let (target, queued) = target(&rest[1..])?;
            Command::Order {
                order: Some(order),
                target,
                queued,
            }
        }
        "rightclick" => {
            let (target, queued) = target(rest)?;
            Command::Order {
                order: None,
                target,
                queued,
            }
        }
        "raw" => Command::Raw(
            rest.iter()
                .map(|b| u8::from_str_radix(b, 16).map_err(|_| format!("`{b}` is not a hex byte")))
                .collect::<Result<_, _>>()?,
        ),
        w => return Err(format!("unknown command `{w}`")),
    };
    Ok(CommandSpec {
        frame,
        player,
        what,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grid_past_the_map_or_the_unit_limit_is_refused() {
        // Found by the `scenario_text` fuzz target: the positions overflowed.
        let base = "map m
seed 1
end 9
player 0 terran
";
        let wide = format!(
            "{base}grid g 0 0 65000 0 1000 0 2 1
"
        );
        assert!(Scenario::parse(&wide).is_err());
        let many = format!(
            "{base}grid g 0 0 0 0 1 1 65535 65535
"
        );
        assert!(Scenario::parse(&many).is_err());
        // Also found by it: ids past their tables indexed past them when the map was built.
        for line in [
            "settings 3616 minerals=1",
            "tech 0 99",
            "upgrade 0 61 1",
            "tech 12 0",
        ] {
            assert!(
                Scenario::parse(&format!(
                    "{base}{line}
"
                ))
                .is_err(),
                "{line}"
            );
        }
        let fine = format!(
            "{base}grid g 0 0 32 32 16 16 2 2
"
        );
        assert_eq!(Scenario::parse(&fine).map(|s| s.units.len()).ok(), Some(4));
    }

    #[test]
    fn a_scenario_reads_its_lines() {
        let s = Scenario::parse(
            "map (2)Space Madness.scm   # terrain\nseed 0x5eed\nend 100\nplayer 0 terran\n\
             tech 0 0x01\nunit ghost 0x01 0 288 240 energy=100 cloaked\n\
             at 8 0 select ghost\nat 10 0 order 0x73 ghost\nat 12 0 order 0x06 300 250 queued\n",
        )
        .unwrap();
        assert_eq!(s.map, "(2)Space Madness.scm");
        assert_eq!(
            (s.seed, s.end, s.players[0], s.techs[0]),
            (0x5eed, 100, (0, 1), (0, 1))
        );
        let u = &s.units[0];
        assert_eq!(
            (u.unit_type, u.x, u.y, u.elements, u.energy, u.state),
            (1, 288, 240, 8, 100, 1)
        );
        assert!(
            matches!(&s.commands[1].what, Command::Order { order: Some(0x73), target: Target::Unit(n), queued: false } if n == "ghost")
        );
        assert!(matches!(
            s.commands[2].what,
            Command::Order {
                target: Target::Point(300, 250),
                queued: true,
                ..
            }
        ));
        assert!(Scenario::parse("seed 1\n").is_err());
    }

    #[test]
    fn a_name_keeps_its_hash() {
        let base = "map m\nend 9\nplayer 0 terran\n";
        let s =
            Scenario::parse(&format!("{base}  name UMS #X3 waits  \nseed 7 # a comment")).unwrap();
        assert_eq!(s.name.as_deref(), Some("UMS #X3 waits"));
        assert_eq!(s.seed, 7);
        assert_eq!(Scenario::parse(base).unwrap().name, None);
        assert!(Scenario::parse(&format!("{base}name 0123456789abcdefghijklmn")).is_err());
        assert!(Scenario::parse(&format!("{base}name")).is_err());
    }

    #[test]
    fn forces_trigger_owners_and_shift_selects_read() {
        let s = Scenario::parse(
            "map m\nend 9\nplayer 0 terran\nplayer 1 zerg computer force=2\nplayer 2 zerg force=1\n\
             trigger force2\nif 22\nend\ntrigger current\nif 22\nend\ntrigger all\nif 22\nend\n\
             at 4 0 selectadd a b\nat 5 0 selectremove b\n",
        )
        .unwrap();
        assert_eq!(
            (s.computers.as_slice(), s.forces.as_slice()),
            (&[1][..], &[(1, 2), (2, 1)][..])
        );
        let owners: Vec<u8> = s.triggers.iter().map(|t| t.owner).collect();
        assert_eq!(owners, [19, 13, 17]);
        assert!(matches!(&s.commands[0].what, Command::SelectAdd(n) if n.len() == 2));
        assert!(matches!(&s.commands[1].what, Command::SelectRemove(n) if n.len() == 1));
        let s = Scenario::parse(
            "map m\nend 9\nplayer 0 terran\nplayer 2 zerg neutral\nplayer 3 terran rescuable\n\
             force 1 allied vision\nforce 4 random victory\n",
        )
        .unwrap();
        assert_eq!(s.passive, [(2, 7), (3, 3)]);
        assert_eq!(s.force_flags, [10, 0, 0, 5]);
        assert!(s.human(0) && !s.human(2) && !s.human(3) && !s.human(1));
        for bad in [
            "player 1 zerg force=5",
            "player 1 zerg human",
            "player 1 zerg computer neutral",
            "trigger force5",
            "force 5 allied",
            "force 1 friendly",
        ] {
            assert!(Scenario::parse(&format!("map m\nend 9\nplayer 0 terran\n{bad}\n")).is_err());
        }
    }

    /// Every committed description still reads, so one cannot rot as the format grows. The
    /// game's maps are not needed: only the text is read.
    #[test]
    fn every_committed_scenario_parses() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        let mut n = 0;
        for entry in std::fs::read_dir(&dir).expect("the scenarios folder") {
            let path = entry.expect("a folder entry").path();
            if path.extension().is_some_and(|e| e == "txt") {
                let text = std::fs::read_to_string(&path).expect("a description reads");
                if let Err(e) = Scenario::parse(&text) {
                    panic!("{}: {e}", path.display());
                }
                n += 1;
            }
        }
        assert!(n > 0, "no scenario found in {}", dir.display());
    }
}
