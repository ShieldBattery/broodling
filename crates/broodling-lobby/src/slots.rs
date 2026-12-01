//! Start slots: `randomize_players_across_starting_slots` and
//! `randomize_start_location_order`, `lobby.md` 4.4 and 4.5.
//!
//! Every melee-family game type resolved here uses random start positions, so players are always
//! dealt out: the last player in lobby order first, each to a random slot among those the map
//! lets a player start in that are still free. The slot a player lands in is its start location.

use crate::rng::Rng;
use crate::{GameType, Lobby, LobbyError, Occupant, SLOTS};

/// Where each lobby slot's player ends up; `None` for an empty slot.
pub(crate) fn shuffle(rng: &mut Rng, lobby: &Lobby) -> Result<[Option<u8>; SLOTS], LobbyError> {
    let mut free = [false; SLOTS];
    for (f, &owner) in free.iter_mut().zip(&lobby.map.owners) {
        *f = start_slot(lobby.game_type, owner);
    }
    let players = lobby
        .slots
        .iter()
        .filter(|s| s.occupant != Occupant::Empty)
        .count();
    let start_slots = free.iter().filter(|&&f| f).count();
    if players > start_slots {
        return Err(LobbyError::TooManyPlayers {
            players: players as u8,
            slots: start_slots as u8,
        });
    }

    let mut placed = [None; SLOTS];
    for (from, slot) in lobby.slots.iter().enumerate().rev() {
        if slot.occupant == Occupant::Empty {
            continue;
        }
        let candidates = free.iter().filter(|&&f| f).count() as u32;
        let pick = rng.below_or_eq(candidates - 1) as usize;
        let to = (0..SLOTS)
            .filter(|&s| free[s])
            .nth(pick)
            .expect("the pick is below the number of free slots");
        free[to] = false;
        placed[from] = Some(to as u8);
    }
    Ok(placed)
}

/// Whether a player can be dealt to a slot whose `OWNR` byte is `owner`: the slot's lobby record,
/// as the map set it up, has a type from 3 to 7. Melee setup first turns types 3, 4, 5 and 7 into
/// open (`normalize_standard_map_lobby_slots`); Top vs Bottom then opens every slot
/// whose type is not 0 (`configure_team_or_top_vs_bottom_lobby_slots`).
fn start_slot(game_type: GameType, owner: u8) -> bool {
    match game_type {
        GameType::TopVsBottom => owner != 0,
        _ => (3..=7).contains(&owner),
    }
}

/// The start location display order: eight draws that deal out 0 to 7, the last entry first.
pub(crate) fn start_order(rng: &mut Rng) -> [u8; SLOTS] {
    let mut left: [u8; SLOTS] = core::array::from_fn(|i| i as u8);
    let mut out = [0; SLOTS];
    for max in (0..SLOTS).rev() {
        let pick = rng.below_or_eq(max as u32) as usize;
        out[max] = left[pick];
        left.copy_within(pick + 1..=max, pick);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Map, Slot};

    fn lobby(occupied: &[usize], owners: [u8; SLOTS]) -> Lobby {
        let mut slots = [Slot::EMPTY; SLOTS];
        for &i in occupied {
            slots[i].occupant = Occupant::Human;
        }
        Lobby {
            seed: 0,
            game_type: GameType::Melee,
            slots,
            map: Map { owners, tileset: 0 },
            randomize_colors: true,
        }
    }

    #[test]
    fn players_land_on_distinct_start_slots_with_one_draw_each() {
        let owners = [6, 6, 0, 6, 6, 0, 0, 0];
        for seed in 0..200 {
            let mut rng = Rng::new(seed);
            let placed = shuffle(&mut rng, &lobby(&[0, 1, 5], owners)).unwrap();
            assert_eq!(rng.draws(), 3);
            let mut seen = [false; SLOTS];
            for to in placed.iter().flatten() {
                let to = usize::from(*to);
                assert!(owners[to] == 6 && !seen[to]);
                seen[to] = true;
            }
            assert_eq!(placed.iter().flatten().count(), 3);
        }
    }

    #[test]
    fn the_last_player_is_dealt_first() {
        // Two start slots, two players: the first draw decides slot 7's player.
        let owners = [6, 6, 0, 0, 0, 0, 0, 0];
        let mut rng = Rng::new(42);
        let first = rng.below_or_eq(1) as u8;
        let mut rng = Rng::new(42);
        let placed = shuffle(&mut rng, &lobby(&[2, 7], owners)).unwrap();
        assert_eq!(placed[7], Some(first));
        assert_eq!(placed[2], Some(1 - first));
    }

    #[test]
    fn more_players_than_start_slots_is_refused() {
        let mut rng = Rng::new(0);
        let r = shuffle(&mut rng, &lobby(&[0, 1, 2], [6, 6, 0, 0, 0, 0, 0, 0]));
        assert_eq!(
            r,
            Err(LobbyError::TooManyPlayers {
                players: 3,
                slots: 2
            })
        );
    }

    #[test]
    fn top_vs_bottom_opens_every_typed_slot() {
        assert!(start_slot(GameType::TopVsBottom, 1));
        assert!(!start_slot(GameType::Melee, 1));
        assert!(start_slot(GameType::Melee, 5));
        assert!(!start_slot(GameType::TopVsBottom, 0));
    }

    #[test]
    fn start_order_is_a_permutation_from_eight_draws() {
        for seed in 0..100 {
            let mut rng = Rng::new(seed);
            let mut order = start_order(&mut rng);
            assert_eq!(rng.draws(), 8);
            order.sort();
            assert_eq!(order, [0, 1, 2, 3, 4, 5, 6, 7]);
        }
    }
}
