//! Record layouts of the 32-bit SC:R build 13515, as offsets into each record.
//!
//! Source for every offset is `bw_dat` `structs.rs` (aise rev `da4fed6`, the revision
//! ShieldBattery pins, which asserts the 32-bit sizes and several offsets), with ShieldBattery's
//! `bw_scr/scr.rs` `Sprite` for the SC:R sprite. Record sizes are also checked against every dump:
//! each pool's storage range is exactly `capacity * size` bytes.
//!
//! Each constant says how far the real dumps (runA/runB of a 1v1 TvP replay on Pole Star, `init`
//! and frames 96-104) confirm it:
//! - **verified**: the values were cross-checked (against the rules tables, against other fields,
//!   against list structure or against the replay's known starting state).
//! - **plausible**: the values look right (ranges, which types carry them) but nothing pins them.
//! - **unverified**: the offset comes from `bw_dat` only; every value in the available dumps is
//!   zero or constant, so a wrong offset would not show. Treat these as leads.
//!
//! The submodules, re-exported here, extend the same convention to the rest of the unit record
//! ([`unit`]), the other records and arrays ([`objects`]) and the game struct ([`game`], whose
//! names are not re-exported since they would collide).

pub mod game;
mod objects;
mod unit;
pub use objects::*;
pub use unit::*;

// --- Flingy part, shared by units and bullets (`bw_dat` `Flingy`, 0x4c bytes) -------------------

/// `next` on the unit's main list or the bullet's active or free list.
pub const FLINGY_NEXT: u32 = 0x04;
/// `sprite` pointer. Verified (see `view.rs`).
pub const FLINGY_SPRITE: u32 = 0x0c;
/// `hitpoints`, i32, 1/256 points. Verified: equals `units.dat` hit points for every unit at
/// `init` (SCV 15360, CC 384000, minerals 25600000).
pub const HP: u32 = 0x08;
/// `move_target`: point. Verified: equals the position of every idle unit; a mining probe's
/// points at its mineral.
pub const MOVE_TARGET: u32 = 0x10;
/// `move_target.unit`. Verified: a mining worker's is its mineral at frame 104.
pub const MOVE_TARGET_UNIT: u32 = 0x14;
/// `next_move_waypoint`. Verified: equals the position when idle; a moving probe's differs.
pub const NEXT_WAYPOINT: u32 = 0x18;
/// `unk_move_waypoint` (OpenBW `next_target_waypoint`). Verified only as equal to the position
/// when idle.
pub const FINAL_WAYPOINT: u32 = 0x1c;
/// `flingy_flags`. Plausible values only (0x01 idle, 0x02/0x12 moving).
pub const FLINGY_FLAGS: u32 = 0x20;
/// `facing_direction`. Verified: matches the image direction and flip flag.
pub const FACING: u32 = 0x21;
/// `turn_speed`. Verified: equals `flingy.dat` turn radius.
pub const TURN_RATE: u32 = 0x22;
/// `movement_direction`. Verified: equals the facing of idle units, follows velocity in motion.
pub const MOVEMENT_DIRECTION: u32 = 0x23;
/// `flingy_id`, u16. Verified: equals `units.dat` flingy.
pub const FLINGY_ID: u32 = 0x24;
/// `movement_type`. Verified: equals `flingy.dat` movement control.
pub const MOVEMENT_TYPE: u32 = 0x27;
/// `position`, two i16. Verified (see `view.rs`); equals the decoded sprite position.
pub const POSITION: u32 = 0x28;
/// `exact_position`, two i32 in 1/256 pixels. Verified: `position * 256` at `init`.
pub const EXACT_POSITION: u32 = 0x2c;
/// `top_speed`, u32. Verified: equals `flingy.dat` top speed.
pub const TOP_SPEED: u32 = 0x34;
/// `current_speed`, i32. Verified: non-zero exactly for moving units.
pub const CURRENT_SPEED: u32 = 0x38;
/// `next_speed`, i32. Plausible: equals current speed in the dumps.
pub const NEXT_SPEED: u32 = 0x3c;
/// `current_speed_x` / `_y`, i32. Verified: a probe facing 192 (west) at speed 1280 has
/// (-1280, 0).
pub const VELOCITY: u32 = 0x40;
/// `acceleration`, u16. Verified: equals `flingy.dat` acceleration.
pub const ACCELERATION: u32 = 0x48;
/// `new_direction`. Plausible: equals the facing when idle.
pub const NEW_DIRECTION: u32 = 0x4a;
/// `target_direction`. Plausible: 0 when idle, the travel direction in motion.
pub const TARGET_DIRECTION: u32 = 0x4b;

// --- Unit (`bw_dat` `Unit`, 0x150 bytes; asserted offsets 0xc0, 0xd0, 0x100, 0x110, 0x134) -----

/// `order`. Verified: 2 (Guard) for idle mobile units, 23 (Nothing) for buildings and
/// resources, 166 (Critter), 85-87 (harvest) for mining workers.
pub const ORDER: u32 = 0x4d;
/// `order_state`. Verified: varies through the harvest orders.
pub const ORDER_STATE: u32 = 0x4e;
/// `order_signal`. Unverified.
pub const ORDER_SIGNAL: u32 = 0x4f;
/// `order_fow_unit`, u16. Verified: 228 (none) everywhere.
pub const ORDER_FOW_UNIT: u32 = 0x50;
/// `order_timer`. Verified: counts down in mining SCVs.
pub const ORDER_TIMER: u32 = 0x54;
/// `ground_cooldown`, `air_cooldown`, `spell_cooldown`. Unverified (all zero).
pub const COOLDOWNS: u32 = 0x55;
/// `order_target`: point then unit pointer. Verified: a mining worker's is its mineral.
pub const ORDER_TARGET: u32 = 0x58;
/// `shields`, i32, 1/256 points. Verified: `units.dat` shield amount * 256 (also for units
/// without shields, such as the SCV's 100).
pub const SHIELDS: u32 = 0x60;
/// `order_queue_begin` / `_end`, order pointers. Verified: the queue walk ends at `_end`, and
/// the queued orders across all units add up to `allocated_order_count`.
pub const ORDER_QUEUE_BEGIN: u32 = 0x74;
/// `order_wait` (OpenBW `main_order_timer`). Plausible: 0 at `init`, 0-8 spread across units
/// once the order timer walk has run.
pub const ORDER_WAIT: u32 = 0x85;
/// `previous_unit_id`, u16. Unverified: 0 in every unit of every dump (no unit has morphed).
pub const PREVIOUS_UNIT_ID: u32 = 0x88;
/// `secondary_order_wait`. Unverified (all zero).
pub const SECONDARY_ORDER_WAIT: u32 = 0x91;
/// `movement_state`. Plausible: 0 at `init`, 10 / 25 in mining workers.
pub const MOVEMENT_STATE: u32 = 0x97;
/// `build_queue`, five u16. Verified: 228 (none) in every slot.
pub const BUILD_QUEUE: u32 = 0x98;
/// `energy`, u16, 1/256 points. Verified: 12800 (50, a quarter of the 200 maximum) at `init`.
pub const ENERGY: u32 = 0xa2;
/// `current_build_slot`. Unverified (all zero).
pub const CURRENT_BUILD_SLOT: u32 = 0xa4;
/// `secondary_order`. Verified: 23 (Nothing) everywhere but hallucinated units' 149
/// (Hallucination).
pub const SECONDARY_ORDER: u32 = 0xa6;
/// `build_hp_gain`, `build_shield_gain`, u16. Verified: OpenBW's construction rates, set even
/// for units placed complete: `(hp - hp / 10 + build_time - 1) / build_time` truncated to u16
/// (SCV 47, CC 192, minerals 36864), and 96 shields on the Nexus, 0 on everything else.
pub const BUILD_GAIN: u32 = 0xa8;
/// `remaining_build_time`, u16. Unverified (every unit is complete).
pub const REMAINING_BUILD_TIME: u32 = 0xac;
/// `unit_specific`: the building or worker union (16 bytes).
pub const SPECIFIC: u32 = 0xc0;
/// `unit_specific2`: the worker or resource union (12 bytes).
pub const SPECIFIC2: u32 = 0xd0;
/// `flags`, u32 status flags. Verified: 0x1 (completed) on every unit; 0x4000_0000
/// (hallucination) exactly on the units with the Hallucination secondary order.
pub const FLAGS: u32 = 0xdc;
/// `wireframe_seed`. Verified: random-looking, differs between units, same in both runs.
pub const WIREFRAME_SEED: u32 = 0xe1;
/// `secondary_order_state`. Unverified (all zero).
pub const SECONDARY_ORDER_STATE: u32 = 0xe2;
/// `move_target_update_timer`. Unverified (all zero).
pub const MOVE_TARGET_UPDATE_TIMER: u32 = 0xe3;
/// `secondary_order_target`: point then unit pointer. Unverified (all zero).
pub const SECONDARY_ORDER_TARGET: u32 = 0xe8;
/// `death_timer` (OpenBW `remove_timer`), u16. Verified: 1350 (the hallucination lifetime)
/// exactly on hallucinated units.
pub const DEATH_TIMER: u32 = 0x110;
/// The path pointer (64-bit +0x188). Verified: the only offset of any unit record that ever holds
/// a pointer into `path_array` (`tests/real_paths.rs`), and the larvae's paths after anthem's
/// second early step equal the core's byte for byte (`tests/early_steps.rs`).
pub const UNIT_PATH: u32 = 0x100;
/// The terrain clearance rect, four i16 (64-bit +0x194). Verified as `UNIT_PATH`.
pub const UNIT_CLEARANCE: u32 = 0x108;
/// `position_search_indices`, four u32. Verified: indices of the unit's left, right, top and
/// bottom entries in the position search arrays, whose entries are `(slot + 1, coordinate)`;
/// all `u32::MAX` for a unit in training. brooddump's range names for those arrays are swapped:
/// `unit_position_search_y` holds the x entries.
pub const POSITION_SEARCH: u32 = 0x13c;
/// `repulse_misc`, `repulse_direction`. Plausible: non-zero only on air units.
pub const REPULSE_MISC: u32 = 0x14c;
/// `repulse_chunk_x`, `repulse_chunk_y`. Verified: `position / 48` on air units.
pub const REPULSE_CHUNK: u32 = 0x14e;

// --- unit_specific / unit_specific2 interpretations ---------------------------------------------

/// Worker union, from `SPECIFIC`: `powerup` pointer. Unverified (all null).
pub const WORKER_POWERUP: u32 = SPECIFIC;
/// `harvest_target_pos`. Verified: the mineral's position.
pub const WORKER_TARGET_POS: u32 = SPECIFIC + 0x4;
/// `current_harvest_target`, unit pointer. Verified: the mineral.
pub const WORKER_CURRENT_TARGET: u32 = SPECIFIC + 0x8;
/// `repair_resource_loss_timer`, u16. Unverified (all zero).
pub const WORKER_REPAIR_TIMER: u32 = SPECIFIC + 0xc;
/// `is_harvesting`. Plausible: 1 on SCVs in order 87 (mining), 0 on the others.
pub const WORKER_IS_HARVESTING: u32 = SPECIFIC + 0xe;
/// `carried_resource_count`. Unverified (no worker carries anything by frame 104).
pub const WORKER_CARRIED: u32 = SPECIFIC + 0xf;
/// From `SPECIFIC2`: `harvest_target` unit pointer. Verified: the mineral while harvesting.
pub const WORKER_HARVEST_TARGET: u32 = SPECIFIC2;
/// `previous_awaiting` / `next_awaiting` unit pointers. Unverified (all null).
pub const WORKER_AWAITING: u32 = SPECIFIC2 + 0x4;

/// Resource union, from `SPECIFIC2`: `amount`, u16. Verified: 1500 per base mineral field,
/// 16 to 571 on Pole Star's mineral blocks, 5000 or 3000 per geyser.
pub const RESOURCE_AMOUNT: u32 = SPECIFIC2;
/// `iscript_anim`. Verified: follows the amount exactly as OpenBW's `set_unit_resources`
/// (13 below 250, 14 below 500, 15 below 750, else 20) on every mineral field; 0 on geysers.
pub const RESOURCE_ANIM: u32 = SPECIFIC2 + 0x2;
/// `has_awaiting_workers`, then `first_awaiting_worker` pointer. Unverified (all zero).
pub const RESOURCE_AWAITING: u32 = SPECIFIC2 + 0x3;
/// `first_awaiting_worker` unit pointer. Unverified (all null).
pub const RESOURCE_FIRST_AWAITING: u32 = SPECIFIC2 + 0x4;
/// `resource_area`. Plausible: small numbers (1 to 18).
pub const RESOURCE_AREA: u32 = SPECIFIC2 + 0x8;

/// Building union, from `SPECIFIC`: `addon` pointer. Unverified (all null).
pub const BUILDING_ADDON: u32 = SPECIFIC;
/// `build_addon_unit_id`, u16. Unverified (all zero).
pub const BUILDING_ADDON_TYPE: u32 = SPECIFIC + 0x4;
/// `research_time_remaining`, u16. Unverified (all zero).
pub const BUILDING_RESEARCH_TIME: u32 = SPECIFIC + 0x6;
/// `tech`. Verified: 44 (none) on every building.
pub const BUILDING_TECH: u32 = SPECIFIC + 0x8;
/// `upgrade`. Verified: 61 (none) on every building.
pub const BUILDING_UPGRADE: u32 = SPECIFIC + 0x9;
/// `larva_timer`. Unverified (all zero).
pub const BUILDING_LARVA_TIMER: u32 = SPECIFIC + 0xa;
/// `creep_spread_cooldown`. Unverified (all zero).
pub const BUILDING_CREEP_TIMER: u32 = SPECIFIC + 0xc;
/// `next_upgrade_level`. Unverified (all zero).
pub const BUILDING_UPGRADE_LEVEL: u32 = SPECIFIC + 0xd;

// --- Sprite (ShieldBattery `scr::Sprite`, 0x28 bytes; `bw_dat` asserts the size) ----------------

pub const SPRITE_SIZE: u32 = 0x28;
/// `prev` / `next` on the sprite's horizontal line. Verified: the lines hold every sprite not on
/// the free list exactly once.
pub const SPRITE_PREV: u32 = 0x00;
pub const SPRITE_NEXT: u32 = 0x04;
/// `sprite_id`, u16. Verified: equals `flingy.dat` sprite of the owning unit.
pub const SPRITE_ID: u32 = 0x08;
/// `player`. Verified: equals the owning unit's player.
pub const SPRITE_PLAYER: u32 = 0x0a;
/// `selection_index`. Unverified (all zero).
pub const SPRITE_SELECTION: u32 = 0x0b;
/// `visibility_mask`. Plausible: the owner's bit at `init`, 0xff for neutral lone sprites.
pub const SPRITE_VISIBILITY: u32 = 0x0c;
/// `elevation_level`. Verified: equals `units.dat` elevation of the owning unit, except the map
/// doodad units 205/206 on Pole Star, which have 1 where units.dat says 4.
pub const SPRITE_ELEVATION: u32 = 0x0d;
/// `flags`. Plausible: 0x20 (hidden) on the cursor marker sprite, 0 elsewhere at `init`.
pub const SPRITE_FLAGS: u32 = 0x0e;
/// `index`, u16. Verified: the sprite's own slot.
pub const SPRITE_INDEX: u32 = 0x10;
/// `width`, `height`. Plausible (72x72 SCV, 96x96 egg); rendering bounds, not gameplay.
pub const SPRITE_SIZE_WH: u32 = 0x12;
/// `main_image`, `first_image`, `last_image`. Verified: `main` is in the list, `last` ends it.
pub const SPRITE_MAIN_IMAGE: u32 = 0x1c;
pub const SPRITE_FIRST_IMAGE: u32 = 0x20;
pub const SPRITE_LAST_IMAGE: u32 = 0x24;

// --- Image (`bw_dat` `Image`, 0x40 bytes) --------------------------------------------------------

pub const IMAGE_SIZE: u32 = 0x40;
/// `prev` / `next` on the sprite's image list. Verified.
pub const IMAGE_PREV: u32 = 0x00;
pub const IMAGE_NEXT: u32 = 0x04;
/// `image_id`, u16. Verified: a unit sprite's main image is `sprites.dat` image.
pub const IMAGE_ID: u32 = 0x08;
/// `drawfunc`. Verified: 10 (shadow) on shadow images, 0 on the bodies.
pub const IMAGE_DRAWFUNC: u32 = 0x0a;
/// `direction`. Verified: `frame = frameset + direction`, mirrored past 16 with flag 0x2.
pub const IMAGE_DIRECTION: u32 = 0x0b;
/// `flags`, u16. Plausible: 0x2 set on mirrored frames (an SCV facing 248 draws direction 1
/// mirrored). Bit 0x1 is the redraw flag
/// (OpenBW `flag_redraw`): rendering clears it, so it differs between runs of the same replay
/// and the snapshot masks it out ([`IMAGE_FLAGS_RENDER`]).
pub const IMAGE_FLAGS: u32 = 0x0c;
/// Image flag bits owned by rendering, not the simulation.
pub const IMAGE_FLAGS_RENDER: u16 = 0x1;
/// `x_offset`, `y_offset`, i8. Verified: the SCV shadow's (0, 7) is its iscript `imgul 248 0 7`.
pub const IMAGE_OFFSET: u32 = 0x0e;
/// `iscript.header` (byte offset of the script's header in iscript.bin), u16. Verified: one value
/// per `images.dat` iscript id.
pub const IMAGE_ISCRIPT_HEADER: u32 = 0x10;
/// `iscript.pos`, u16. Plausible: offsets into iscript.bin.
pub const IMAGE_ISCRIPT_POS: u32 = 0x12;
/// `iscript.return_pos`, u16. Unverified (all zero).
pub const IMAGE_ISCRIPT_RETURN: u32 = 0x14;
/// `iscript.animation`. Verified: 0 (Init) at `init`, 11 (Walking) on moving probes, 15
/// (AlmostBuilt, which OpenBW's `order_MiningMinerals` runs) on mining SCVs.
pub const IMAGE_ISCRIPT_ANIM: u32 = 0x16;
/// `iscript.wait`. Plausible: non-zero waits on idle scripts.
pub const IMAGE_ISCRIPT_WAIT: u32 = 0x17;
/// `frameset`, `frame`, u16. Verified (see `IMAGE_DIRECTION`).
pub const IMAGE_FRAMESET: u32 = 0x18;
pub const IMAGE_FRAME: u32 = 0x1a;
// 0x1c `map_position`, 0x20 `screen_position`, 0x24 `grp_bounds`, 0x2c `grp` and the draw
// pointers are left out: they are rendering state (`map_position` differs between runA and runB
// at the same frame once the game has drawn).
/// `parent` sprite pointer. Verified: the sprite whose list holds the image.
pub const IMAGE_PARENT: u32 = 0x3c;

// --- Order (`bw_dat` `Order`, 0x14 bytes) -------------------------------------------------------

pub const ORDER_SIZE: u32 = 0x14;
/// `prev` / `next` in the unit's queue. Verified: the queue walk ends at the unit's queue end.
pub const ORDER_PREV: u32 = 0x00;
pub const ORDER_NEXT: u32 = 0x04;
/// `order_id`. Verified: 88 (Harvest) and 151 (Reset Collision) queued behind harvest orders.
pub const ORDER_ID: u32 = 0x08;
/// `unit_id` (fog target type), u16. Verified: 228 (none).
pub const ORDER_UNIT_TYPE: u32 = 0x0a;
/// `target`: point then unit pointer. Verified: queued attack-moves of a group hold the group's
/// shared destination, and a probe's queued harvest names a mineral field at exactly that
/// field's position.
pub const ORDER_TARGET_POS: u32 = 0x0c;

// --- Bullet (`bw_dat` `Bullet`, 0x70 bytes; Flingy part as above) -------------------------------

pub const BULLET_SIZE: u32 = 0x70;
/// `player`. Verified: the shooter's player.
pub const BULLET_PLAYER: u32 = 0x4c;
/// `state`. Plausible: 5 on harvest sparks.
pub const BULLET_STATE: u32 = 0x4d;
/// `target`: point then unit pointer. Verified: the mined mineral.
pub const BULLET_TARGET: u32 = 0x58;
/// `weapon_id`. Verified: 14 (Fusion Cutter, harvest) from mining SCVs.
pub const BULLET_WEAPON: u32 = 0x60;
/// `death_timer`. Unverified (255 on both bullets seen).
pub const BULLET_DEATH_TIMER: u32 = 0x61;
/// `flags`. Unverified (all zero).
pub const BULLET_FLAGS: u32 = 0x62;
/// `bounces_remaining`. Unverified (all zero).
pub const BULLET_BOUNCES: u32 = 0x63;
/// `parent` unit pointer. Verified: the mining SCV.
pub const BULLET_PARENT: u32 = 0x64;
/// `previous_bounce_target` unit pointer. Unverified (all null).
pub const BULLET_PREV_BOUNCE: u32 = 0x68;
/// `spread_seed`. Unverified (all zero).
pub const BULLET_SPREAD_SEED: u32 = 0x6c;

// --- Lone and fog sprites (`bw_dat` `LoneSprite`, 0x10 bytes) -----------------------------------

pub const LONE_SIZE: u32 = 0x10;
pub const LONE_PREV: u32 = 0x00;
pub const LONE_NEXT: u32 = 0x04;
/// `hitpoints` in `bw_dat`; OpenBW calls it `value` (a fog sprite's unit type). Plausible: 1 on
/// every lone sprite; no fog sprites in the dumps.
pub const LONE_VALUE: u32 = 0x08;
/// `sprite` pointer. Verified: a live sprite.
pub const LONE_SPRITE: u32 = 0x0c;

// --- Game ---------------------------------------------------------------------------------------

/// `Game.map_width_tiles`, `map_height_tiles`, u16. Verified: 128x128 for Pole Star.
pub const GAME_MAP_TILES: u32 = 0xe4;
