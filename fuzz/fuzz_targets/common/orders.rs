//! Well-formed commands built from the fuzzer's bytes against a game's units, as the wire bytes
//! a 13515 client sends: shared by `play_orders`, which decodes and plays them, and `live_turns`,
//! which sends them through ShieldBattery's filter in a turn. The vocabulary is the scenario
//! generator's (`broodling_scenario::generate`), with an id outside it drawn now and then.

use broodling_core::Game;
use broodling_core::list::Slot;
use broodling_scenario::generate::{BUILDINGS, PRODUCED, SIMPLE_COMMANDS, TARGETED_ORDERS};

/// The orders a build command carries.
const BUILD_ORDERS: [u8; 7] = [0x19, 0x1e, 0x1f, 0x24, 0x2e, 0x47, 0x9b];

/// No fog type: a target given by unit or by point.
const NO_FOW: u16 = 0xe4;

/// Reads the input a byte at a time, zero once it runs out.
pub struct Bytes<'a>(pub &'a [u8]);

impl Bytes<'_> {
    pub fn u8(&mut self) -> u8 {
        let Some((&b, rest)) = self.0.split_first() else {
            return 0;
        };
        self.0 = rest;
        b
    }

    pub fn u16(&mut self) -> u16 {
        u16::from(self.u8()) | u16::from(self.u8()) << 8
    }

    /// One of `items` most of the time, any byte otherwise.
    fn listed(&mut self, items: &[u16]) -> u16 {
        let pick = self.u8();
        if pick < 0xe0 {
            items[usize::from(pick) % items.len()]
        } else {
            u16::from(self.u8())
        }
    }
}

/// A unit of any player, or none.
fn any_unit(game: &Game, b: &mut Bytes) -> Option<Slot> {
    let n = game.units.walk(game.units.active).count();
    if n == 0 {
        return None;
    }
    game.units
        .walk(game.units.active)
        .nth(usize::from(b.u16()) % n)
}

fn tag(game: &Game, s: Slot) -> u32 {
    game.units.pool.tag_of(s).raw()
}

/// A point on the map, from two bytes scaled to its size.
fn point(game: &Game, b: &mut Bytes) -> (u16, u16) {
    let (w, h) = game.map_size();
    let x = u32::from(b.u16()) * u32::from(w) / 65536;
    let y = u32::from(b.u16()) * u32::from(h) / 65536;
    (x as u16, y as u16)
}

fn position(game: &Game, s: Slot) -> (u16, u16) {
    let q = game.units[s].flingy.position;
    (q.x as u16, q.y as u16)
}

/// A target: a unit with its position; or a point with no unit, which is most often anywhere on
/// the map, else a unit's exact position, or the position of a unit in `p`'s selection, the
/// one the command acts on (an order at its own position, which a point drawn anywhere almost
/// never is).
fn target(game: &Game, p: u8, b: &mut Bytes) -> ((u16, u16), u32) {
    let form = b.u8();
    if form & 1 == 0 {
        let Some(s) = any_unit(game, b) else {
            return ((0, 0), 0);
        };
        return (position(game, s), tag(game, s));
    }
    let at = match (form >> 1) & 3 {
        2 => any_unit(game, b),
        3 => {
            let n = game.selections.len(p);
            (n > 0).then(|| game.selections.units[usize::from(p)][usize::from(b.u8()) % n])
        }
        _ => None,
    };
    match at {
        Some(s) => (position(game, s), 0),
        None => (point(game, b), 0),
    }
}

fn push_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// Appends one command `p`'s client could send to `out`.
pub fn command(game: &Game, p: u8, b: &mut Bytes, out: &mut Vec<u8>) {
    let queued = b.u8() & 1;
    match b.u8() % 16 {
        0 | 1 => {
            let own: Vec<Slot> = game.units.player_units(p).collect();
            let n = if own.is_empty() { 0 } else { b.u8() % 13 };
            out.extend_from_slice(&[0x63, n]);
            for _ in 0..n {
                let s = own[usize::from(b.u16()) % own.len()];
                out.extend_from_slice(&tag(game, s).to_le_bytes());
            }
        }
        2..=6 => {
            // A targeted order (0x61) three times in five, a right click (0x60) otherwise.
            let order = (b.u8() % 5 < 3).then(|| {
                let pick = b.u8();
                if pick < 0xe0 {
                    TARGETED_ORDERS[usize::from(pick) % TARGETED_ORDERS.len()]
                } else {
                    b.u8() % 0xbd
                }
            });
            let ((x, y), t) = target(game, p, b);
            out.push(if order.is_some() { 0x61 } else { 0x60 });
            push_u16(out, x);
            push_u16(out, y);
            out.extend_from_slice(&t.to_le_bytes());
            push_u16(out, NO_FOW);
            out.extend(order);
            out.push(queued);
        }
        7 => {
            let (x, y) = point(game, b);
            let buildings: Vec<u16> = BUILDINGS
                .iter()
                .flat_map(|r| r.iter().flat_map(|&(id, addon, _)| [id, addon]))
                .filter(|&id| id != 0)
                .collect();
            out.extend_from_slice(&[0x0c, BUILD_ORDERS[usize::from(b.u8()) % BUILD_ORDERS.len()]]);
            push_u16(out, x / 32);
            push_u16(out, y / 32);
            push_u16(out, b.listed(&buildings));
        }
        8 => {
            out.push(0x1f);
            push_u16(out, b.listed(PRODUCED));
        }
        9 => match b.u8() % 3 {
            0 => {
                out.push(0x23);
                push_u16(out, b.listed(PRODUCED));
            }
            1 => {
                out.push(0x35);
                push_u16(out, b.listed(PRODUCED));
            }
            _ => {
                out.push(0x20);
                push_u16(out, u16::from(b.u8() % 6));
            }
        },
        10 => {
            if b.u8() & 1 == 0 {
                out.extend_from_slice(&[0x30, b.u8() % 48]);
            } else {
                out.extend_from_slice(&[0x32, b.u8() % 64]);
            }
        }
        11 => out.extend_from_slice(&[0x13, b.u8() % 3, b.u8() % 18]),
        12 => {
            let t = any_unit(game, b).map_or(0, |s| tag(game, s));
            out.push(0x62);
            out.extend_from_slice(&t.to_le_bytes());
        }
        13 => {
            let (x, y) = point(game, b);
            out.push(0x2f);
            push_u16(out, x);
            push_u16(out, y);
        }
        _ => {
            let (id, with_queued) = SIMPLE_COMMANDS[usize::from(b.u8()) % SIMPLE_COMMANDS.len()];
            out.push(id);
            if with_queued {
                out.push(queued);
            }
        }
    }
}
