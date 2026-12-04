//! Record layouts of SC:R build 13515, as offsets into each record.
//!
//! The offsets that depend on the dumped process's word size are the fields of a [`Layout`], one
//! per [`Arch`]: [`X86`] for the 32-bit client, [`X64`] for the 64-bit one. [`Layout::of`] picks a
//! dump's once, where its pools are located, and the decoders read every offset through it. What
//! is the same at both widths stays a constant: the game struct ([`game`], which holds no
//! pointers; its names are not re-exported since they would collide), the player, path and
//! resource area records, the CHK trigger records, and the counts.
//!
//! Source for every offset is `bw_dat` `structs.rs` (aise rev `da4fed6`, the revision
//! ShieldBattery pins, which asserts the 32-bit sizes and several offsets), with ShieldBattery's
//! `bw_scr/scr.rs` `Sprite` for the SC:R sprite. Record sizes are also checked against every dump:
//! each pool's storage range is exactly `capacity * size` bytes.
//!
//! Each field and constant says how far the real 32-bit dumps (runA/runB of a 1v1 TvP replay on
//! Pole Star, `init` and frames 96-104, and the later captures where noted) confirm it:
//! - **verified**: the values were cross-checked (against the rules tables, against other fields,
//!   against list structure or against the replay's known starting state).
//! - **plausible**: the values look right (ranges, which types carry them) but nothing pins them.
//! - **unverified**: the offset comes from `bw_dat` only; every value in the available dumps is
//!   zero or constant, so a wrong offset would not show. Treat these as leads.

mod ai;
pub mod game;
mod objects;
mod pathing;
mod x64;
mod x86;
use crate::dump::Arch;
pub use ai::AiLayout;
pub use objects::*;
pub use pathing::PathingLayout;
pub use x64::X64;
pub use x86::X86;

/// Image flag bits owned by rendering, not the simulation.
pub const IMAGE_FLAGS_RENDER: u16 = 0x1;

/// The record offsets and sizes of one word size: each field is a byte offset into its record, or
/// a record's size (`*_size`). A field's grade, and every offset or size its doc quotes, are those
/// of the 32-bit value in [`X86`].
#[derive(Clone, Debug)]
pub struct Layout {
    /// Bytes in a pointer, [`Arch::word`]. A pool vector header is three words (`data`, `length`
    /// and `capacity`, the capacity's top bit a flag); the global pointer arrays (list heads,
    /// sprite lines, selections, the lurker hit ring's pairs) are a word per entry.
    pub word: u32,
    /// The dump ranges holding the unit finder's x and y arrays (`snapshot/finder.rs`): brooddump
    /// names them swapped in a 32-bit dump. Verified: the x array holds each unit's left and
    /// right edges, and the 64-bit dumps' arrays equal the 32-bit ones of the same frame.
    pub finder_ranges: (&'static str, &'static str),
    /// The point-then-unit-pointer targets (`move_target`, `order_target`, the rally, a bullet's
    /// and an order's target): the unit pointer's offset from the point.
    pub target_unit: u32,

    // --- Flingy part, shared by units and bullets (`bw_dat` `Flingy`, 0x4c bytes) ----------------
    /// `prev` on the unit's main list (active, hidden, dying, revealers or free) or the bullet's
    /// list. Source: `bw_dat` `Flingy` field order.
    pub flingy_prev: u32,
    /// `next` on the unit's main list or the bullet's active or free list. `sanity.py` walks it.
    pub flingy_next: u32,
    /// `sprite` pointer, null for a unit slot with no unit (`bw_dat` `get_by_unique_id` tells free
    /// slots from used ones by it). Verified: `sanity.py` (`unit + 0xc`), and see `view.rs`.
    pub flingy_sprite: u32,
    /// `hitpoints`, i32, 1/256 points. Verified: equals `units.dat` hit points for every unit at
    /// `init` (SCV 15360, CC 384000, minerals 25600000).
    pub hp: u32,
    /// `move_target`: point. Verified: equals the position of every idle unit; a mining probe's
    /// points at its mineral.
    pub move_target: u32,
    /// `move_target.unit`. Verified: a mining worker's is its mineral at frame 104.
    pub move_target_unit: u32,
    /// `next_move_waypoint`. Verified: equals the position when idle; a moving probe's differs.
    pub next_waypoint: u32,
    /// `unk_move_waypoint` (OpenBW `next_target_waypoint`). Verified only as equal to the position
    /// when idle.
    pub final_waypoint: u32,
    /// `flingy_flags`. Plausible values only (0x01 idle, 0x02/0x12 moving).
    pub flingy_flags: u32,
    /// `facing_direction`. Verified: matches the image direction and flip flag.
    pub facing: u32,
    /// `turn_speed`. Verified: equals `flingy.dat` turn radius.
    pub turn_rate: u32,
    /// `movement_direction`. Verified: equals the facing of idle units, follows velocity in motion.
    pub movement_direction: u32,
    /// `flingy_id`, u16. Verified: equals `units.dat` flingy.
    pub flingy_id: u32,
    /// Flingy `unk_26`, the byte between `flingy_id` and `movement_type`. Zero in every unit and
    /// bullet of every capture.
    pub flingy_unk26: u32,
    /// `movement_type`. Verified: equals `flingy.dat` movement control.
    pub movement_type: u32,
    /// `position`, two i16. Verified (see `view.rs`); equals the decoded sprite position.
    pub position: u32,
    /// `exact_position`, two i32 in 1/256 pixels. Verified: `position * 256` at `init`.
    pub exact_position: u32,
    /// `top_speed`, u32. Verified: equals `flingy.dat` top speed.
    pub top_speed: u32,
    /// `current_speed`, i32. Verified: non-zero exactly for moving units.
    pub current_speed: u32,
    /// `next_speed`, i32. Plausible: equals current speed in the dumps.
    pub next_speed: u32,
    /// `current_speed_x` / `_y`, i32. Verified: a probe facing 192 (west) at speed 1280 has
    /// (-1280, 0).
    pub velocity: u32,
    /// `acceleration`, u16. Verified: equals `flingy.dat` acceleration.
    pub acceleration: u32,
    /// `new_direction`. Plausible: equals the facing when idle.
    pub new_direction: u32,
    /// `target_direction`. Plausible: 0 when idle, the travel direction in motion.
    pub target_direction: u32,

    // --- Unit (`bw_dat` `Unit`, 0x150 bytes; asserted offsets 0xc0, 0xd0, 0x100, 0x110, 0x134) ---
    /// The record's size: also the length of the `units` pool range divided by its capacity in
    /// every dump.
    pub unit_size: u32,
    /// `player`, the byte after the 0x4c-byte `Flingy`. Verified: values 0, 3 and 11 in a real
    /// dump agree with the players' starting units and neutral map units.
    pub unit_player: u32,
    /// `unit_id`, the type id (u16). Verified: a real dump shows 7, 106, 64, 154 and 176 to 178
    /// (SCV, command center, probe, nexus, minerals).
    pub unit_id: u32,
    /// `prev_player_unit` / `next_player_unit`: the owner's list.
    pub unit_prev_player: u32,
    pub unit_next_player: u32,
    /// `subunit`: a turret's base and a base's turret point at each other (`bw_dat`
    /// `subunit_linked`).
    pub unit_subunit: u32,
    /// `minor_unique_index`, the per-slot use counter that forms the tag's high bits
    /// (`(index + 1) | (minor << 11 or 13)`). Verified: a real dump shows 1 in exactly the slots
    /// in use at `init`.
    pub unit_use_counter: u32,
    /// `order`. Verified: 2 (Guard) for idle mobile units, 23 (Nothing) for buildings and
    /// resources, 166 (Critter), 85-87 (harvest) for mining workers.
    pub order: u32,
    /// `order_state`. Verified: varies through the harvest orders.
    pub order_state: u32,
    /// `order_signal`. Unverified.
    pub order_signal: u32,
    /// `order_fow_unit`, u16. Verified: 228 (none) everywhere.
    pub order_fow_unit: u32,
    /// `order_timer`. Verified: counts down in mining SCVs.
    pub order_timer: u32,
    /// `ground_cooldown`, `air_cooldown`, `spell_cooldown`. Unverified (all zero).
    pub cooldowns: u32,
    /// `order_target`: point then unit pointer. Verified: a mining worker's is its mineral.
    pub order_target: u32,
    /// `shields`, i32, 1/256 points. Verified: `units.dat` shield amount * 256 (also for units
    /// without shields, such as the SCV's 100).
    pub shields: u32,
    /// `order_queue_begin` / `_end`, order pointers. Verified: the queue walk ends at `_end`, and
    /// the queued orders across all units add up to `allocated_order_count`.
    pub order_queue_begin: u32,
    /// `order_wait` (OpenBW `main_order_timer`). Plausible: 0 at `init`, 0-8 spread across units
    /// once the order timer walk has run.
    pub order_wait: u32,
    /// `previous_unit_id`, u16. Unverified: 0 in every unit of every dump (no unit has morphed).
    pub previous_unit_id: u32,
    /// `secondary_order_wait`. Unverified (all zero).
    pub secondary_order_wait: u32,
    /// `movement_state`. Plausible: 0 at `init`, 10 / 25 in mining workers.
    pub movement_state: u32,
    /// `build_queue`, five u16. Verified: 228 (none) in every slot.
    pub build_queue: u32,
    /// `energy`, u16, 1/256 points. Verified: 12800 (50, a quarter of the 200 maximum) at `init`.
    pub energy: u32,
    /// `current_build_slot`. Unverified (all zero).
    pub current_build_slot: u32,
    /// `secondary_order`. Verified: 23 (Nothing) everywhere but hallucinated units' 149
    /// (Hallucination).
    pub secondary_order: u32,
    /// `build_hp_gain`, `build_shield_gain`, u16. Verified: OpenBW's construction rates, set even
    /// for units placed complete: `(hp - hp / 10 + build_time - 1) / build_time` truncated to u16
    /// (SCV 47, CC 192, minerals 36864), and 96 shields on the Nexus, 0 on everything else.
    pub build_gain: u32,
    /// `remaining_build_time`, u16. Unverified (every unit is complete).
    pub remaining_build_time: u32,
    /// `unit_specific`: the building or worker union (16 bytes).
    pub specific: u32,
    /// `unit_specific2`: the worker or resource union (12 bytes).
    pub specific2: u32,
    /// `flags`, u32 status flags. Verified: 0x1 (completed) on every unit; 0x4000_0000
    /// (hallucination) exactly on the units with the Hallucination secondary order.
    pub flags: u32,
    /// `wireframe_seed`. Verified: random-looking, differs between units, same in both runs.
    pub wireframe_seed: u32,
    /// `secondary_order_state`. Unverified (all zero).
    pub secondary_order_state: u32,
    /// `move_target_update_timer`. Unverified (all zero).
    pub move_target_update_timer: u32,
    /// `secondary_order_target`: point then unit pointer. Unverified (all zero).
    pub secondary_order_target: u32,
    /// `death_timer` (OpenBW `remove_timer`), u16. Verified: 1350 (the hallucination lifetime)
    /// exactly on hallucinated units.
    pub death_timer: u32,
    /// The path pointer (64-bit +0x188). Verified: the only offset of any unit record that ever
    /// holds a pointer into `path_array` (`tests/real_paths.rs`), and the larvae's paths after
    /// anthem's second early step equal the core's byte for byte (`tests/early_steps.rs`).
    pub unit_path: u32,
    /// The terrain clearance rect, four i16 (64-bit +0x194). Verified as `unit_path`.
    pub unit_clearance: u32,
    /// `position_search_indices`, four u32. Verified: indices of the unit's left, right, top and
    /// bottom entries in the position search arrays, whose entries are `(slot + 1, coordinate)`;
    /// all `u32::MAX` for a unit in training. brooddump's range names for those arrays are swapped:
    /// `unit_position_search_y` holds the x entries.
    pub position_search: u32,
    /// `repulse_misc`, `repulse_direction`. Plausible: non-zero only on air units.
    pub repulse_misc: u32,
    /// `repulse_chunk_x`, `repulse_chunk_y`. Verified: `position / 48` on air units.
    pub repulse_chunk: u32,

    // --- Unit, the rest of the record ------------------------------------------------------------

    // Evidence is from the late captures (Pole Star TvP to frame 14500, Anthem ZvP and Fighting
    // Spirit 2v2 to 9040 and 8030) on top of the early ones; `snapshot/validate.rs` re-checks
    // every cross-field claim made here. Every byte of the 0x150 record is accounted for here and
    // in `view.rs`; the map is `unit_bytes`.
    /// `unused52`, u16 between `order_fow_unit` and `order_timer`. Zero in every unit of every
    /// dump.
    pub unit_unused52: u32,
    /// `unused66`, u16 after `unit_id`. Zero in every unit of every dump.
    pub unit_unused66: u32,
    /// `order_queue_end`, order pointer. Verified: the last order of the queue walk (`view.rs`).
    pub order_queue_end: u32,
    /// `previous_attacker`, unit pointer. Verified: set only on units that took damage, always a
    /// unit of another player (fs2v2 8030: scourge attacked by a corsair).
    pub previous_attacker: u32,
    /// `related` (core `connected`), unit pointer. Verified: an addon's is the building whose
    /// `addon` is the addon (Comsat, Machine Shop); a larva's, and every zerg unit's or building's
    /// that came from one, a hatchery or lair; a loaded marine's, its bunker; a Terran building's,
    /// the SCV that built it.
    pub related: u32,
    /// `highlight_order_count`. Verified: the number of queued orders whose `orders.dat` highlight
    /// is not 0xffff.
    pub highlight_order_count: u32,
    /// `unk86`. Zero in every dump; no known writer.
    pub unit_unk86: u32,
    /// `attack_notify_timer`. Unverified: zero in every dump, also on units with a previous
    /// attacker, so it probably only runs for the local player's units (the under-attack alert).
    pub attack_notify_timer: u32,
    /// `minimap_draw_counter`, `minimap_draw_color`. Local (minimap drawing); zero everywhere.
    pub minimap_draw: u32,
    /// `unused8c`, u16. Zero in every dump.
    pub unit_unused8c: u32,
    /// `rank`. Unverified: zero everywhere (melee units do not gain rank).
    pub rank: u32,
    /// `kills`. Plausible: 0 to 4 on zerglings, sieged tanks, cannons and corsairs that fought.
    pub kills: u32,
    /// `last_attacking_player`. Verified: 8 (none) on units never hit, else another player.
    pub last_attacking_player: u32,
    /// `ai_spell_flags`. Unverified: zero everywhere (no computer players).
    pub ai_spell_flags: u32,
    /// `order_flags` (core: bit 0 lets a queued order interrupt). Plausible: 0 or 2.
    pub order_flags: u32,
    /// `buttons`, u16: the button set. Verified: the unit's own type id when complete; 231 (cancel)
    /// on units in training and Protoss or Terran buildings under construction, 232..=234 on
    /// buildings under construction or morphing, 228 on geysers, 244 on critters.
    pub buttons: u32,
    /// `invisibility_effects`. Plausible: 1 exactly on burrowed spider mines.
    pub invisibility_effects: u32,
    /// `building_overlay_state`. Plausible: non-zero only on buildings (2, 3, 4 or 6).
    pub building_overlay_state: u32,
    /// `previous_hp`, u16 whole hit points. Verified (every unit of every dump): 1 when
    /// `previous_unit_id` is 0, else at most the previous type's hit points: what the unit had when
    /// it morphed or transformed (a zergling's is its egg's 200, a hatchery's its drone's 40, a
    /// lair's its hatchery's 1250 or what it had left, an extractor's the geyser's 100000 truncated
    /// to 34464, a tank's its other mode's 150).
    pub previous_hp: u32,
    /// `loaded_units`, eight u16 unit tags `(slot + 1) | use_counter << 13`. Verified: a bunker's
    /// three entries name the three marines inside it (flag 0x20 set), with matching use counters.
    pub loaded_units: u32,
    /// `carried_powerup_flags` (core `cargo_flags`). Verified: 1 (gas) or 2 (minerals) on workers
    /// only.
    pub carried_powerup_flags: u32,
    /// `detection_status`, u32, bit per player. Verified: `u32::MAX` on every unit except burrowed
    /// spider mines, which have their owner's bit only.
    pub detection_status: u32,
    /// `prev_invisible` / `next_invisible`, unit pointers. Verified: the walk from
    /// `first_invisible_unit` along `next` is exactly the burrowed mines, and `prev` mirrors it.
    pub invisible_links: u32,
    /// The rally union: a point then a unit pointer on producing buildings (verified: the unit is a
    /// mineral field or a unit; the point a map position), or a pylon's `prev`/`next` on the pylon
    /// list (verified: the walk from `first_pylon` is exactly the pylons, `prev` mirrors it).
    pub rally_pylon: u32,
    /// `path_frame`: the movement collision counter (`movement.md`). Plausible: non-zero only on
    /// moving ground units.
    pub path_frame: u32,
    /// `pathing_flags`. Plausible: 1 on ground units (3 on a handful), 0 on air units.
    pub pathing_flags: u32,
    /// `unk106`. Zero in every dump.
    pub unit_unk106: u32,
    /// `is_being_healed`. Unverified: zero everywhere (no medics fought).
    pub is_being_healed: u32,
    /// `defensive_matrix_dmg`, u16, then the timers: matrix 0x114, stim 0x115, ensnare 0x116,
    /// lockdown 0x117, irradiate 0x118, stasis 0x119, plague 0x11a, storm 0x11b. Unverified: no
    /// spell was cast in any capture, so all are zero.
    pub status_matrix_hp: u32,
    pub status_timers: u32,
    /// `irradiated_by`, unit pointer, and `irradiate_player` (0x120). Unverified (null / zero).
    pub irradiated_by: u32,
    pub irradiate_player: u32,
    /// `parasited_by_players`, bit per player. Unverified (zero).
    pub parasited_by: u32,
    /// `master_spell_timer`: the 8-frame status cycle (`unit-timers.md`). Verified: 0..=7 on every
    /// unit, spread across units.
    pub master_spell_timer: u32,
    /// `is_blind`, `maelstrom_timer`, `_unk125`, `acid_spore_count`. The count verified by
    /// `acid-f19400` (1 to 3).
    pub is_blind: u32,
    pub maelstrom_timer: u32,
    pub unit_unk125: u32,
    pub acid_spore_count: u32,
    /// `acid_spore_timers`, nine bytes. Verified by `acid-f19400` (150 counting down).
    pub acid_spore_timers: u32,
    /// `bullet_spread_seed`, u16. Unverified: zero everywhere.
    pub unit_bullet_spread_seed: u32,
    /// `scr_carried_unit_high_bits`, u16. Unverified: zero everywhere.
    pub carried_unit_high_bits: u32,
    /// `ai`, pointer to the unit's AI record, decoded as the AI pool and slot it names. Unverified:
    /// null everywhere (no computer players).
    pub unit_ai: u32,
    /// `air_strength`, `ground_strength`, u16. Plausible: one pair per type (goliath 245/191, SCV
    /// 0/23, cannon 308/308, turret 372/0, buildings and resources 1/1), zero on eggs and larvae.
    pub strength: u32,
    /// Where each byte range of the unit record is decoded: `(start, end, field)`, in order and
    /// gap-free over the whole record (checked by a unit test).
    pub unit_bytes: &'static [(u32, u32, &'static str)],

    // --- The `unit_specific` and `unit_specific2` unions -----------------------------------------
    /// Worker union, from `specific`: `powerup` pointer. Unverified (all null).
    pub worker_powerup: u32,
    /// `harvest_target_pos`. Verified: the mineral's position.
    pub worker_target_pos: u32,
    /// `current_harvest_target`, unit pointer. Verified: the mineral.
    pub worker_current_target: u32,
    /// `repair_resource_loss_timer`, u16. Unverified (all zero).
    pub worker_repair_timer: u32,
    /// `is_harvesting`. Plausible: 1 on SCVs in order 87 (mining), 0 on the others.
    pub worker_is_harvesting: u32,
    /// `carried_resource_count`. Unverified (no worker carries anything by frame 104).
    pub worker_carried: u32,
    /// From `specific2`: `harvest_target` unit pointer. Verified: the mineral while harvesting.
    pub worker_harvest_target: u32,
    /// `previous_awaiting` / `next_awaiting` unit pointers. Unverified (all null).
    pub worker_awaiting: u32,

    /// Resource union, from `specific2`: `amount`, u16. Verified: 1500 per base mineral field,
    /// 16 to 571 on Pole Star's mineral blocks, 5000 or 3000 per geyser.
    pub resource_amount: u32,
    /// `iscript_anim`. Verified: follows the amount exactly as OpenBW's `set_unit_resources`
    /// (13 below 250, 14 below 500, 15 below 750, else 20) on every mineral field; 0 on geysers.
    pub resource_anim: u32,
    /// `has_awaiting_workers`, then `first_awaiting_worker` pointer. Unverified (all zero).
    pub resource_awaiting: u32,
    /// `first_awaiting_worker` unit pointer. Unverified (all null).
    pub resource_first_awaiting: u32,
    /// `resource_area`. Plausible: small numbers (1 to 18).
    pub resource_area: u32,
    /// Resource view: `ai_used_resource`. Unverified: zero everywhere (no computer players).
    pub resource_ai_used: u32,

    /// Building union, from `specific`: `addon` pointer. Unverified (all null).
    pub building_addon: u32,
    /// `build_addon_unit_id`, u16. Unverified (all zero).
    pub building_addon_type: u32,
    /// `research_time_remaining`, u16. Unverified (all zero).
    pub building_research_time: u32,
    /// `tech`. Verified: 44 (none) on every building.
    pub building_tech: u32,
    /// `upgrade`. Verified: 61 (none) on every building.
    pub building_upgrade: u32,
    /// `larva_timer`. Unverified (all zero).
    pub building_larva_timer: u32,
    /// Building view: `is_landing`, between `larva_timer` and `creep_spread_cooldown`. Unverified:
    /// zero everywhere (no building landed during a dump).
    pub building_is_landing: u32,
    /// `creep_spread_cooldown`. Unverified (all zero).
    pub building_creep_timer: u32,
    /// `next_upgrade_level`. Unverified (all zero).
    pub building_upgrade_level: u32,

    /// Carrier and reaver view of `specific`: `first_inside_child`, `first_outside_child` unit
    /// pointers, then `in_hangar_count`, `out_hangar_count`. Verified: the engine's hangar lists
    /// and counts match these on pvt-long, pvp-long and the mix captures.
    pub hangar_inside: u32,
    pub hangar_outside: u32,
    pub hangar_counts: u32,
    /// Interceptor and scarab view: `parent`, `next`, `prev` unit pointers, `is_outside_hangar`.
    /// Verified with the parent's view.
    pub child_parent: u32,
    pub child_next: u32,
    pub child_prev: u32,
    pub child_outside: u32,
    /// Vulture view: `mines`, spider mines left. Plausible: 0 to 3 on vultures, mostly 3; the mines
    /// laid in the same games exist as units.
    pub vulture_mines: u32,
    /// Nydus canal view: `linked` exit, unit pointer. Unverified: no nydus in any capture.
    pub nydus_linked: u32,
    /// Powerup view: `orig_pos`, then the carrying `worker`. Unverified: no powerup in any capture.
    pub powerup_orig_pos: u32,
    pub powerup_worker: u32,
    /// Nuclear silo view: `nuke` unit pointer, `has_nuke` u32. Verified: a silo training, readying
    /// and launching its missile (`tvb6-nuke`).
    pub silo_nuke: u32,
    pub silo_has_nuke: u32,
    /// Ghost view: the nuke target dot, a lone sprite pointer, while the Ghost tracks a missile.
    /// Verified: imports mid-track step like the game (`tvb6-nuke` 28531 to 28540).
    pub ghost_nuke_dot: u32,
    /// Pylon view: the aura sprite pointer. Verified: a sprite of id 0x141 at the pylon's position.
    pub pylon_aura: u32,
    /// Hatchery, lair and hive view: the larva side weights, four i16 left, top, right, bottom
    /// (core `larva_weights`, 64-bit +0x128). Plausible: 0 to 124 on the zerg main buildings, zero
    /// when no larva is around.
    pub larva_weights: u32,

    // --- Sprite (ShieldBattery `scr::Sprite`, 0x28 bytes; `bw_dat` asserts the size) -------------
    pub sprite_size: u32,
    /// `prev` / `next` on the sprite's horizontal line. Verified: the lines hold every sprite not
    /// on the free list exactly once.
    pub sprite_prev: u32,
    pub sprite_next: u32,
    /// `sprite_id`, u16. Verified: equals `flingy.dat` sprite of the owning unit.
    pub sprite_id: u32,
    /// `player`. Verified: equals the owning unit's player.
    pub sprite_player: u32,
    /// `selection_index`. Unverified (all zero).
    pub sprite_selection: u32,
    /// `visibility_mask`. Plausible: the owner's bit at `init`, 0xff for neutral lone sprites.
    pub sprite_visibility: u32,
    /// `elevation_level`. Verified: equals `units.dat` elevation of the owning unit, except the map
    /// doodad units 205/206 on Pole Star, which have 1 where units.dat says 4.
    pub sprite_elevation: u32,
    /// `flags`. Plausible: 0x20 (hidden) on the cursor marker sprite, 0 elsewhere at `init`.
    pub sprite_flags: u32,
    /// `selection_flash_timer`. Local (UI); zero everywhere.
    pub sprite_flash_timer: u32,
    /// `index`, u16. Verified: the sprite's own slot.
    pub sprite_index: u32,
    /// `width`, `height`. Plausible (72x72 SCV, 96x96 egg); rendering bounds, not gameplay.
    pub sprite_size_wh: u32,
    /// The two obfuscated position words (see `position.rs`). Their stored values are local (they
    /// differ between runA and runB); the decoded position is not.
    pub sprite_position_words: u32,
    /// `main_image`, `first_image`, `last_image`. Verified: `main` is in the list, `last` ends it.
    pub sprite_main_image: u32,
    pub sprite_first_image: u32,
    pub sprite_last_image: u32,

    // --- Image (`bw_dat` `Image`, 0x40 bytes) ----------------------------------------------------
    pub image_size: u32,
    /// `prev` / `next` on the sprite's image list. Verified.
    pub image_prev: u32,
    pub image_next: u32,
    /// `image_id`, u16. Verified: a unit sprite's main image is `sprites.dat` image.
    pub image_id: u32,
    /// `drawfunc`. Verified: 10 (shadow) on shadow images, 0 on the bodies.
    pub image_drawfunc: u32,
    /// `direction`. Verified: `frame = frameset + direction`, mirrored past 16 with flag 0x2.
    pub image_direction: u32,
    /// `flags`, u16. Plausible: 0x2 set on mirrored frames (an SCV facing 248 draws direction 1
    /// mirrored). Bit 0x1 is the redraw flag (OpenBW `flag_redraw`): rendering clears it, so it
    /// differs between runs of the same replay and the snapshot masks it out
    /// ([`IMAGE_FLAGS_RENDER`]).
    pub image_flags: u32,
    /// `x_offset`, `y_offset`, i8. Verified: the SCV shadow's (0, 7) is its iscript
    /// `imgul 248 0 7`.
    pub image_offset: u32,
    /// `iscript.header` (byte offset of the script's header in iscript.bin), u16. Verified: one
    /// value per `images.dat` iscript id.
    pub image_iscript_header: u32,
    /// `iscript.pos`, u16. Plausible: offsets into iscript.bin.
    pub image_iscript_pos: u32,
    /// `iscript.return_pos`, u16. Unverified (all zero).
    pub image_iscript_return: u32,
    /// `iscript.animation`. Verified: 0 (Init) at `init`, 11 (Walking) on moving probes, 15
    /// (AlmostBuilt, which OpenBW's `order_MiningMinerals` runs) on mining SCVs.
    pub image_iscript_anim: u32,
    /// `iscript.wait`. Plausible: non-zero waits on idle scripts.
    pub image_iscript_wait: u32,
    /// `frameset`, `frame`, u16. Verified (see `image_direction`).
    pub image_frameset: u32,
    pub image_frame: u32,
    /// `map_position`, `screen_position` (two i16 each), `grp_bounds` (four i16). Local: they
    /// differ between runA and runB at the same frame.
    pub image_map_position: u32,
    pub image_screen_position: u32,
    pub image_grp_bounds: u32,
    /// `grp` pointer: a heap address, so only its presence is decoded (null once freed,
    /// `sprites.md` 2.1). Verified: set on every live image.
    pub image_grp: u32,
    /// `drawfunc_param`, u32. Verified: a warp flash (draw function 0x11) holds
    /// `level | timer << 8` with level 0x34..=0x37 and timer 0..=1 in the windows captures; a remap
    /// image (draw function 9) holds a heap pointer that differs between runA and runB; zero
    /// elsewhere.
    pub image_drawfunc_param: u32,
    /// `draw`, `step_frame` (u32 each). Unverified: zero on every image of every capture.
    pub image_draw: u32,
    pub image_step_frame: u32,
    /// `parent` sprite pointer. Verified: the sprite whose list holds the image.
    pub image_parent: u32,

    // --- Order (`bw_dat` `Order`, 0x14 bytes) ----------------------------------------------------
    pub order_size: u32,
    /// `prev` / `next` in the unit's queue. Verified: the queue walk ends at the unit's queue end.
    pub order_prev: u32,
    pub order_next: u32,
    /// `order_id`. Verified: 88 (Harvest) and 151 (Reset Collision) queued behind harvest orders.
    pub order_id: u32,
    /// `unit_id` (fog target type), u16. Verified: 228 (none).
    pub order_unit_type: u32,
    /// `target`: point then unit pointer. Verified: queued attack-moves of a group hold the group's
    /// shared destination, and a probe's queued harvest names a mineral field at exactly that
    /// field's position.
    pub order_target_pos: u32,

    // --- Bullet (`bw_dat` `Bullet`, 0x70 bytes; Flingy part as above) ----------------------------
    pub bullet_size: u32,
    /// `player`. Verified: the shooter's player.
    pub bullet_player: u32,
    /// `state`. Plausible: 5 on harvest sparks.
    pub bullet_state: u32,
    /// `order_state`, `order_signal`, `order_fow_unit` (u16), `unused52` (u16), `order_timer` and
    /// the three cooldowns: the unit-shaped head of a bullet. Unverified: 0, 0, 228, 0, 0 and zeros
    /// in every bullet of every capture.
    pub bullet_order_state: u32,
    pub bullet_order_signal: u32,
    pub bullet_order_fow_unit: u32,
    pub bullet_unused52: u32,
    pub bullet_order_timer: u32,
    pub bullet_cooldowns: u32,
    /// `target`: point then unit pointer. Verified: the mined mineral.
    pub bullet_target: u32,
    /// `weapon_id`. Verified: 14 (Fusion Cutter, harvest) from mining SCVs.
    pub bullet_weapon: u32,
    /// `death_timer`. Unverified (255 on both bullets seen).
    pub bullet_death_timer: u32,
    /// `flags`. Unverified (all zero).
    pub bullet_flags: u32,
    /// `bounces_remaining`. Unverified (all zero).
    pub bullet_bounces: u32,
    /// `parent` unit pointer. Verified: the mining SCV.
    pub bullet_parent: u32,
    /// `previous_bounce_target` unit pointer. Unverified (all null).
    pub bullet_prev_bounce: u32,
    /// `spread_seed`. Unverified (all zero).
    pub bullet_spread_seed: u32,
    /// The three bytes after `spread_seed`: padding, zero everywhere.
    pub bullet_padding: u32,

    // --- Lone and fog sprites (`bw_dat` `LoneSprite`, 0x10 bytes) --------------------------------
    pub lone_size: u32,
    pub lone_prev: u32,
    pub lone_next: u32,
    /// `hitpoints` in `bw_dat`; OpenBW calls it `value` (a fog sprite's unit type). Plausible: 1 on
    /// every lone sprite; no fog sprites in the dumps.
    pub lone_value: u32,
    /// `sprite` pointer. Verified: a live sprite.
    pub lone_sprite: u32,

    // --- Receding creep (`creep.md` 2.2, 64-bit records shrunk to 32-bit pointers) ---------------
    /// `dcreep_state_pool`: 1024 entries of 0x14 bytes. Verified: the range is 0x5000 bytes, and at
    /// game start the free list head is entry 1023 (`creep.md` 2.2's initial state).
    pub dcreep_size: u32,
    /// Entry fields: list `next` 0x0, list `prev` 0x4, bucket `next` 0x8, bucket `prev` 0xc, tile x
    /// 0x10, tile y 0x11, neighbor count 0x12 (9 when free). Verified for the free list only: in
    /// every dump it runs 1023, 1022, ..., 0 through `next`, `prev` points the other way, and every
    /// entry's count is 9. Tile x and y are unverified: no capture has receding creep (every dump's
    /// nine lists are empty); `validate.rs` checks list sizes, counts and tile flags once one does.
    pub dcreep_list_next: u32,
    pub dcreep_list_prev: u32,
    pub dcreep_bucket_next: u32,
    pub dcreep_tile: u32,
    pub dcreep_neighbors: u32,

    // --- Triggers --------------------------------------------------------------------------------
    /// `player_trigger_lists`: 8 list heads of 12 bytes, `{first, last, count}`, circular through
    /// the head itself (an empty list's first and last are the head's own address). Verified: Pole
    /// Star's two players with triggers have two nodes each, linked `next` at node +0 and `prev`
    /// at +4.
    pub trigger_list_head: u32,
    /// The list head's `count`, after `first` and `last`.
    pub trigger_list_count: u32,
    /// A node: `next`, `prev`, then the 0x960-byte trigger.
    pub trigger_node_size: u32,
    /// Trigger: 16 conditions of 20 bytes, 64 actions of 32, execution flags (u32), 27 player bytes
    /// and the current action index. Verified for conditions on the melee pair (`death.md` 1.9):
    /// "Opponents, at most 0" (condition 14, comparison 1, player 13) and "Command, at most 0, unit
    /// 231" (condition 2), and their actions Victory (1) and Defeat (2); the player bytes have only
    /// index 17 (All Players) set. Execution flags and the current action are 0 in every dump, so
    /// their offsets are unverified.
    pub trigger_conditions: u32,
    pub trigger_actions: u32,
    pub trigger_flags: u32,
    pub trigger_players: u32,

    // --- The computer AI and the region graph ------------------------------------------------------
    pub ai: AiLayout,
    pub pathing: PathingLayout,
}

impl Layout {
    /// The layout of a dump taken from an `arch` process.
    pub const fn of(arch: Arch) -> &'static Self {
        match arch {
            Arch::X86 => &X86,
            Arch::X64 => &X64,
        }
    }
}
