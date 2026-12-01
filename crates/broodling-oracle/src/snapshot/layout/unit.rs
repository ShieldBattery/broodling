//! The unit record's bytes beyond what the frame-0 comparison needed, and the union views.
//!
//! Evidence is from the late captures (Pole Star TvP to frame 14500, Anthem ZvP and Fighting
//! Spirit 2v2 to 9040 and 8030) on top of the early ones; `snapshot/validate.rs` re-checks every
//! cross-field claim made here. Every byte of the 0x150 record is accounted for below or in
//! [`super`] and `view.rs`; the map is in [`UNIT_BYTES`].

/// `unused52`, u16 between `order_fow_unit` and `order_timer`. Zero in every unit of every dump.
pub const UNIT_UNUSED52: u32 = 0x52;
/// `unused66`, u16 after `unit_id`. Zero in every unit of every dump.
pub const UNIT_UNUSED66: u32 = 0x66;
/// `order_queue_end`, order pointer. Verified: the last order of the queue walk (`view.rs`).
pub const ORDER_QUEUE_END: u32 = 0x78;
/// `previous_attacker`, unit pointer. Verified: set only on units that took damage, always a unit
/// of another player (fs2v2 8030: scourge attacked by a corsair).
pub const PREVIOUS_ATTACKER: u32 = 0x7c;
/// `related` (core `connected`), unit pointer. Verified: an addon's is the building whose
/// `addon` is the addon (Comsat, Machine Shop); a larva's, and every zerg unit's or building's
/// that came from one, a hatchery or lair; a loaded marine's, its bunker; a Terran building's,
/// the SCV that built it.
pub const RELATED: u32 = 0x80;
/// `highlight_order_count`. Verified: the number of queued orders whose `orders.dat` highlight
/// is not 0xffff.
pub const HIGHLIGHT_ORDER_COUNT: u32 = 0x84;
/// `unk86`. Zero in every dump; no known writer.
pub const UNIT_UNK86: u32 = 0x86;
/// `attack_notify_timer`. Unverified: zero in every dump, also on units with a previous
/// attacker, so it probably only runs for the local player's units (the under-attack alert).
pub const ATTACK_NOTIFY_TIMER: u32 = 0x87;
/// `minimap_draw_counter`, `minimap_draw_color`. Local (minimap drawing); zero everywhere.
pub const MINIMAP_DRAW: u32 = 0x8a;
/// `unused8c`, u16. Zero in every dump.
pub const UNIT_UNUSED8C: u32 = 0x8c;
/// `rank`. Unverified: zero everywhere (melee units do not gain rank).
pub const RANK: u32 = 0x8e;
/// `kills`. Plausible: 0 to 4 on zerglings, sieged tanks, cannons and corsairs that fought.
pub const KILLS: u32 = 0x8f;
/// `last_attacking_player`. Verified: 8 (none) on units never hit, else another player.
pub const LAST_ATTACKING_PLAYER: u32 = 0x90;
/// `ai_spell_flags`. Unverified: zero everywhere (no computer players).
pub const AI_SPELL_FLAGS: u32 = 0x92;
/// `order_flags` (core: bit 0 lets a queued order interrupt). Plausible: 0 or 2.
pub const ORDER_FLAGS: u32 = 0x93;
/// `buttons`, u16: the button set. Verified: the unit's own type id when complete; 231 (cancel)
/// on units in training and Protoss or Terran buildings under construction, 232..=234 on
/// buildings under construction or morphing, 228 on geysers, 244 on critters.
pub const BUTTONS: u32 = 0x94;
/// `invisibility_effects`. Plausible: 1 exactly on burrowed spider mines.
pub const INVISIBILITY_EFFECTS: u32 = 0x96;
/// `building_overlay_state`. Plausible: non-zero only on buildings (2, 3, 4 or 6).
pub const BUILDING_OVERLAY_STATE: u32 = 0xa7;
/// `previous_hp`, u16 whole hit points. Verified (every unit of every dump): 1 when
/// `previous_unit_id` is 0, else at most the previous type's hit points: what the unit had when
/// it morphed or transformed (a zergling's is its egg's 200, a hatchery's its drone's 40, a lair's
/// its hatchery's 1250 or what it had left, an extractor's the geyser's 100000 truncated to 34464,
/// a tank's its other mode's 150).
pub const PREVIOUS_HP: u32 = 0xae;
/// `loaded_units`, eight u16 unit tags `(slot + 1) | use_counter << 13`. Verified: a bunker's
/// three entries name the three marines inside it (flag 0x20 set), with matching use counters.
pub const LOADED_UNITS: u32 = 0xb0;
/// `carried_powerup_flags` (core `cargo_flags`). Verified: 1 (gas) or 2 (minerals) on workers
/// only.
pub const CARRIED_POWERUP_FLAGS: u32 = 0xe0;
/// `detection_status`, u32, bit per player. Verified: `u32::MAX` on every unit except burrowed
/// spider mines, which have their owner's bit only.
pub const DETECTION_STATUS: u32 = 0xe4;
/// `prev_invisible` / `next_invisible`, unit pointers. Verified: the walk from
/// `first_invisible_unit` along `next` is exactly the burrowed mines, and `prev` mirrors it.
pub const INVISIBLE_LINKS: u32 = 0xf0;
/// The rally union: a point then a unit pointer on producing buildings (verified: the unit is a
/// mineral field or a unit; the point a map position), or a pylon's `prev`/`next` on the pylon
/// list (verified: the walk from `first_pylon` is exactly the pylons, `prev` mirrors it).
pub const RALLY_PYLON: u32 = 0xf8;
/// `path_frame`: the movement collision counter (`movement.md`). Plausible: non-zero only on
/// moving ground units.
pub const PATH_FRAME: u32 = 0x104;
/// `pathing_flags`. Plausible: 1 on ground units (3 on a handful), 0 on air units.
pub const PATHING_FLAGS: u32 = 0x105;
/// `unk106`. Zero in every dump.
pub const UNIT_UNK106: u32 = 0x106;
/// `is_being_healed`. Unverified: zero everywhere (no medics fought).
pub const IS_BEING_HEALED: u32 = 0x107;
/// `defensive_matrix_dmg`, u16, then the timers: matrix 0x114, stim 0x115, ensnare 0x116,
/// lockdown 0x117, irradiate 0x118, stasis 0x119, plague 0x11a, storm 0x11b. Unverified: no
/// spell was cast in any capture, so all are zero.
pub const STATUS_MATRIX_HP: u32 = 0x112;
pub const STATUS_TIMERS: u32 = 0x114;
/// `irradiated_by`, unit pointer, and `irradiate_player` (0x120). Unverified (null / zero).
pub const IRRADIATED_BY: u32 = 0x11c;
pub const IRRADIATE_PLAYER: u32 = 0x120;
/// `parasited_by_players`, bit per player. Unverified (zero).
pub const PARASITED_BY: u32 = 0x121;
/// `master_spell_timer`: the 8-frame status cycle (`unit-timers.md`). Verified: 0..=7 on every
/// unit, spread across units.
pub const MASTER_SPELL_TIMER: u32 = 0x122;
/// `is_blind`, `maelstrom_timer`, `_unk125`, `acid_spore_count`. The count verified by
/// `acid-f19400` (1 to 3).
pub const IS_BLIND: u32 = 0x123;
pub const MAELSTROM_TIMER: u32 = 0x124;
pub const UNIT_UNK125: u32 = 0x125;
pub const ACID_SPORE_COUNT: u32 = 0x126;
/// `acid_spore_timers`, nine bytes. Verified by `acid-f19400` (150 counting down).
pub const ACID_SPORE_TIMERS: u32 = 0x127;
/// `bullet_spread_seed`, u16. Unverified: zero everywhere.
pub const UNIT_BULLET_SPREAD_SEED: u32 = 0x130;
/// `scr_carried_unit_high_bits`, u16. Unverified: zero everywhere.
pub const CARRIED_UNIT_HIGH_BITS: u32 = 0x132;
/// `ai`, pointer to the unit's AI record. Decoded as presence only. Unverified: null everywhere
/// (no computer players).
pub const UNIT_AI: u32 = 0x134;
/// `air_strength`, `ground_strength`, u16. Plausible: one pair per type (goliath 245/191, SCV
/// 0/23, cannon 308/308, turret 372/0, buildings and resources 1/1), zero on eggs and larvae.
pub const STRENGTH: u32 = 0x138;

// --- unit_specific views beyond worker and building ----------------------------------------------

/// Carrier and reaver view of `SPECIFIC`: `first_inside_child`, `first_outside_child` unit
/// pointers, then `in_hangar_count`, `out_hangar_count`. Verified: the engine's hangar lists and
/// counts match these on pvt-long, pvp-long and the mix captures.
pub const HANGAR_INSIDE: u32 = super::SPECIFIC;
pub const HANGAR_OUTSIDE: u32 = super::SPECIFIC + 0x4;
pub const HANGAR_COUNTS: u32 = super::SPECIFIC + 0x8;
/// Interceptor and scarab view: `parent`, `next`, `prev` unit pointers, `is_outside_hangar`.
/// Verified with the parent's view.
pub const CHILD_PARENT: u32 = super::SPECIFIC;
pub const CHILD_NEXT: u32 = super::SPECIFIC + 0x4;
pub const CHILD_PREV: u32 = super::SPECIFIC + 0x8;
pub const CHILD_OUTSIDE: u32 = super::SPECIFIC + 0xc;
/// Vulture view: `mines`, spider mines left. Plausible: 0 to 3 on vultures, mostly 3; the mines
/// laid in the same games exist as units.
pub const VULTURE_MINES: u32 = super::SPECIFIC;
/// Building view: `is_landing`, between `larva_timer` and `creep_spread_cooldown`. Unverified:
/// zero everywhere (no building landed during a dump).
pub const BUILDING_IS_LANDING: u32 = super::SPECIFIC + 0xb;

// --- unit_specific2 views beyond worker and resource ---------------------------------------------

/// Resource view: `ai_used_resource`. Unverified: zero everywhere (no computer players).
pub const RESOURCE_AI_USED: u32 = super::SPECIFIC2 + 0x9;
/// Nydus canal view: `linked` exit, unit pointer. Unverified: no nydus in any capture.
pub const NYDUS_LINKED: u32 = super::SPECIFIC2;
/// Powerup view: `orig_pos`, then the carrying `worker`. Unverified: no powerup in any capture.
pub const POWERUP_ORIG_POS: u32 = super::SPECIFIC2;
pub const POWERUP_WORKER: u32 = super::SPECIFIC2 + 0x4;
/// Nuclear silo view: `nuke` unit pointer, `has_nuke` u32. Verified: a silo training, readying and
/// launching its missile (`tvb6-nuke`).
pub const SILO_NUKE: u32 = super::SPECIFIC2;
pub const SILO_HAS_NUKE: u32 = super::SPECIFIC2 + 0x4;
/// Ghost view: the nuke target dot, a lone sprite pointer, while the Ghost tracks a missile.
/// Verified: imports mid-track step like the game (`tvb6-nuke` 28531 to 28540).
pub const GHOST_NUKE_DOT: u32 = super::SPECIFIC2;
/// Pylon view: the aura sprite pointer. Verified: a sprite of id 0x141 at the pylon's position.
pub const PYLON_AURA: u32 = super::SPECIFIC2;
/// Hatchery, lair and hive view: the larva side weights, four i16 left, top, right, bottom
/// (core `larva_weights`, 64-bit +0x128). Plausible: 0 to 124 on the zerg main buildings, zero
/// when no larva is around.
pub const LARVA_WEIGHTS: u32 = super::SPECIFIC2;

/// Where each byte range of the unit record is decoded: `(start, end, field)`, in order and
/// gap-free over the whole record (checked by a unit test).
pub const UNIT_BYTES: &[(u32, u32, &str)] = &[
    (0x00, 0x08, "main list prev, next (lists)"),
    (0x08, 0x4c, "flingy"),
    (
        0x4c,
        0x52,
        "player, order, order_state, order_signal, order_fow_unit",
    ),
    (0x52, 0x54, "unused52 (zero)"),
    (0x54, 0x58, "order_timer, cooldowns"),
    (0x58, 0x60, "order_target"),
    (0x60, 0x66, "shields, unit_id"),
    (0x66, 0x68, "unused66 (zero)"),
    (0x68, 0x70, "player list prev, next (lists)"),
    (0x70, 0x7c, "subunit, order_queue begin and end"),
    (0x7c, 0x84, "previous_attacker, related"),
    (
        0x84,
        0x8a,
        "highlight_order_count, order_wait, unk86, attack_notify, prev unit_id",
    ),
    (0x8a, 0x8c, "minimap draw counter and colour (local)"),
    (0x8c, 0x8e, "unused8c (zero)"),
    (0x8e, 0x98, "rank .. movement_state"),
    (0x98, 0xa4, "build_queue, energy"),
    (
        0xa4,
        0xb0,
        "build slot, use counter, secondary order .. previous_hp",
    ),
    (0xb0, 0xc0, "loaded_units"),
    (0xc0, 0xd0, "unit_specific views"),
    (0xd0, 0xdc, "unit_specific2 views"),
    (0xdc, 0xf0, "flags .. secondary_order_target"),
    (0xf0, 0x100, "invisible links, rally or pylon links"),
    (0x100, 0x110, "path, path_frame .. clearance"),
    (0x110, 0x130, "death_timer, status effects"),
    (
        0x130,
        0x13c,
        "spread seed, carried high bits, ai presence, strengths",
    ),
    (0x13c, 0x150, "position search indices, repulse"),
];

#[cfg(test)]
mod tests {
    use super::UNIT_BYTES;

    #[test]
    fn every_unit_byte_is_accounted_for() {
        let mut at = 0;
        for &(start, end, what) in UNIT_BYTES {
            assert_eq!(start, at, "{what}");
            assert!(end > start, "{what}");
            at = end;
        }
        assert_eq!(at, crate::view::UNIT_SIZE);
    }
}
