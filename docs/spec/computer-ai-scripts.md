# Computer AI: scripts

The script interpreter: the step over every script, one script's step, the state its opcodes
leak, and each opcode, numbered as section 5 of `computer-ai.md`, whose status and conventions,
and what is not built (`computer-ai-status.md` 2), apply here.

## 5. Scripts

### 5.1 `step_ai_scripts`

```
s = first_script
while s:
    next = s.next                     // taken before the step
    w = s.wait; s.wait = w - 1        // u32, wrapping
    if w == 0:
        if s.flags & 4: free s        // killed: freed without running
        else: step_ai_script(s)
    s = next
    if first_script == null: break
```

Newest first, whatever the owner. `wait N` resumes the script N + 1 frames later. A script
created during the walk is prepended behind the cursor and first runs on the next frame. A
killed script keeps its slot until its own wait next reads 0. Freeing clears no field, and moves
the head when the head is the script (not when its `prev` is null; on a well-formed list the
two agree), here and in `remove_ai_scripts_for_town`.

A step can free the script `next` names: Rscu (5.4) takes the player's units off the AI, its
town goes and the town's scripts with it. The engine marks the game `NonStock` ("an AI script
walk onto a freed script") when the walk comes to a freed script whose wait reads 0, and ends
the walk there; before that the walk changes nothing that is read. A walk longer than the pool
is `NonStock` too ("an AI script walk longer than the pool").

### 5.2 `step_ai_script`

A player of 8 or more takes the error path. Then, with the file the script's flag 1 names, **with
no opcode budget**: read the opcode at `pos` (requiring `pos < size` and `pos + 1 < size`),
advance, and dispatch; an opcode above 0x70 frees the script. Each operand read requires `pos <
size` and `pos + n < size` and advances first; a jump stores its target in `pos`. A case leaves
the loop by:

- **wait N**: `wait = N`, return;
- **block**: rewind onto the opcode (1 byte, or 4 for the `b u` waits), `wait = 30`, return; it
  runs again 31 frames later and repeats its side effects;
- **stop**: unlink, onto the free head, return (also a failed `start_town`);
- **the error path**: a position past the file, a unit operand of 228 or more, a `sharedvision`
  player of 12 or more, a town needed and missing. It builds an "Invalid AI script" message; what
  it does after that is in obfuscated code, unread. The engine marks the game non-stock and leaves
  the script; so does a script that runs 0x10000 opcodes without leaving.

The engine runs each file decoded at generation time (`computer-ai.md` 3.3): the instructions
reachable from every directory entry with a non-zero position and every `panic` position
(always in `aiscript.bin`, `computer-ai-towns.md` 2.13), following fall-through and every
jump-type operand (jumps, `call`, and the positions `expand`, `multirun` and `allies_watch`
start scripts at), each beside its byte offset. The position stays the game's byte offset at
every point above: past the opcode byte while an opcode runs, the next instruction's offset
after one (a wait included), the jump's target, or the opcode's own offset on a block. A step
looks its position up among the offsets, as does a `return`; a position that starts no decoded
instruction, which no stock script reaches, marks the game non-stock and leaves the script.

The generator fails unless every decoded instruction re-encodes to the file's bytes, no
reachable code runs off its file or lands inside another instruction, no reachable opcode is
above 0x70 and no reachable unit operand is 228 or more. So in stock play no operand read
passes the file and none of those cases comes up; the opcode above 0x70 and the unit error
path have no representation. Each file also has unreachable bytes, decoded as nothing.

Without AI state only the opcodes the ungated scripts and a neutral player's Rscu use run (0x00,
0x02, 0x24, 0x25, 0x27, 0x29, 0x4A, 0x55 to 0x58, 0x5A, 0x67); any other marks the game
non-stock and stops the script.

### 5.3 Leaks

- **One call/return slot for every script**: `call` stores the position after its
  operand there, `return` jumps to it and zeroes it. A nested call overwrites it; a return in
  another script takes it. Neither happens in the stock files: the generator checks that no
  `return` is reachable from where a script starts without passing a `call`'s target, and that
  the code from each `call`'s target to its `return` holds no other `call` and no opcode that
  waits, blocks or stops, so the slot holds the position after the same script's `call`.
- Slot reuse keeps flag bits 1 and 2 (`computer-ai.md` 3.3), so the free list's order and its
  slots' flags are state (`compare/ai.rs` compares both).
- `random_jump` draws once each time it runs, taken or not.
- A blocking `train` re-arms the pending unit every 31 frames until it has its count.

### 5.4 Opcodes

All 113 operand layouts match the community table (`b` u8, `w` u16, `u` a unit id u16 below
228, `j` a jump u16, `d` u32, `s` a NUL-ended string). The decoded form keeps each operand but
`debug`'s string, which only the UI reads; a `j` operand becomes the index of the instruction it
names. "Town" means a missing town takes the error path. An opcode not built is decoded with its
operands, reports its name (`computer-ai-status.md` 2) and continues as if it did nothing; one
built in part runs, and what it does not build reports itself.
Counts: *all* counts incomplete units (game +0x3234), *completed* (+0x5CF4), both
`[unit][player]`.

The built ones, and those built in part:

| Op | Name | Ops | Effect |
|---|---|---|---|
| 00 | goto | j | jump |
| 01 | notowns_jump | u j | all count 0: jump |
| 02 | wait | w | wait |
| 03 | start_town | | `computer-ai-towns.md` 1.1; failing, stop |
| 04 | start_areatown | | the town of the player's units in the area, `computer-ai-towns.md` 1.1; failing, stop |
| 05 | expand | b j | the town count ≤ b: `ai_script_try_expand` with mode b, `computer-ai-towns.md` 2.13 |
| 06 | build | b u b | town; count ≤ 30: a town request, kind 0 |
| 07 | upgrade | b w b | town; level ≤ 3 and id < 61: a kind 1 request |
| 08 | tech | w b | town; id < 44: a kind 2 request, count 1 |
| 09 | wait_build | b u | town; block (4) while the town has fewer than b completed |
| 0A | wait_buildstart | b u | town; the same, counting queued ones |
| 0B | attack_clear | | `ai_attack_clear(p, 1)` (`computer-ai-military.md` 6.4): attack force, attack region and attack time zeroed, every region in state 8 to 0 |
| 0C | attack_add | b u | b < 63: b copies of u + 1 from the first empty slot, to 63 |
| 0D, 0E | attack_prepare, attack_do | | `ai_attack_prepare(p, cx, cy, 1, 0)` (`computer-ai-attacks.md` 1); `attack_do` blocks (1) on 0 |
| 0F | wait_secure | | town; flag 0x1 clear: block (1) |
| 10 | capt_expand | | town; `propagate_ai_town_region_coverage(p, 0)` (`computer-ai.md` 6.9); no wait |
| 11, 34 | build_bunkers, build_turrets | | regions flagged 0x02 (0x10), `computer-ai-placement.md` 5; in no stock script, reports itself |
| 12, 35 | wait_bunkers, wait_turrets | | a region flagged 0x02 (0x10): block (1); in no stock script, reports itself |
| 13..16 | defensebuild_gg, ag, ga, aa | b u | b ≤ 10: b copies of u + 1 into list 0..3 from its first empty slot, to 20 |
| 17..1A | defenseuse_gg, ag, ga, aa | b u | the same into lists 4..7 |
| 1B..1E | defenseclear_gg, ag, ga, aa | | **lists k and k + 4** zeroed (k = 0..3): the build list and the use list |
| 1F | send_suicide | b | `computer-ai-attacks.md` 1 |
| 20, 21 | player_enemy, player_ally | | each unit the border query over the area finds (corners cut to 16 bits), of another player, neutral included, sets the owner's alliance towards its player to 0 or 2 (`set_relation_to_units_in_rect`); nothing else changes |
| 22 | default_min | b | default min strength |
| 23, 36 | defaultbuild_off, default_build | | flag 0x4 set, cleared: an idle producer's default army (`computer-ai-towns.md` 2.9) |
| 24 | stop | | stop |
| 25 | switch_rescue | | `remove_player_units_from_ai_lists`: the owner becomes rescuable (type 3) and allied (1) both ways with every player, itself included; then each of its units not removed or dying loses its AI (`ai_remove_unit(u, 0)`, the type already written, so the player no longer counts as a computer) and takes Rescuable Idle (0xA1) at once. Runs without AI data (a neutral player's Rscu) |
| 26 | move_dt | | each Dark Templar (0x3D) and Zeratul (0x4A) of the owner not removed or dying loses any AI and joins, forced, the military of the owner's region at the center (`assign_unit_to_ai_region_for_position`) |
| 27 | debug | j s | the string is UI only; jump |
| 29, 55, 56 | enter_bunker, enter_transport, exit_transport | | the owner's units (or transports) in the area each take Enter Transport into the nearest Bunker or transport, or Move Unload at themselves (`computer-ai-abilities.md` 4) |
| 2A | value_area | | the owner's region at the center, in a state below 5, goes to state 5 and then needs at least 200 ground and air strength (`activate_ai_region_at_position`) |
| 2B, 2C | transports_off, check_transports | | flag 0x8 set, cleared |
| 2D | nuke_rate | b | player below 8: the minutes between a Ghost's own nukes, PlayerAi +0x40A |
| 2E | max_force | w | the max region strength need (`set_ai_region_strength_limit`) |
| 2F | clear_combatdata | | `computer-ai-attacks.md` 1 |
| 30 | random_jump | b j | one draw; its low byte ≤ b: jump |
| 31 | time_jump | b j | elapsed seconds ≥ 60·b: jump |
| 32, 33 | farms_notiming, farms_timing | | flag 0x10 set, cleared |
| 38 | start_campaign | | flag 0x20 |
| 39 | race_jump | j j j | town; `computer-ai.md` 6.8 |
| 3C | groundmap_jump | j | town; `computer-ai.md` 6.8 |
| 3D | place_guard | u b | town (tested first); a guard record at the town's position, mineral or gas (`computer-ai-guards.md` 3) |
| 3E | wait_force | b u | as train, counting completed |
| 3F | guard_resources | u | a guard record at each free resource area without one near (`computer-ai-guards.md` 3) |
| 40, 41 | call, return | j; none | 5.3 |
| 43 | creep | b | town; flag 0x80 set if b is 4, else cleared |
| 44 | panic | w | panic script pos |
| 45 | player_need | b u | town; count ≤ 30: a request, kind 0, flag 1, priority 80 |
| 46 | do_morph | b u | as train, counting completed, never blocking |
| 48 | multirun | j | a new script at j for the player, with this one's area, file and town |
| 49 | rush | b j | `computer-ai-attacks.md` 8; no rush: jump |
| 4A | scout_with | u | nothing (the operand is not range-checked) |
| 4B | define_max | b u | build limit |
| 4C | train | b u | all count (siege pair together) < b: pending unit = u + 1, block (4) |
| 4E | wait_train | b u | completed (pair together) < b: block (4) |
| 50 | set_gencmd | | the area becomes the player's patrol area (`set_ai_patrol_target_area`); zero until set |
| 51 | make_patrol | | the owner's units that can move (status 0x20000) among those the border query over the area finds take Patrol (0x98) at once to the patrol area's center (`ai_patrol_units_in_area`) |
| 52 | give_money | | `grant_ai_emergency_resources`: minerals below 500 (signed) gain 2000, then gas the same |
| 54 | resources_jump | w w j | minerals ≥ w1 and gas ≥ w2 (signed): jump |
| 57, 58 | sharedvision_on, _off | b | b < 12; the owner's bit in player b's vision word |
| 59, 6D | nuke_location, nuke_pos | ; w w | the owner's first Ghost in Guard, Computer AI or AI Guard (`find_idle_unit_with_energy`, energy 0) and a silo with a missile it may launch (`find_player_nuclear_silo_with_nuke(ghost, 1, ghost)`), else nothing; Nuke Paint (0x7E) at once and the silo's missile related to the Ghost, with no nuke timer written. `nuke_pos` paints its point. `nuke_location` searches the map from the Ghost (`find_nearest_unit_with_search_state`) for the nearest enemy whose position is in the area, inclusive, and whose 0xC0 square scores 800, invisible or not; failing one, the last in-area enemy the search tested (in cursor order, not the nearest); failing that, the point `(l + r) / 2` |
| 5A | harass_location | | nothing (its table entry is the loop head) |
| 5C | guard_all | | `mark_ai_region_for_town_unit` for each of the player's units (`computer-ai.md` 6.3) |
| 5D | enemyowns_jump | u j | an active unit of the type whose owner p is not allied to: jump |
| 5E | enemyresources_jump | w w j | the **first** active unit p is an enemy of (`player_is_enemy_of_unit`: its owner, or its sprite's player for player 11's) names a player, its owner byte; that player's minerals ≥ w1 and gas ≥ w2 (signed): jump. No such unit: no jump |
| 5F | if_dif | b b j | mode 0: difficulty < v jumps, else difficulty > v |
| 60 | easy_attack | b u | difficulty 0 only: attack_add |
| 61 | kill_thread | | every active killable script gets flag 4, itself included |
| 62 | killable | | flag 2 |
| 63 | wait_finishattack | | a region in state 1, 2, 8 or 9: block (1); in no stock script, reports itself |
| 64 | quick_attack | | attack prepare, attack time `elapsed + 5 - 180`; in no stock script, reports itself |
| 65 | junkyard_dog | | the owner's units the border query over the area finds take Junk Yard Dog (0xBB, `orders.md`) at once (`order_player_units_in_rect`) |
| 66 | fake_nuke | | player below 8: the last launch time (+0x40C) = elapsed seconds + 1 (`start_ai_nuke_cooldown`) |
| 67, 68 | disruption_web, recall_location | | the owner's first Corsair (Arbiter) with Disruption Web's (Recall's) energy shown, in Guard, Computer AI or AI Guard, casts Disruption Web (0xB5) or Recall (0x89) at once at the area's center |
| 69 | set_randomseed | d | `game_random_seed` = d, **not** the synced LCG state. In play only ShieldBattery's state hash reads it (and the Create Unit trigger, which saves and restores it around 123456789); the dumps hold it as the RNG range's second word |
| 6A | if_owned | u j | all count non-zero: jump |
| 6B | create_nuke | | the player's first Nuclear Silo, in player list order, whose ready flag (+0x130, `unit_nuclear_silo_has_nuke`) is 0, one still training a missile included: a Nuclear Missile created at its position, `complete_unit_without_placement`, `hide_unit`, `unit_attach_nuke` (the silo's missile and ready flag, the missile's related unit) and `add_ai_to_trained_unit(silo, missile)` |
| 6C | create_unit | u w w | the unit by `create_unit_at_clamped_map_position` (the Create Unit trigger's, computer AI given there); if its cloaking tech (`unit_cloaking_tech_id`, none 0x2C) passes `check_tech_use_requirements` for its owner, `unit_set_cloaked` |
| 6E | help_iftrouble | | `mark_mutual_allied_ai_regions`: each player i of the first eight allied with p both ways (any non-zero entry), p included; each region from 1 where p's region is not in state 0 and i's is: i's to state 4 |
| 6F | allies_watch | b j | `reserve_resource_area(b)`: b from 1 to 249 and occupied or reserved refuses; otherwise the area is reserved and `spawn_ai_script_for_resource_area` starts a script at j for it (as `expand`'s, `computer-ai-towns.md` 2.13). Past the map's areas, 0 or past 249: reports itself |
| 70 | try_townpoint | b j | town count == b: jump |
| 71+ | | | free the script; reachable in no stock script |

The utility scripts' opcodes take the script's area as left, top, right, bottom; "the center"
is `l + (r - l) / 2`, `t + (b - t) / 2`, signed and truncating, which `create_ai_script` also
stores, cut to 16 bits for an order.

**Not built**, with the game's behavior as read: 28 `fatal_error` (obfuscated); 37
`harass_factor` w; 3A `region_size` b j (town); 3B `get_oldpeons` b (town;
`ai_town_transfer_workers`); 42 `eval_harass` j; 47 `wait_upgrades` (flag 0x400 clear: block
(1)); 4D `target_expansion` (flag 0x800); 4F `set_attacks` b (the attack count); 53
`prep_down` b b u (attack_add of `max(all + pair − a, m)`, signed); 5B `implode` (town).

**Counts.** `get_player_unit_count_total` counts all or completed units of a type
and, for Siege Tank (siege mode 0x1E) and Siege Tank (tank mode 5), the other mode too; `train`,
`wait_force`, `do_morph` and `wait_train` use it. `notowns_jump` and `if_owned` count all units
of the type alone.

**`wait_build` and `wait_buildstart`**: for the race's worker in a town with a
resource area, `b` is first capped at `get_resource_area_worker_capacity`. Then
`count_ai_town_units_by_completion_state` counts the town's workers then buildings
of the type, with its Zerg morph results (`computer-ai-towns.md` 1.4); `wait_build` counts
completed units of the type, `wait_buildstart` also what build queues hold of it.

**`train`, `wait_force`, `do_morph`** (one case): if the count (all for `train`,
completed for the others) is below `b`, `set_ai_pending_unit_id` stores `u + 1`;
then `train` and `wait_force` block, `do_morph` continues. The pending unit is taken by the next
idle producer (`computer-ai-towns.md` 2.9).

**`multirun`**: a failed creation does nothing; the new script inherits this one's
area (its center recomputed), file bit and town, and slot flag bits as `computer-ai.md` 3.3.
