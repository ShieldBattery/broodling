//! Active-mover and per-block inert-unit lists (`kernel.md` 3.2, Passes 6 and 8).
//!
//! Permanently movement-inert active units (no subunit, uncloaked, in `LUMP`, `FAKE_FLYER`, or
//! `HIDDEN`, with an on-map placement box spanning at most 2x2 8x8 vision blocks) are parked off
//! [`Units::active_movers`] and linked into [`Units::inert_blocks`] by their top-left 8x8 vision
//! block, reusing [`Units::mover_links`]. Pass 6 skips them on non-refresh frames, and Pass 8
//! visits only inert units in blocks dilated from [`crate::vision::VisionStamps`]'s dirty set.

use super::{NO_INERT_BLOCK, Units, status};
use crate::game::Game;
use crate::list::Slot;

const ON_ACTIVE: u8 = 1;
const ON_MOVERS: u8 = 2;

impl Units {
    /// Insert `slot` at the second position of [`Self::active`] and update [`Self::active_movers`]
    /// in O(1).
    #[inline]
    pub(crate) fn active_insert_second(&mut self, slot: Slot) {
        self.body_before_insert_second();
        self.active.insert_second(&mut self.links, slot);
        self.active_version = self.active_version.wrapping_add(1);
        self.body_insert_second(slot);
        if !self.movers_dirty {
            let head = self.active.head();
            if head == slot || self.mover_state[head.index()] & ON_MOVERS == 0 {
                self.active_movers.push_head(&mut self.mover_links, slot);
            } else {
                self.active_movers
                    .insert_after(&mut self.mover_links, head, slot);
            }
            self.mover_state[slot.index()] = ON_ACTIVE | ON_MOVERS;
            self.inert_block[slot.index()] = NO_INERT_BLOCK;
        }
    }

    /// Unlink `slot` from [`Self::active`] and from [`Self::active_movers`] or
    /// [`Self::inert_blocks`] in O(1).
    #[inline]
    pub(crate) fn active_unlink(&mut self, slot: Slot) {
        self.body_unlink_before_active(slot);
        self.active.unlink(&mut self.links, slot);
        self.active_version = self.active_version.wrapping_add(1);
        if !self.movers_dirty {
            let state = self.mover_state[slot.index()];
            if state & ON_MOVERS != 0 {
                self.active_movers.unlink(&mut self.mover_links, slot);
            } else if state == ON_ACTIVE {
                self.unlink_inert(slot);
            }
            self.mover_state[slot.index()] = 0;
        }
    }

    /// True if `r` is movement-inert (no subunit, uncloaked, and in `LUMP`, `FAKE_FLYER`, or
    /// `HIDDEN`): skipped in Pass 6 on non-refresh frames and in Pass 8 unless one of the 8x8
    /// blocks under its placement box changed. A parked unit is not tested again, so each writer
    /// of its cloak bits calls `wake_mover`.
    #[inline]
    pub(crate) fn is_move_inert(r: &super::Unit) -> bool {
        use crate::movement::state;
        r.subunit.is_none()
            && r.status_flags & status::INVISIBILITY == 0
            && matches!(
                r.movement_state,
                state::LUMP | state::FAKE_FLYER | state::HIDDEN
            )
    }

    #[inline]
    pub(crate) fn link_inert(&mut self, slot: Slot, block: u16) {
        self.inert_block[slot.index()] = block;
        if block != NO_INERT_BLOCK {
            let b = usize::from(block);
            self.inert_blocks[b].push_head(&mut self.mover_links, slot);
            self.inert_nonempty[b >> 6] |= 1u64 << (b & 63);
        }
    }

    #[inline]
    pub(crate) fn unlink_inert(&mut self, slot: Slot) {
        let block = self.inert_block[slot.index()];
        if block != NO_INERT_BLOCK {
            let b = usize::from(block);
            self.inert_blocks[b].unlink(&mut self.mover_links, slot);
            if self.inert_blocks[b].is_empty() {
                self.inert_nonempty[b >> 6] &= !(1u64 << (b & 63));
            }
            self.inert_block[slot.index()] = NO_INERT_BLOCK;
        }
    }

    /// Remove an active unit that entered a permanently movement-inert state from
    /// [`Self::active_movers`] and park it in `inert_blocks[block]`.
    #[inline]
    pub(crate) fn mark_move_inert(&mut self, slot: Slot, block: u16) {
        self.active_movers.unlink(&mut self.mover_links, slot);
        self.mover_state[slot.index()] = ON_ACTIVE;
        self.link_inert(slot, block);
    }

    /// Note that `slot`'s movement, cloak, position, or type changed from outside movement: if
    /// it is currently active and parked off [`Self::active_movers`], mark the mover list for
    /// rebuild and force the next Pass 8 to run in full.
    #[inline]
    pub(crate) fn wake_mover(&mut self, slot: Slot) {
        if !self.movers_dirty && self.mover_state[slot.index()] == ON_ACTIVE {
            self.movers_dirty = true;
            self.pass8_full_needed = true;
        }
    }

    /// Mark [`Self::active_movers`] stale and advance [`Self::active_version`].
    #[inline]
    pub(crate) fn invalidate_active(&mut self) {
        self.movers_dirty = true;
        self.pass8_full_needed = true;
        self.active_version = self.active_version.wrapping_add(1);
        self.body_invalidate();
    }

    #[cfg(debug_assertions)]
    pub(crate) fn assert_movers_complete(&self) {
        let mut mcur = self.active_movers.head();
        for u in self.active.iter(&self.links) {
            if mcur == u {
                debug_assert_eq!(self.mover_state[u.index()], ON_ACTIVE | ON_MOVERS);
                debug_assert_eq!(self.inert_block[u.index()], NO_INERT_BLOCK);
                mcur = self.mover_links[u.index()].next;
                continue;
            }
            debug_assert_eq!(self.mover_state[u.index()], ON_ACTIVE);
            let r = &self.records[u.index()];
            debug_assert!(
                Self::is_move_inert(r),
                "non-inert unit {u:?} (state {}, subunit {:?}, flags {:#x}) missing from active_movers",
                r.movement_state,
                r.subunit,
                r.status_flags
            );
        }
        debug_assert!(mcur.is_none(), "stale slot left in active_movers");
    }
}

impl Game {
    /// Ensure [`Units::active_movers`] and [`Units::inert_blocks`] are synchronized with
    /// [`Units::active`].
    #[inline]
    pub(crate) fn sync_active_movers(&mut self) {
        if !self.units.movers_dirty {
            #[cfg(debug_assertions)]
            self.units.assert_movers_complete();
            return;
        }
        self.rebuild_active_movers();
    }

    #[inline(never)]
    fn rebuild_active_movers(&mut self) {
        while self
            .units
            .active_movers
            .pop_head(&mut self.units.mover_links)
            .is_some()
        {}
        for w in 0..16 {
            let mut bits = self.units.inert_nonempty[w];
            while bits != 0 {
                let bit = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                let b = (w << 6) | bit;
                while self.units.inert_blocks[b]
                    .pop_head(&mut self.units.mover_links)
                    .is_some()
                {}
            }
            self.units.inert_nonempty[w] = 0;
        }
        self.units.mover_state.fill(0);
        self.units.inert_block.fill(NO_INERT_BLOCK);
        let mut tail = Slot::NONE;
        let mut cur = self.units.active.head();
        while let Some(u) = cur.get() {
            cur = self.units.links[u.index()].next;
            let r = &self.units.records[u.index()];
            if Units::is_move_inert(r)
                && let Some(block) = self.inert_vis_block(u)
            {
                self.units.mover_state[u.index()] = ON_ACTIVE;
                self.units.link_inert(u, block);
                continue;
            }
            if tail.is_none() {
                self.units
                    .active_movers
                    .push_head(&mut self.units.mover_links, u);
            } else {
                self.units
                    .active_movers
                    .insert_after(&mut self.units.mover_links, tail, u);
            }
            tail = u;
            self.units.mover_state[u.index()] = ON_ACTIVE | ON_MOVERS;
        }
        self.units.movers_dirty = false;
        self.units.pass8_full_needed = true;
    }
}
