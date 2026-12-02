//! A typed view of the unit pool and the kernel globals in a state dump.
//!
//! Slots are indices into the pool's storage. Pointers inside unit records are converted to slot
//! indices; a pointer that is non-null but not the start of a slot is an error, since the game
//! never stores one.

use crate::dump::{Dump, Range};
use crate::error::DumpError;

#[cfg(test)]
mod tests;

/// Size of a unit record in the 32-bit game. Source: `bw_dat` `structs.rs`, `Unit` on x86; also
/// the length of the `units` pool range divided by its capacity in every dump.
pub const UNIT_SIZE: u32 = 0x150;

/// `Unit.flingy.prev`, the previous unit on the main list the unit is on (active, hidden, dying,
/// revealers or free). Source: `bw_dat` `Flingy` field order; `sanity.py` walks `+4`.
pub const UNIT_PREV: u32 = 0x00;
/// `Unit.flingy.next`. Source: `bw_dat` `Flingy`; `sanity.py` walks `+4`.
pub const UNIT_NEXT: u32 = 0x04;
/// `Unit.flingy.sprite`, null for a slot with no unit. Source: `sanity.py` (`unit + 0xc`);
/// `bw_dat` `get_by_unique_id` uses it to tell free slots from used ones.
pub const UNIT_SPRITE: u32 = 0x0c;
/// `Unit.flingy.position`, two `i16`. Source: `sanity.py` (`unit + 0x28`); `bw_dat` `Flingy`.
pub const UNIT_POSITION: u32 = 0x28;
/// `Unit.player`. Source: `bw_dat` `Unit`, the byte after the 0x4c-byte `Flingy`; values 0, 3
/// and 11 in a real dump agree with the players' starting units and neutral map units.
pub const UNIT_PLAYER: u32 = 0x4c;
/// `Unit.unit_id`, the type id (`u16`). Source: `bw_dat` `Unit`; real dump shows 7, 106, 64,
/// 154 and 176 to 178 (SCV, command center, probe, nexus, minerals).
pub const UNIT_ID: u32 = 0x64;
/// `Unit.prev_player_unit`: previous unit on the owner's list. Source: `bw_dat` `Unit`.
pub const UNIT_PREV_PLAYER: u32 = 0x68;
/// `Unit.next_player_unit`: next unit on the owner's list. Source: `bw_dat` `Unit`.
pub const UNIT_NEXT_PLAYER: u32 = 0x6c;
/// `Unit.subunit`: a turret's base and a base's turret point at each other. Source: `bw_dat`
/// `Unit`, `subunit_linked`.
pub const UNIT_SUBUNIT: u32 = 0x70;
/// `Unit.minor_unique_index`, the per-slot use counter that forms the tag's high bits
/// (`(index + 1) | (minor << 11 or 13)`). Source: `bw_dat` `Unit` field order and
/// `get_by_unique_id`; a real dump shows 1 in exactly the slots in use at `init`.
pub const UNIT_USE_COUNTER: u32 = 0xa5;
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
    const fn offsets(self) -> (u32, u32) {
        match self {
            Self::Main => (UNIT_PREV, UNIT_NEXT),
            Self::Player => (UNIT_PREV_PLAYER, UNIT_NEXT_PLAYER),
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
    pub sprite: u32,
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
    base: u32,
    capacity: usize,
    length: usize,
}

impl<'a> StateView<'a> {
    /// Locate the unit pool. The `units` ranges are a 12-byte vector header (`data`, `length`,
    /// `capacity`, the last with its top bit used as a flag) and the storage the header points
    /// at, which must be exactly `capacity` records long.
    pub fn new(dump: &'a Dump) -> Result<Self, DumpError> {
        let pool = |msg: String| DumpError::UnitPool(msg);
        let mut header = None;
        for r in dump.named("units").filter(|r| r.len() == 12) {
            if header.replace(r).is_some() {
                return Err(pool("more than one 12-byte `units` range".into()));
            }
        }
        let header = header.ok_or_else(|| pool("no 12-byte `units` vector header".into()))?;
        let data_ptr = dump.u32_at(header, 0)?;
        let length = dump.u32_at(header, 4)?;
        let capacity = dump.u32_at(header, 8)? & 0x7fff_ffff;
        let data = dump
            .resolve(data_ptr)
            .map_err(|_| pool(format!("storage pointer {data_ptr:#x} is not in the dump")))?;
        if data.offset != 0 || data.range.name() != "units" {
            return Err(pool(format!(
                "storage pointer {data_ptr:#x} is not the start of a `units` range"
            )));
        }
        if u64::from(data.range.len()) != u64::from(capacity) * u64::from(UNIT_SIZE) {
            return Err(pool(format!(
                "storage is {:#x} bytes but capacity {capacity} needs {:#x}",
                data.range.len(),
                u64::from(capacity) * u64::from(UNIT_SIZE)
            )));
        }
        Ok(Self {
            dump,
            base: data_ptr,
            capacity: capacity as usize,
            length: length as usize,
        })
    }

    /// The dump being viewed.
    pub const fn dump(&self) -> &'a Dump {
        self.dump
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
    pub fn slot_of(&self, ptr: u32, what: &str) -> Result<Option<usize>, DumpError> {
        if ptr == 0 {
            return Ok(None);
        }
        let not_a_unit = || DumpError::NotAUnit {
            what: what.to_string(),
            ptr,
        };
        let delta = ptr.checked_sub(self.base).ok_or_else(not_a_unit)?;
        if delta % UNIT_SIZE != 0 || (delta / UNIT_SIZE) as usize >= self.capacity {
            return Err(not_a_unit());
        }
        Ok(Some((delta / UNIT_SIZE) as usize))
    }

    fn addr(&self, slot: usize, field: u32) -> Result<u32, DumpError> {
        u32::try_from(slot)
            .ok()
            .filter(|_| slot < self.capacity)
            .map(|s| self.base + s * UNIT_SIZE + field)
            .ok_or_else(|| DumpError::UnitPool(format!("slot {slot} is out of range")))
    }

    fn link(&self, slot: usize, field: u32, what: &str) -> Result<Option<usize>, DumpError> {
        let ptr = self.dump.u32_abs(self.addr(slot, field)?)?;
        self.slot_of(ptr, &format!("slot {slot} {what}"))
    }

    /// The slot's use counter (0 for a slot never used).
    pub fn use_counter(&self, slot: usize) -> Result<u8, DumpError> {
        self.dump.u8_abs(self.addr(slot, UNIT_USE_COUNTER)?)
    }

    /// Read the fields the checks use.
    pub fn unit(&self, slot: usize) -> Result<UnitRecord, DumpError> {
        let d = self.dump;
        let at = |field| self.addr(slot, field);
        Ok(UnitRecord {
            prev: self.link(slot, UNIT_PREV, "prev")?,
            next: self.link(slot, UNIT_NEXT, "next")?,
            prev_player: self.link(slot, UNIT_PREV_PLAYER, "prev_player")?,
            next_player: self.link(slot, UNIT_NEXT_PLAYER, "next_player")?,
            subunit: self.link(slot, UNIT_SUBUNIT, "subunit")?,
            sprite: d.u32_abs(at(UNIT_SPRITE)?)?,
            position: (
                d.i16_abs(at(UNIT_POSITION)?)?,
                d.i16_abs(at(UNIT_POSITION + 2)?)?,
            ),
            player: d.u8_abs(at(UNIT_PLAYER)?)?,
            unit_id: d.u16_abs(at(UNIT_ID)?)?,
            use_counter: d.u8_abs(at(UNIT_USE_COUNTER)?)?,
        })
    }

    fn word(&self, name: &str) -> Result<u32, DumpError> {
        let range: &Range = self.dump.only(name)?;
        self.dump.u32_at(range, 0)
    }

    fn head(&self, name: &str) -> Result<Option<usize>, DumpError> {
        self.slot_of(self.word(name)?, name)
    }

    /// The heads of every unit list.
    pub fn heads(&self) -> Result<ListHeads, DumpError> {
        let players = self.dump.only("first_player_unit")?;
        let mut player = [None; PLAYER_LISTS];
        for (i, head) in player.iter_mut().enumerate() {
            let ptr = self.dump.u32_at(players, 4 * i as u32)?;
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
        let (_, next) = links.offsets();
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
        self.link(slot, links.offsets().0, "prev")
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
