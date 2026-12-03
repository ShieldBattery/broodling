//! A typed view of the unit pool and the kernel globals in a state dump.
//!
//! Slots are indices into the pool's storage. Pointers inside unit records are converted to slot
//! indices; a pointer that is non-null but not the start of a slot is an error, since the game
//! never stores one. The unit record's offsets are the dump's [`Layout`].

use crate::dump::{Dump, Range};
use crate::error::DumpError;
use crate::pool::VectorHeader;
use crate::snapshot::layout::Layout;

#[cfg(test)]
mod tests;

/// `Game.frame_count`. Source: brooddump's `CLAUDE.md` (Game+0x14c) and `sanity.py`.
pub const GAME_FRAME_COUNT: u32 = 0x14c;

/// Players with a list head in `first_player_unit` (twelve words).
pub const PLAYER_LISTS: usize = 12;

/// Which pair of link fields a list walk follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Links {
    /// `prev`/`next`: active, hidden, dying, revealer and free lists.
    Main,
    /// `prev_player_unit`/`next_player_unit`: a player's list.
    Player,
}

impl Links {
    const fn offsets(self, l: &Layout) -> (u32, u32) {
        match self {
            Self::Main => (l.flingy_prev, l.flingy_next),
            Self::Player => (l.unit_prev_player, l.unit_next_player),
        }
    }
}

/// The fields of one slot that the checks read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitRecord {
    pub prev: Option<usize>,
    pub next: Option<usize>,
    pub prev_player: Option<usize>,
    pub next_player: Option<usize>,
    pub subunit: Option<usize>,
    /// The sprite pointer; 0 means the slot holds no unit.
    pub sprite: u64,
    pub position: (i16, i16),
    pub player: u8,
    pub unit_id: u16,
    pub use_counter: u8,
}

/// The first slot of each list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListHeads {
    pub active: Option<usize>,
    pub hidden: Option<usize>,
    pub dying: Option<usize>,
    pub revealer: Option<usize>,
    pub free: Option<usize>,
    /// `last_free_unit`, which should be the free list's last slot.
    pub last_free: Option<usize>,
    pub player: [Option<usize>; PLAYER_LISTS],
}

/// A state dump read as the kernel's unit pool and globals.
#[derive(Clone, Copy, Debug)]
pub struct StateView<'a> {
    dump: &'a Dump,
    layout: &'static Layout,
    base: u64,
    capacity: usize,
    length: usize,
}

impl<'a> StateView<'a> {
    /// Locate the unit pool. The `units` ranges are a three-word vector header (`data`,
    /// `length`, `capacity`, the last with its top bit used as a flag) and the storage the header
    /// points at, which must be exactly `capacity` records long.
    pub fn new(dump: &'a Dump) -> Result<Self, DumpError> {
        Self::with_layout(dump, Layout::of(dump.arch()))
    }

    /// [`Self::new`] with the offsets of `layout` rather than the dump's own.
    pub fn with_layout(dump: &'a Dump, layout: &'static Layout) -> Result<Self, DumpError> {
        let size = layout.unit_size;
        let pool = |msg: String| DumpError::UnitPool(msg);
        let header = VectorHeader::find(dump, "units", |why| pool(format!("`units`: {why}")))?;
        let (data_ptr, length, capacity) = (header.data, header.length, header.capacity);
        let data = dump
            .resolve(data_ptr)
            .map_err(|_| pool(format!("storage pointer {data_ptr:#x} is not in the dump")))?;
        if data.offset != 0 || data.range.name() != "units" {
            return Err(pool(format!(
                "storage pointer {data_ptr:#x} is not the start of a `units` range"
            )));
        }
        let needed = capacity.saturating_mul(u64::from(size));
        if u64::from(data.range.len()) != needed {
            return Err(pool(format!(
                "storage is {:#x} bytes but capacity {capacity} needs {needed:#x}",
                data.range.len(),
            )));
        }
        Ok(Self {
            dump,
            layout,
            base: data_ptr,
            capacity: capacity as usize,
            length: length as usize,
        })
    }

    /// The dump being viewed.
    pub const fn dump(&self) -> &'a Dump {
        self.dump
    }

    /// The dump's record layout.
    pub const fn layout(&self) -> &'static Layout {
        self.layout
    }

    /// Number of unit slots.
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    /// The pool vector's length: the unit limit the game runs with, which can be below the
    /// storage it keeps allocated (a replay on the legacy limits after a game on the extended
    /// ones).
    pub const fn length(&self) -> usize {
        self.length
    }

    /// The slot a unit pointer names: `None` for null, an error for anything that is not the
    /// start of a record in the pool.
    pub fn slot_of(&self, ptr: u64, what: &str) -> Result<Option<usize>, DumpError> {
        if ptr == 0 {
            return Ok(None);
        }
        let not_a_unit = || DumpError::NotAUnit {
            what: what.to_string(),
            ptr,
        };
        let size = u64::from(self.layout.unit_size);
        let delta = ptr.checked_sub(self.base).ok_or_else(not_a_unit)?;
        let slot = usize::try_from(delta / size).unwrap_or(usize::MAX);
        if delta % size != 0 || slot >= self.capacity {
            return Err(not_a_unit());
        }
        Ok(Some(slot))
    }

    fn addr(&self, slot: usize, field: u32) -> Result<u64, DumpError> {
        u64::try_from(slot)
            .ok()
            .filter(|_| slot < self.capacity)
            .map(|s| self.base + s * u64::from(self.layout.unit_size) + u64::from(field))
            .ok_or_else(|| DumpError::UnitPool(format!("slot {slot} is out of range")))
    }

    fn link(&self, slot: usize, field: u32, what: &str) -> Result<Option<usize>, DumpError> {
        let ptr = self.dump.word_abs(self.addr(slot, field)?)?;
        self.slot_of(ptr, &format!("slot {slot} {what}"))
    }

    /// The slot's use counter (0 for a slot never used).
    pub fn use_counter(&self, slot: usize) -> Result<u8, DumpError> {
        self.dump
            .u8_abs(self.addr(slot, self.layout.unit_use_counter)?)
    }

    /// Read the fields the checks use.
    pub fn unit(&self, slot: usize) -> Result<UnitRecord, DumpError> {
        let (d, l) = (self.dump, self.layout);
        let at = |field| self.addr(slot, field);
        Ok(UnitRecord {
            prev: self.link(slot, l.flingy_prev, "prev")?,
            next: self.link(slot, l.flingy_next, "next")?,
            prev_player: self.link(slot, l.unit_prev_player, "prev_player")?,
            next_player: self.link(slot, l.unit_next_player, "next_player")?,
            subunit: self.link(slot, l.unit_subunit, "subunit")?,
            sprite: d.word_abs(at(l.flingy_sprite)?)?,
            position: (d.i16_abs(at(l.position)?)?, d.i16_abs(at(l.position + 2)?)?),
            player: d.u8_abs(at(l.unit_player)?)?,
            unit_id: d.u16_abs(at(l.unit_id)?)?,
            use_counter: d.u8_abs(at(l.unit_use_counter)?)?,
        })
    }

    fn word(&self, name: &str) -> Result<u32, DumpError> {
        let range: &Range = self.dump.only(name)?;
        self.dump.u32_at(range, 0)
    }

    fn head(&self, name: &str) -> Result<Option<usize>, DumpError> {
        self.slot_of(self.dump.word_of(name)?, name)
    }

    /// The heads of every unit list.
    pub fn heads(&self) -> Result<ListHeads, DumpError> {
        let players = self.dump.only("first_player_unit")?;
        let word = self.dump.word();
        let mut player = [None; PLAYER_LISTS];
        for (i, head) in player.iter_mut().enumerate() {
            let ptr = self.dump.word_at(players, word * i as u32)?;
            *head = self.slot_of(ptr, &format!("first_player_unit[{i}]"))?;
        }
        Ok(ListHeads {
            active: self.head("first_active_unit")?,
            hidden: self.head("first_hidden_unit")?,
            dying: self.head("first_dying_unit")?,
            revealer: self.head("first_revealer")?,
            free: self.head("first_free_unit")?,
            last_free: self.head("last_free_unit")?,
            player,
        })
    }

    /// `last_active_unit`, which should be the active list's last slot.
    pub fn last_active(&self) -> Result<Option<usize>, DumpError> {
        self.head("last_active_unit")
    }

    /// Follow `links` from `head` to the end, returning every slot. A walk longer than the pool
    /// is a cycle and an error. `what` names the list in errors.
    pub fn walk(
        &self,
        head: Option<usize>,
        links: Links,
        what: &str,
    ) -> Result<Vec<usize>, DumpError> {
        let (_, next) = links.offsets(self.layout);
        let mut out = Vec::new();
        let mut cur = head;
        while let Some(slot) = cur {
            if out.len() >= self.capacity {
                return Err(DumpError::ListCycle {
                    what: what.to_string(),
                });
            }
            out.push(slot);
            cur = self.link(slot, next, what)?;
        }
        Ok(out)
    }

    /// The `prev` of `slot` along `links`.
    pub fn prev_along(&self, slot: usize, links: Links) -> Result<Option<usize>, DumpError> {
        self.link(slot, links.offsets(self.layout).0, "prev")
    }

    /// `unit_count`: units the game counts as allocated.
    pub fn unit_count(&self) -> Result<u32, DumpError> {
        self.word("unit_count")
    }

    /// The RNG seed: the first word of the `rng_seed` range (the rest are debug counters).
    pub fn rng_seed(&self) -> Result<u32, DumpError> {
        self.word("rng_seed")
    }

    /// The six words of the `rng_seed` range: the seed, the game's random seed, the draw total,
    /// the enable flag and the draw counters of sources 0 and 1 (`rng.rs`).
    pub fn rng_words(&self) -> Result<[u32; 6], DumpError> {
        let range: &Range = self.dump.only("rng_seed")?;
        let mut out = [0; 6];
        for (i, w) in out.iter_mut().enumerate() {
            *w = self.dump.u32_at(range, 4 * i as u32)?;
        }
        Ok(out)
    }

    /// The main order timer walk countdown.
    pub fn order_timer_reset(&self) -> Result<u32, DumpError> {
        self.word("order_timer_reset")
    }

    /// The secondary order timer walk countdown.
    pub fn secondary_order_timer_reset(&self) -> Result<u32, DumpError> {
        self.word("secondary_order_timer_reset")
    }

    /// The vision refresh countdown.
    pub fn vision_update_counter(&self) -> Result<u32, DumpError> {
        self.word("vision_update_counter")
    }

    /// The game's frame counter, read from offset 0x14c of the `game` object (dumped in pieces).
    pub fn frame_counter(&self) -> Result<u32, DumpError> {
        self.dump.u32_named("game", GAME_FRAME_COUNT)
    }
}
