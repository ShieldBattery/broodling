//! Debug builds: the state outside a unit's own record that the inline quiet FAST body step
//! (`kernel.md` 3.2, Pass 9) leaves alone, so that the full timers and orders it stands for may
//! not write it either.
//!
//! Pass 9 checks a quiet FAST unit by running its full step on the live game after the inline
//! one and comparing the unit's record. A full step that also wrote elsewhere would leave a
//! debug build on the full step's state while a release build stays on the fast one's, so the
//! check also compares a [`QuietWitness`] taken before and after the full step: the RNG, the
//! pool counts, every unit list's ends and the unit's links and bookkeeping, its sprite and
//! finder box, its order target's record and the iscript context. One unit in [`SAMPLE_UNITS`],
//! on one frame in [`SAMPLE_FRAMES`], also takes a digest of every slot's links and bookkeeping
//! and the state hash, which reads every unit's record: each reads the whole game, so every
//! frame would cost a debug build more than the step it checks. It is built without allocating.

use crate::game::{Game, IscriptContext, PoolUse};
use crate::list::{Link, List, Slot};
use crate::state_hash::StateHash;

/// The frames whose first candidate unit takes the sampled witness: one in this many.
const SAMPLE_FRAMES: u32 = 32;
/// The candidate units of such a frame: one slot in this many, a different one each time.
const SAMPLE_UNITS: u32 = 16;

#[derive(Debug, PartialEq)]
pub(crate) struct QuietWitness {
    rng: crate::rng::Rng,
    pools: (PoolUse, u32, u32),
    lists: [List; 9],
    version: u32,
    dirty: [bool; 3],
    next_deep_wake: u32,
    links: [Link; 3],
    slot: [u8; 4],
    sprite: Option<(crate::sprite::Sprite, crate::sprite::Sleep)>,
    finder_box: Option<crate::finder::FinderBox>,
    target: Option<super::Unit>,
    context: IscriptContext,
    inexact: bool,
    sampled: Option<(u64, StateHash)>,
}

impl Game {
    /// Whether `unit`'s witness is to be sampled, unless one was this frame.
    pub(crate) fn quiet_sample(&self, unit: Slot) -> bool {
        self.frame.is_multiple_of(SAMPLE_FRAMES)
            && (unit.index() as u32)
                .wrapping_add(self.frame / SAMPLE_FRAMES)
                .is_multiple_of(SAMPLE_UNITS)
    }

    /// What a quiet FAST unit's full timers and orders must leave as they found it; `sample`
    /// adds the digest of every slot and the state hash.
    pub(crate) fn quiet_witness(&self, unit: Slot, sample: bool) -> QuietWitness {
        let ui = unit.index();
        let us = &self.units;
        let r = &us.records[ui];
        let s = r.flingy.sprite;
        let t = r.order_target.unit;
        let sampled = sample.then(|| (self.slot_digest(), self.state_hash(0, false)));
        QuietWitness {
            rng: self.rng,
            pools: (self.pool_use(), self.orders.used(), us.pool.count()),
            lists: [
                us.active,
                us.hidden,
                us.dying,
                us.revealers,
                us.invisible,
                us.active_body,
                us.deep_sleepers,
                us.detached_deep,
                us.active_movers,
            ],
            version: us.active_version,
            dirty: [us.movers_dirty, us.pass8_full_needed, us.body_dirty],
            next_deep_wake: us.next_deep_wake,
            links: [us.links[ui], us.body_links[ui], us.mover_links[ui]],
            slot: [
                us.dormant[ui],
                us.body_state[ui],
                us.mover_state[ui],
                us.ref_hints[ui],
            ],
            sprite: s.get().map(|s| (self.sprites[s], self.sleep[s.index()])),
            finder_box: self.finder.stored_box(unit),
            target: t
                .get()
                .filter(|&t| t != unit)
                .map(|t| us.records[t.index()].clone()),
            context: self.context,
            inexact: self.inexact().is_some(),
            sampled,
        }
    }

    /// A digest of every slot's unit links and derived bookkeeping.
    fn slot_digest(&self) -> u64 {
        let us = &self.units;
        let mut h = 0u64;
        let mut fold = |v: u64| h = (h.rotate_left(5) ^ v).wrapping_mul(0x517c_c1b7_2722_0a95);
        for i in 0..us.links.len() {
            let words = [
                us.links[i],
                us.body_links[i],
                us.mover_links[i],
                us.player_links[i],
                us.invisible_links[i],
                us.hangar_links[i],
            ];
            for l in words {
                fold(raw(l.prev) << 16 | raw(l.next));
            }
            fold(
                u64::from(us.dormant[i])
                    | u64::from(us.body_state[i]) << 8
                    | u64::from(us.mover_state[i]) << 16
                    | u64::from(us.ref_hints[i]) << 24
                    | u64::from(us.queued_unit_targets[i]) << 32,
            );
        }
        h
    }
}

fn raw(s: Slot) -> u64 {
    s.get().map_or(u64::from(u16::MAX), |s| s.index() as u64)
}
