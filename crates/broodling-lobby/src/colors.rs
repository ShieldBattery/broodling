//! Player colours: `randomize_player_colors`, `lobby.md` 4.3.
//!
//! Colours never reach the simulation, but each random colour is a draw, and the start slots are
//! drawn after them. Kept colours go first, in slot order; then each slot left random draws from
//! the palette entries still free, less a set of colours too like the terrain or like a colour
//! an active player already has.

use crate::rng::Rng;
use crate::{LobbyError, Occupant, SLOTS, Slot};

/// The palette the game picks player colours from, indexes 0 to 21.
pub const PALETTE_SIZE: u8 = 22;

/// A slot's colour as the lobby left it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColorChoice {
    /// The game picks one.
    Random,
    /// A palette index the player picked. It is kept if no earlier slot kept it, and then no
    /// later slot can have it.
    Chosen(u8),
    /// A palette index the map sets (`CRGB` mode 3). It is kept if no earlier slot kept it, but
    /// stays available to later slots.
    MapPreset(u8),
    /// A colour the map gives as RGB (`CRGB` mode 2). The slot takes no part.
    MapRgb,
}

/// A slot's colour after resolution.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Color {
    /// A palette index, 0 to 21.
    Palette(u8),
    /// The map's own RGB colour.
    MapRgb,
}

/// The game's "random" colour choice.
const RANDOM: u8 = 0x16;

/// Checks the palette indexes of a lobby whose colours are not randomised.
pub(crate) fn validate(slots: &[Slot; SLOTS]) -> Result<(), LobbyError> {
    for slot in slots {
        if let ColorChoice::Chosen(c) | ColorChoice::MapPreset(c) = slot.color
            && c >= PALETTE_SIZE
        {
            return Err(LobbyError::Color(c));
        }
    }
    Ok(())
}

/// The colour of every slot, in lobby order.
pub(crate) fn randomize(
    rng: &mut Rng,
    slots: &[Slot; SLOTS],
    tileset: u8,
) -> Result<[Color; SLOTS], LobbyError> {
    validate(slots)?;
    // The pool of free palette entries, one bit each, kept in index order like the game's tree.
    let mut pool: u32 = (1 << PALETTE_SIZE) - 1;
    let mut choice = [RANDOM; SLOTS];
    let mut out = [Color::MapRgb; SLOTS];

    for (i, slot) in slots.iter().enumerate() {
        let (c, keep_in_pool) = match slot.color {
            ColorChoice::Random | ColorChoice::MapRgb => continue,
            ColorChoice::Chosen(c) => (c, false),
            ColorChoice::MapPreset(c) => (c, true),
        };
        if pool & (1 << c) != 0 {
            choice[i] = c;
            out[i] = Color::Palette(c);
            if !keep_in_pool {
                pool &= !(1 << c);
            }
        }
    }

    for (i, slot) in slots.iter().enumerate() {
        if slot.color == ColorChoice::MapRgb || choice[i] != RANDOM {
            continue;
        }
        pool &= !excluded(slots, &choice, tileset);
        let index = rng.below_or_eq(pool.count_ones().wrapping_sub(1));
        // The pool cannot be empty: the exclusions and seven other colours never cover 22 entries.
        let c = nth_set_bit(pool, index).unwrap_or(0);
        choice[i] = c;
        out[i] = Color::Palette(c);
        pool &= !(1 << c);
    }
    Ok(out)
}

/// The colours a random slot may not take (`init_hash_map_and_add_player`, as
/// `randomize_player_colors` calls it): light blue, the ones too like the tileset, and each
/// active player's colour with the colours like it.
fn excluded(slots: &[Slot; SLOTS], choice: &[u8; SLOTS], tileset: u8) -> u32 {
    let mut set = 1 << 0x0e;
    set |= match tileset & 7 {
        1 | 3 => (1 << 0x15) | (1 << 0x14),
        5 => 1 << 4,
        6 => 1 << 6,
        7 => 1 << 0x0d,
        _ => 0,
    };
    for (slot, &c) in slots.iter().zip(choice) {
        // Player types 1, 2, 5 and 6; after the type normalisation only humans and computers.
        if slot.occupant != Occupant::Empty && c != RANDOM {
            set |= (1 << c) | similar(c);
        }
    }
    set
}

/// `build_player_id_vector_for_case`: three groups of colours that look alike.
fn similar(c: u8) -> u32 {
    const GREENS: u32 = (1 << 2) | (1 << 8) | (1 << 0x0c);
    const YELLOWS: u32 = (1 << 7) | (1 << 9) | (1 << 0x11);
    const BLUES: u32 = (1 << 1) | (1 << 0x0d) | (1 << 0x12);
    [GREENS, YELLOWS, BLUES]
        .into_iter()
        .find(|group| group & (1 << c) != 0)
        .unwrap_or(0)
}

fn nth_set_bit(mut bits: u32, n: u32) -> Option<u8> {
    for _ in 0..n {
        bits &= bits.checked_sub(1)?;
    }
    (bits != 0).then(|| bits.trailing_zeros() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lobby(colors: [ColorChoice; SLOTS], humans: usize) -> [Slot; SLOTS] {
        let mut slots = [Slot::EMPTY; SLOTS];
        for (i, s) in slots.iter_mut().enumerate() {
            s.color = colors[i];
            if i < humans {
                s.occupant = Occupant::Human;
            }
        }
        slots
    }

    #[test]
    fn each_random_slot_draws_once() {
        let mut colors = [ColorChoice::Random; SLOTS];
        colors[0] = ColorChoice::Chosen(0);
        colors[3] = ColorChoice::MapRgb;
        let mut rng = Rng::new(7);
        let out = randomize(&mut rng, &lobby(colors, 2), 0).unwrap();
        assert_eq!(rng.draws(), 6);
        assert_eq!(out[0], Color::Palette(0));
        assert_eq!(out[3], Color::MapRgb);
    }

    #[test]
    fn a_taken_choice_falls_back_to_random() {
        let mut colors = [ColorChoice::Chosen(5); SLOTS];
        colors[0] = ColorChoice::Chosen(5);
        let mut rng = Rng::new(1);
        randomize(&mut rng, &lobby(colors, 8), 0).unwrap();
        assert_eq!(rng.draws(), 7);
    }

    #[test]
    fn random_colors_avoid_the_exclusions_and_each_other() {
        for seed in 0..500 {
            let mut colors = [ColorChoice::Random; SLOTS];
            colors[0] = ColorChoice::Chosen(8);
            let mut rng = Rng::new(seed);
            let out = randomize(&mut rng, &lobby(colors, 4), 1).unwrap();
            let mut seen = 0u32;
            for (i, c) in out.iter().enumerate() {
                let Color::Palette(c) = *c else { panic!() };
                assert_eq!(seen & (1 << c), 0, "duplicate {c}");
                seen |= 1 << c;
                if i > 0 {
                    assert!(![0x0e, 0x14, 0x15, 2, 0x0c].contains(&c), "{c} excluded");
                }
            }
        }
    }

    #[test]
    fn nth_set_bit_walks_in_index_order() {
        assert_eq!(nth_set_bit(0b1011_0000, 0), Some(4));
        assert_eq!(nth_set_bit(0b1011_0000, 2), Some(7));
        assert_eq!(nth_set_bit(0b1011_0000, 3), None);
    }

    #[test]
    fn colours_outside_the_palette_are_refused() {
        let mut colors = [ColorChoice::Random; SLOTS];
        colors[2] = ColorChoice::Chosen(22);
        let mut rng = Rng::new(0);
        assert_eq!(
            randomize(&mut rng, &lobby(colors, 1), 0),
            Err(LobbyError::Color(22))
        );
    }
}
