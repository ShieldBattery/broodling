//! How far the real 64-bit captures pin each [`X64`] offset: a tool, not a check. Each field is
//! moved by one byte either way, every 64-bit dump that has a 32-bit twin is decoded again, and
//! the field is graded by whether any decoded snapshot changes (or fails to decode). A field whose
//! move changes nothing is zero or constant there, so these captures cannot tell its offset from
//! another. Built with the `captures` feature only, and runs only when `LAYOUT_GRADES=1` is set
//! (otherwise it says so in a notice); prints one line per field, and fails when it finds no
//! dump to grade.
//!
//! [`X64`]: broodling_oracle::snapshot::layout::X64

use broodling_oracle::snapshot::layout::{Layout, X64};
use broodling_oracle::{Dump, Snapshot};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

type Mutation = fn(&mut Layout, i32);

/// A field by its path, and moving it by `delta` bytes.
macro_rules! fields {
    ($($($f:ident).+),* $(,)?) => {
        &[$((
            stringify!($($f).+),
            (|l, d| l.$($f).+ = l.$($f).+.wrapping_add_signed(d)) as Mutation,
        )),*]
    };
}

/// Every offset and size (not `unit_bytes` or `finder_ranges`).
const FIELDS: &[(&str, Mutation)] = fields![
    word,
    target_unit,
    flingy_prev,
    flingy_next,
    flingy_sprite,
    hp,
    move_target,
    move_target_unit,
    next_waypoint,
    final_waypoint,
    flingy_flags,
    facing,
    turn_rate,
    movement_direction,
    flingy_id,
    flingy_unk26,
    movement_type,
    position,
    exact_position,
    top_speed,
    current_speed,
    next_speed,
    velocity,
    acceleration,
    new_direction,
    target_direction,
    unit_size,
    unit_player,
    unit_id,
    unit_prev_player,
    unit_next_player,
    unit_subunit,
    unit_use_counter,
    order,
    order_state,
    order_signal,
    order_fow_unit,
    order_timer,
    cooldowns,
    order_target,
    shields,
    order_queue_begin,
    order_wait,
    previous_unit_id,
    secondary_order_wait,
    movement_state,
    build_queue,
    energy,
    current_build_slot,
    secondary_order,
    build_gain,
    remaining_build_time,
    specific,
    specific2,
    flags,
    wireframe_seed,
    secondary_order_state,
    move_target_update_timer,
    secondary_order_target,
    death_timer,
    unit_path,
    unit_clearance,
    position_search,
    repulse_misc,
    repulse_chunk,
    unit_unused52,
    unit_unused66,
    order_queue_end,
    previous_attacker,
    related,
    highlight_order_count,
    unit_unk86,
    attack_notify_timer,
    minimap_draw,
    unit_unused8c,
    rank,
    kills,
    last_attacking_player,
    ai_spell_flags,
    order_flags,
    buttons,
    invisibility_effects,
    building_overlay_state,
    previous_hp,
    loaded_units,
    carried_powerup_flags,
    detection_status,
    invisible_links,
    rally_pylon,
    path_frame,
    pathing_flags,
    unit_unk106,
    is_being_healed,
    status_matrix_hp,
    status_timers,
    irradiated_by,
    irradiate_player,
    parasited_by,
    master_spell_timer,
    is_blind,
    maelstrom_timer,
    unit_unk125,
    acid_spore_count,
    acid_spore_timers,
    unit_bullet_spread_seed,
    carried_unit_high_bits,
    unit_ai,
    strength,
    worker_powerup,
    worker_target_pos,
    worker_current_target,
    worker_repair_timer,
    worker_is_harvesting,
    worker_carried,
    worker_harvest_target,
    worker_awaiting,
    resource_amount,
    resource_anim,
    resource_awaiting,
    resource_first_awaiting,
    resource_area,
    resource_ai_used,
    building_addon,
    building_addon_type,
    building_research_time,
    building_tech,
    building_upgrade,
    building_larva_timer,
    building_is_landing,
    building_creep_timer,
    building_upgrade_level,
    hangar_inside,
    hangar_outside,
    hangar_counts,
    child_parent,
    child_next,
    child_prev,
    child_outside,
    vulture_mines,
    nydus_linked,
    powerup_orig_pos,
    powerup_worker,
    silo_nuke,
    silo_has_nuke,
    ghost_nuke_dot,
    pylon_aura,
    larva_weights,
    sprite_size,
    sprite_prev,
    sprite_next,
    sprite_id,
    sprite_player,
    sprite_selection,
    sprite_visibility,
    sprite_elevation,
    sprite_flags,
    sprite_flash_timer,
    sprite_index,
    sprite_size_wh,
    sprite_position_words,
    sprite_main_image,
    sprite_first_image,
    sprite_last_image,
    image_size,
    image_prev,
    image_next,
    image_id,
    image_drawfunc,
    image_direction,
    image_flags,
    image_offset,
    image_iscript_header,
    image_iscript_pos,
    image_iscript_return,
    image_iscript_anim,
    image_iscript_wait,
    image_frameset,
    image_frame,
    image_map_position,
    image_screen_position,
    image_grp_bounds,
    image_grp,
    image_drawfunc_param,
    image_draw,
    image_step_frame,
    image_parent,
    order_size,
    order_prev,
    order_next,
    order_id,
    order_unit_type,
    order_target_pos,
    bullet_size,
    bullet_player,
    bullet_state,
    bullet_order_state,
    bullet_order_signal,
    bullet_order_fow_unit,
    bullet_unused52,
    bullet_order_timer,
    bullet_cooldowns,
    bullet_target,
    bullet_weapon,
    bullet_death_timer,
    bullet_flags,
    bullet_bounces,
    bullet_parent,
    bullet_prev_bounce,
    bullet_spread_seed,
    bullet_padding,
    lone_size,
    lone_prev,
    lone_next,
    lone_value,
    lone_sprite,
    dcreep_size,
    dcreep_list_next,
    dcreep_list_prev,
    dcreep_bucket_next,
    dcreep_tile,
    dcreep_neighbors,
    trigger_list_head,
    trigger_list_count,
    trigger_node_size,
    trigger_conditions,
    trigger_actions,
    trigger_flags,
    trigger_players,
    ai.script_size,
    ai.town_size,
    ai.worker_size,
    ai.building_size,
    ai.military_size,
    ai.guard_size,
    ai.player_size,
    ai.region_size,
    ai.script_pos,
    ai.script_wait,
    ai.script_player,
    ai.script_area,
    ai.script_center,
    ai.script_town,
    ai.script_flags,
    ai.player_requests,
    ai.request_size,
    ai.request_context,
    ai.player_request_count,
    ai.player_attack_force,
    ai.player_defense_units,
    ai.player_build_limits,
    ai.player_free_medic,
    ai.player_gencmd_area,
    ai.region_air_target,
    ai.region_ground_target,
    ai.region_slowest_military,
    ai.region_detector,
    ai.region_military,
    ai.town_workers,
    ai.town_buildings,
    ai.town_player,
    ai.town_position,
    ai.town_main_building,
    ai.town_building_scv,
    ai.town_mineral,
    ai.town_gas,
    ai.town_requests,
    ai.worker_ai_type,
    ai.worker_last_update,
    ai.worker_parent,
    ai.worker_town,
    ai.building_ai_type,
    ai.building_parent,
    ai.building_town,
    ai.building_queue,
    ai.military_ai_type,
    ai.military_unka,
    ai.military_parent,
    ai.military_region,
    ai.guard_ai_type,
    ai.guard_parent,
    ai.guard_unit_id,
    ai.guard_home,
    ai.guard_other_home,
    ai.guard_previous_update,
    pathing.size,
    pathing.split_end,
    pathing.tiles,
    pathing.splits,
    pathing.regions,
    pathing.region_size,
    pathing.region_neighbors,
    pathing.region_center,
    pathing.region_area,
    pathing.region_priority,
    pathing.dynamic_counts,
];

/// The 64-bit state dumps that have a 32-bit twin: those under `assets/oracle/x64`, or under
/// `BROODLING_X64_CAPTURES` when set. `LAYOUT_GRADES_PER_CAPTURE` keeps that many per capture,
/// evenly spaced, to bound a run over many captures.
fn dumps() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/oracle");
    let wide =
        std::env::var_os("BROODLING_X64_CAPTURES").map_or_else(|| root.join("x64"), PathBuf::from);
    let per: usize = std::env::var("LAYOUT_GRADES_PER_CAPTURE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(usize::MAX);
    let mut out = Vec::new();
    for e in std::fs::read_dir(&wide).into_iter().flatten().flatten() {
        let name = e.file_name();
        let twin = root.join(&name).join("dumps");
        let mut stems: Vec<PathBuf> = std::fs::read_dir(e.path().join("dumps"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|f| {
                let n = f.file_name().to_string_lossy().into_owned();
                let stem = n.strip_suffix(".csv").filter(|s| s.starts_with("state-"))?;
                twin.join(&n)
                    .exists()
                    .then(|| e.path().join("dumps").join(stem))
            })
            .collect();
        stems.sort();
        let step = stems.len().div_ceil(per.max(1)).max(1);
        out.extend(stems.into_iter().step_by(step));
    }
    out.sort();
    assert!(
        !out.is_empty(),
        "no 64-bit state dump with a 32-bit twin in {}",
        wide.display()
    );
    out
}

fn read(dump: &Dump, l: &'static Layout) -> Option<Snapshot> {
    catch_unwind(AssertUnwindSafe(|| Snapshot::read_with(dump, l).ok()))
        .ok()
        .flatten()
}

#[test]
fn grade_the_x64_layout() {
    if std::env::var_os("LAYOUT_GRADES").is_none() {
        use std::io::Write as _;
        // Straight to standard error, so that the notice shows in a plain `cargo test`.
        let _ = writeln!(
            std::io::stderr(),
            "grade_the_x64_layout: LAYOUT_GRADES is not set, so nothing graded"
        );
        return;
    }
    let dumps: Vec<Dump> = dumps()
        .iter()
        .map(|s| Dump::load(s).expect("dump loads"))
        .collect();
    let base: Vec<Snapshot> = dumps
        .iter()
        .map(|d| read(d, &X64).expect("decodes"))
        .collect();
    println!("{} dumps", dumps.len());
    std::panic::set_hook(Box::new(|_| {}));
    let moved = |mutate: Mutation, delta| {
        let mut l = X64.clone();
        mutate(&mut l, delta);
        let l: &'static Layout = Box::leak(Box::new(l));
        dumps
            .iter()
            .zip(&base)
            .filter(|(d, b)| read(d, l).as_ref() != Some(*b))
            .count()
    };
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
    let lines: Vec<String> = std::thread::scope(|s| {
        let handles: Vec<_> = FIELDS
            .chunks(FIELDS.len().div_ceil(workers))
            .map(|chunk| {
                s.spawn(move || {
                    chunk
                        .iter()
                        .map(|&(name, mutate)| {
                            let (up, down) = (moved(mutate, 1), moved(mutate, -1));
                            let grade = if up + down > 0 {
                                "verified"
                            } else {
                                "unverified"
                            };
                            format!("{name} {grade} (+1 changes {up} dumps, -1 {down})")
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("worker"))
            .collect()
    });
    let _ = std::panic::take_hook();
    for line in lines {
        println!("{line}");
    }
}
