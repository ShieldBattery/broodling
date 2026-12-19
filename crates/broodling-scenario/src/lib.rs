//! Purpose-built scenario replays (`docs/scenarios.md`): a small text description of a game
//! (Use Map Settings unless it names another template) on a map bundled with the game, turned
//! into a replay the real game plays, so that a behavior can be captured without waiting for a
//! replay that happens to show it.
//!
//! The engine is used only to build the input: it starts the written game to name the units a
//! command refers to. What the game then does is judged only against the real game's capture.
//!
//! [`anonymize`] uses the same replay writer on a replay of a real game, to take its players'
//! names, chat and ids out before it is published.

pub mod anonymize;
mod chk;
pub mod container;
pub mod generate;
mod header;
pub mod scenario;
pub mod triggers;

use broodling_core::Game;
use broodling_core::command::tag_shift;
use container::{ReplayParts, write_replay};
use scenario::{Command, Scenario, Target};
use std::path::Path;

/// The base maps folder of a standard install.
pub const DEFAULT_MAPS: &str = r"C:\Program Files (x86)\StarCraft\Maps";

/// Why [`build_from_text`] wrote no replay.
#[derive(Debug)]
pub enum BuildError {
    /// The base map could not be read: the folder is not an install's maps, or lacks the map.
    Map(String),
    /// The scenario itself: its text does not parse, or the tool refuses what it describes.
    Scenario(String),
}

impl std::fmt::Display for BuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Map(e) | Self::Scenario(e) => f.write_str(e),
        }
    }
}

/// The replay for a scenario's text, its base map read from the `maps` folder by the file name
/// the text gives.
pub fn build_from_text(text: &str, maps: &Path) -> Result<Vec<u8>, BuildError> {
    let scenario = Scenario::parse(text).map_err(|e| BuildError::Scenario(e.to_string()))?;
    let map_path = maps.join(&scenario.map);
    let at = |e: &dyn std::fmt::Display| BuildError::Map(format!("{}: {e}", map_path.display()));
    let map = std::fs::read(&map_path).map_err(|e| at(&e))?;
    let mut raw = Vec::new();
    broodmap::extract_chk_from_map_with(&map, None, None, &Default::default(), |b| {
        raw.extend_from_slice(b)
    })
    .map_err(|e| at(&e))?;
    build(&scenario, &raw).map_err(BuildError::Scenario)
}

/// The replay for a scenario, on the base map's raw `CHK`.
pub fn build(s: &Scenario, base_chk: &[u8]) -> Result<Vec<u8>, String> {
    let chk = chk::build_chk(s, base_chk)?;
    let dim = chk::sections(&chk)
        .into_iter()
        .find(|(t, _)| t == b"DIM ")
        .map(|(_, d)| d.to_vec())
        .ok_or("no DIM")?;
    let (w, h) = (
        u16::from_le_bytes([dim[0], dim[1]]),
        u16::from_le_bytes([dim[2], dim[3]]),
    );
    let header = header::header(s, w, h);
    let names = header::names(s);
    let tagged = header::tagged(s);
    let replay = |commands: &[u8]| {
        write_replay(&ReplayParts {
            header: &header,
            commands,
            chk: &chk,
            names: &names,
            tagged: &tagged,
        })
    };
    let units = UnitNames::of(&replay(&[]), s)?;
    let commands = encode_commands(s, &units)?;
    Ok(replay(&commands))
}

/// `s`'s header, names and tagged sections around a `CHK` and a command section taken as they
/// are, with no check of either: the fuzzer's way past the replay container to the map's
/// sections (`fuzz/`). The header's map size is the first well-formed `DIM`'s, else 64 by 64.
pub fn replay_around(s: &Scenario, chk: &[u8], commands: &[u8]) -> Vec<u8> {
    let (w, h) = chk::sections(chk)
        .into_iter()
        .find(|(t, d)| t == b"DIM " && d.len() >= 4)
        .map_or((64, 64), |(_, d)| {
            (
                u16::from_le_bytes([d[0], d[1]]),
                u16::from_le_bytes([d[2], d[3]]),
            )
        });
    write_replay(&ReplayParts {
        header: &header::header(s, w, h),
        commands,
        chk,
        names: &header::names(s),
        tagged: &header::tagged(s),
    })
}

/// From a unit's position to a placed one, in 64 bits: a placement's coordinates span all of
/// `u16`, whose square overflows `i32`.
fn distance_squared(at: (i16, i16), placed: (u16, u16)) -> i64 {
    let dx = i64::from(at.0) - i64::from(placed.0);
    let dy = i64::from(at.1) - i64::from(placed.1);
    dx * dx + dy * dy
}

/// The tag and position of each named unit, read from the engine's game at its start.
struct UnitNames(Vec<(String, u32, u16, u16)>);

impl UnitNames {
    fn of(replay: &[u8], s: &Scenario) -> Result<Self, String> {
        let loaded = broodling_load::game_setup_from_replay(replay).map_err(|e| e.to_string())?;
        let shift = tag_shift(loaded.setup.limits.units);
        let game = Game::start(&loaded.setup).map_err(|e| format!("{e:?}"))?;
        let image = game.export();
        let live: Vec<_> = image
            .units
            .iter()
            .filter(|u| {
                image.lists.active.contains(&u.slot) || image.lists.hidden.contains(&u.slot)
            })
            .collect();
        let mut names = Vec::new();
        // A start location is no unit. In a melee-family game the map's units of the players
        // are not placed, so a name there takes the starting unit of the type and owner nearest
        // its position.
        for spec in s.units.iter().filter(|u| u.unit_type != START_LOCATION) {
            // The unit of the type and owner nearest the position it was placed at.
            let found = live
                .iter()
                .filter(|u| u.unit.unit_id.0 == spec.unit_type && u.unit.player == spec.owner)
                .min_by_key(|u| {
                    let p = u.unit.flingy.position;
                    distance_squared((p.x, p.y), (spec.x, spec.y))
                });
            // A unit the start does not create (its slot is empty, say) has no name; a command
            // naming it is refused.
            let Some(found) = found else {
                continue;
            };
            let tag = (found.slot.index() as u32 + 1) | u32::from(found.use_counter) << shift;
            let p = found.unit.flingy.position;
            names.push((spec.name.clone(), tag, p.x as u16, p.y as u16));
        }
        Ok(Self(names))
    }

    fn get(&self, name: &str) -> Result<(u32, u16, u16), String> {
        self.0
            .iter()
            .find(|(n, ..)| n == name)
            .map(|&(_, tag, x, y)| (tag, x, y))
            .ok_or_else(|| format!("no unit named `{name}` in the game at its start"))
    }
}

/// The start location unit type.
const START_LOCATION: u16 = 0xd6;

/// No fog type: a target given by unit or by point.
const NO_FOW: u16 = 0xe4;

/// The command stream: per frame, the frame, the byte count, then each command's user byte (the
/// player's storm id, its slot here) and bytes. Select is the extended 0x63, an order the
/// extended targeted order 0x61 and a right click 0x60, as a 13515 client sends them; a shift
/// select adds with 0x64 and removes with 0x65.
fn encode_commands(s: &Scenario, units: &UnitNames) -> Result<Vec<u8>, String> {
    let mut by_frame: Vec<(u32, Vec<u8>)> = Vec::new();
    let mut commands = s.commands.clone();
    // A live game runs a step's turns by storm id, 7 down to 0, and records them in that order;
    // a ShieldBattery replay holds no other, so its frame's commands go by player descending.
    if s.shieldbattery.is_some() {
        commands.sort_by_key(|c| (c.frame, std::cmp::Reverse(c.player)));
    } else {
        commands.sort_by_key(|c| c.frame);
    }
    for c in &commands {
        if c.frame >= s.end {
            return Err(format!("a command at frame {} is past the end", c.frame));
        }
        let mut b = vec![c.player];
        match &c.what {
            Command::Select(names) | Command::SelectAdd(names) | Command::SelectRemove(names) => {
                let id = match &c.what {
                    Command::SelectAdd(_) => 0x64,
                    Command::SelectRemove(_) => 0x65,
                    _ => 0x63,
                };
                b.extend_from_slice(&[id, names.len() as u8]);
                for n in names {
                    b.extend_from_slice(&units.get(n)?.0.to_le_bytes());
                }
            }
            Command::Order {
                order,
                target,
                queued,
            } => {
                let (tag, x, y) = match target {
                    Target::Unit(n) => units.get(n)?,
                    Target::Point(x, y) => (0, *x, *y),
                };
                // A targeted order is 0x61; a right click, 0x60, has no order byte.
                b.push(if order.is_some() { 0x61 } else { 0x60 });
                b.extend_from_slice(&x.to_le_bytes());
                b.extend_from_slice(&y.to_le_bytes());
                b.extend_from_slice(&tag.to_le_bytes());
                b.extend_from_slice(&NO_FOW.to_le_bytes());
                b.extend(order.iter().copied().chain([u8::from(*queued)]));
            }
            Command::Raw(bytes) => b.extend_from_slice(bytes),
        }
        match by_frame.last_mut() {
            Some((f, batch)) if *f == c.frame && batch.len() + b.len() <= 0xff => {
                batch.extend_from_slice(&b)
            }
            _ => by_frame.push((c.frame, b)),
        }
    }
    let mut out = Vec::new();
    for (frame, batch) in by_frame {
        out.extend_from_slice(&frame.to_le_bytes());
        out.push(batch.len() as u8);
        out.extend_from_slice(&batch);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A blank 64 by 64 base map: what `chk::build_chk` takes from one.
    fn blank_base() -> Vec<u8> {
        let mut chk = Vec::new();
        let mut section = |tag: &[u8; 4], data: &[u8]| {
            chk.extend_from_slice(tag);
            chk.extend_from_slice(&(data.len() as u32).to_le_bytes());
            chk.extend_from_slice(data);
        };
        section(b"DIM ", &[64, 0, 64, 0]);
        section(b"ERA ", &[0, 0]);
        section(b"MTXM", &[0; 64 * 64 * 2]);
        section(b"THG2", &[]);
        section(b"VCOD", &[0; 0x420]);
        chk
    }

    #[test]
    fn limits_legacy_drops_only_the_limits_section() {
        let text = "map blank\nend 10\nplayer 0 terran\n";
        let plain = Scenario::parse(text).expect("parses");
        let legacy = Scenario::parse(&format!("{text}limits legacy\n")).expect("parses");
        let tags = |s: &Scenario| -> Vec<[u8; 4]> {
            header::tagged(s).into_iter().map(|(t, _)| t).collect()
        };
        assert_eq!(
            tags(&plain),
            [*b"SKIN", *b"LMTS", *b"BFIX", *b"CCLR", *b"GCFG"]
        );
        assert_eq!(tags(&legacy), [*b"SKIN", *b"BFIX", *b"CCLR", *b"GCFG"]);
        // Every other section is byte for byte the same, so a scenario without the line writes
        // what it wrote before.
        let without: Vec<_> = header::tagged(&plain)
            .into_iter()
            .filter(|(t, _)| t != b"LMTS")
            .collect();
        assert_eq!(without, header::tagged(&legacy));
        // The engine reads the replays' limits back: legacy without the section.
        let chk = chk::build_chk(&plain, &blank_base()).expect("a map");
        let pools = |s: &Scenario| {
            let replay = replay_around(s, &chk, &[]);
            broodling_load::game_setup_from_replay(&replay)
                .expect("loads")
                .setup
                .limits
        };
        assert_ne!(pools(&plain), pools(&legacy));
        // One pool set alone: only that word of the section changes.
        let low = Scenario::parse(&format!("{text}limits sprites=2600\n")).expect("parses");
        let lmts = |s: &Scenario| {
            header::tagged(s)
                .into_iter()
                .find(|(t, _)| t == b"LMTS")
                .expect("LMTS")
                .1
        };
        let (a, b) = (lmts(&plain), lmts(&low));
        assert_eq!(a[..4], b[..4]);
        assert_eq!(b[4..8], 2600u32.to_le_bytes());
        assert_eq!(a[8..], b[8..]);
        assert_eq!(pools(&low).sprites, 2600);
    }

    #[test]
    fn the_engine_reads_back_the_sbat_section_it_was_given() {
        let text = "map blank\nend 10\ntemplate 11 subtype=1 value=2 victory=1 resources=1 \
                    units=2 teams=2\nshieldbattery\nplayer 0 terran\nplayer 1 protoss\n\
                    player 2 zerg force=2\nplayer 3 terran force=2\n";
        let s = Scenario::parse(text).expect("parses");
        let chk = chk::build_chk(&s, &blank_base()).expect("a map");
        let replay = replay_around(&s, &chk, &[]);
        let loaded = broodling_load::game_setup_from_replay(&replay).expect("loads");
        let shared = loaded.setup.shared_control.expect("shared control");
        assert_eq!(shared.main_players, [0, 2, 0xff, 0xff]);
        // Each team's four lobby slots take its humans' races in turn.
        assert_eq!(shared.starting_races, [1, 2, 1, 2, 0, 1, 0, 1, 0, 0, 0, 0]);
        assert_eq!(loaded.setup.logic.version, 3);
        // Without the line, no section: stock playback.
        let plain = Scenario::parse(&text.replace("shieldbattery\n", "")).expect("parses");
        let replay = replay_around(&plain, &chk, &[]);
        let loaded = broodling_load::game_setup_from_replay(&replay).expect("loads");
        assert!(loaded.setup.shared_control.is_none());
        // Without teams the section holds no main players, and the game is not shared control.
        let no_teams = "map blank
end 10
shieldbattery logic=8
player 0 zerg
";
        let s = Scenario::parse(no_teams).expect("parses");
        let chk = chk::build_chk(&s, &blank_base()).expect("a map");
        let loaded =
            broodling_load::game_setup_from_replay(&replay_around(&s, &chk, &[])).expect("loads");
        assert!(loaded.setup.shared_control.is_none());
        assert_eq!(loaded.setup.logic.version, 8);
    }

    #[test]
    fn a_placement_at_the_far_corner_has_a_distance() {
        let far = distance_squared((i16::MIN, i16::MIN), (u16::MAX, u16::MAX));
        assert_eq!(far, 2 * (65535i64 + 32768).pow(2));
    }
}
