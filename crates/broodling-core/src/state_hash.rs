//! ShieldBattery's `StateHash` (`shieldbattery/game/src/rollback/state_hash.rs`): the hash of the
//! synced state its clients and relay compare in a rollback session, computed from the engine's
//! state exactly as ShieldBattery computes it from the game's memory.
//!
//! Each component is an FxHash64 (fxhash 0.2.1, ShieldBattery's dependency) of its fields in
//! order, starting from 0; the combined hash is one more FxHash64 of the six components. Every
//! integer write is the value zero-extended to 64 bits; a byte slice goes eight bytes at a time
//! (little-endian), then four, then one by one. A unit another object refers to is written as
//! `(use counter << 16 | unit id) + 1`, or 0 for none.

use crate::flingy::{Flingy, Target};
use crate::game::Game;
use crate::list::Slot;
use crate::players::PLAYERS;

/// The multiplier of FxHash64.
const SEED: u64 = 0x517c_c1b7_2722_0a95;

/// The upgrades and techs of the original game; the rest are Brood War's, kept by the game in
/// separate arrays.
const SC_UPGRADES: usize = 0x2e;
const BW_UPGRADES: usize = 0x0f;
const SC_TECHS: usize = 0x18;
const BW_TECHS: usize = 0x14;

/// fxhash 0.2.1's `FxHasher64`.
#[derive(Clone, Copy, Default)]
struct Fx(u64);

impl Fx {
    fn word(&mut self, w: u64) {
        self.0 = (self.0.rotate_left(5) ^ w).wrapping_mul(SEED);
    }

    fn bytes(&mut self, mut b: &[u8]) {
        while let Some((head, rest)) = b.split_first_chunk::<8>() {
            self.word(u64::from_le_bytes(*head));
            b = rest;
        }
        if let Some((head, rest)) = b.split_first_chunk::<4>() {
            self.word(u64::from(u32::from_le_bytes(*head)));
            b = rest;
        }
        for &x in b {
            self.word(u64::from(x));
        }
    }

    /// The component so far, leaving the hasher empty for the next.
    fn take(&mut self) -> u64 {
        core::mem::take(self).0
    }
}

/// The hash and its parts, as ShieldBattery's `StateHash` holds them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StateHash {
    pub frame: u32,
    pub frame_rng: u64,
    pub economy: u64,
    pub supply: u64,
    pub tech: u64,
    pub unit_count: u32,
    pub units: u64,
    pub bullet_count: u32,
    pub bullets: u64,
}

impl StateHash {
    /// The single hash clients send each other.
    pub fn combined(&self) -> u64 {
        let mut h = Fx::default();
        for c in [
            self.frame_rng,
            self.economy,
            self.supply,
            self.tech,
            self.units,
            self.bullets,
        ] {
            h.word(c);
        }
        h.0
    }
}

impl Game {
    /// ShieldBattery's `StateHash` of the current state.
    ///
    /// `game_seed` is the second of the six words it reads from the RNG seed on: the game's
    /// random seed, which in a live game is the lobby's seed (the one the engine started from)
    /// on every client, but on the single-player path a replay is played on is the time of day.
    /// `rng_enabled` is the fourth word, the generator's enable flag: 0 after a whole step, where
    /// ShieldBattery takes the hash (the game enables it only around the command, object and
    /// trigger phases), 1 inside the trigger step.
    pub fn state_hash(&self, game_seed: u32, rng_enabled: bool) -> StateHash {
        let mut h = Fx::default();
        h.word(u64::from(self.frame));
        let [s0, s1] = self.rng.source_draws();
        let enabled = u32::from(rng_enabled);
        for w in [
            self.rng.seed(),
            game_seed,
            self.rng.draws(),
            enabled,
            s0,
            s1,
        ] {
            h.word(u64::from(w));
        }
        let frame_rng = h.take();

        let p = &self.players;
        for &v in p.minerals.iter().chain(&p.gas) {
            h.word(u64::from(v));
        }
        let economy = h.take();

        for race in 0..3 {
            for row in [
                &p.completed.supply[race],
                &p.all.supply[race],
                &p.supply_max[race],
            ] {
                for &v in row {
                    h.word(u64::from(v as u32));
                }
            }
        }
        let supply = h.take();

        h.bytes(&flatten::<{ PLAYERS * SC_UPGRADES }, _>(
            &p.upgrade_level,
            0..SC_UPGRADES,
        ));
        h.bytes(&flatten::<{ PLAYERS * SC_TECHS }, _>(
            &p.tech_researched,
            0..SC_TECHS,
        ));
        h.bytes(&flatten::<{ PLAYERS * BW_UPGRADES }, _>(
            &p.upgrade_level,
            SC_UPGRADES..SC_UPGRADES + BW_UPGRADES,
        ));
        h.bytes(&flatten::<{ PLAYERS * BW_TECHS }, _>(
            &p.tech_researched,
            SC_TECHS..SC_TECHS + BW_TECHS,
        ));
        let tech = h.take();

        let mut unit_count = 0u32;
        for list in [self.units.active, self.units.hidden] {
            let mut n = 0u64;
            for u in list.iter(&self.units.links) {
                self.hash_unit(&mut h, u);
                n += 1;
            }
            h.word(n);
            unit_count += n as u32;
        }
        let units = h.take();

        let mut bullet_count = 0u32;
        for b in self.bullets.active.iter(&self.bullets.links) {
            let r = &self.bullets[b];
            self.hash_flingy(&mut h, &r.flingy);
            for v in [
                r.player,
                r.state,
                r.held.order_timer,
                r.weapon.0,
                r.death_timer,
                r.flags,
                r.bounces_remaining,
            ] {
                h.word(u64::from(v));
            }
            self.hash_target(&mut h, r.target);
            h.word(u64::from(self.unit_identity(r.parent)));
            bullet_count += 1;
        }
        h.word(u64::from(bullet_count));
        let bullets = h.take();

        StateHash {
            frame: self.frame,
            frame_rng,
            economy,
            supply,
            tech,
            unit_count,
            units,
            bullet_count,
            bullets,
        }
    }

    fn hash_unit(&self, h: &mut Fx, slot: Slot) {
        let u = &self.units[slot];
        self.hash_flingy(h, &u.flingy);
        h.word(u64::from(self.units.pool.counter(slot)));
        h.word(u64::from(u.unit_id.0));
        h.word(u64::from(u.player));
        h.word(u64::from(u.shields as u32));
        h.word(u64::from(u.energy));
        h.word(u64::from(u.status_flags));
        for v in [
            u.order.0,
            u.order_state,
            self.unit_order_timer(slot),
            u.secondary_order.0,
            u.secondary_order_state,
            u.cooldowns[0],
            u.cooldowns[1],
            u.cooldowns[2],
        ] {
            h.word(u64::from(v));
        }
        h.word(u64::from(u.remaining_build_time));
        for &q in &u.build_queue {
            h.word(u64::from(q));
        }
        self.hash_target(h, u.order_target);
        h.word(u64::from(self.unit_identity(u.subunit)));
    }

    fn hash_flingy(&self, h: &mut Fx, f: &Flingy) {
        h.word(u64::from(f.hp as u32));
        h.word(u64::from(f.exact_position.0 as u32));
        h.word(u64::from(f.exact_position.1 as u32));
        h.word(u64::from(f.current_speed as u32));
        h.word(u64::from(f.facing));
        h.word(u64::from(f.movement_direction));
        self.hash_target(h, f.move_target);
    }

    fn hash_target(&self, h: &mut Fx, t: Target) {
        h.word(u64::from(t.pos.x as u16));
        h.word(u64::from(t.pos.y as u16));
        h.word(u64::from(self.unit_identity(t.unit)));
    }

    /// `unit_identity`: `(use counter << 16 | unit id) + 1`, 0 for no unit.
    fn unit_identity(&self, unit: Slot) -> u32 {
        if unit.is_none() {
            return 0;
        }
        let counter = u32::from(self.units.pool.counter(unit));
        let id = u32::from(self.units[unit].unit_id.0);
        (counter << 16 | id).wrapping_add(1)
    }
}

/// `rows[player][range]` for every player in turn, as the game's per-player arrays lie in
/// memory.
fn flatten<const N: usize, const M: usize>(
    rows: &[[u8; M]; PLAYERS],
    range: core::ops::Range<usize>,
) -> [u8; N] {
    let mut out = [0; N];
    let w = range.len();
    for (chunk, row) in out.chunks_exact_mut(w).zip(rows) {
        chunk.copy_from_slice(&row[range.clone()]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// fxhash 0.2.1's `write`: eight bytes at a time, then four, then single bytes.
    #[test]
    fn byte_slices_hash_as_fxhash_writes_them() {
        let mut a = Fx::default();
        a.bytes(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14]);
        let mut b = Fx::default();
        b.word(u64::from_le_bytes([1, 2, 3, 4, 5, 6, 7, 8]));
        b.word(u64::from(u32::from_le_bytes([9, 10, 11, 12])));
        b.word(13);
        b.word(14);
        assert_eq!(a.0, b.0);
    }

    /// One known value of FxHash64: a single word from zero is the word times the seed.
    #[test]
    fn one_word_from_zero_is_the_word_times_the_seed() {
        let mut h = Fx::default();
        h.word(3);
        assert_eq!(h.0, 3u64.wrapping_mul(SEED));
    }
}
