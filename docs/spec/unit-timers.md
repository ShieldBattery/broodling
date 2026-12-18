# Unit timers: cooldowns, status effects, regeneration and decay

Everything a unit does each frame in the body pass that is not an order body: countdowns,
cooldowns, status effects and their expiry, regeneration and decay, burning, the derived speed
and cooldown modifiers, building damage flames, and the player counters touched at creation,
completion and death. `orders.md` owns the order queue, `step_order` and every order body; this
spec stops at "this timer calls order or death function X".

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*. Function names are
the Binary Ninja database's.

**Witnessed** by `crates/broodling-oracle/tests/early_steps.rs` over the two early object steps
of three captures: the order timer countdown (workers after Guard's draw, the doors' 15 → 14),
the move-target update timer (larvae and Kakarus, 15 → 14), the death timer of five
hallucinations (1350 → 1348), and that full shields, hit points and energy do not change. Every
later capture compares hit points, shields, energy, the cooldowns, the order, death and
move-target timers, the status cycle, the flame state and the strengths at every dump; the
witnesses of particular rules are named where they apply. Unit, image, order, weapon and upgrade
ids are hex, as the game uses them. "Raw" means the stored fixed-point value: hit points, shields
and energy are 1/256 units.

Several functions here contain `rdtsc`-gated integrity checks (the frame-count comparison against
an obfuscated copy). They write nothing the simulation reads and are left out *(inferred: they
only compare and rewrite their own guard word)*.

## 1. Contract

For each unit stepped in the body pass, the timer step:

- decrements the unit's countdowns in a fixed order and runs each expiry at the transition to 0;
- regenerates shields, Zerg hit points and energy, drains cloak energy, burns Terran buildings;
- every 8th eligible frame, steps the status effects;
- keeps the building damage flames in step with hit points whenever hit points change;
- keeps the derived top speed, acceleration and turn rate correct after every event that changes
  their inputs.

It also guarantees the player counters (unit counts, supply, scores) are adjusted at creation,
completion and death as section 3.10 lists.

## 2. State

### 2.1 Per unit

| Field | Offset | Width | Meaning |
|---|---|---|---|
| hit points | 0x10 | i32 raw | 1/256 hp. Displayed hp is `(hp + 0xFF) >> 8` (arithmetic). |
| shields | 0x88 | i32 raw | Maximum is `units.dat shields << 8`. |
| energy | 0xE6 | u16 raw | |
| order timer | 0x70 | u8 | General order countdown, owned by orders (not the order gate). |
| ground / air cooldown | 0x71 / 0x72 | u8 | Weapon cooldowns. |
| spell cooldown | 0x73 | u8 | |
| move-target update timer | 0x147 | u8 | Owned by movement; decremented here. |
| death timer | 0x19C | u16 | Timed life. 0 means none. |
| matrix absorb left | 0x19E | u16 raw | Defensive matrix hit points left. |
| matrix, stim, ensnare, lockdown, irradiate, stasis, plague timers | 0x1A0..0x1A6 | u8 each | Status timers, in status ticks except stim (see 3.3). |
| storm timer | 0x1A7 | u8 | Status ticks left in which storm cannot hit the unit again. |
| irradiated by, irradiate player | 0x1A8, 0x1B0 | unit ref, u8 | Credit for irradiate damage. |
| parasited by | 0x1B1 | u8 | Player bitmask. No timer. |
| status cycle | 0x1B2 | u8 | Counts 0..7, gates the status tick. |
| blind | 0x1B3 | u8 | Mask of blinding players (`|= 1 << player`, `spells.md` 2.9). No timer. |
| maelstrom timer | 0x1B4 | u8 | |
| acid spore count, spore timers | 0x1B6, 0x1B7..0x1BF | u8, u8 x 9 | |
| being healed | 0x193 | u8 | Cleared every frame (3.2 step 7). |
| building overlay state | 0xEB | u8 | Damage-flame state (3.8). |
| last attacking player | 0xD4 | u8 | 8 means none. |
| flags | 0x140 | u32 | Bits used here: 0x1 completed, 0x2 landed building, 0x4 air, 0x100 and 0x200 invisibility, 0x400 disabled, 0x800 cloaked passively, paying no upkeep (`vision.md` 1.9), 0x8000 under disruption web, 0x0400_0000 invincible, 0x1000_0000 speed upgrade, 0x2000_0000 cooldown upgrade, 0x4000_0000 hallucination. |

Initial values (`initialize_unit` zeroes 0x19C..0x1C3 with one block): every status
field above is 0, including irradiate player (0, not 8) and the status cycle, and so is the
bullet spread word at 0x1C0 (a reused slot does not keep its last owner's index: witnessed,
tvz-long frame 10200).
`initialize_unit_type` sets last attacking player to 8 and the building overlay
state to the main image's flame-state count (3.8); `switch_construction_image` resets the latter
for the new main image.

The unit is "hidden" when its sprite flag 0x20 is set (`unit_is_hidden`).
"Disabled" is flag 0x400 or a nonzero lockdown, stasis or maelstrom timer (`unit_is_disabled`).

### 2.2 Rules data read

- `units.dat`: hit points (u32, already raw), shields and has-shields, flingy, supply provided and
  required, group flags (race bits 1 Zerg, 2 Terran, 4 Protoss; 8 men, 0x10 building, 0x20
  factory) and special flags (0x20 flying building, 0x40 hero, 0x80 regenerates, 0x400 two units
  per egg, 0x20_0000 spellcaster, 0x200_0000 medium overlays, 0x400_0000 large overlays,
  0x2000_0000 invincible).
- `flingy.dat`: top speed, acceleration, turn rate, movement type.
- `weapons.dat`: damage and cooldown of weapons 0x22 (irradiate) and 0x3C (plague).
- Per image, the flame-state count built at load (`initialize_fire_overlay_max_table`):
  `2 x` the number of entries among the first 22 of frame 0 of the image's damage
  overlay table (`sprites.md` 5.1) that are not `(0x7F, 0x7F)`; 0 when the image has none.

## 3. Ordering and RNG

### 3.1 Where the timer step runs

`step_unit_timers` is reached from three walks:

- **Active list, body pass** (`step_active_unit_body`; `kernel.md` 3.2 pass 9), and
  the **revealer list** last of all (pass 14: the walk, in an unnamed tail of
  `step_units` that the database does not index as a call, runs the same `step_active_unit_body`
  on each revealer, next unit chosen before the step). In this order per unit:
  1. Selection-flash countdown on the sprite (non-subunits that are not hidden). It reads the
     local player's vision and only adds or removes the selection circle, which has its own pool
     (`kernel.md` 5.1). **Not simulation.**
  2. `step_unit_timers`.
  3. `step_order` (orders spec).
  4. Secondary order: if it is 0x95, `order_hallucinated` (3.9), whatever the unit's state.
     Otherwise, if the unit is not disabled, one of the secondary order bodies (orders spec).
  5. If the unit has a subunit and is not itself a subunit type: this whole list (1 to 6) for
     the subunit.
  6. The unit's own sprite step (`flingy_step_sprite_and_clear_if_empty`).
- **Hidden list** (`step_hidden_unit_frame`; pass 10): the subunit's whole hidden
  step first, then the unit's movement, then `step_unit_timers`, then the order gate and the
  reduced secondary orders (orders spec), then the sprite step.

So a parent's timers run before its subunit's on the active list and after them on the hidden
list. Revealers (scanner sweeps, map revealers) get the full body, timers included, so any death
timer they carry counts down there. Units on the dying list get no timer step. Disabled units get
the full timer step; being disabled only skips the order gate and the secondary order bodies.

### 3.2 `step_unit_timers`, in order

1. Order timer, ground cooldown, air cooldown, spell cooldown: each decremented if nonzero.
2. **Shields**, for any type with shields, completed or not: if `shields != max << 8`, then
   `shields = min(shields + 7, max << 8)`, signed compare.
3. Zergling family (0x25, 0x36): if the ground cooldown (after step 1) is 0, the order wait
   (`kernel.md` 3.7) is set to 0.
4. Being-healed flag cleared.
5. **Status cycle**, if the unit is completed or not hidden: increment; if it is now 8 or more,
   set it to 0 and run the status tick (3.3).
6. **Return here if the unit is not completed.**
7. **Zerg hp regeneration**, if the type has flag 0x80 and `hp > 0` (signed) and
   `hp != units.dat hp`: `unit_add_hitpoints(unit, 4)` (3.6).
8. **Energy**, if the type is a spellcaster and the unit is not a hallucination:
   - not invisible (flags 0x300 clear) or flag 0x800 set: if `energy != cap`, add 8, then if
     `energy > cap` set it to the cap (3.5);
   - otherwise, if energy is at least the cloak cost (3.5), subtract the cost;
   - otherwise, if the secondary order is 0x6D (Cloak), set it to 0x17 (only if different: the
     secondary target and state are cleared). Decloaking is that order's business.
9. Move-target update timer decremented if nonzero.
10. **Death timer**: if nonzero, decrement; if the value read was 1, `kill_unit` (3.6) and
    **return** (no burning this frame).

    Steps 9 and 10 come after the return of step 6, so both timers count down only for completed
    units (confirmed in the binary).
11. **Burning**, for Terran units (`unit_race` 1; it tests the group flags in the order Zerg 1,
    Protoss 4, Terran 2, so a type with a Zerg or Protoss flag is not Terran) that are landed
    buildings (flag 0x2) or of a flying-building type: if
    `(displayed_hp * 100) / displayed_max <= 33`, then
    `damage_unit(unit, 20, no attacker, last attacking player, 1)`. `displayed_max` is
    `units.dat hp >> 8`, or the displayed hp if that is 0, or 1. The division is signed 32-bit,
    the comparison unsigned. Witnessed from Pole Star frame 12025 (`polestar-long`).

Every step runs every frame except the status tick.

### 3.3 The status tick

`step_unit_status_effect_timers` runs when the status cycle wraps, so every 8th
eligible frame. The phase is set by how many eligible frames the unit has had since creation and
is **never restaggered**; it survives transformation (same slot) and is copied by archon merging
and two-units-per-egg hatching (`copy_unit_status_effects`). The timers below
therefore count status ticks, not frames.

In order:

| # | Timer | Each tick | At 0 |
|---|---|---|---|
| 1 | stasis | decrement | `unit_expire_stasis` (3.4) |
| 2 | stim | decrement | `unit_update_speed` (3.7) |
| 3 | ensnare | decrement | `unit_expire_ensnare` |
| 4 | matrix | decrement | `damage_defensive_matrix(unit, absorb left)`, which ends it |
| 5 | irradiate | decrement, **then** damage (3.5), even on the last tick | `unit_expire_irradiate` |
| 6 | lockdown | decrement | `unit_expire_lockdown` |
| 7 | maelstrom | decrement | `unit_expire_maelstrom` |
| 8 | plague | decrement, **then** damage (3.5), even on the last tick | `unit_expire_plague` |
| 9 | storm | decrement | nothing |
| 10 | acid spores | each of the 9 timers decremented if nonzero; each reaching 0 decrements the count | overlay update (3.4) |

"At 0" means the decrement took the timer from 1 to 0. Rows 5 and 8 test the timer after the
damage, so a damage that kills the unit does not stop the expiry or the later rows: the dead unit
finishes its status tick, the rest of `step_unit_timers` (hp regeneration is skipped by
`hp > 0`), and then `step_order` runs its Die order in the same pass.

### 3.4 Expiry and overlays

Overlay ids are given as small, medium, large; the variant is `unit_overlay_size_index`: 1 if the
type has flag 0x200_0000, else 2 if it has 0x400_0000, else 0. Overlays are added as top overlays on
the **subunit if there is one, else the unit** (`unit_add_top_overlay_to_subunit_or_self`; read for
first application too, `spells.md` 1.8, except the matrix back image 0x176-0x178, which goes on the
unit's own sprite); a new image runs its Init animation inline. The ensnare, plague and acid spore
overlays' Init starts with `WaitRandom(1, 3)`, so each creation draws once (source 3). "Remove"
below means `remove_unit_or_subunit_overlay_image`: free the first image in the range on the unit's
sprite, else the first on the subunit's. Only one image is freed.

| Effect | Overlay | Expiry does |
|---|---|---|
| Lockdown | 0x169-0x16B | timer 0; disable end (below) |
| Stasis | 0x16D-0x16F | timer 0; clear flag 0x0400_0000 unless the type is invincible (or id >= 0xE4); disable end |
| Maelstrom | 0x3D6-0x3D8 | timer 0; disable end |
| Ensnare | 0x180-0x182 | remove; timer 0; `unit_update_speed` |
| Irradiate | 0x17C-0x17E | remove; timer 0; irradiated-by none; irradiate player 8 |
| Plague | 0x184-0x186 | remove; timer 0 |
| Defensive matrix | 0x173-0x175 and 0x176-0x178; hit flash 0x179-0x17B | absorb left 0, timer 0, remove 0x173-0x175, free the first 0x176-0x178 on the **unit's own sprite only** |
| Acid spores | `0x3DA + 4 * size + min(count >> 1, 3)` | see below |

**Disable end** (`end_unit_disable_effect`), with the effect's range:

1. Find the first image in the range on the unit's sprite, else on the subunit's.
2. If there is a subunit and the unit is no longer disabled: clear the subunit's disabled flag and
   give it its rules return-to-idle order immediately.
3. If an image was found, start its Death animation (`image_set_iscript_animation`, stepped
   inline; the image ends itself).
4. A worker resumes gathering if it is not disabled and was waiting on its resource
   (`resume_waiting_worker_gathering_if_resource_idle`; gathering spec).
5. The order wait is set to 15.

Before calling it, lockdown, stasis and maelstrom expiry refresh the command buttons if the unit
is no longer disabled; that is UI only.

**Defensive matrix absorbing** (`damage_defensive_matrix`, also the combat path):
if `damage < absorb left` (signed), subtract it; otherwise end the matrix as in the table. Then,
if the timer is still nonzero and the unit is not burrowed, add the hit flash `0x179 + size`.

**Acid spores** (`step_unit_acid_spore_timers`, the tail call of the status tick): if
the count is nonzero after the decrements and the unit (or its subunit) does not already carry
exactly the image for the current count, remove one image in 0x3DA-0x3E5 and add the right one.
If the count was nonzero before this tick and is now 0, remove one image in 0x3DA-0x3E5.
Witnessed ticking by `acid-f19400` (19418 to 19600), and a spore running out by `spore-f30300`
(frame 30354, exact from frame 0). Ensnare's tick and expiry (`unit_expire_ensnare`)
are witnessed by the scenario `ensnare` (`docs/scenarios.md`); no corpus replay casts it.

Starting to burrow hides irradiate, ensnare and plague overlays and removes the matrix images
without ending the matrix (`unit_hide_status_overlays_for_burrow`, from
`order_begin_ability_animation`). Unburrowing, transformation, a construction-image switch and
hangar production re-add them (`unit_reapply_status_effects`); archon merging and
egg hatching copy and re-add them (`copy_and_reapply_unit_status_effects`). Each
re-add creates the overlay again (Init inline), and re-adding ensnare recomputes speed.
Application (timer values, overlays added, stacking) is `spells.md`.

`unit_reapply_status_effects` runs, in this order, each reapply whose timer is
nonzero: matrix (`check_tech_targeting(unit, 6, unit)` failing zeroes the timer and
absorb and leaves the images; else timer and absorb zeroed, `apply_defensive_matrix`, both
restored), lockdown, maelstrom, irradiate (`check_weapon_targeting_flags(unit, 0x22,
unit)` failing zeroes the timer and the credit unit but not the player; else the overlay again
unless burrowed, fields kept), ensnare (timer saved and zeroed, the overlay `0x180 +
size` unless burrowed, timer 0x4B, `unit_update_speed`, the saved timer back), stasis
(timer zeroed, then `unit_apply_stasis` with the old value), plague, and acid spores
when the count is nonzero (the overlay for the count, **with no burrow test**). Callers:
`transform_unit` (a tail call), `switch_construction_image`, `order_unburrow`, hangar production.
Witnessed: `mix-long` 33446, a type change under a status effect, exact to 37000.

### 3.5 Regeneration and decay

| What | Amount (raw) | Cadence | Conditions | Bound |
|---|---|---|---|---|
| Shields | +7 | frame | type has shields; incomplete and hidden units too | `min(.., max << 8)` |
| Zerg hp | +4 | frame | completed, type flag 0x80, `hp > 0`, `hp != max` | clamped to max |
| Energy | +8 | frame | completed spellcaster, not hallucination, not paying for cloak | cap, also clamps down |
| Cloak drain | -10 or -13 | frame | completed spellcaster, invisible, flag 0x800 clear, energy >= cost | none |
| Terran burn | -20 | frame | completed Terran building, displayed hp <= 33% | through `damage_unit` |
| Irradiate | `(damage[0x22] << 8) / cooldown[0x22]` = 853 stock | status tick | per target, below | through `do_weapon_damage` |
| Plague | `(damage[0x3C] << 8) / 76` = 1010 stock | status tick | not invincible, and only if `hp > damage` | never kills |

All divisions are unsigned 32-bit and truncate.

**Energy cap** (`unit_energy_regeneration_cap_fixed`): 50 (0x3200) for a Dark
Archon (0x3F) whose order is 0x6A in state 0; otherwise `unit_max_energy`: 250
(0xFA00) for heroes; 250 if the player has the type's energy upgrade at level 1 or more, else 200
(0xC800):

| Unit | Upgrade | Unit | Upgrade |
|---|---|---|---|
| 0x01 Ghost | 0x15 | 0x2E Defiler | 0x20 |
| 0x08 Wraith | 0x16 | 0x3C Corsair | 0x2F |
| 0x09 Science Vessel | 0x13 | 0x3F Dark Archon | 0x31 |
| 0x0C Battlecruiser | 0x17 | 0x43 High Templar | 0x28 |
| 0x22 Medic | 0x33 | 0x47 Arbiter | 0x2C |
| 0x2D Queen | 0x1F | other | none (200) |

Energy above the cap (the Dark Archon case) drops to the cap on the next frame, because the
"`!= cap`" test passes and the clamp follows the +8.

**Cloak cost** (`unit_cloak_upkeep_cost`): 10 for 0x01, 0x10, 0x33, 0x63, 0x64,
0x68; 13 for 0x08, 0x15; 0 otherwise. A cloaked unit with zero cost neither regenerates nor
drains.

"Invisible" in the drain row is invisibility flags 0x300 nonzero, so the drain continues through a
decloak transition (0x200 only). Flag 0x800 is set on Arbiter-cloaked and on burrowed units, so a
burrowed Defiler regenerates. With too little energy for the cost, the secondary order becomes 0x17
only if it is 0x6D; otherwise nothing changes (`step_unit_timers`, `unit-modes.md`
1.14).

**Irradiate damage** (`apply_irradiate_damage_tick`) picks targets by where the
irradiated unit is:

- burrowed: only itself;
- not in a transport: every unit the finder returns in the square of half-size 160 around its
  position, in finder order (`find_unit_in_square_with_callback`, the border query of
  `unit-finder.md`; the callback always returns 0);
- in a transport: every passenger of that transport, slot order, itself included
  (`unit_has_loaded_unit_matching` on the unit's related unit; nothing if that is null).

Witnessed outside a transport (build-9411 TvZ, 20262 onward).

A target is damaged (`irradiate_damage_callback`) if it is organic, not a building,
not 0x23, 0x24 or 0x61, not burrowed unless it is the irradiated unit itself, and either the
irradiated unit is in a transport or the target is within 32 of it
(`unit_is_within_distance_of_unit`). The damage goes through `do_weapon_damage` with weapon 0x22,
divisor 1, direction 0, attacker "irradiated by", player "irradiate player": so it passes through
the target's defensive matrix, shields and the combat rules.

### 3.6 Hit points and death

`unit_add_hitpoints`: `hp += n`; if `hp > units.dat hp` (signed) set it to that.
Then, if completed and the main image has a damage overlay, the flame state is updated (3.8);
then, if completed, the unit's air and ground strengths are recomputed.

The strengths are synced unit state: the computer AI reads them, but every unit stores them and
captures compare them. `unit_update_strength` recomputes both
(`unit_calculate_strength`, from a per-type base in the table built with
`compute_unit_weapon_strength`). Its callers: the end of `finish_unit_post`, the
end of `do_weapon_damage`, `damage_unit` when not lethal, `unit_add_hitpoints` and `unit_set_hp`
for completed units, transformation, and hallucination marking. Creation does not reset them, so
a new unit keeps its slot's stale values until it completes. Witnessed: `polestar-f2200` frame
2206, SCV 3206 reads (0, 23).

`damage_unit`, the path every decay in 3.5 ends in, does nothing if `hp == 0`.
Otherwise, after the hit reaction for a non-null attacker:

- **Not lethal** (`damage < hp`, signed): subtract, recompute strengths, update the flame state
  if completed with a damage overlay.
- **Lethal**: if the unit can carry units and is not a building, each passenger not already under
  the Die order is killed and its death recorded. Then `hp = 0`, `kill_unit`, and
  `record_unit_death_statistics(unit, attacking player)` (3.10). Then, with a non-null attacker
  that is an enemy of the unit, `increment_unit_kills(attacker)` (3.10).

`kill_unit`: drop any carried powerup; release every queued order; set order flag
bit 0x01; issue order 0x00 (Die) at the current order target position with no target unit; start
the next queued order; remove the unit from the computer AI. The death itself is the Die order
(orders spec).

### 3.7 Speed and cooldown modifiers

Three inputs combine to one modifier, `m = [stim timer != 0] + [flag 0x1000_0000] - [ensnare
timer != 0]`, in each of these:

| Function | Base | m > 0 | m < 0 |
|---|---|---|---|
| `unit_buffed_flingy_speed`, `unit_modified_top_speed` | flingy top speed (u32) | 0x6AB for 0x46, 0x50, 0x58; else `s + (s >> 1)`, at least 0x355 | `s >> 1` |
| `unit_buffed_acceleration` | flingy acceleration | `a * 2`, stored as u16 | `a - (a >> 2)` |
| `unit_buffed_turn_speed` | flingy turn rate | `t * 2`, stored as u8 | `t - (t >> 2)` |
| `unit_modified_iscript_speed` | a `Move` distance | `d * 2` | `d - (d >> 2)` |
| `unit_cooldown_speed_modifier` (flag 0x2000_0000 instead of 0x1000_0000) | weapon cooldown | `c >> 1` | `c + (c >> 2)` |

`m = 0` leaves the base. All shifts are unsigned.

**Weapon cooldown** (`unit_weapon_cooldown`), computed when a weapon fires:
`c = cooldown[w]`; with acid spores, `c += max(cooldown[w] >> 3, 3) * count`; then the modifier;
then clamp to `5..=250`. The firing code then adds `(draw & 3) - 1` **after** the clamp (source
0x0C in `do_attack_main`, 0x0D in `unit_try_stationary_attack`; `combat-orders.md` 1.5) and
stores the byte in both the ground and the air cooldown, so a stored cooldown is `4..=252`.

**`unit_update_speed`**: if the type's flingy movement type is 2 or more, run the
iscript measurement (`iscript.md`, `unit_update_speed_iscript`, which applies
`unit_modified_iscript_speed` to each step) and stop. Otherwise set top speed, acceleration and
turn rate from the three buffed functions. It is called on these events only:

- creation and transformation (`initialize_unit_type`, also through `unit_apply_speed_upgrades`);
- stim applied (`try_activate_stim`) and stim expiring (3.3);
- ensnare applied, expired, or re-applied (3.4);
- archon merging and egg hatching (`copy_and_reapply_unit_status_effects`);
- an upgrade completing (`player_gained_upgrade`), for each matching unit in the
  player's unit list order; only for the speed upgrades of the table below (0x35 also on 0x30),
  and Adrenal Glands (0x1C) sets the cooldown flag with no speed update (`production.md` 1.5);
- a unit changing owner (`unit_apply_speed_upgrades` from `unit_changing_player`).

Iscript movers also read the modifier live: the `Move` opcode applies `unit_modified_top_speed`
each time it runs.

`unit_update_speed`'s readable part: the iscript test reads the units.dat type's
flingy movement type, not the unit's current one; the three setters (`flingy_set_top_speed`,
`_acceleration`, `_turn_speed`) are plain stores. An anti-tamper span sits between the test and
the stores.

**Upgrade flags** (`unit_apply_speed_upgrades`), set only, never cleared. A type
outside the table (and any id above 0x67) returns without a speed update. In the table, each
case ends with `unit_update_speed`; setting the speed flag also runs it once before that, so a
flagged unit is updated twice (an iscript mover measures its Walking script twice). For 0x25 the
speed flag and its update come first, then the cooldown flag, then the final update; for 0x36
the speed flag, an update, the cooldown flag, an update. `initialize_unit_type` then calls
`unit_update_speed` once more.

| Unit | Speed flag if | Cooldown flag if |
|---|---|---|
| 0x02, 0x13 | upgrade 0x11 | |
| 0x25 | upgrade 0x1B | upgrade 0x1C |
| 0x26 | 0x1D | |
| 0x27 | 0x35 | |
| 0x2A | 0x1A | |
| 0x30 | the Brood War flag `G+0x10350` set (the byte requirement op 0xFF24 tests, `production.md` 1.2) | |
| 0x36 | always | always |
| 0x35, 0x39, 0x4D, 0x50, 0x58, 0x67 | always | |
| 0x41 | 0x22 | |
| 0x45 | 0x25 | |
| 0x46 | 0x2A | |
| 0x54 | 0x27 | |

### 3.8 Building damage flames

`unit_update_building_overlay_state_from_hitpoints` runs from `unit_add_hitpoints`
and `damage_unit` for completed units whose main image has a damage overlay. With `M` the
`units.dat` hit points (raw), `F` the main image's flame-state count (2.2):

```
third = M / 3                       (signed, truncating)
step  = (M - third) / (F + 1)       (u32)
r     = (M - third) % step          (u32)
t     = (hp - r - third - 1) / step (signed); t = max(t, 0) as u8
```

While the stored state is below `t`, increment it with `building_overlay_state_increment`; while
above, decrement it with `building_overlay_state_decrement`. Flame images are 0x1C2 + i (small) and
0x1D8 + i (large) for slot `i` in `0..=21`.

- **Increment** (hp rose): if a large flame exists (first in the image list), free it and add the
  small flame of the same slot; else free the first small flame.
- **Decrement** (hp fell): if a small flame exists (first in the list), free it and add the large
  flame of its slot. Else draw a slot: `n = rand(source 8) % (F >> 1) + 1`; walk `i = 0, 1, ...`,
  wrapping after 21, skipping entries equal to `(0x7F, 0x7F)` at the main image's current frame
  and counting the others; stop at the first counted slot that has no large flame once the count
  is at least `n`; add a small flame there.

The offset of a flame is its slot's entry in the damage table at the main image's current frame,
with the main image's flip (`sprites.md` 5.1). It is inserted into the sprite's image list by
`sprite_add_damage_overlay_image`: with no flames present, before the first image;
otherwise the first `L` images are walked (`L` the number of large flames) and it goes before the
first whose y offset is below the flame's, or after those `L` images. Its Init runs inline, then
its direction index is set to 0 (`sprite_add_image_relative`).

Read again: "no flames present" is the small and large counts
passed in both being 0, and that path always adds the **small** image of the slot. Decrement
counts the flames before freeing the small one it grows; increment counts them after freeing the
large one it shrinks. The random walk counts a used slot even when it already has a large flame.
The state is set to the main image's count by `initialize_unit_type` and again at
the end of every `switch_construction_image`. Exercised on `anthem-long` by Probes
damaging a completed Zerg building from frame 2581, with Zerg regeneration giving hit points back
through `unit_add_hitpoints`; every dump through frame 2900 matches. The flame images themselves
are compared with every capture's images, a burning Terran building's among them (`polestar-long`
from frame 12025, 3.2 step 11).

Two cases have no defined result: `step` when `M - third < F + 1`, and the slot draw when `F < 2`.
Stock data reaches neither (every image with a damage overlay has a used slot, tested in
`flames.rs`, and raw hit points are at least 0x100), so both report a non-stock input. A second
reading of these rules on the Pole Star branch agrees on the state, the placement and the walk.

### 3.9 Other per-frame flags

- **Disruption web** (`step_units`, `kernel.md` 3.2 passes 3 and 4): flag 0x8000 is
  cleared on every active unit that is not air or that has the flag, together with its subunit,
  or, for a transport, its passengers. Then, if player 11 has a completed 0x69, each 0x69 in
  player 11's unit list flags every ground unit in its collision rectangle (finder order), plus
  that unit's subunit or passengers. Air units are never flagged.
- **Hallucination** (`order_hallucinated`, secondary order 0x95, active list only):
  the unit is killed if it has any of matrix absorb, stim, ensnare, lockdown, irradiate, stasis,
  parasite, storm, plague, blind or maelstrom. Acid spores do not count. Its timed life is the
  death timer.
- **Dark swarm** has no per-unit state; it is tested when attacks resolve (`weapons.md` 1.4,
  miss chance).
- **Parasite and blind** have no timer and are not touched here; finishing a building clears
  them (`unit-creation.md` 4.1).
- **Storm timer**: read by splash damage, which skips units whose timer is nonzero.

### 3.10 Player counters

Two functions keep the per-player counters in the game struct, both skipping hallucinations and
subunit types. Offsets are into the game struct; arrays are u32, indexed by player or by
`type * 12 + player`.

- **All units** (`player_unit_counters_apply_b`), +1 at creation
  (`initialize_unit`), -1 at death and cancellation: the per-type count (0x3234, clamped to 0
  unless EUD), the race's supply used (Zerg 0x3084, Terran 0x3114, Protoss 0x31A4) by the type's
  supply required, and the total men (0x2CF4), buildings (0x2E44) and factories (0x2F94) counts.
  By units.dat group flags, in order: men if flag 0x08, else buildings if flag 0x10, else an egg
  0x24, 0x3B or 0x61 counts as men; factories are flag 0x20. Zerg eggs use the queued unit's
  supply; a two-per-egg type counts double while incomplete.
- **Completed units** (`player_unit_counters_apply_a`), +1 at completion
  (`finish_unit_post`), -1 at death: the per-type completed count (0x5CF4, clamped to 0), the
  race's supply provided (0x3054, 0x30E4, 0x3174), and the completed men (0x2D24), buildings
  (0x2E74) and factories (0x2FC4) counts by the same flags, with no egg rule. Witnessed: Pole
  Star at init, player 11's eight Zerg Egg doodads (THG2, owner 11) give completed men 0 and
  all-units men 8. Nothing gates these six totals by player or score flag. The trigger unit
  groups 229 to 232 read them (`death.md` 1.9).
- **The scores table** is `[18][12]` u32 at game +0x2CF4, and the six totals are its rows: 0 and
  1 men all and completed, 2 produced, 3 lost, 4 killed, 5 unit score, 6 kill score; 7 and 8
  buildings all and completed, 9 constructed, 10 lost, 11 razed, 12 building score, 13 razing
  score; 14 and 15 factories all and completed, 16 lost, 17 razed.
- **Score writes in apply_a**, only with the score argument set and a player other than 11: men
  add `n` to row 2 except for the morph types 0x2C, 0x3E, 0x3F, 0x44, 0x67, and build score
  times `n` to row 5 (every men type); else buildings add `n` to row 9 except for 0x84, 0x85,
  0x89, 0x90, 0x92, and build score times `n` to row 12; factories have no score row. The score
  argument per caller: `finish_unit_post` +1 on; transformation -1 on
  then +1 on; `mark_unit_and_children_hallucinated` -1 on then +1 off;
  `cancel_unit_construction` -1 on; `build_refinery` -1 on; death cleanup off;
  `unit_changing_player` -1 off, then +1 with the caller's flag; Drone Build, Zerg
  Build Self and unit morph -1 off; a visible gas building's death
  (`unit_death_cleanup`) -1 off, then +1 on as a geyser. `cancel_unit_construction`
  on a Zerg building's new-building branch also takes the Drone's build score off row 5 and 1 off
  row 2 directly (`construction.md` 1.5.6). Witness: anthem-f2900
  frame 2900, player 1 rows 2 and 5.
- **Completion of a two-per-egg type** re-applies the all-units counters around setting the
  completed flag, so its supply halves.
- **Death** (`record_unit_death_statistics`): the loss goes to row 3 for men, else
  row 10 for buildings, and row 16 for factories, plus the per-type deaths (+0xB274). If the
  credited player is below 8, is not the owner and is still in the game: men, or Larva or Egg
  (0x23, 0x24), add to row 4 and the kill score to row 6, else buildings add to row 11 and the
  razing score to row 13; factories add to row 17; then the per-type kills (+0x87B4). Witnessed:
  `polestar-f1290` frame 1303 to 1304 single-steps equal; `polestar-long` from frame 0 matches
  through frame 4700, with Marine 3127 credited a kill by frame 4200.
- **Unit kills** (+0xD3 in the 64-bit unit) are added by `increment_unit_kills`,
  saturating at 255, from `damage_unit` on a lethal hit by a non-null enemy attacker (3.6). Its
  tail also credits an Interceptor's hangar parent, recursively. Rank (+0xD2) has no simulation
  writer.

Morphs, ownership changes, hallucination marking and infestation adjust the same counters.
Simulation readers include unit requirements, supply checks and the disruption-web pass (completed
count of 0x69 for player 11). The scores feed only triggers and the end screen.

### 3.11 RNG

The timer step draws only:

1. **Source 8**, once per flame-state decrement that has no small flame to grow (3.8): from
   burning, plague, irradiate and every other damage to a completed building with flames.
2. Iscript draws made inline by images this step creates (status overlays, flames, the matrix
   hit flash, shield-hit overlays inside `do_weapon_damage`) or sends to Death (disable end),
   as their scripts dictate (`iscript.md`).

Order follows 3.1 to 3.4: units in list order, and within a unit the step order above.

## 4. Observability

| State | Read by, mid-count | Pure countdown? |
|---|---|---|
| ground / air cooldown | attack orders, zergling order wait (3.2 step 3) | no: read as "is 0" each frame |
| spell cooldown | casting, unloading | read as "is 0" |
| order timer | many order bodies (orders spec) | no |
| move-target update timer | movement | read as "is 0" |
| death timer | nothing in the simulation (status bar only) | **yes** |
| status cycle | nothing but the tick | **yes**, phase per unit |
| stasis, lockdown, maelstrom | `unit_is_disabled` (orders, targeting, everywhere) | read as nonzero |
| stim, ensnare | speed functions (3.7), cooldown, iscript `Move`, hallucination check | read as nonzero |
| matrix timer / absorb | combat absorb, hallucination check | absorb is read and written by combat |
| irradiate, plague | tick damage, hallucination check, burrow overlays | nonzero only |
| storm timer | storm splash | nonzero only |
| acid spore timers | count read by cooldown and combat | count changes mid-way |
| being healed | medic target search and heal (set by the medic, cleared in the target's own step, so list order decides what a medic sees) | no |

Every "read as nonzero" timer can be stored as an expiry tick, with `active = now < expiry`,
provided expiry still runs its side effects at the exact tick. Status timers expire only on a
status tick, so their expiry tick is `phase + 8k`.

**Closed forms.** Shields `min(max, s0 + 7t)`, Zerg hp `min(max, h0 + 4t)` and energy
`min(cap, e0 + 8t)` are exact between writes, given:

- no other write in between (damage, healing, spending, transformation, ownership change);
- for energy, the cap and the cloak state are unchanged (an upgrade completing or cloaking breaks
  the segment);
- for Zerg hp of a completed building with flames, the flame state crossings are applied at their
  exact frames (increments free images, which changes the image pool count);
- for hp of a completed unit, the strengths (3.6) are recomputed at every hp write, so they must
  follow the closed form too.

Every reader of shields, hp or energy (combat, spells, targeting, requirements) must evaluate the
closed form at the current frame.

## 5. Limits and failure

- Overlay and flame creation fail silently when the image pool is empty; the timers are
  unaffected.
- The random flame search finds no slot if every usable slot already has a large flame. It
  cannot happen while the state count matches the slots *(inferred)*.
- A building whose `(M - M/3) / (F + 1)` is 0 has no defined state; the engine reports a
  non-stock input. No stock type is that small *(inferred)*.
- Status timers are u8; the death timer u16. Nothing here overflows: every addition is bounded
  by a cap below the field's range.

## 6. Differences from OpenBW (1.16.1)

- **Irradiate inside a transport**: SC:R damages every passenger of the transport, itself
  included, with no range check (`unit_has_loaded_unit_matching`, slot by slot, each
  read as it is reached), and nothing outside it; a mechanical carrier takes nothing but still
  hurts its organic fellows. OpenBW damages only the transport. Witnessed by the scenario
  `irradiate-loaded` (Dropships and a Bunker).
- **0x36** gets the speed flag as well as the cooldown flag; OpenBW gives only the cooldown.
  **0x30**'s speed flag depends on a game-struct byte; OpenBW has no case for it.
- **`kill_unit`** also sets order flag bit 0x01 and removes the unit from the computer AI.
- **Overlay removal** frees one image, from the unit's sprite or else the subunit's; OpenBW
  destroys one from each. The matrix's second image (0x176-0x178) is freed only from the unit's
  sprite. Same result while overlays live on one sprite only.
- **Random flame search** wraps at a fixed 22 slots; OpenBW wraps at the table's actual length.
- **Flame insertion**: SC:R places a new flame by y offset among the large flames (3.8); OpenBW
  puts it at the top of the list.
- **Flame state step of 0**: OpenBW uses 1; the engine reports a non-stock input.
- **Scores and death statistics** are recorded; OpenBW leaves them as TODOs.
- The status tick, regeneration amounts, energy caps, cloak costs, burning threshold and the
  speed and cooldown arithmetic otherwise match OpenBW.
- **ShieldBattery**: none of its `LogicFix` rules (`live-vs-replay.md` 3.4) touches these
  functions.

## 7. Design notes

- **Built:** the status tick runs only when one of its timers or the spore count is nonzero.
  Every row of 3.3 does nothing at a timer of 0 (the acid spore row needs the count and all
  nine timers at 0), so a tick with all of them at 0 changes nothing; the status cycle itself
  still counts every eligible frame.
- **Built:** one byte per unit type (`TIMER_CLASS`, from units.dat) says which of shields, the
  Zergling wait, regeneration, energy and burning apply, so a type with none of them pays only
  for its countdowns and the status cycle. Hidden is read only for an incomplete unit, the one
  case step 5 needs it; nothing before step 5 changes the sprite.
- **Built: body-dormant units** (`dormant.rs`; unrelated to the Dormant movement state). A
  completed unit at rest (no weapon cooldown, death timer, status effect or heal mark; shields
  full, Zerg hit points full or 0, a spellcaster's energy at its cap with no cloak to pay for, no
  burn) has timers that only count the order timer and the move-target update timer down and count
  the status cycle. If its order has no every-frame body and it is not disabled or webbed, its
  order step is the gate alone; if the disabled flag (and no status effect) disables it, its order
  step is the order timer reload of `ai_focus_disabled` alone. With no secondary body to run
  either, the unit takes a short body step that does exactly that, running the gated body (and
  then the secondary order step) only when the gate opens, and not even that for Nothing with an
  empty queue. The kind is recorded per unit after every body step that ran anything else, and
  every write that can change the test from outside the unit's step clears it: orders, queued and
  secondary orders, damage, status effects, energy taken, the disabled, web and cloak flags, a
  medic's heal mark, a stop or move target (the move-target timer's two writers), a type or owner
  change, an upgrade level. The hidden step clears it every frame. A debug build checks the test
  at every short step. Dormant units with no subunit and `effects.cycle < 8` take an inline fast
  path in pass 9: `GATED_FAST`, `NOTHING_FAST` (for `NOTHING` with an empty queue or unarmed
  `NEUTRAL` with no previous attacker), `DISABLED_FAST` (disabled flag alone), and `ZERGLING_FAST`
  (completed, full-HP, zero-cooldown Zerglings on a gated order, which skip `step_unit_timers` and
  `step_order` and open the gate every frame), skipping `step_active_unit_body`, context setup, and
  redundant sprite-sleep checks (including after `run_gated_body`). `step_awake_unit_body` inlines
  the `COMPLETED`/`GATED`/secondary-body pre-check before calling `dormant_kind`, and `dormant_kind`
  tests shield/HP/energy/burn rest before `status_idle`. When no computer AI is active,
  `NOTHING_FAST` (`order_wait <= 8`, no AI spell mark) and `DISABLED_FAST` units whose sprite is absent or sleeping
  for at least 16 walks park off `Units::active_body` in deep sleep (`unit/body.rs`, `kernel.md` 7)
  — deferring `order_timer` and `move_target_update_timer` alongside `cycle` and `order_wait` — and
  materialize lazily on wake, sprite catch-up, expiry, restagger, or state inspection.
- **Built: compile-time base unit strength table** (`unit/strength.rs`). The per-type `[air, ground]`
  base strength table (which reads only the stock dat tables) is precomputed at compile time using
  exact integer square roots, and `update_strength` computes both rows in one pass.
- **Built: hot-adjacent `Unit` and `Flingy` layout.** `Flingy` (64 bytes) and `Unit` use
  `#[repr(C)]` so `Flingy`'s tail (`facing_target`, `move_target`, `position`, `sprite`) sits
  immediately adjacent to the hot `Unit` fields (`status_flags`, `unit_id`, `subunit`,
  `movement_state`, `order`, timers, `order_wait`, `effects`, `shields`, `order_queue`, `energy`,
  `death_timer`, `cooldowns`, `stim_timer`, `ensnare_timer`, and pathing flags) in a single
  64-byte cache line read by passes 6, 8 and 9, `step_unit_timers`, and `dormant_kind`.
  `StatusEffects` keeps its 17 zero-checked status timers contiguous at its tail for `status_idle`
  (evaluated inline via two `u64` loads), while `Debug` (`unit/debug.rs`) destructures both
  structs exhaustively and preserves the canonical field order for `Game::digest`.
- Each pure countdown becomes an expiry tick. The death timer and the status phase need no
  per-frame work at all.
- The status tick can be one bucketed schedule per phase (8 buckets), visiting only units with a
  nonzero status timer or spore count. Units with nothing active still need their phase, which is
  a single byte.
- Shields, Zerg hp and energy are candidates for read-time closed forms (section 4), with
  scheduled events only for flame crossings and caps.
- The derived speed fields stay stored, because movement reads them every frame and they change
  only on the events in 3.7.

## 8. Open questions

- Whether any flame or Death script of a status overlay draws from the RNG. Partly answered: the
  Init of the ensnare, plague, stasis and acid spore overlays draws (source 3); lockdown, matrix,
  matrix hit, irradiate, restoration and flare Inits do not (`spells.md` 6.1).
- The full list of counter adjustments at morph, ownership change and cancellation.
