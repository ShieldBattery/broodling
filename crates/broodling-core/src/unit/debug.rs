//! Canonical `Debug` formatting for [`Unit`] and [`StatusEffects`].
//!
//! `Game::digest` hashes the derived `Debug` output of `StateImage`, which depends on field order.
//! Keeping the canonical field order here lets `Unit` and `StatusEffects` group hot fields under
//! `#[repr(C)]` without changing any digest.

use super::{StatusEffects, Unit};

impl core::fmt::Debug for StatusEffects {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let Self {
            cycle,
            being_healed,
            matrix_absorb,
            irradiated_by,
            irradiate_player,
            matrix,
            lockdown,
            irradiate,
            stasis,
            plague,
            storm,
            maelstrom,
            acid_spore_count,
            acid_spores,
        } = self;
        f.debug_struct("StatusEffects")
            .field("matrix_absorb", matrix_absorb)
            .field("matrix", matrix)
            .field("lockdown", lockdown)
            .field("irradiate", irradiate)
            .field("irradiated_by", irradiated_by)
            .field("irradiate_player", irradiate_player)
            .field("stasis", stasis)
            .field("plague", plague)
            .field("storm", storm)
            .field("maelstrom", maelstrom)
            .field("acid_spore_count", acid_spore_count)
            .field("acid_spores", acid_spores)
            .field("cycle", cycle)
            .field("being_healed", being_healed)
            .finish()
    }
}

impl core::fmt::Debug for Unit {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let Self {
            flingy,
            status_flags,
            unit_id,
            subunit,
            movement_state,
            order,
            order_timer,
            order_wait,
            move_target_update_timer,
            secondary_order,
            secondary_order_wait,
            ai_spell_flags,
            invisibility_effects,
            player,
            order_state,
            order_flags,
            effects,
            shields,
            order_queue,
            energy,
            death_timer,
            cooldowns,
            stim_timer,
            ensnare_timer,
            pathing_flags,
            pathing_collision_counter,
            secondary_order_state,
            clearance,
            detection_status,
            order_target,
            secondary_order_target,
            path,
            ai,
            order_queue_count,
            repulse,
            repulse_chunk,
            last_attacking_player,
            parasites,
            blind,
            passengers,
            building,
            worker,
            resource,
            powerup,
            build_queue,
            larva_weights,
            rally,
            hangar_inside,
            hangar_outside,
            order_fow_unit,
            previous_attacker,
            connected,
            remaining_build_time,
            build_gain,
            previous_unit_id,
            previous_hp,
            buttons,
            strength,
            nuke_dot,
            hangar_parent,
            current_build_slot,
            overlay_state,
            wireframe_seed,
            kills,
            rank,
            ai_used_resource,
            held,
            spread_index,
            mine_count,
            hangar_in_flight,
        } = self;
        f.debug_struct("Unit")
            .field("flingy", flingy)
            .field("unit_id", unit_id)
            .field("player", player)
            .field("shields", shields)
            .field("energy", energy)
            .field("status_flags", status_flags)
            .field("subunit", subunit)
            .field("movement_state", movement_state)
            .field("order", order)
            .field("order_state", order_state)
            .field("order_fow_unit", order_fow_unit)
            .field("order_timer", order_timer)
            .field("order_wait", order_wait)
            .field("order_target", order_target)
            .field("order_queue", order_queue)
            .field("order_queue_count", order_queue_count)
            .field("previous_attacker", previous_attacker)
            .field("connected", connected)
            .field("last_attacking_player", last_attacking_player)
            .field("detection_status", detection_status)
            .field("parasites", parasites)
            .field("blind", blind)
            .field("larva_weights", larva_weights)
            .field("order_flags", order_flags)
            .field("secondary_order", secondary_order)
            .field("secondary_order_state", secondary_order_state)
            .field("secondary_order_wait", secondary_order_wait)
            .field("secondary_order_target", secondary_order_target)
            .field("cooldowns", cooldowns)
            .field("build_queue", build_queue)
            .field("current_build_slot", current_build_slot)
            .field("remaining_build_time", remaining_build_time)
            .field("build_gain", build_gain)
            .field("previous_unit_id", previous_unit_id)
            .field("previous_hp", previous_hp)
            .field("overlay_state", overlay_state)
            .field("wireframe_seed", wireframe_seed)
            .field("move_target_update_timer", move_target_update_timer)
            .field("death_timer", death_timer)
            .field("repulse", repulse)
            .field("repulse_chunk", repulse_chunk)
            .field("pathing_flags", pathing_flags)
            .field("pathing_collision_counter", pathing_collision_counter)
            .field("stim_timer", stim_timer)
            .field("ensnare_timer", ensnare_timer)
            .field("effects", effects)
            .field("path", path)
            .field("clearance", clearance)
            .field("invisibility_effects", invisibility_effects)
            .field("worker", worker)
            .field("resource", resource)
            .field("building", building)
            .field("powerup", powerup)
            .field("buttons", buttons)
            .field("kills", kills)
            .field("rank", rank)
            .field("strength", strength)
            .field("ai", ai)
            .field("ai_spell_flags", ai_spell_flags)
            .field("ai_used_resource", ai_used_resource)
            .field("held", held)
            .field("spread_index", spread_index)
            .field("rally", rally)
            .field("passengers", passengers)
            .field("mine_count", mine_count)
            .field("nuke_dot", nuke_dot)
            .field("hangar_inside", hangar_inside)
            .field("hangar_outside", hangar_outside)
            .field("hangar_parent", hangar_parent)
            .field("hangar_in_flight", hangar_in_flight)
            .finish()
    }
}
