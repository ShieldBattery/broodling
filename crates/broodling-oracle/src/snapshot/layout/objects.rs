//! The records and arrays whose layout is the same at both word sizes (they hold no pointers),
//! and the counts: paths, receding creep, resource areas, players, trigger records and the lurker
//! hit ring.

// --- Path pool (`path_array`, 1024 records of 0x80; `PathRecord` in core) ----------------------

pub const PATH_SIZE: u32 = 0x80;
pub const PATH_COUNT: usize = 1024;

// --- Receding creep (`creep.md` 2.2; the entry layout is [`super::Layout`]'s `dcreep_*`) --------

/// `dcreep_state_pool` entries.
pub const DCREEP_COUNT: usize = 1024;
/// `dcreep_list_begin`: ten head pointers, the nine lists by neighbour count then the free list.
/// `dcreep_list_size`: ten u16, the nine sizes then the free count. Verified: the free count is
/// 1024 and equals the free list's walked length.
pub const DCREEP_LISTS: usize = 10;

// --- Resource areas (`bw_dat` `ResourceAreaArray`) ---------------------------------------------

/// 250 areas of 0x30 bytes, then `used_count` and `frames_till_update` (u32). Verified: areas 1-4
/// of Pole Star sit at its start locations with `is_start_location` set, the mineral and gas
/// totals are multiples of the field amounts, `used_count` is the last used index, and resource
/// units' `resource_area` indices fall in 1..=used.
pub const RESOURCE_AREA_SIZE: u32 = 0x30;
pub const RESOURCE_AREA_COUNT: usize = 250;

// --- Players (`bw_dat` `Player`, 0x24 bytes, 12 of them) ---------------------------------------

/// `id` u32, `storm_id` u32, `type`, `race`, `team`, then the 25-byte name. Verified: ids 0..=11,
/// the two humans of Pole Star (type 2) are Terran (1) in slot 0 and Protoss (2) in slot 3 as
/// the replay says, storm id `u32::MAX` on empty slots.
pub const PLAYER_SIZE: u32 = 0x24;

// --- Triggers (the CHK `TRIG` records; where they sit in a node is [`super::Layout`]'s) --------

pub const TRIGGER_CONDITION_SIZE: u32 = 20;
pub const TRIGGER_ACTION_SIZE: u32 = 32;

// --- Lurker hit ring (`weapons.md` 5.4) ----------------------------------------------------------

/// `lurker_hits`: 32 rows of 16 `(lurker, target)` unit pointer pairs. Unverified: all null (no
/// lurkers in any capture). `lurker_hits_frame` is the current row, `lurker_hits_pos` its fill.
pub const LURKER_ROWS: usize = 32;
pub const LURKER_ROW_PAIRS: usize = 16;

/// `repulse_state`: 171 by 171 bytes, one per 48-pixel chunk. Plausible: non-zero only where air
/// units stand.
pub const REPULSE_SIDE: usize = 171;
