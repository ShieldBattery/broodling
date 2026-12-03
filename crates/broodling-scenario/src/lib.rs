//! Purpose-built scenario replays (`docs/scenarios.md`): a small text description of a Use Map
//! Settings game on a map bundled with the game, turned into a replay the real game plays, so
//! that a behaviour can be captured without waiting for a replay that happens to show it.
//!
//! The engine is used only to build the input: it starts the written game to name the units a
//! command refers to. What the game then does is judged only against the real game's capture.

mod chk;
mod container;
pub mod generate;
mod header;
pub mod scenario;
pub mod triggers;

use broodling_core::Game;
use broodling_core::command::tag_shift;
use container::{ReplayParts, write_replay};
use scenario::{Command, Scenario, Target};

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
    let tagged = header::tagged();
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
        tagged: &header::tagged(),
    })
}

/// From a unit's position to a placed one, in 64 bits: a placement's coordinates span all of
/// `u16`, whose square overflows `i32` (found by the `scenario_text` fuzz target).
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
    commands.sort_by_key(|c| c.frame);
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

    #[test]
    fn a_placement_at_the_far_corner_has_a_distance() {
        let far = distance_squared((i16::MIN, i16::MIN), (u16::MAX, u16::MAX));
        assert_eq!(far, 2 * (65535i64 + 32768).pow(2));
    }
}
