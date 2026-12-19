//! Random races: `resolve_random_player_races`, `lobby.md` 4.1.
//!
//! Empty slots draw a race of their own, at once. Players who chose random take values from a
//! three-race bag, which are then shuffled among them, so random players in one game tend to get
//! different races. Shared control games also copy a computer's race to its team; they are
//! refused before this runs.

use crate::rng::Rng;
use crate::{Occupant, Race, RaceChoice, SLOTS, Slot};

/// The races of `slots` after resolution, empty slots included, from a fresh seed: the game's
/// initial-race table (ShieldBattery's `starting_races`).
pub fn initial_races(seed: u32, slots: &[Slot; SLOTS]) -> [Race; SLOTS] {
    resolve(&mut Rng::new(seed), slots)
}

pub(crate) fn resolve(rng: &mut Rng, slots: &[Slot; SLOTS]) -> [Race; SLOTS] {
    let in_bag = |s: &Slot| s.race == RaceChoice::Random && s.occupant != Occupant::Empty;
    // `R`: the number of random players, counted before any draw.
    let random_players = slots.iter().filter(|s| in_bag(s)).count();

    let mut races: [Option<Race>; SLOTS] = [None; SLOTS];
    let mut picks = [0u8; SLOTS];
    let mut picked = 0;
    let mut bag = Bag::FULL;
    for i in (0..SLOTS).rev() {
        let slot = &slots[i];
        races[i] = match slot.race {
            RaceChoice::Zerg => Some(Race::Zerg),
            RaceChoice::Terran => Some(Race::Terran),
            RaceChoice::Protoss => Some(Race::Protoss),
            RaceChoice::Random if in_bag(slot) => {
                picks[picked] = bag.take(rng, picked, random_players);
                picked += 1;
                None
            }
            RaceChoice::Random => Some(Race::from_id(rng.below_or_eq(2))),
        };
    }

    // Sixteen swaps over the picks, two draws each, made even when there is one pick.
    if random_players > 0 {
        let last = random_players as u32 - 1;
        for _ in 0..16 {
            let a = rng.below_or_eq(last) as usize;
            let b = rng.below_or_eq(last) as usize;
            picks.swap(a, b);
        }
    }

    // Picks are handed out in the order they were taken: slots 7 down to 0.
    let mut next = picks.iter();
    let mut out = [Race::Zerg; SLOTS];
    for i in (0..SLOTS).rev() {
        out[i] = match races[i] {
            Some(race) => race,
            None => Race::from_id(u32::from(*next.next().unwrap_or(&0))),
        };
    }
    out
}

/// The three-race bag. A random player takes an unused race, or the last one, and the bag
/// refills once empty.
struct Bag {
    used: [bool; 3],
    left: u32,
}

impl Bag {
    const FULL: Self = Self {
        used: [false; 3],
        left: 3,
    };

    /// The value for the random player who comes after `taken` others, of `total`.
    fn take(&mut self, rng: &mut Rng, taken: usize, total: usize) -> u8 {
        if self.left == 1 {
            // No draw for the last race; the bag refills without marking it. The third of three
            // and the sixth of six random players draw afresh instead.
            let last = match self.used {
                [false, ..] => 0,
                [true, false, _] => 1,
                [true, true, _] => 2,
            };
            *self = Self::FULL;
            if (taken == 2 && total == 3) || (taken == 5 && total == 6) {
                return rng.below_or_eq(2) as u8;
            }
            return last as u8;
        }
        let mut value = rng.below_or_eq(self.left - 1);
        if self.left == 2 {
            // The draw picks between the two unused races, in ascending order.
            if value == 0 {
                if self.used[0] {
                    value = 1;
                }
            } else if !self.used[2] {
                value = 2;
            }
            // The second of two random players: one in eight times, a fresh race.
            if taken == 1 && total == 2 && rng.below_or_eq(7) == 4 {
                value = rng.below_or_eq(2);
            }
        }
        self.used[value as usize] = true;
        self.left -= 1;
        value as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::{prelude::prop, proptest};

    // A list-based reading of the race rules, including the draws interleaved with empty slots.
    fn model(seed: u32, slots: &[Slot; SLOTS]) -> ([Race; SLOTS], Rng) {
        let mut rng = Rng::new(seed);
        let total = slots
            .iter()
            .filter(|s| s.occupant != Occupant::Empty && s.race == RaceChoice::Random)
            .count();
        let mut available = vec![0, 1, 2];
        let mut picks = Vec::new();
        let mut result = [Race::Zerg; SLOTS];
        for i in (0..SLOTS).rev() {
            let s = &slots[i];
            result[i] = match s.race {
                RaceChoice::Zerg => Race::Zerg,
                RaceChoice::Terran => Race::Terran,
                RaceChoice::Protoss => Race::Protoss,
                RaceChoice::Random if s.occupant == Occupant::Empty => {
                    Race::from_id(rng.below_or_eq(2))
                }
                RaceChoice::Random => {
                    let n = picks.len();
                    let value = if available.len() == 1 {
                        let last = available[0];
                        available = vec![0, 1, 2];
                        if (n == 2 && total == 3) || (n == 5 && total == 6) {
                            rng.below_or_eq(2)
                        } else {
                            last
                        }
                    } else {
                        let index = rng.below_or_eq(available.len() as u32 - 1) as usize;
                        let mut value = available[index];
                        if n == 1 && total == 2 && rng.below_or_eq(7) == 4 {
                            value = rng.below_or_eq(2);
                        }
                        available.retain(|&race| race != value);
                        value
                    };
                    picks.push(value);
                    Race::Zerg
                }
            };
        }
        if total > 0 {
            for _ in 0..16 {
                let a = rng.below_or_eq(total as u32 - 1) as usize;
                let b = rng.below_or_eq(total as u32 - 1) as usize;
                picks.swap(a, b);
            }
        }
        let recipients = (0..SLOTS).rev().filter(|&i| {
            slots[i].occupant != Occupant::Empty && slots[i].race == RaceChoice::Random
        });
        for (i, race) in recipients.zip(picks) {
            result[i] = Race::from_id(race);
        }
        (result, rng)
    }

    fn check(seed: u32, slots: &[Slot; SLOTS]) {
        let (expected, mut model_rng) = model(seed, slots);
        let mut rng = Rng::new(seed);
        assert_eq!(
            resolve(&mut rng, slots),
            expected,
            "seed={seed}, slots={slots:?}"
        );
        assert_eq!(rng.draws(), model_rng.draws());
        assert_eq!(rng.below_or_eq(32767), model_rng.below_or_eq(32767));
    }

    proptest! {
        #[test]
        fn mixed_slots_match_race_model(seed: u32, choices in prop::array::uniform8(0u8..12)) {
            let mut slots = [Slot::EMPTY; SLOTS];
            for (slot, choice) in slots.iter_mut().zip(choices) {
                slot.occupant = match choice / 4 {
                    0 => Occupant::Empty, 1 => Occupant::Human, _ => Occupant::Computer,
                };
                slot.race = match choice % 4 {
                    0 => RaceChoice::Random, 1 => RaceChoice::Zerg,
                    2 => RaceChoice::Terran, _ => RaceChoice::Protoss,
                };
            }
            check(seed, &slots);
        }
    }

    #[test]
    fn every_random_player_mask_matches_race_model() {
        for mask in 0u16..256 {
            let mut slots = [Slot::EMPTY; SLOTS];
            for (i, slot) in slots.iter_mut().enumerate() {
                if mask & (1 << i) != 0 {
                    slot.occupant = Occupant::Human;
                }
            }
            for seed in 0..64 {
                check(seed, &slots);
            }
        }
    }

    fn slots(players: &[(usize, RaceChoice)]) -> [Slot; SLOTS] {
        let mut slots = [Slot::EMPTY; SLOTS];
        for &(i, race) in players {
            slots[i].occupant = Occupant::Human;
            slots[i].race = race;
        }
        slots
    }

    #[test]
    fn empty_slots_draw_in_descending_order() {
        let s = slots(&[(0, RaceChoice::Terran), (1, RaceChoice::Protoss)]);
        let mut rng = Rng::new(99);
        let races = resolve(&mut rng, &s);
        assert_eq!(rng.draws(), 6);
        let mut expect = Rng::new(99);
        for i in (2..SLOTS).rev() {
            assert_eq!(races[i].id() as u32, expect.below_or_eq(2));
        }
        assert_eq!(races[0], Race::Terran);
        assert_eq!(races[1], Race::Protoss);
    }

    #[test]
    fn one_random_player_takes_one_draw_and_the_shuffle() {
        let s = slots(&[(0, RaceChoice::Random), (1, RaceChoice::Zerg)]);
        let mut rng = Rng::new(5);
        resolve(&mut rng, &s);
        assert_eq!(rng.draws(), 6 + 1 + 32);
    }

    #[test]
    fn two_random_players_differ_unless_the_one_in_eight_draw_hits() {
        let s = slots(&[(0, RaceChoice::Random), (1, RaceChoice::Random)]);
        let (mut same, mut extra) = (0, 0);
        for seed in 0..2000 {
            let mut rng = Rng::new(seed);
            let races = resolve(&mut rng, &s);
            // 6 empty slots, two bag draws, the one-in-eight draw, the swaps.
            match rng.draws() {
                41 => assert_ne!(races[0], races[1]),
                42 => extra += 1,
                n => panic!("{n} draws"),
            }
            same += usize::from(races[0] == races[1]);
        }
        assert!(extra > 150 && extra < 350, "{extra}");
        assert!(same <= extra);
    }

    #[test]
    fn three_random_players_redraw_the_third() {
        let s = slots(&[
            (0, RaceChoice::Random),
            (1, RaceChoice::Random),
            (2, RaceChoice::Random),
        ]);
        let mut rng = Rng::new(1234);
        resolve(&mut rng, &s);
        assert_eq!(rng.draws(), 5 + 3 + 32);
    }

    #[test]
    fn four_random_players_refill_the_bag_without_a_draw() {
        let s = slots(&[
            (0, RaceChoice::Random),
            (1, RaceChoice::Random),
            (2, RaceChoice::Random),
            (3, RaceChoice::Random),
        ]);
        for seed in 0..500 {
            let mut rng = Rng::new(seed);
            let races = resolve(&mut rng, &s);
            // Three take the first bag, two of them by draw; the fourth starts a new bag.
            assert_eq!(rng.draws(), 4 + 2 + 1 + 32);
            let mut seen = [0; 3];
            for r in &races[..4] {
                seen[usize::from(r.id())] += 1;
            }
            assert!(seen.iter().all(|&n| n >= 1), "{races:?}");
        }
    }

    #[test]
    fn a_computer_is_in_the_bag() {
        let mut s = slots(&[(0, RaceChoice::Random)]);
        s[5].occupant = Occupant::Computer;
        s[5].race = RaceChoice::Random;
        let mut rng = Rng::new(77);
        resolve(&mut rng, &s);
        // 6 empty draws, two bag draws, the one-in-eight draw (and maybe one more), the swaps.
        assert!(matches!(rng.draws(), 41 | 42));
    }
}
