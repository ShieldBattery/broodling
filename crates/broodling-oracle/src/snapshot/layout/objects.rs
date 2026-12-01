//! Bullet, sprite and image bytes beyond the frame-0 set, and the smaller pools and arrays: paths,
//! receding creep, resource areas, players, trigger nodes and the lurker hit ring.

/// Flingy `unk_26`, the byte between `flingy_id` and `movement_type`. Zero in every unit and
/// bullet of every capture.
pub const FLINGY_UNK26: u32 = 0x26;

// --- Bullet ---------------------------------------------------------------------------------------

/// `order_state`, `order_signal`, `order_fow_unit` (u16), `unused52` (u16), `order_timer` and the
/// three cooldowns: the unit-shaped head of a bullet. Unverified: 0, 0, 228, 0, 0 and zeros in
/// every bullet of every capture.
pub const BULLET_ORDER_STATE: u32 = 0x4e;
pub const BULLET_ORDER_SIGNAL: u32 = 0x4f;
pub const BULLET_ORDER_FOW_UNIT: u32 = 0x50;
pub const BULLET_UNUSED52: u32 = 0x52;
pub const BULLET_ORDER_TIMER: u32 = 0x54;
pub const BULLET_COOLDOWNS: u32 = 0x55;
/// The three bytes after `spread_seed`: padding, zero everywhere.
pub const BULLET_PADDING: u32 = 0x6d;

// --- Sprite ---------------------------------------------------------------------------------------

/// `selection_flash_timer`. Local (UI); zero everywhere.
pub const SPRITE_FLASH_TIMER: u32 = 0x0f;
/// The two obfuscated position words (see `position.rs`). Their stored values are local (they
/// differ between runA and runB); the decoded position is not.
pub const SPRITE_POSITION_WORDS: u32 = 0x14;

// --- Image ----------------------------------------------------------------------------------------

/// `map_position`, `screen_position` (two i16 each), `grp_bounds` (four i16). Local: they differ
/// between runA and runB at the same frame.
pub const IMAGE_MAP_POSITION: u32 = 0x1c;
pub const IMAGE_SCREEN_POSITION: u32 = 0x20;
pub const IMAGE_GRP_BOUNDS: u32 = 0x24;
/// `grp` pointer: a heap address, so only its presence is decoded (null once freed, `sprites.md`
/// 2.1). Verified: set on every live image.
pub const IMAGE_GRP: u32 = 0x2c;
/// `drawfunc_param`, u32. Verified: a warp flash (draw function 0x11) holds `level | timer << 8`
/// with level 0x34..=0x37 and timer 0..=1 in the windows captures; a remap image (draw function
/// 9) holds a heap pointer that differs between runA and runB; zero elsewhere.
pub const IMAGE_DRAWFUNC_PARAM: u32 = 0x30;
/// `draw`, `step_frame` (u32 each). Unverified: zero on every image of every capture.
pub const IMAGE_DRAW: u32 = 0x34;
pub const IMAGE_STEP_FRAME: u32 = 0x38;

// --- Path pool (`path_array`, 1024 records of 0x80; `PathRecord` in core) ----------------------

pub const PATH_SIZE: u32 = 0x80;
pub const PATH_COUNT: usize = 1024;

// --- Receding creep (`creep.md` 2.2, 64-bit records shrunk to 32-bit pointers) --------------------

/// `dcreep_state_pool`: 1024 entries of 0x14 bytes. Verified: the range is 0x5000 bytes, and at
/// game start the free list head is entry 1023 (`creep.md` 2.2's initial state).
pub const DCREEP_SIZE: u32 = 0x14;
pub const DCREEP_COUNT: usize = 1024;
/// Entry fields: list `next` 0x0, list `prev` 0x4, bucket `next` 0x8, bucket `prev` 0xc, tile x
/// 0x10, tile y 0x11, neighbour count 0x12 (9 when free). Verified for the free list only: in
/// every dump it runs 1023, 1022, ..., 0 through `next`, `prev` points the other way, and every
/// entry's count is 9. Tile x and y are unverified: no capture has receding creep (every dump's
/// nine lists are empty); `validate.rs` checks list sizes, counts and tile flags once one does.
pub const DCREEP_LIST_NEXT: u32 = 0x0;
pub const DCREEP_LIST_PREV: u32 = 0x4;
pub const DCREEP_BUCKET_NEXT: u32 = 0x8;
pub const DCREEP_TILE: u32 = 0x10;
pub const DCREEP_NEIGHBOURS: u32 = 0x12;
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

// --- Triggers -------------------------------------------------------------------------------------

/// `player_trigger_lists`: 8 list heads of 12 bytes, `{first, last, count}`, circular through the
/// head itself (an empty list's first and last are the head's own address). Verified: Pole Star's
/// two players with triggers have two nodes each, linked `next` at node +0 and `prev` at +4.
pub const TRIGGER_LIST_HEAD: u32 = 12;
/// A node: `next`, `prev`, then the 0x960-byte trigger.
pub const TRIGGER_NODE_SIZE: u32 = 0x968;
/// Trigger: 16 conditions of 20 bytes, 64 actions of 32, execution flags (u32), 27 player bytes
/// and the current action index. Verified for conditions on the melee pair (`death.md` 1.9):
/// "Opponents, at most 0" (condition 14, comparison 1, player 13) and "Command, at most 0, unit
/// 231" (condition 2), and their actions Victory (1) and Defeat (2); the player bytes have only
/// index 17 (All Players) set. Execution flags and the current action are 0 in every dump, so
/// their offsets are unverified.
pub const TRIGGER_CONDITIONS: u32 = 8;
pub const TRIGGER_CONDITION_SIZE: u32 = 20;
pub const TRIGGER_ACTIONS: u32 = TRIGGER_CONDITIONS + 16 * TRIGGER_CONDITION_SIZE;
pub const TRIGGER_ACTION_SIZE: u32 = 32;
pub const TRIGGER_FLAGS: u32 = TRIGGER_ACTIONS + 64 * TRIGGER_ACTION_SIZE;
pub const TRIGGER_PLAYERS: u32 = TRIGGER_FLAGS + 4;

// --- Lurker hit ring (`weapons.md` 5.4) ----------------------------------------------------------

/// `lurker_hits`: 32 rows of 16 `(lurker, target)` unit pointer pairs. Unverified: all null (no
/// lurkers in any capture). `lurker_hits_frame` is the current row, `lurker_hits_pos` its fill.
pub const LURKER_ROWS: usize = 32;
pub const LURKER_ROW_PAIRS: usize = 16;

/// `repulse_state`: 171 by 171 bytes, one per 48-pixel chunk. Plausible: non-zero only where air
/// units stand.
pub const REPULSE_SIDE: usize = 171;
