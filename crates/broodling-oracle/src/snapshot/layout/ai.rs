//! The computer AI's records (`bw_dat` `structs.rs`, which asserts every size at both widths):
//! the script pool, the per-player data, the regions, towns and the four unit AI pools.
//!
//! Each pool record starts with its `next` and `prev` links, so its `next` is at offset 0. Each
//! list head (`player_ai_towns`, `first_guard_ai`, a town's worker and building lists, a region's
//! military) is `bw_dat` `AiListHead`: the pool's `full_array`, then the `first` record, a word
//! each. A record's size is also checked against its storage range in every dump.
//!
//! The 32-bit values in [`super::X86`] equal `bw_dat`'s `offset_of!` on i686, and are the ones
//! every enrolled computer-AI capture (`computer-ai.md`) is decoded and compared with.

/// Offsets into the AI records, and their sizes (`*_size`).
#[derive(Clone, Debug)]
pub struct AiLayout {
    pub script_size: u32,
    pub town_size: u32,
    pub worker_size: u32,
    pub building_size: u32,
    pub military_size: u32,
    pub guard_size: u32,
    /// `PlayerAiData`, one per player in `player_ai`.
    pub player_size: u32,
    /// `AiRegion`, the elements of each player's region array.
    pub region_size: u32,

    // --- Script (`AiScript`) ---------------------------------------------------------------------
    /// `pos`, `wait`, `player` (u32 each).
    pub script_pos: u32,
    pub script_wait: u32,
    pub script_player: u32,
    /// `area` (four i32) and `center` (two i32).
    pub script_area: u32,
    pub script_center: u32,
    /// `town` pointer.
    pub script_town: u32,
    /// `flags` (u32).
    pub script_flags: u32,

    // --- Player (`PlayerAiData`) -----------------------------------------------------------------
    /// `requests`: 63 spending requests of `request_size`, each `priority`, `type`, `id` (u16)
    /// and the context pointer at `request_context`.
    pub player_requests: u32,
    pub request_size: u32,
    pub request_context: u32,
    /// `request_count`, the first of 32 bytes the same at both widths: the counters, flags,
    /// timers and cooldowns up to `difficulty` at +0x1f.
    pub player_request_count: u32,
    /// `attack_force`: 63 u16 and the terminator.
    pub player_attack_force: u32,
    /// `defense_units`: 8 lists of 20 u16.
    pub player_defense_units: u32,
    /// `build_limits`: 228 bytes.
    pub player_build_limits: u32,
    /// `free_medic` pointer, then `gencmd_area` (four i32).
    pub player_free_medic: u32,
    pub player_gencmd_area: u32,

    // --- Region (`AiRegion`); the 28 bytes from `id` to `enemy_ground_strength` lead it -------
    /// `air_target`, `ground_target`, `slowest_military`, `detector` unit pointers.
    pub region_air_target: u32,
    pub region_ground_target: u32,
    pub region_slowest_military: u32,
    pub region_detector: u32,
    /// The `military` list head's `first`.
    pub region_military: u32,

    // --- Town (`AiTown`) ---------------------------------------------------------------------------
    /// The `workers` and `buildings` list heads' `first`.
    pub town_workers: u32,
    pub town_buildings: u32,
    /// `player`, the first of 8 bytes: `inited`, worker count and limit, `resource_area`,
    /// `resource_units_not_set`, `in_battle`, `unk1f`.
    pub town_player: u32,
    /// `position` (a point).
    pub town_position: u32,
    /// `main_building`, `building_scv`, `mineral` and three `gas_buildings` unit pointers.
    pub town_main_building: u32,
    pub town_building_scv: u32,
    pub town_mineral: u32,
    pub town_gas: u32,
    /// `town_units`: 100 requests of 4 bytes.
    pub town_requests: u32,

    // --- Worker (`WorkerAi`) -----------------------------------------------------------------------
    /// `ai_type`, then `target_resource`, `reassign_count`, `wait_timer`.
    pub worker_ai_type: u32,
    /// `last_update_second` (u32).
    pub worker_last_update: u32,
    /// `parent` unit and `town` pointers.
    pub worker_parent: u32,
    pub worker_town: u32,

    // --- Building (`BuildingAi`) -------------------------------------------------------------------
    /// `ai_type`, then the five `train_queue_types`.
    pub building_ai_type: u32,
    /// `parent` unit and `town` pointers.
    pub building_parent: u32,
    pub building_town: u32,
    /// `train_queue_values`: five context pointers.
    pub building_queue: u32,

    // --- Military (`MilitaryAi`) -------------------------------------------------------------------
    /// `ai_type`, `unk9`.
    pub military_ai_type: u32,
    /// `unka` (u16).
    pub military_unka: u32,
    /// `parent` unit and `region` pointers.
    pub military_parent: u32,
    pub military_region: u32,

    // --- Guard (`GuardAi`) -------------------------------------------------------------------------
    /// `ai_type`, `times_died`.
    pub guard_ai_type: u32,
    /// `parent` unit pointer.
    pub guard_parent: u32,
    /// `unit_id` (u16), `home` and `other_home` (points), `previous_update` (u32).
    pub guard_unit_id: u32,
    pub guard_home: u32,
    pub guard_other_home: u32,
    pub guard_previous_update: u32,
}
