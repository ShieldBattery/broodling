# Combat orders: acquisition, the attack decision and the combat bodies

This spec owns the decisions that end in an attack animation being requested: how an idle or
moving unit picks a target, how it closes in, when it may fire, and the order bodies of the
combat family. Everything from "fire this weapon at that target" onward (the iscript attack
opcodes, bullets, damage, miss, splash) belongs to `weapons.md`. The framework (queue,
activation, the 9-frame gate, every-frame versus gated orders, run to idle, the turret order
mapping) is `orders.md`; this spec extends it.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*. **Witnessed** by `tests/replay_run.rs` on Pole Star (`polestar-long` and the dense
captures `polestar-f3700`, `polestar-f3800`, `polestar-f4395`; exact from the Attack Move command
at frame 3707 through 4562): Attack Move's publish and acquisition, the auto-target pick with its
priorities and ranges, Attack Unit with its target update and approach, `do_attack` with the
cooldown draws, firing, the hit reaction and Player Guard's retaliation. Later witnesses are
noted in the sections they cover; the hangar units' are in `special-units.md`. Addresses are for
that executable; function names are the Binary Ninja database's, corrected in place where they
mislead. Order ids, unit ids, flags and draw sources are hex as the game uses them. Paths taken
only by computer-owned units (`unit->ai` set, or `unit_player_is_computer`) are named here and
specified in `computer-ai-military.md` 4.7 and 5.5; the siege tank's decisions (1.4 step 5,
Turret Attack in 1.7) are specified here.

Unit fields and flags used throughout:

| Name | Where | Meaning here |
|---|---|---|
| ground, air cooldown | unit +0x71, +0x72 (`u8`) | weapon cooldowns, decremented by `step_unit_timers` |
| order timer, order wait | +0x70, +0xC9 | `orders.md` 2 |
| previous attacker | +0xB8 | the unit to retaliate against (OpenBW `auto_target_unit`) |
| unit flag 0x8 | +0x140 | "retaliating": set when Player Guard or Turret Guard retaliates |
| unit flag 0x08000000 | +0x140 | "auto attack": the attack came from the unit itself, not a command (OpenBW `ready_to_attack`) |
| unit flags 0x4, 0x10, 0x20, 0x300 | +0x140 | in air, burrowed, in bunker, invisibility |
| unit flags 0x8000, 0x10000, 0x20000, 0x80000 | +0x140 | cannot attack, can turn, can move, immovable |
| flingy flag 0x2 | +0x38 | moving |
| flingy flag 0x8 | +0x38 | **attack refusal**: set when a weapon fires, cleared by iscript `GotoRepeatAttack` and by run to idle (`iscript.md` 5.6, 6.3) |
| pathing flag 0x2 | unit pathing flags | path not settled; refuses `do_attack` |

Both unit flags 0x8 and 0x08000000 are cleared by every activation (`orders.md` 1.4 step 4) and
set again after it by the caller that wants them.

## 1. Contract

### 1.1 Distances and ranges

All range tests use one of these, all with `approximate_distance` (`movement.md` 5.8) and a
unit's **collision box** `[x - l, y - t, x + r, y + b]` (`unit_collision_rect`:
sprite position and units.dat extents `l, t, r, b`, signed 16-bit).

- **Box to box** (`unit_collision_rect_distance`, and the same arithmetic inside
  `unit_is_within_distance_of_unit`). `A` is the first unit's box, or its parent's if
  the first unit is a subunit type (units.dat flag 0x10); `B` is the target's. Right and bottom of
  both are made exclusive (+1, 16-bit). `gx = A.left - B.right'`; if that is negative,
  `gx = max(0, B.left - A.right')`. The same in y. Result `approximate_distance(gx, gy)`;
  "within `d`" is `result <= d`, unsigned. Touching boxes are at distance 0; a gap of one
  empty pixel column is distance 1.
- **Box to point** (`unit_collision_rect_distance_to_point`), with the same box
  choice: `gx = L - px`; if negative, `gx = max(0, px - (R + 1))`. So a point at `R + 1` is at
  distance 0 but a point at `L - 1` is at distance 1.
- **Center to center**: `approximate_distance` between sprite positions. Used only to rank
  acquisition candidates (1.2).
- **Moving lead** (`unit_target_in_range`, unit `U`, target `T`, distance `d`):
  if `U`'s flingy flag 0x2 is set and either `T`'s is clear or
  `circular_direction_distance(U.movement_direction, T.movement_direction) > 0x20`, then
  `d += flingy_stopping_distance(U) >> 8` (signed). Then "within `d`", box to box.

**Weapon range** (`get_attack_range(unit, w)`): `weapons.dat max range[w]` (0 for
`w >= 0x82` outside EUD play), plus, all from `unit` (the parent when a turret's range is
asked through the parent):

| Bonus | Condition |
|---|---|
| +0x40 | unit flag 0x20 (in a bunker) |
| +0x20 | unit 0x00 (Marine), upgrade 0x10 |
| +0x20 | unit 0x26 (Hydralisk), upgrade 0x1E |
| +0x40 | unit 0x42 (Dragoon), upgrade 0x21 |
| +0x40 | unit 0x4E (Fenix Dragoon), Brood War flag (`G+0x10350`) |
| +0x60 | units 0x03, 0x04 (Goliath, turret), `w == 8`, upgrade 0x36 |
| +0x60 | units 0x11, 0x12 (Alan Schezar, turret), `w == 0x0A`, Brood War flag |

**Acquisition range** (`get_target_acquisition_range`, `u8` result, tiles):

1. A ghost-family unit (0x01, 0x10, 0x63, 0x64, 0x68) with invisibility flags (0x300) whose
   order is not 0x6B returns 0.
2. Otherwise `acq[type] + bonus` (8-bit add): Marine +1 (0x10); Hydralisk +1 (0x1E); Dragoon +2
   (0x21); Fenix Dragoon +2 with the Brood War flag; Goliath and its turret +3 (0x36); Alan
   Schezar and turret +3 with the Brood War flag.

**`acq[type]` is not the raw units.dat column.** At every game start `init_units` calls
`compute_unit_max_weapon_range` (it computes acquisition range, not weapon range),
which for each type `i` in 0..0xE3, with `s` = units.dat subunit 1 of `i` if not 0xE4 else `i`,
stores `acq[i] = max(acq[s], gw_range(s) >> 5, aw_range(s) >> 5)` as a byte, where a weapon
counts only if its id is below 0x82 and `>> 5` is unsigned. Types run in increasing order and
every stock turret id is its parent's + 1, so a parent reads its turret's **raw** value and its
own raw value is discarded. Examples: Marine 0 → 4; Goliath 5 → 6 (turret: 0, 6, 5);
Siege Tank 8 → 8; sieged tank (0x1E) → 12; SCV 1; Probe and Drone 0 → 1. The table is
`map-init.md` 2.8.

### 1.2 Target acquisition

**`pick_auto_target(unit)`**. No draws.

1. Clear the six bucket counts.
2. `max = acquisition range` (1.1); +2 if in a bunker; else, **a unit with AI only**, raised to
   units.dat sight range if larger (`aud-4065-f4030`: a computer's Marine takes a Zergling 6
   tiles off). `max <<= 5` (pixels, `u32`).
3. `min`: with `g = unit_effective_ground_weapon_id` (0x82 for an unburrowed Lurker;
   else the type's ground weapon, or the subunit's if the type has none) and
   `a = unit_air_weapon_id` (the type's, else the subunit's): `min(minr[g], minr[a])`
   over the ones that are not 0x82, else 0.
4. **Search**: `find_unit_in_square_with_callback(x, y, (i16)(max + 0x40), collect, unit)`, the
   border query of `unit-finder.md` 4.1 over the square of that half-size around the sprite
   position. The callback never accepts, so every result is visited **in x-array order**.
5. Take the first bucket 0..5 with a candidate. None: no target. One candidate: it. Otherwise the
   candidate with the smallest center-to-center distance to the unit, scanning in bucket order and
   replacing only on **strictly** less, so ties go to the earliest found. (Scourge with AI,
   0x2F, instead take the highest `unit_current_health`, strictly greater.)

**Candidate filter** (`collect_attack_target_priority_candidate`), in this order;
any failure drops the candidate:

1. Not the unit itself.
2. **Visible**: the candidate's sprite visibility mask has the attacker's owner bit
   (`unit_visibility_masked`, `vision.md` 1.7).
3. **`can_attack_unit(attacker, candidate, detect = true)`**:
   attacker not disabled (`unit_is_disabled`); candidate not invincible and not hidden; with
   `detect`, candidate not invisible to the attacker (`unit_is_invisible_to`, `vision.md` 1.9);
   then by attacker family: carrier family (`unit_is_carrier_family`: 0x48, 0x52) →
   yes; reaver family (`unit_is_reaver_family`: `(id - 0x51) & 0xFFFD == 0`, so 0x51
   and 0x53) → candidate not in the air (`unit_is_air`, unit flag 0x4) and
   `are_units_in_same_pathing_group` (the group ids of the regions at the two units'
   positions) (re-read from the binary for the engine's Reaver and Carrier arms); queen family → `unit_can_be_infested`; then
   **Arbiter with an AI** → no: `unit_id(attacker) == 0x47` (the attacker's own id through
   a plain id read, not a family test, so Danimoth 0x56 and a subunit are never refused) and the
   attacker's AI pointer (64-bit unit +0x1C8) not null.
   The pointer is set only for units an AI has taken on, so in a game without AI the arm never
   fires. Otherwise, with `w` = the subunit if it is a subunit type else the attacker: candidate in
   the air (unit flag 0x4) → `units.dat air weapon[w] != 0x82`; else
   `unit_ground_weapon_id(w) != 0x82` (0x82 for an unburrowed Lurker, else the raw
   column, no subunit fallback).
4. **Enemy**: `units_are_enemies(attacker, candidate)`: the candidate's player, or
   its sprite's player when the candidate's player is 11; enemy when
   `alliance[attacker.player][that] == 0`.
5. **Range**: drop if `min != 0` and the candidate is within `min` (box to box, 1.1, so distance
   `<= min` is dropped), or if it is not within `max`. Box to box measures a turret from its base
   unit's box (1.1), so a turret's acquisition reaches as far as its base's (witnessed: a sieged
   tank's turret re-acquiring in Turret Attack's `update_attack_target`, Pole Star frame 14175,
   `polestar-f14095`).
6. **Arc**: `f` = the attacker's subunit if it is a subunit type, else the attacker. If `f` cannot
   turn (unit flag 0x10000 clear), drop unless `unit_target_in_attack_angle(f, ground weapon of
   f's type, candidate position)` (circular distance between `f`'s facing and the
   direction to the candidate, `<= weapons.dat attack angle`). The ground weapon is used even for
   an air candidate. **For a Lurker `f` the function writes `f`'s facing to that direction and
   passes.**
7. `ai_should_ignore_target`: computer owners only (a ground attacker out of range
   of a candidate with unit flag 0x80).
8. Bucket by priority (below). A bucket holds 16; **a 17th candidate of the same priority is
   dropped**, whatever its distance.

There is no test for dark swarm, disruption web, stasis on the candidate, hallucination or
burrowed state beyond what `can_attack_unit` and detection give.

**Priority** (inlined in the callback; also `unit_attack_target_priority`, same
result). `C` is the candidate, `S` the ranking subject:

1. `C` is a Bunker (0x7D): `S` = its first loaded unit if any, else `C`; skip to step 3. (The
   engine takes the first passenger slot that resolves, `unit-modes.md` 1.2 *(inferred)*.)
2. `C` is Larva, Egg, Cocoon or Lurker Egg (0x23, 0x24, 0x3B, 0x61): **5**, done.
3. `S` is a worker (units.dat flag 0x8): 2. Else `can_attack_unit(S, attacker, true)`: 0. Else
   `S` has no attack capability: 3 if `S` can move (unit flag 0x20000), else 4. Else 2.
   Attack capability (`unit_has_attack_capability`): a ground weapon (not for an
   unburrowed Lurker) or an air weapon on the type; a carrier with any interceptor; a reaver
   with a scarab inside; or a subunit with either weapon.
4. +1 if `S` is incomplete or `S != C` (a loaded bunker).
5. If the result is 0 and `S` has unit flag 0x8000 (cannot attack), 1.

So 0 is "can shoot back at me", 1 "could but is a loaded bunker or disabled-from-attacking", 2
workers and armed units that cannot hit the attacker, 3 unarmed movers, 4 unarmed buildings, 5
larvae and eggs.

**`pick_random_target(unit)`**, used by Hold Position, Tower Guard and Bunker Guard:
the same search and filter with `max = acq << 5`, +0x40 in a bunker (no sight-range rule),
and **`min = 0`**. In the first nonempty bucket: one candidate is returned; with `n >= 2`,
**draw source 0x13**, index `r % n` (unsigned, full 32-bit draw). A second copy of the same
search, `unit_pick_hangar_fallback_target`, is the hangar units' acquisition
(`special-units.md` 1.7).

**When acquisition runs**: only from the bodies of 2, each behind the order timer:

| Caller | Function | Cadence while idle |
|---|---|---|
| Player Guard (0x03), gated | `pick_auto_target` | timer reload 15, checked at gates: every 18 frames |
| Turret Guard (0x04), every frame | `pick_auto_target` | every 15 frames |
| Attack Move (0x0E), Patrol (0x98), gated | via `acquire_auto_attack_target` | every 18 frames |
| Hold Position (0x6B), Bunker Guard (0x05), Tower Guard (0x12), gated | `pick_random_target` | every 18 frames, only when not attacking |
| Attack Unit, Attack Fixed Range, Turret Attack, stationary attacks | `update_attack_target` (1.3) | every body run with flag 0x08000000 |

"Every 18 frames" assumes the gate is not re-phased: the timer is set to 15 when it fires, reads 0
at +15, and the next gate that sees it is +18.

### 1.3 Retargeting: `update_attack_target` and the previous attacker

**`update_attack_target(unit)`**. Nothing unless unit flag 0x08000000 is set, so a
commanded attack never switches target.

1. `best = 0x7FFFFFFF`, `sel = order target unit`. If `sel`: (computer: not enemies → return.)
   If `!can_attack_unit(sel, detect)`: `sel = none`. Else (computer: ignored → `sel = none`.)
   Else `best = priority(sel)`; if 0 and `unit_target_in_current_weapon_range(unit, sel)`,
   **return** (keep it); if 0 and out of range, `best = 1`.
2. Previous attacker `P`: if `!can_attack_unit(P, detect)`, or not enemies, (or computer-ignored),
   clear `P`. Otherwise `p = priority(P)`, 1 if it was 0 and `P` is not in current weapon range;
   if `p < best` (signed): `sel = P`, `best = p`.
3. If `sel` is none or `best != 0`: (computer: `ai_update_attack_target`; return if it acted.)
   `c = pick_auto_target(unit)`; if `c` and `priority(c) < best`, `sel = c`.
4. If `sel` exists and `!can_attack_unit(sel, detect)`, return. Otherwise **order target unit =
   `sel`** (possibly none; the stored position is not touched), and if the raw subunit field is
   set and that unit's order is its type's attack-unit order or 0x6B, its order target unit too.

**In current weapon range** (`unit_target_in_current_weapon_range(unit, T)`; `T` =
order target if none given; no target at all → true): false if `T` is not visible to the owner
or is undetected (`unit_target_visibility_mask`). `w` = the subunit if a subunit type,
else the unit. Weapon: `T` in the air → units.dat air weapon of `w`, else
`unit_ground_weapon_id(w)`; `>= 0x82` → false. False if `minr != 0` and `w` is within `minr` of
`T`. Else `unit_target_in_range(w, get_attack_range(unit, weapon), T)` (1.1, with the moving
lead of `w`). Both distance tests go through `unit_is_within_distance_of_unit`,
which **measures a subunit from its base unit's collision box**, so a turret's range and
minimum range are taken from the hull; only the moving lead is the turret's own. The same
redirect is in `unit_collision_rect_distance` and its point form,
which `do_attack` and `unit_try_stationary_attack` use for their range tests; `get_attack_range`
there takes the turret itself. Witnessed: a tank-mode turret firing as its hull stops, Pole Star
frame 10593 (`polestar-f10495`).

**Previous attacker writes** (`unit_was_hit`, called by the damage code of
`weapons.md`; the decision is recorded here because Player Guard consumes it). With attacker `A`
of another player: `last_attacking_player = A.player`; (computer: previous attacker set if empty,
AI hook); reveal `A` to the victim's owner if asked and `A` is detected (at `A`'s own position); `A`
in a bunker → `A` = its related unit =
the bunker. Then if `should_switch_attack_target(V, V.previous_attacker, A)` (`A` is
not the current one and is an enemy; true if there is none, or it cannot be attacked, or it is no
enemy, or `A` is in current weapon range and the current is not):

- Larva: nothing.
- Burrowed, not irradiated, not a Lurker: unburrow if burrowable (`begin_unburrow`).
- A building, or a non-worker that `can_attack_unit(V, A, detect)`: previous attacker = `A`
  (and the turret's, with its last attacking player).
- Otherwise, unless a burrowed Lurker: a flee move (`find_reachable_position_near_target`, order
  0x06) under conditions not fully read (8).

Then, for a non-computer victim: every unit found by the border query of
`[x - 0x60, y - 0x60, x + 0x60, y + 0x60]` around `V`, in result order, that is not `V`, has `V`'s
player, is not arbiter family, not a worker, not burrowed, has attack capability and passes
`should_switch_attack_target(it, its previous attacker, A)`, gets previous attacker = `A` (and
its turret).

**Retaliation** (`retaliate_against_previous_attacker`, inlined in Player Guard and
Turret Guard): non-computer unit with previous attacker `P`: if enemies and
`can_attack_unit(P, detect)`: `attack_unit(unit, P, true, false)`, unit flag |= 0x8, done;
otherwise clear `P`.

### 1.4 `attack_unit` and the auto-attack insertions

**`attack_unit(unit, target, auto, mode)`**:

1. A target Interceptor (0x49) with a hangar parent is replaced by the parent.
2. `issue_immediate_order_targeting_unit(unit, units.dat attack-unit order, target)`: the full
   activation of `orders.md` 1.4, including the turret mapping.
3. `auto`: unit flag |= 0x08000000, and the same on the unit in the raw subunit field.
4. If the unit has a subunit-type subunit: issue it **again**, immediately, its own attack-unit
   order on the target (so the turret is activated twice in the same call), and with `auto` set
   0x08000000 on it and on its raw subunit field (the parent).
5. The sieged tank's tail (engine `ai_sieged_tank_out_of_range`,
   `orders/siege.rs`): nothing unless the unit has AI (any kind), is 0x1E, is not in Tank Mode
   (0x63) and the target (after step 1) is not `unit_target_in_current_weapon_range` (beyond the
   range or inside the minimum one). Then, without
   `unit_has_nearby_attackable_enemy_in_weapon_range` (in the ±0x200 border box
   around the unit, another unit, an enemy, not invisible to it, `can_attack_unit(detect)` and
   in current weapon range): immediate Tank Mode (0x63) and, queued (not clearing), units.dat's
   attack-unit order of 0x05 (Stay In Range 0x15) on the target (`scn-ai-tank-unsiege` f8: a
   map guard placed sieged acquires a Zergling beside it, is a tank again at 116 and fights
   it). With one: `mode` 0 → `ai_update_attack_target(unit, 1, 1, 0)`, which passes its mode
   back to `attack_unit` (`scn-ai-tank-retarget` f8: with a Drone in range the tank keeps its
   Watch Target on the Zergling and stays sieged); `mode` 1 →
   `ai_request_detection_for_invisible_target(unit, target)` (`computer-ai-military.md` 7.7;
   built, reports "a computer Siege Tank's detection request": a mode-1 retarget must have
   chosen another target that is out of range too). Every direct caller passes `mode` 0; only
   `ai_update_attack_target` passes its own.

The attack-unit order is 0x0A for most units, 0x0B Lurker, 0x15 Goliath, Siege Tank and Shuttle,
0x16 turrets, 0x64 sieged tank, 0x13 Missile Turret, Photon Cannon and Sunken and Spore Colony,
0x35 Carrier, 0x3B Reaver, 0x40 Interceptor.

**`acquire_auto_attack_target(unit, order)`**, Attack Move's acquisition:
acquisition range 0 → nothing. (Computer → `ai_update_attack_target`.) `t = pick_auto_target`;
none → nothing. Else `stop_moving`; prepend `order` with the current target (point and unit);
insert the attack-unit order targeting `t` before the new head;
`unit_begin_next_queued_or_idle_order_clearing_flag_1000`; unit flag |= 0x08000000 on the unit
and its raw subunit field.

**`attack_move_publish_destination_and_retaliate(unit, order)`**, returning whether
the caller should continue: state 0: `set_unit_move_target_position(order target)`; failure →
false; state = 1. Previous attacker `P` present, enemy, not hidden, not invincible and not
invisible to the unit (**no weapon test**): (computer → AI.) `stop_moving`, prepend `order` with
the current target, insert the attack-unit order on `P` before the head, clear `P`, begin next
(clearing 0x1000), flag 0x08000000 on unit and subunit field, false. Otherwise true.

### 1.5 The attack decision

**`do_attack(unit, 5)`**: `reset_last_bullet_spawner`; nothing if unit flag
0x8000. Target in the air: air weapon (units.dat, own type), cooldown index 2 (+0x72),
animation 6 (AirAttkRpt). Else (or no target unit): ground weapon (0x82 for an unburrowed
Lurker), index 1 (+0x71), animation 5 (GndAttkRpt). Then:

**`do_attack_main(unit, idx, w, anim)`**:

1. `w == 0x82`: nothing (no wait cap either).
2. Cooldown `c = unit[+0x70 + idx]` not 0: if `wait > c - 1`, **wait = c − 1**. Nothing else.
3. Flingy flag 0x8 set (an attack animation has not reached `GotoRepeatAttack`): nothing.
4. `d` = box to box to the order target unit, or box to point to the order target position.
   Refuse if `minr[w] != 0 && d < minr[w]`, or `d > get_attack_range(unit, w)`, or pathing flag
   0x2 set.
5. **Arc**: if the flingy facing target differs from the flingy position, `dir` = direction from
   the sprite position to the facing target. A Lurker sets its facing to `dir` and passes.
   Otherwise refuse if the circular distance between facing and `dir` exceeds `attack angle[w]`,
   and in that case **wait = 0** (try again next frame).
6. **Fire**: flingy flag |= 0x8; `c' = (u8)(unit_weapon_cooldown(unit, w) + (draw(0x0C) & 3) - 1)`
   (`unit_weapon_cooldown` is `unit-timers.md` 3.7, clamped 5..250 before the jitter, so `c'` is
   4..252); **both** cooldowns = `c'`; `unit_set_iscript_animation(unit, anim, force = 1)`, which
   steps the sprite's images inline. The repeat request becomes GndAttkInit or AirAttkInit unless
   the image is already in that attack's init or repeat animation (`iscript.md` 6.1 step 4).

The order wait is set to 8 at the gate before the body runs, so step 2 makes the next gate fire
on the frame the cooldown reaches 0.

**`unit_try_stationary_attack(unit)`**, for units that do not move to attack;
returns "still attacking":

1. No order target unit → false. `update_attack_target`. False unless
   `unit_can_see_order_target` (visible and detected) and `can_attack_unit(detect)`.
2. Order target position = target position. A unit with a subunit-type subunit → **true** here
   (the turret does the firing).
3. Air target: air weapon, animation 6, air cooldown; else `unit_ground_weapon_id`, 5, ground.
4. Cooldown `c != 0`: wait = `min(wait, c - 1)` as in 1.5 step 2; true.
5. Flingy flag 0x8 → true.
6. `d` box to box; `d < minr` (when nonzero) or `d > range` → false. No pathing test.
7. Arc to the order target position (not the facing target): outside → if the unit can turn,
   **wait = 0**, true; else false.
8. Unit flag 0x8000 → false.
9. In a bunker (unit flag 0x20, `unit_is_in_bunker`): a lone sprite for player 0 at
   the unit's position plus entry `k = (facing + 16) >> 5 & 7` of the attack overlay (kind 0) of
   the **Bunker's** main image (through the unit's related unit), x negated if that image is
   flipped: sprite 0x179 with images facing `(k * 2) << 4`, or for the firebat family
   (`unit_is_firebat_family`: 0x20, 0x0A) sprite 0x17A facing
   `((facing + 8) >> 4 & 15) << 4` (still entry `k`); elevation the unit's sprite's + 1; then
   `update_visibility_point` on it. Nothing if the lone sprite pool is full.
10. `reset_last_bullet_spawner`; flingy flag |= 0x8; `c' = cooldown + (draw(0x0D) & 3) - 1` into
    both cooldowns; animation forced as in 1.5; true.

### 1.6 Closing in: `unit_update_attack_target_movement`

Attack Unit's movement step; returns whether to attempt the attack.

1. **Cannot attack the target** (`can_attack_unit(target, detect)` false, including no target):
   no target or flag 0x08000000 → `stop_moving`, `unit_begin_next_queued_or_idle_order`, false.
   Otherwise (commanded attack): a human-owned unit **prepends Move (0x06) to the target's
   position**, then begin next; false.
2. Order target position = target position; facing target = it.
3. **State 0**: `in = unit_target_in_current_weapon_range`. Not `in`:
   `unit_update_move_target_unit(target)` (`movement.md` 7.1); if that failed (computer hook only)
   stay in state 0 and return false. State = 1; return true (so the attack is tried in the same
   body even when out of range; it will be refused by range).
4. **State 1, in range** (`is_outside_attack_range` false: visible, and within
   `get_attack_range` with the moving lead; **no minimum-range test**; the weapon is the
   holder's air weapon against the air, else `unit_ground_weapon_id`, and **weapon 0x82 counts as
   in range at any distance**): Scourge (0x2F) →
   predictive pursuit (below), true; else `stop_moving`, true. (Scourge witnessed on Anthem from
   frame 11623, with its self-destruct, `weapons.md` 1.4; exact through 12300.) So the hangar
   units (Carrier 0x48/0x52 against anything, Reaver 0x53/0x51 against the ground) and the Queen
   family, which `can_attack_unit` lets attack with no weapon, head for the target in state 0,
   then `stop_moving` at the next run and stand with Attack Unit (hangar units witnessed on
   `scn-hangar-attack`; the Queen family by reading). The same test makes such a unit a threat
   at any distance in `ai_can_target_attack_this`.
5. **State 1, out of range**:
   - Human: if flag 0x08000000 and not 0x8, the unit is not in the air and the target is: give up
     (`stop_moving_and_reset_target_waypoint`, begin next, false). Else if
     `unit_move_target_reached_state == 2` (at its move target and immovable, unit flag 0x80000):
     give up the same way.
   - (Computer: AI pathing and retarget.)
   - Chase: Scourge, or a ground weapon whose weapons.dat flingy is 0 (melee), →
     `unit_update_pursuit_target_with_prediction`; no ground weapon or a projectile weapon →
     `unit_update_move_target_unit_if_ready`. False.

**`unit_update_move_target_unit_if_ready(T)`**: move-target update timer not 0 →
true. `T` visible to the owner (sprite mask) or within 0x1C0 box to box →
`unit_update_move_target_unit(T)`. Else if reached state is 1 → begin next queued or idle, false;
else true.

**Predictive pursuit**: `T` not visible or detected, or not moving (flingy 0x2) →
the above. Else `p = T.pos + (direction vector[T.movement_direction] × 3 × stopping distance of
the unit) >> 8` per axis (`flingy_direction_speed_components`), used if both coordinates are
below the map size in pixels (unsigned), else `T.pos`; then `unit_update_move_target_position`
unless the update timer is not 0.

Read again: "visible" is `unit_target_visibility_mask`, the target's sprite
visibility bit for the pursuer's owner unless the target is invisible to it; the stopping
distance is the pursuer's own; the components are `(v × 3d) >> 8` and the offset added is that
`>> 8` again (so pixels); the timer test is `unit_update_move_target_position_if_ready`.
Witnessed: Zerglings chasing Probes (`anthem-long`, from frame 3501, every dump
through frame 3700), and their `AttackMelee` hits (`apply_melee_weapon_damage`: the
ground weapon, or 0x82 for an unburrowed Lurker; `(damage + bonus × upgrade level) << 8` as
`u16` sums, divisor 1, the attacker's facing; a hallucination goes to `hallucination_hit`): the
Probes' hit points and shields match every dump from 3800 to 5100.

### 1.7 Order bodies

"Begin next" is `unit_begin_next_queued_or_idle_order` (`orders.md` 1.4). Facing writes go
through `flingy_set_facing_target`, which stores only on change.

**Attack Unit (0x0A)**, `order_attack_unit`, gated. A computer's unit whose order
target is not a building (or that has none) first runs `ai_try_return_home(unit, 0)`
(`computer-ai-guards.md` 7): a guard off home takes Computer Return and the body ends.
`update_attack_target`; `unit_update_attack_target_movement`; if it returned true, a unit with
AI may stim (`try_ai_stim_against_order_target`: a Marine or Firebat with a target,
no speed boost, displayed hit points at least half its maximum, the target able to hit it and in
its current weapon range, Stim Packs usable and the target's health at least 100:
`try_activate_stim`, its sound's draw included), then `do_attack(unit, 5)`.

**Attack Fixed Range (0x0B)**, gated (Lurker's attack order). Witnessed: Lurkers from TvZ frame
14080 (`tvz-long`); the Lurker's facing writes below are the byte at +0x39 only, no movement
direction and no image refacing. `update_attack_target` (computer: target = `pick_auto_target`).
Target present → order target position = its position. `!can_attack_unit(detect)` → begin next. In
current weapon range → facing target = order target position, `do_attack(5)`. Otherwise human →
begin next (computer → Attack Move at the order target position).

**Attack Move (0x0E)**, gated. `attack_move_publish_destination_and_retaliate`
(1.4); stop if false. Order timer not 0 → return; timer = 15. At the move target (reached state
1 or 2) → begin next. Else `acquire_auto_attack_target(unit, 0x0E)`. So arrival is only checked
on acquisition frames.

**Player Guard (0x03)**, gated (`orders.md` 1.6.3): retaliation (1.3); order timer
not 0 → return, else 15; a subunit type copies its parent's facing target; acquisition range 0 →
return; `pick_auto_target` → `attack_unit(unit, t, true, false)`.

**Turret Guard (0x04)**, **every frame**: facing target = the parent's facing
target; retaliation; order timer gate (15); again the parent's facing target; acquisition range
0 → return; `pick_auto_target` → `attack_unit`. The turret acquires on its own, with its own
range, while the parent may be idle.

**Turret Attack (0x16)**, **every frame**. `update_attack_target`; target position
copied. Cannot attack the target, or it is not visible or detected → issue Turret Guard
immediately. Then the **siege decision** (engine `ai_turret_sieges`,
`orders/siege.rs`): the turret is a tank-mode turret (0x06), its parent (the raw subunit field)
has AI (any kind: a Use Map Settings map guard takes it), `check_tech_use_requirements(Tank Siege
Mode, turret's player, parent)` is 1, `unit_can_see_order_target(turret)`, and the target is in
range of units.dat's ground weapon of 0x1F (the sieged turret) but not of 0x06's, both
`unit_target_in_range(parent, get_attack_range(turret, w), target)` (the turret's range bonuses,
the parent's box and moving lead), and is not a critter (`unit_is_critter`: 0x59,
0x5A, 0x5D to 0x60). Then: turret immediate Nothing (0x17), turret queued (not clearing) the
attack-unit order of 0x1F (Turret Attack, which Nothing takes at once) with no target, parent
immediate Siege Mode (0x62), parent queued (not clearing) the attack-unit order of 0x1E (Watch
Target 0x64) on the target; return. No campaign flag, no script and no command is involved: a
map's computer tank with no script sieges by itself (`scn-ai-tank-siege` f65: 0x62 with 0x64
queued on a walking Drone, sieged at 76, Watch Target taken at 140 and the Drone killed;
`scn-r3-ai-tank-siege`, the round 3 seeds 1211 and 1220). In current weapon range → facing
target = order target position, and if the parent is not moving (its flingy 0x2 clear)
`do_attack(5)` with the turret's own weapon and cooldowns. Out of range: if the parent's order is
not its attack-unit order → Turret Guard; else if the parent's right-click action is 3 → Turret
Guard; else face and attack as above (the attack is then refused by range).

**Stay In Range (0x15)**, gated (the attack order of the Goliath, the tank-mode Siege
Tank, the Shuttle and the Overlord; the last two cannot attack, so a targeted Attack walks them to
the target: witnessed for an Overlord at Anthem frame 13899, `anthem-long`). No target →
`stop_moving_and_reset_target_waypoint`, begin next. Target position copied. Cannot attack →
with neither flag 0x08000000 nor a computer AI, prepend Move (0x06) to the target position; begin
next. `in = unit_target_in_current_weapon_range`. State 0: not `in` →
`unit_update_move_target_unit`; on `in` or success, state 1 and go straight to the facing tail
below (**no stop on the first run**: a unit already in range keeps its move target and walks on;
witnessed on tank-mode Siege Tanks ordered to attack while moving, Pole Star frame 12007), else
return. State 1: `in` → stop and reset waypoint; else `unit_update_move_target_unit_if_ready`,
returning if false. Then, for Goliath (0x03) and
Alan Schezar (0x11) not moving: if `|(i8)(dir_to_target - facing)| >= 0x20` (-0x80 counts as
0x80), facing target = target position. The parent never fires; its turret does.

**Watch Target (0x64)**, gated (sieged tank's attack order). If the target exists,
can be attacked, and is in current weapon range or the unit's right-click action is not 3: keep
watching. Otherwise `unit_begin_idle_order_at_position_if_queue_empty(order target position)`
(with an empty queue, the return-to-idle order at that point with order flag 1;
then activate).

**Hold Position (0x6B)**, gated. State 0: `stop_moving_and_reset_target_waypoint`,
flag 0x08000000 on unit and raw subunit field, state 1. Then `unit_try_stationary_attack`: true →
facing target = order target position unless the unit has a subunit-type subunit that is not of
the Goliath family. False → order timer not 0: nothing; else timer 15, **order target unit =
`pick_random_target`** (possibly none), and if one was found **wait = 0**.

**Hold Position 0x6C, 0x88** (inline): state 0 stops exactly like
`stop_moving_and_reset_target_waypoint`, state 1; then as Nothing (activate a non-empty queue).
No acquisition.

**Tower Guard (0x12)**, gated (Missile Turret, Photon Cannon, Sunken and Spore
Colony idle). Disabled or order timer not 0 → return; timer 15; order target unit =
`pick_random_target` (stored even when none); found → issue Tower Attack (0x13) on it
immediately, flag 0x08000000 on unit and subunit field.

**Tower Attack (0x13)**, gated. Disabled, or `unit_try_stationary_attack` false →
begin next. Else `unit_update_move_target_position(own position)`, facing target = order target
position.

Tower Guard's idle timer and acquisition are witnessed on a Photon Cannon from Pole Star frame
7137 (`polestar-long`, `polestar-f7095`, exact through 7300). Turret Guard, Turret Attack, Stay
In Range and `attack_unit`'s second issue to the turret are witnessed on tank-mode Siege Tanks
from frame 7688 (`polestar-long`, exact through 9100, every 100 frames). Hold Position (0x6B,
from the command at 9186, with the orders.dat program's 0xFF1D "has a right-click action") on
tank-mode Siege Tanks, exact through 9300.

**Bunker Guard (0x05)**, gated, hidden units (`orders.md` 1.7). Any other unit
returns with no write; the body runs for `unit_is_marine_family` (0x00, 0x14),
`unit_is_ghost_family` (0x01, 0x10, 0x63, 0x64, 0x68) and
`unit_is_firebat_family` (0x20, 0x0A): flag 0x08000000 on the unit and on the unit
in its raw subunit field; `unit_try_stationary_attack` → facing target = order target position;
else the timer gate and `pick_random_target` as in Hold Position.

Hold Position's facing write on a true stationary attack is skipped only when the unit has a
subunit-type subunit (`unit_is_subunit`) and the unit itself is not of the Goliath
family (`unit_is_goliath_family`: 0x03, 0x11).

**Patrol (0x98)**, gated. Witnessed from frame 5714 of `tvz-long`: the re-issue with
the return leg queued, and the legs swapping at each end. Retaliation is witnessed frame by frame
by `tvz-f9110` (frame 9211), and the Medic's heal search, which no corpus replay reaches, by the
scenario `medic-patrol` (`docs/scenarios.md`). Acquisition (step 7) has no witness of its own.

1. State 0 with a queue head that is not 0x98: issue Patrol immediately with the current target,
   then append Patrol at the unit's own position; return. (The re-issued Patrol runs next gate.)
2. State 0: `set_unit_move_target_position(order target)`; failure → return; state 1.
3. Previous attacker present, enemy, not hidden, not invincible, not invisible to the unit: insert
   Patrol (current target) before the head, insert the attack-unit order on it before that, clear
   it, begin next (clearing 0x1000), flag 0x08000000 on unit and subunit field. No `stop_moving`.
4. Order timer not 0 → return; 15.
5. Medic (0x22) with no order target unit and a `find_medic_heal_target`: as step 3 with order
   0xB0 on that unit (the previous attacker is cleared too).
6. At the move target: append Patrol at the order target position if reached state is 2, else at
   the unit's position; begin next (clearing 0x1000).
7. Acquisition range 0 → return. `pick_auto_target`; found → as step 3 with that target.

**Follow (0x31)**, gated. No target → begin next. (Computer HP test.) State 0:
`set_unit_move_target_unit`, failure → return; a Nydus Canal (0x86) target this unit can enter →
issue 0x2F; a Shield Battery (0xAC) that can recharge it → issue 0x42; else state 1. Then the
order timer gate with reload **7**: enemies and attackable → issue Guard (0x02) immediately. Not
in the air and not in the target's pathing group → stop and reset waypoint. A rescuable target
(player type 3 or 4) not within 1 → `set_unit_move_target_unit`. Not within 0x60 →
`unit_update_move_target_unit_if_ready`. Within 0x60: a landed building target (unit flag 0x2) or
a non-empty queue → begin next; else stop and reset waypoint.

`unit_can_enter_nydus_canal(unit, canal)`: the canal is completed and has a
completed exit (+0x128), the owners match, and the unit is a Zerg (`unit_race` 0) ground unit
(unit flag 0x4 clear). `can_shield_battery_recharge` is `spells-protoss.md` 1.11. Only a target
that qualifies leaves Follow; a canal or battery that does not is followed like any unit. The
Nydus branch issues 0x2F (`order_enter_nydus_canal`, then
`teleport_unit_through_nydus_canal`; `unit-modes.md` 1.8). Witnessed: a Lurker
following an exit-less canal (`nydus-f27150`, frame 27183, exact through 27300); units following a
canal with a completed exit and entering it (`nydus3-f18445`, eighteen of them from 22359); the
battery branch by the 1.11 witnesses.

**`order_obscured_target`** (0x09, 0x1C, 0x23, 0x36, 0x3C, 0x50, 0x72), gated. State
0: a unit that can move sets its move target to the order point (state 1 on success); one that
cannot goes to state 1 directly. State 1: when the point's tile is visible to the owner,
`find_unit_in_square_0x60` (border query of half-size 0x60, first unit of the
remembered fow type whose placement box contains the point: `(w/2 - px + ux) <u w` per axis).
Found: the orders.dat obscured order (0x08 → 0x0A via the attack-unit column, which also
prepends the turret's attack order and activates it; 0x1B, 0x22, 0x35, 0x3B, 0x4F, 0x71) is
prepended on it. Found or not, begin next. While the tile is not visible, nothing, including no
arrival test. Witnessed: Hydralisks attacking a fogged unit, Dragon's Lair frame 9547
(`dlair-long`).

### 1.8 Specified elsewhere (table only)

| Order | Function | Summary |
|---|---|---|
| 0x14 Vulture Mine | `order_spider_mine` | `special-units.md` 1.2 (states 0 to 2 also `unit-modes.md` 1.11) |
| 0x84 Place Mine | `order_place_mine` | `special-units.md` 1.2 |
| 0x86 Sap Unit | `order_sap_unit` | `special-units.md` 1.3 |
| 0x87 Sap Location | `order_sap_location` | `special-units.md` 1.3 |
| 0x05 Bunker Guard | `order_bunker_guard` | 1.7 |
| 0x32/0x38/0x39, 0x34, 0x35, 0x37 | carrier orders | `special-units.md` 1.7, 1.8 |
| 0x3A/0x3D/0x3E, 0x07, 0x3B | reaver orders | `special-units.md` 1.7, 1.9 |
| 0x40, 0x45 | interceptor attack, return | `special-units.md` 1.10 |
| 0x41 | `order_scarab_attack` | every frame; `special-units.md` 1.11 |
| 0xAF, 0xB0..0xB3 | medic orders | `spells.md` 2.1 |
| 0x9C..0xA0, 0xA3 | computer AI orders | `orders.md` 1.9; `computer-ai-towns.md` 3.3, 3.7; `computer-ai-military.md` 4.6; `computer-ai-guards.md` 7 |
| — | `ai_update_attack_target` | computer retargeting, `computer-ai-military.md` 5.1 |

## 2. State

Per unit, owned or written here: ground and air cooldowns (+0x71, +0x72); previous attacker
(+0xB8); last attacking player; unit flags 0x8 and 0x08000000; flingy flag 0x8; the order target
unit and position, facing target and order wait as written by the bodies above.

Per game, derived: `acq[228]` (1.1), computed at game start from units.dat and weapons.dat.

Scratch: the six bucket counts and the 6 × 16 candidate array, the search min and max
(`attack_target_search_*`), cleared or set by every search. Not state.

## 3. Ordering and RNG

### 3.1 Draws

| Source | Where | When |
|---|---|---|
| 0x0C | `do_attack_main` | every fire through `do_attack` (Attack Unit, Fixed Range, Turret Attack, interceptors) |
| 0x0D | `unit_try_stationary_attack` | every stationary fire (Hold Position, Tower Attack, Bunker Guard) |
| 0x13 | `pick_random_target` | the first nonempty bucket holds 2 or more |
| 0x1D | `order_guard` | `orders.md` 3.1 (Follow issues Guard) |
| iscript | attack animation request, run to idle at each activation, bunker flash sprite | inline steps (`iscript.md`) |

No draw in `pick_auto_target`, the filter, `update_attack_target`, `attack_unit` itself, the
movement step, Attack Move, Patrol, Follow, Stay In Range, Watch Target or the turret orders
other than through `do_attack`. The `rdtsc` code inside `do_attack_main` is
anti-tamper: both branches rejoin before the fire.

### 3.2 Order within a frame

- Acquisition sees unit positions and finder order as of the attacker's order step: units
  earlier in the active list have already moved this frame (`kernel.md` 3.2).
- `attack_unit` activates at once (wait 0), but the attack body runs at the **next** gate, the
  following frame, because the gate already fired this frame. Every-frame turret orders run
  their new body in the same call only if activated from an every-frame body (`orders.md` 1.5).
- The fire draw happens in the order step, before the unit's iscript step; the animation's first
  inline step happens inside the draw's call.
- A parent's order runs before its turret's; the turret reads the parent's flingy flags of this
  frame.

### 3.3 Worked sequence: an idle human unit meets an enemy

Unit `U` (say a Marine, `acq` 4, max 128, ground weapon range 128) in Player Guard, enemy `E`
moving in. `G` is the gate frame at which Player Guard reads order timer 0 with `E` within 128
box to box and visible.

| Frame | What happens |
|---|---|
| before `G` | Gates every 9 frames; at each, Player Guard returns while the order timer is not 0. The last scan was at `G − 18` (or `E` was not yet in range then). |
| `G` timers | Cooldowns and order timer decrement (`orders.md` 1.5). |
| `G` gate | Wait read 0 → 8. Player Guard: no previous attacker; timer 0 → 15; `pick_auto_target`: border query of half-size 192, filter, priority 0 for an armed `E` that can hit `U`, nearest center. `attack_unit(U, E, true)`: activation of 0x0A (wait 0, update timer 0, flags 0x8 and 0x08000000 cleared, state 0, target `E` and its position, previous attacker cleared, run to idle); flag 0x08000000 set. |
| `G` iscript | Unchanged (idle). |
| `G + 1` gate | Wait 0 → 8. Attack Unit: `update_attack_target` keeps `E` (priority 0, in range) or rescans. Movement state 0: target position and facing target = `E`; in range → state 1, attempt. `do_attack`: cooldown 0, flag 8 clear, range and pathing pass. Arc: facing within the weapon's angle of `E` → **fire at `G + 1`**: flag 8, draw 0x0C, both cooldowns `c'`, GndAttkRpt → GndAttkInit started inline. Outside the arc: wait = 0, and the test repeats every frame `G + 2, …` while movement turns `U` toward its facing target; it fires on the first frame within the arc. |
| after firing | Wait is capped to `c' − 1` at that gate, so the next gate is the frame the cooldown reaches 0. In between, the iscript's attack opcode fires the weapon (`weapons.md`) and `GotoRepeatAttack` clears flag 8. At each gate: state 1, `is_outside_attack_range` false → `stop_moving`, `do_attack`. |

Out of range at `G + 1` (a melee unit, max 96 for acquisition but weapon range ~15): state 0
calls `unit_update_move_target_unit(E)` and goes to state 1; the attack attempt is refused by
range (no wait change). Each later gate (every 9 frames) re-runs the chase (predictive pursuit for
melee weapons); the first gate at which `E` is within weapon range stops `U` and fires.

## 4. Observability

- Previous attacker, last attacking player, unit flags 0x8 and 0x08000000, flingy flag 0x8,
  cooldowns and the order target are synced unit state.
- The order target **position** of Attack Unit, Stay In Range and the stationary attacks tracks
  the target only when the body runs (every gate), and `update_attack_target` changes the target
  unit without touching the position until then.
- The acquisition buckets are observable only through the target chosen: finder order decides
  ties and the 16-per-bucket cap.
- `acq[]` is visible only through acquisition, but it differs from units.dat for most units.
- The attack arc retry (`wait = 0`) makes the order body run every frame while turning; each run
  calls `update_attack_target`, which may run a full `pick_auto_target` when the current target's
  priority is not 0.

## 5. Limits and failure

- A bucket holds 16; extra candidates of that priority are silently ignored, even nearer ones.
- The search half-size is `(i16)(max + 0x40)`; with stock data `max` is at most
  `(12 + 3 + 2) × 32` and cannot overflow.
- `acq[i]` is a byte; `range >> 5` of a stock weapon is at most 12.
- `do_attack_main` with weapon 0x82 does nothing, not even the wait cap: a unit commanded to
  attack a target it has no weapon for is stopped earlier by `can_attack_unit`.
- `unit_try_stationary_attack` does not test for weapon 0x82; `can_attack_unit` has already
  established it for the same target class.
- `get_attack_range` reads EUD memory for weapon ids from 0x82 up when EUD play is on; outside
  scope.

## 6. Differences from OpenBW

- **Acquisition range fixup**: both raise `acq` to weapon range at load, but SC:R reads the
  subunit's raw `acq` and discards the parent's own (OpenBW the same, via `turret_unit_type`), and
  runs it in `init_units` for every game. Matches.
- **Bonuses gated on Brood War**: SC:R gives Fenix Dragoon (0x4E) and Alan Schezar (0x11, 0x12)
  their acquisition and weapon range bonuses only with the Brood War flag, and Alan's only for
  weapon 0x0A; OpenBW unconditionally.
- **Computer-only paths** absent from OpenBW: sight range as acquisition range, Scourge
  highest-HP choice, `ai_should_ignore_target`, Arbiter refusal in `can_attack_unit`, the siege
  tank logic in `attack_unit` and Turret Attack, AI retargeting in `update_attack_target` and the
  movement step, the computer prelude of `unit_was_hit`.
- **Stationary fire draw source** is 0x0D in SC:R; OpenBW's `try_attack_something` uses 12.
- **Lurker** in `unit_target_in_attack_angle`: SC:R writes the facing and passes; OpenBW raises
  "unreachable".
- **`attack_unit`** issues the turret's order a second time after the activation already mapped
  it; OpenBW sets each once. Observable only through the second run to idle and activation.
- **Previous attacker** checks in `update_attack_target` run can-attack, then enemy (then AI);
  OpenBW tests can-attack and enemy together. Same result for humans.
- **Watch Target** and **Turret Attack** test the right-click action 3 where OpenBW tests
  `unit_is_immovable_attacker` *(inferred equal)*.
- **`unit_was_hit`**'s flee branch reads an orders.dat column, `guard_ai_unit_at_home` and a cover
  score; OpenBW uses the order's `unk11`, `u_can_move` and the dodge chance. Not resolved (8).
- Matching: the priority function (OpenBW checks Larva and eggs on the bunker's occupant, SC:R on
  the bunker, equal because occupants are never eggs), the filter order and min/max rules,
  the tie-breaks, `update_attack_target`'s shape, the movement step and its give-up rules, the
  cooldown jitter `(draw & 3) − 1` with source 0x0C, the wait cap, the arc retry, Attack Move,
  Fixed Range, Patrol, Follow, Stay In Range (Goliath facing), Hold Position (source 0x13),
  Tower Guard and Attack, Turret Guard.

## 7. Design notes

- The engine derives `acq` on demand from the static units.dat and weapons.dat tables
  (`acquisition_range`, `orders/idle.rs`) rather than storing `acq[]`.
- Acquisition is the dominant cost of idle armies. The order timer means a unit scans at most
  every 15 or 18 frames; a coarse per-player occupancy grid can prove a scan empty before the
  finder query (`subsystems.md`). Any shortcut must keep finder order for ties and the
  16-per-bucket cap.
- `acquisition_best_bucket` skips the border query when the finder's domain-split occupancy counts
  (`unit-finder.md` 8, `may_hold_mask_domain`) show no unit of an enemy owner and attackable domain
  (ground, air, or both) near its rectangle. That is exact: a candidate that is not an enemy or
  cannot be attacked is always dropped, every test made before that one is free of effects (the
  Lurker's facing write comes after it), the query makes no draws, and past the generation window
  it changes nothing either. The enemy keys are the players not allied to the searcher, plus key 12
  (a player-11 unit judged by another player's sprite) always; inside the window the query always
  runs. Past the window, the common path streams matching enemy units directly through
  `Finder::border_each_active_while` using the 3-bit folded `key_bucket` stored inline in each
  `NarrowEdge`, keeping only the best non-empty priority bucket (`best_prio`) and stopping early
  as soon as priority-0's 16-slot bucket is full (since no later candidate can enter bucket 0 or
  beat it). After that scan, and at the early exit, debug builds walk the unkeyed border query
  (`Finder::border_each`) over the same rectangle: every unit in it must be counted under its
  `finder_key` (or under key 12 where that is 11, which a player-11 unit whose foreign sprite has
  gone keeps) and under its current flying domain, and no enemy that `can_attack_unit` accepts may
  have a stored key (`Finder::key`) outside the key mask the scan filtered by (none, at the early
  exit). The scan's early stop on a full priority-0 bucket is not what this checks.
- The arc retry and the cooldown cap make the wait the natural wake frame for an attacking unit.

## 8. Open questions

- `unit_was_hit`'s flee branch for human units (`guard_ai_unit_at_home`,
  `unit_existing_cover_score`, a table, `find_reachable_position_near_target`): when
  does a human worker or unarmed unit flee? Belongs with `weapons.md`.
- Whether alliance changes clear order targets in SC:R (OpenBW clears targets of orders that
  target enemies). As read, a human auto attack keeps a target that becomes allied:
  `can_attack_unit` has no alliance test and `update_attack_target` tests alliance only for
  computer owners.
- `get_unit_right_click_action`'s building adjustments were not re-read here (`commands.md` 4.2).
- A dense capture of an idle Marine engaging (frames `G`, `G + 1`, cooldown draw) would witness
  3.3 step by step.
