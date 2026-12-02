//! The scenario description: a line-based text file, `#` starting a comment.
//!
//! ```text
//! map (2)Boxer.scm            # base terrain: a map bundled with the game
//! seed 0x5eed                 # the game's random seed
//! end 1400                    # the replay's last frame
//! player 0 terran             # a human player; every other slot is empty
//! tech 0 0x01                 # player 0 has Lockdown researched
//! upgrade 0 0x05 1            # player 0 starts with level 1 of upgrade 5
//! unit ghost 0x01 0 1000 1000 energy=100   # name, type, owner, x, y, properties
//! at 4 0 select ghost         # at frame 4, player 0 selects
//! at 6 0 order 0x73 dropship  # targeted order 0x73 on a named unit
//! at 9 0 order 0x06 1200 1000 queued   # or at a point
//! at 12 0 raw 13 01 00        # any other command, as bytes after the user byte
//! ```
//!
//! Unit properties are those of a map's `UNIT` entry: `hp=`, `shields=` and `energy=` in
//! percent, `resources=`, `hangar=`, and the state flags `cloaked`, `burrowed`, `lifted`,
//! `hallucinated` and `invincible`.

/// A parsed scenario.
#[derive(Clone, Debug, Default)]
pub struct Scenario {
    pub map: String,
    pub seed: u32,
    pub end: u32,
    /// Each human player and its race (0 Zerg, 1 Terran, 2 Protoss).
    pub players: Vec<(u8, u8)>,
    /// (player, tech) researched.
    pub techs: Vec<(u8, u8)>,
    /// (player, upgrade, starting level).
    pub upgrades: Vec<(u8, u8, u8)>,
    pub units: Vec<UnitSpec>,
    pub commands: Vec<CommandSpec>,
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
    /// A targeted order on a named unit or at a point, queued or not.
    Order {
        order: u8,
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
fn number<T: TryFrom<u64>>(s: &str) -> Result<T, String> {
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
    pub fn parse(text: &str) -> Result<Self, ParseError> {
        let mut s = Scenario::default();
        for (i, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            s.line(line).map_err(|message| ParseError {
                line: i + 1,
                message,
            })?;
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
            "end" => self.end = number(arg(1)?)?,
            "player" => {
                let p: u8 = number(arg(1)?)?;
                if p >= 8 {
                    return Err("a player is 0 to 7".into());
                }
                self.players.push((p, race(arg(2)?)?));
            }
            "tech" => self.techs.push((number(arg(1)?)?, number(arg(2)?)?)),
            "upgrade" => {
                let u = (number(arg(1)?)?, number(arg(2)?)?, number(arg(3)?)?);
                self.upgrades.push(u);
            }
            "unit" => self.units.push(unit(&words)?),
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
    for w in &words[6..] {
        match w.split_once('=') {
            Some(("hp", v)) => (u.elements, u.hp) = (u.elements | 0x2, number(v)?),
            Some(("shields", v)) => (u.elements, u.shields) = (u.elements | 0x4, number(v)?),
            Some(("energy", v)) => (u.elements, u.energy) = (u.elements | 0x8, number(v)?),
            Some(("resources", v)) => {
                (u.elements, u.resources) = (u.elements | 0x10, number(v)?);
            }
            Some(("hangar", v)) => (u.elements, u.hangar) = (u.elements | 0x20, number(v)?),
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
    Ok(u)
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
        "order" => {
            let order = number(rest.first().ok_or("order: id and target")?)?;
            let queued = rest.last() == Some(&"queued");
            let target = match rest.get(1..) {
                Some([name]) | Some([name, _]) if number::<u16>(name).is_err() => {
                    Target::Unit(name.to_string())
                }
                Some([x, y, ..]) => Target::Point(number(x)?, number(y)?),
                _ => return Err("order: a unit name or x y".into()),
            };
            Command::Order {
                order,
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
            matches!(&s.commands[1].what, Command::Order { order: 0x73, target: Target::Unit(n), queued: false } if n == "ghost")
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
