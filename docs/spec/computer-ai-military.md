# Computer AI: military

A computer's army: the military records and the regions' lists of them, the AI a trained unit
gets, the defense training of `ai_train_military`, the orders a military unit gets and its 0x9C
turn, how a unit with AI picks what to attack, and the strength comparison that may start an
attack. The data, the regions and their states are in
`computer-ai.md`, the spending turn, the heap and the producers in `computer-ai-towns.md`; the
status and conventions of `computer-ai.md` and what is not built (`computer-ai-status.md` 2)
apply here.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable; the 32-bit `MilitaryAi`
layout from the 32-bit database's save-game loader. The engine is `ai/military.rs` (records, the
order), `ai/defense.rs` (training), `ai/army.rs` (turns), `ai/moves.rs` (0x9D, 0x9E),
`ai/targets.rs` (targets), `ai/attack.rs` (6) and `ai/hit.rs` (7). Witnessed: the defense
training, the military order and its draws by `a2-535`, `a2-817`, `a2-2820` and the `a2s-*`
games; the hit reaction by `a2-3641` and `a2-4325`; the rest where each section names it
(`computer-ai-status.md` 1).

## 1. Records

### 1.1 `MilitaryAi`

One pool of 1000 shared by every player (`computer-ai.md` 2.1), 0x14 / 0x28 bytes (32 / 64):
next 0 / 0, prev 4 / 8, ai_type 8 / 0x10 (= 4), a byte 9 / 0x11 and a u16 0xA / 0x12 that nothing
writes (0 from the pool's start), parent 0xC / 0x18, region 0x10 / 0x20 (a pointer into a
player's region array; serialized as `player * 2500 + index + 1`). The free
head follows the storage (storage + 0x4E20 in the 32-bit build, + 0x9C40 in the 64-bit). **A freed record is not
cleared**: only its links change, so a free record keeps its parent and region. The dumps'
free records are stale and not compared; the free list's order is (`compare/ai.rs`).

Each `AiRegion` heads a list (0x30 / 0x48). Its **ground unit count** (u16, +0x0A) is the number
of its records whose unit is not in the air (status 0x4): +1 at every add, −1 (wrapping) at
every removal, in every state; states 1 and 2 read it (`>= 20`).

### 1.2 `add_military_ai(region, unit, force)`

1. A region in state 3 is replaced, unless forced, by `ai_regions[unit's player][the unit's
   region]`.
2. The pool's free head is taken (none: nothing, no order) and put at the **head** of the
   region's list; type 4, parent, region written; the ground count +1 for a ground unit; the
   unit's AI pointer = the record.
3. `ai_issue_military_order(unit, Medic ? 0xB1 : 0x9D, the region's center)` (2).
4. A region in state 1, 2, 8 or 9: `ai_region_update_slowest_military` (1.4).

### 1.3 Removal and moving

`remove_military_ai_from_region(region, m)`: the ground count −1 for a ground
unit, the record unlinked and pushed on the free head. The unit's pointer is untouched; callers
clear it.

**Moving** has no helper of its own: each mover inlines `remove; unit.ai = null;
add_military_ai(new, unit, 1)`. The free list being LIFO, the unit gets **its own slot back**, at
the head of the new list, and the military order is issued (2). A walker over a list takes each
record's successor before moving it and stops at the end or once the list is empty. The movers:

- `ai_region_abandon_if_overwhelmed`, after its state change: every record to the
  region its unit stands in; those standing in the abandoned region are re-added to it, so the
  list comes out reversed.
- `step_ai_region_send_reinforcements` (state 7), after the detector handoff: every
  record to the target region, except a unit in a bunker without flag 0x20.
- the defense reassignment (3.5).
- `reassign_guard_ai_unit_to_region` (state 7's guards in the target, `computer-ai-guards.md` 6).
- the attack states 1, 2 (to the attack target), 8 and 9 (`computer-ai-attacks.md` 4, 5).

`ai_remove_unit_military`, the first step of `ai_remove_unit` after its region
pass (`computer-ai.md` 6.7; `computer-ai-towns.md` 3.10): for a unit with a military record, a
region in state 8 marks the attack force (`computer-ai-attacks.md` 5); else **when the unit was
killed** (the flag is 1 from `kill_unit` and `unit_death_cleanup`, 0 from a change of owner, the
retreat and the other callers), the region in state 3 to 7, the unit standing outside it and the
player having no worker or building in it: the region goes to **state 3**. Then the record is
removed.

### 1.4 `ai_region_update_slowest_military(region)`

Nothing without flag 0x20. Under it: seeded by the current slowest unit, the list from its head,
the strictly lowest flingy top speed (signed) per class, ground and air; the ground one if any,
else the air one. In melee `slowest_military` is never set.

## 2. The military order: `ai_issue_military_order(unit, order, x, y)`

Callers: `add_military_ai` (0x9D, a Medic 0xB1) and `unit_ai_military` (0x0E).

1. Nothing unless the unit's record is military with the unit as parent, the unit is not a
   building and is completed, and its order is not 0x6A or 0x96.
2. In a bunker: `try_unload_unit` (0x9C to the unit, `unit-modes.md` 1.4), and on whether or not
   it left (`aud-2865-f8365`: Marines taken for an attack). Else in order 0x62 or 0x06: nothing.
3. A sieged tank (0x1E): in Tank Mode (0x63) already, nothing. With an attackable enemy in its
   weapon range near it (`unit_has_nearby_attackable_enemy_in_weapon_range`,
   `combat-orders.md` 1.4), no order: `ai_update_attack_target(unit, 0, 1, 0)`, and when that
   finds nothing, `pick_auto_target`'s unit, if any, attacked by `attack_unit(unit, t, 0, 0)`
   after its order target (and its turret's) is cleared. Otherwise immediate Tank Mode, and the
   order below is queued behind it (step 7). `unit_has_valid_nonbuilding_military_ai`
   (the record tests of step 1 without the completed one) is then asked again, which
   nothing between can change. Witnessed: 24 guard tanks sieged at home, dispatched by the
   strength update (6) at 5763, each unsieging with 0x9D queued at its jittered point
   (`scn-ai-tank-military`).
4. Unless a noncombat caster (Science Vessel, Queen, Defiler, High Templar), a record in a
   region in state 1, 8 or 9 (not 2) has the order replaced by 0xB1 for a Medic, else 0x9E.
5. Loaded outside a bunker (status 0x40): no order and no draw. The game has a branch for a
   burrowed unit, which no game reaches: both loaders, Enter Transport and Pick Up, ask
   `unit_can_enter_transport`, which refuses a burrowed passenger; it is not
   built and reports "a burrowed loaded AI unit's military order". Any other takes immediate
   0x9C only with no order target, so a unit waiting in Pick Up, whose target is its transport,
   is left alone (`aud-4692-f22239` f22395, `aud-22-f26383` f29003).
6. **The jitter.** If `ai_regions_are_reachable(player, the unit's region, the point's region)`
   (`computer-ai.md` 2.4; it writes the cache), from `c` = the center of the **unit's** region:
   `d = xy_direction(c → point)`; draw `r1` (source 0x38): `d += r1 & 8 ? 0x40 : 0xC0`
   (`(~(r1 << 4) & 0x80) | 0x40`, wrapping at 0x100); draw `r2 & 0x7F`; `o = point +
   velocity(d, r2)`; `d2 = xy_direction(c → o)`, `dist = approximate_distance(o − c)`; draw `r3 &
   0x7F`; `s = max(dist + r3 − 0x40, 0)`; `q = c + velocity(d2, s)`. `q` replaces the point when
   it is inside the map (0 ≤ q < size in pixels) and its region's ground group is the point's.
   **Three draws, masks not moduli**, made whether or not `q` is kept; an unreachable point: no
   draw, the point as given. `S == D` is reachable, so a unit ordered within its own region
   draws.
7. Immediate order at the point; after the tank branch's Tank Mode, with the queue empty only,
   the order queued at the point (`issue_order_at_position(..., 0)`) and
   `unit_begin_next_queued_or_idle_order`, which leaves Tank Mode running (it cannot be
   interrupted); with a queue, no order at all.

## 3. Defense

### 3.1 `ai_request_unit(p, context, id, priority, preserve, bypass)`

The one military request: not bypassed under flag 0x200, nothing; else flag 0x1 cleared unless
preserved, **flag 0x40 set**, the cost added (two-per-egg doubled), the request enqueued (kind 1,
`computer-ai-towns.md` 2.5, which may drop it), then `ai_enqueue_unit_prerequisites`:
Guardian and Devourer one Mutalisk, Archon two High Templar, Dark Archon two Dark
Templar, Lurker one Hydralisk, each its cost then a kind-1 request with the same context at
`priority − 1` (u8). Callers: the defense passes (preserve 0, bypass 0), the idle producer
(`computer-ai-towns.md` 2.9; 1, 1), the attack training and the transports (1, 1; 3.3).

### 3.2 `decay_ai_defense_priority(p)`

With flag 0x40: the defense priority (+0x223 / +0x41B) −1 unless 0, flag 0x40 cleared. Nothing
else clears 0x40: a request made between turns (the idle producer's) carries into the next
turn's first defense region.

### 3.3 `ai_train_military(p)`

From `ai_spend_money` after 10 elapsed seconds (`computer-ai-towns.md` 2.1), the defense
priority just set to 9. Regions 1 and up in index order:

- state 3 or below: skipped;
- state 8: the attack force's training (`computer-ai-attacks.md` 3), no decay;
- otherwise (4 to 7, 9): the target `T` is the region itself below state 7, else its target
  region; the air pass, the ground pass, then the decay (3.2), whether anything was asked or not.

Then without flag 0x8 the tail: a Terran with a completed Control Tower wants Dropships; a
Protoss first asks for `2 − all` Observers (`ai_request_unit_without_prerequisites`, kind 8,
0x50), then wants Shuttles; any other race nothing. With the **last** region served in state 4 or
5 (none: nothing), `5 − all` of the type (2 under flag 0x20) requests `ai_request_unit(p, that
region, type, 0x50 while the player has none, else 0x32, 1, 1)`. Witnessed in `c22`, `c277`,
`c4342` (`aud-277-f15000`, `aud-22-f18300`).

**A meld** (Archon 0x44, Dark Archon 0x3F) at the heap's top, from any producer
(`ai_try_start_unit_spending_request`): `find_ai_high_templars_for_meld` or
`find_ai_dark_templars_for_meld` over the player's unit list: completed templar of
the type, live, not loaded, not already in Archon Warp (0x69) or Dark Archon Meld (0xB7), with
AI. The first two **ready** ones win: a guard, or a military unit (a High Templar only with 75
energy or more) whose region is in state 0, 4, 5, 8 or 9. Without two, a fallback from the
military ones: for High Templar the two of least energy (a new least takes the first place and
drops the old one, else it may take the second), for Dark Templar the first and the last. A
pair: each is ordered at once to merge with the other (`issue_immediate_order_targeting_unit`)
and the request completes; none: discarded. Never a start; no retry. Witnessed in `c18` and the
`c22`, `c277`, `c4342` games (`aud-18-f13150`).

**A pass** for region `R` and target `T`: `credited` = `R`'s all air (ground) strength, `need` =
`T`'s needed air (ground). Nothing if `need` is 0 or covered; else repeat
`credited += prepare(R, T, aa, need − credited)` while `T`'s need (read again) exceeds
`credited` (u32). The air pass has `aa` = 1; **the ground pass has `aa` = `T`'s enemy air
strength ≠ 0**, so a target with enemy air is defended from the anti-air lists, credited with air
strength. A pass can credit nothing (a list whose types have no strength on that side), and the
engine cannot know the outcome; it reports it ("an AI defense pass crediting nothing") and stops.

### 3.4 `ai_prepare_region_defense(R, T, aa, remaining)`

`unw` = `R` or `T` unwalkable; `k = 2 * unw + aa`.

1. `T` not in state 4: `got` = reassignment from use list `4 + k` (3.5); non-zero: return it.
   `T` in state 4 with fewer than 16 tiles: return 999.
2. Build list `k` empty: return 999.
3. `pri = defense priority + R's priority add` (u8). For each entry until a 0, **not bounded at
   20** (a full list runs on into the next; past list 7 the engine reports it): `ai_request_unit
   (p, R, id, pri, 0, 0)` and `credit +=` the type's base air (aa) or ground strength
   (`type_strength`); under flag 0x20 stop once `credit >= remaining`. **A melee AI asks for the
   whole list every pass.** Return `credit`.

Every request's context is `R`, the iterated region, also for a state-7 region.

### 3.5 Reassignment: `ai_assign_existing_defenders(R, _, list, aa)`

For each entry until a 0: `ai_add_military_to_region(R, id, R's priority add)` (which the attack
training shares): `c` = `R`'s center, `X` = `R`'s target region (stale outside state 7);
the first finder, else the second. A guard (type 1): its unit's pointer cleared,
`add_military_ai(R, unit, 1)`, the guard's parent cleared (the record stays in its list), the
strength of the region the unit stands in updated. A military record: moved to `R` (1.3); in a
bunker, `try_unload_unit` (the military order `add_military_ai` gives, 2 step 2, tried first); the
old region's strength updated (`computer-ai.md` 6.6,
which may raise its needs). Found: credit the **requested** type's strength.

**Availability** (`ai_unit_is_available_for_region_assignment(unit, id, exclude_bunkered)`):
not removed or dying, not a subunit, with AI, of type `id` (asking for 5 accepts
0x1E), completed and not in 0x6A or 0x96, not engaged, not in a bunker when excluded; then a
Marine not in 0x5C, a Firebat, Zergling, Hydralisk, Zealot or Dragoon, or any other with current
health (hp displayed + shields) at least half its maximum (truncated). **Engaged**
(`ai_can_target_attack_this(unit, 0)`): its order target is an enemy, not a damaged
hallucination, that can attack it and has it in range (`is_outside_attack_range`; always, for one
with no weapon for it, `combat-orders.md` 1.6), or a loaded enemy Bunker.

**Finder 1**, `find_reassignable_military_ai_for_region`: none for id 5. Over the
player's unit list, available with bunkered excluded, military AI, its region `D` not `R`, not in
state 7 to 9, not `X` when `R` is in 7 to 9; with air strength `a`: `D.all_air − a ≥
D.needed_air`; with ground strength `g`: `D.all_ground − g > D.needed_ground` (strict, signed).
The nearest (`approximate_distance` to `c`, strictly less, first of equals). Its path-safety call
discards its result and has no effect.

**Finder 2**, `find_nearest_ai_unit_for_region_request`: over the same list,
available with bunkered allowed, the nearest that qualifies: a guard if flag 0x20 and `R` not in
state 7, or without flag 0x20 when `R` is in 8 or 9; a military record whose region `D` is not
`R`, not in state 1 or 2 without flag 0x20, not bunkered when the priority is 0x14 or (without
flag 0x20) when `R` is not in 8 or 9, not `X` when `R` is in 7 to 9, and with `D`'s priority add
**below** the priority. No strength test. So a melee defense never takes a guard, and takes
military only from regions of lower priority add.

## 4. Turns

### 4.1 Computer AI (0x9C) for a Medic and for military AI

In `order_computer_ai` (`computer-ai-towns.md` 3.3), **a Medic is handled before the test for
AI**: if it has military AI in a region in state 0 (`military_ai_unit_region_is_idle`),
`ai_try_retreat_to_nearest_town_region` (4.2); otherwise immediate 0xAF; the turn
ends there, the timer at 15. A unit with military AI runs `unit_ai_military` (4.3) and **then**
its timer is set to 3, whatever order it now has: behind the 9-frame gate a unit staying in 0x9C
acts every 9 frames.

### 4.2 `ai_try_retreat_to_nearest_town_region(unit)`

No AI: false. Its region in state 4 or 5 with a worker or building of its player: false. Else the
nearest (strictly, center distance, regions in index order) such region; none: false. A military
record: `ai_remove_unit(unit, 0)` (which renews the Medic cache) and `add_military_ai(that region,
unit, 1)`. Then immediate 0xB1 for a Medic, else 0x06, or 0x70 for a unit in 0x6F or 0x70, to its
center; true.

### 4.3 `unit_ai_military(unit)`

1. Its own military record, not a building, else nothing.
2. A Marine or Firebat: among the units the finder returns for its record's region's rectangle,
   standing in that region, the first Bunker of its player it can enter (a Firebat skips one
   holding a Firebat): immediate 0x5C into it (`aud-2076-f6540`). Inside, a hidden unit in
   0x9C runs Bunker Guard's work behind the gate (`orders.md` 1.7; `aud-4408-f9720`).
3. `ai_spell_cast(unit, 0)` (`computer-ai-spells.md`): does anything only for Ghost, Science
   Vessel, Battlecruiser, Medic, Queen, Defiler, Corsair, Dark Archon, High Templar and Arbiter
   while the player's spell mark (+0x22D / +0x425) is 0; true ends the turn.
4. `ai_update_attack_target(unit, 0, 1, 0)` (5): true ends the turn.
5. The destination is its region; in state 1 (with the slowest unit found, 1.4) the slowest
   unit's region while any unit of the list is incomplete or in 0x6A / 0x96.
6. Standing in it: `stop_moving_and_reset_target_waypoint`, no draw. Else
   `ai_issue_military_order(unit, 0x0E, its center)`.

### 4.4 The region's orders: `ai_region_update_target`

After the targets are picked, with either one: each record's unit that has the record, is not a
building, has an interruptible order (status 0x1000 / 0x2000 clear), whose order target is
neither region target (**a null order target equals a null region target**), not in 0x0E, 0x9D or
0x9E, not a transport, and can attack one of the targets: burrowed (but a Lurker with an order
target), `begin_unburrow` and, with nothing queued, 0x9C queued behind (`issue_order_without_target`
with no clearing); with no order target, **immediate 0x9C**. So an unburrowed unit is reordered
only when the region has both targets. Witnessed: `atk-417`.

### 4.5 Trained units: `add_ai_to_trained_unit(trainer, unit)`

For a computer trainer: `cache_ai_medic(unit)` (a computer's Medic becomes its
player's cached Medic, +0x4D4 / +0x6D0, if none); a worker, an Overlord as
`computer-ai-towns.md` 3.9; a Broodling `add_broodling_ai` (`computer-ai-spells.md` 5); else
`add_trained_nonworker_ai`:

1. Guardian, Devourer: nothing. A hallucination: `add_military_ai(its own region, unit, 1)`.
   Dark Archon, Archon, Observer, Lurker, Nuclear Missile: nothing (no AI from the hook).
2. The trainer's building AI; none: nothing. Another kind the engine marks ("a trained unit's
   producer without building AI").
3. The slot: the trainer itself (a hatched Zerg unit) drops its own building AI first (as
   `computer-ai-towns.md` 3.9, no recycling) and reads slot 0 of the freed, uncleared record; a
   trainer of the unit's type (a Zerg twin) slot 0; else its current build slot.
4. Kind 2 (a guard request): the record without a parent takes the unit; with one, the slot
   turns kind 1 for the unit's region (`computer-ai-guards.md` 4). Kind 1:
   `add_military_ai(the context region, unit, 0)`. Any other: `add_guard_ai_to_unit`.

A hatched unit is not yet completed at its hook, so its military order draws nothing; its twin,
created completed, draws. `refresh_ai_medic_cache`, the last step of
`ai_remove_unit`: a removed Medic that is its player's cached Medic is replaced by the first Medic
of its player's unit list, which may be itself.

### 4.6 AI Attack Move (0x9D) and AI Harass Move (0x9E)

Both gated (`order_ai_attack_move`, `order_ai_harass_move`; engine
`ai/moves.rs`). orders.dat gives them Attack Move's columns but queueable 0 (obscured 0x9D for
both); neither handler tests the AI pointer, so a human unit given 0x9D by a crafted targeted
command (the only way: 0x9E has no requirement program) runs it with the human retaliation and
acquisition. No draw. `region(U)` is the unit's region, `region(P)` the order point's.

**0x9D**: publish (5.5; `false` ends the step); the timer 0 else return, set to 15; then
1. `region(U) == region(P)`: `stop_moving_and_reset_target_waypoint`, begin the next order (0x9C),
   no acquisition. The unit stops the first timer turn after it **enters the point's region**,
   which for a jittered point (2) may be a neighbor of the record's region.
2. Reached (`unit_move_target_reached_state` ≠ 0) and not exactly on the point:
   `set_unit_move_target_position(P)` (the path re-requested every timer turn); its refusal (AI
   only, A3): stop if
   `unit_cannot_reach_position`, and return without acquisition.
3. `acquire_auto_attack_target`.

**0x9E**: publish, timer as 0x9D; then
1. `S`, the record's region's slowest unit (`get_ai_region_slowest_military_unit`:
   through the unit's own military record, not a building), set only under flag 0x20 (1.4).
   - The unit is `S`: `ai_harass_should_wait_for_group` decides the stop of 2.
   - Else, with `S` and not `ai_harass_unit_may_advance(unit)`: the move target
     becomes `S` (`unit_update_move_target_unit`) and the step ends. Else on to 2.

   **May advance** (unit `U`, its own record's region `R`, `S` = R's slowest; no own record:
   yes): yes when `S` is none or loaded (status 0x40), is `U`, R is in state 2, `S`'s region has
   under 60 tiles, `ai_regions_are_reachable(U's player, region(U), region(S))` fails, or `S` is
   within 0x80 of `U`; else whether `U` is within 0x180 of R's center (`approximate_distance`,
   unsigned).

   **Should wait** (`S` itself; no own record or R in state 2: no): over R's military list,
   each other unit `B` within 0x180 of `S`, with `ai_regions_are_reachable(S's player,
   region(S), region(B))`, its own record, and not may advance (as above, for `B`): wait when
   `B` is more than 0x100 from `S`. Witnessed with two Zerglings in `scn-ai-state9`.
2. `ai_region_has_pending_transport_load`, for a unit that is not `S`: the unit
   has its own military record (not a building), its region is not in state 2 and another of
   its records' units is in 0x60 outside a transport (status 0x40). Either test true: stop and
   return.
3. `return_ai_unit_to_assigned_region`: own record, reached, outside the record's
   region (`AiRegion.id`): immediate 0x9E (a Medic 0xB1) to the region's exact center, no jitter.
4. Not reached: acquisition, return.
5. With the order target as it now is: in the point's region and exactly on the point or more
   than 0x60 from it (`approximate_distance`, signed): begin the next order, **then acquisition
   still runs** (on the new 0x9C: a target replaces it). Else `set_unit_move_target_position(P)`
   (refusal: return), acquisition.

### 4.7 The AI branches of the shared orders

Each tests the AI pointer; a human unit is untouched.

- **`set_unit_move_target_position`** and **`set_unit_move_target_unit`**
  return the update's result and write the facing target whatever it is. The
  update returns 0 only when a unit with AI refuses (`ai_prepare_moving_to`; for a unit target
  not in 0x60). Attack Move's publish returns 0 then.
- **Move** (0x06 `order_move`): state 0 goes to 1 only if the setter returned 1;
  state 1 at its move target begins the next order, then a unit with AI forgets its previous
  attacker.
- **Follow** (0x31): after the target test, a unit with AI at full hit points
  (`unit_hitpoints_displayed` = `unit_max_hitpoints_displayed`) begins the next order; state 0
  returns on a refused move target. `unit_update_move_target_unit_if_ready` returns the update.
- **Medic** (0xAF): with AI, `ai_spell_cast(U, 0)` first (true: return;
  `computer-ai-spells.md`); after the heal search finds nothing, a military Medic (any AI type but guard) takes
  immediate 0x9C, a guard off its home (GuardAi +0x22, +0x24) immediate 0xA3 to it (Computer
  Return, `computer-ai-guards.md` 7). So a military Medic in a quiet region alternates
  0x9C and 0xAF.
- **Heal Move** (0xB1): `unit_update_move_target_position_if_ready`
  returning 0 ends the step.

## 5. Attack targets

### 5.1 `ai_update_attack_target(U, mode, allow_critters, check)`

Every caller passes `check` 0 but Pick Up (0x60, `computer-ai-abilities.md` 4), and a unit in
0x60 checks whatever it is passed. False without AI or attack capability, or with Patrol queued
first; in 0x60, also with no previous attacker and Attack Unit (0x0A) queued first. With
`check` each candidate is first tested for a path (`ai_target_is_pathing_unreachable`:
`unit_cannot_reach_position` at its sprite position, the reachability flood, so it
writes the cache) before `can_attack_unit`: the AI targets, the order target, the previous attacker
(first on its own, then again when the Bunker and target-owner test keeps it) and the
automatic target (`aud-4692-f22200`). Then:

1. With an order target and able to move, its move target an enemy unit reached while immovable:
   move target position = position, status 0x80000 cleared, **the order target gets status 0x80**
   (the target-ignore flag), the previous attacker forgotten if it is that target, the order
   target cleared (the turret's too).
2. `A`: for military AI the record's region's air (an air unit) or ground target, else the
   other; for any other AI `ai_pick_nearby_target` (5.3); valid when it can be attacked and is
   not a critter unless allowed. `O`: the order target if the order uses weapon targeting
   (orders.dat), valid likewise.
3. The previous attacker, unless disabled: forgotten when it is not a Bunker and its order target
   is none or not of `U`'s player, then when `U` cannot attack it or it is a disallowed critter.
4. `best = choose(choose(O, A), previous attacker)` (5.2).
5. None: false for a military unit standing in its own region in state 7; else, unless a guard
   would go home (`ai_try_return_home`, check only: guard AI, not a damaged Terran
   machine, no previous attacker, away from home by region and 0xC0 pixels, its order target not
   in range, no Patrol queued), `choose(none, pick_auto_target)`; none or not attackable: false.
6. Already the order target: true. In a bunker the order target is written raw; else
   `attack_unit(U, best, 1)`. A Carrier, Reaver or their kin out of range get status 0x08. True.

### 5.2 `ai_choose_better_attack_target(U, F, S)`

Each normalized (`ai_normalize_attack_target`: an Interceptor stands for its Carrier
when `U` can move or has the Carrier in range) and dropped if ignored (5.4) or not attackable.
One missing: the other. `S` unarmed (no attack capability, not a loaded Bunker) and `F` armed:
`F`. `F` unarmed and not a loaded Bunker, `S` armed: `S`. `F` not engaging `U`
(`ai_can_target_attack_this`) and `S` engaging: `S`. `F` in range: `F`; `S` in range: `S`; else
the nearer by box distance, `F` on ties.

### 5.3 `ai_pick_best_target` with an attacker

`ai_pick_nearby_target(U, row)`: the finder over `U`'s region's rectangle grown by
0x120, `U`'s player's view. As the attacker-less form (`computer-ai.md` 6.6), then `U` can attack
it and does not ignore it; placed: for a guard, in its home's region, or it and `U` within 0xC0
of home; for any other, in `U`'s region or within 0x120 of `U` (box). A Wraith (0x08) adds 1000
to the score of an active detector (`unit_is_active_detector`: detector type, complete, not
disabled, locked down, in stasis, maelstromed or blind; a hallucination counts) that can move
(status 0x20000), whatever its score was (`scn-ai-wraith-detector`: a guard Wraith attacks a
Science Vessel scoring 2, not a Dropship scoring 8, at 17). Strictly greater wins, signed, from
−1.

**The score's divisor** (both forms) is `unit_current_health`, hit points displayed plus whole
shields, at least 1, and a hallucination is dropped when its current health is below its maximum
(shields included).

### 5.4 `ai_should_ignore_target(U, X)`

`U`'s player is a computer (slot type, not the AI pointer), `U` is not in the air, `X` is out of
its current weapon range and `X` has status 0x80. Called in acquisition (after the arc test,
before bucketing), `update_attack_target`, 5.2 and 5.3.

### 5.5 The combat orders

All on the AI pointer:

- **Retaliation** (`combat-orders.md`): a unit with AI does nothing and keeps its previous
  attacker; Player Guard and Turret Guard go on to their timer and acquisition.
- **`update_attack_target`**: an order target that is not an enemy returns at once (nothing
  written); an ignored order target or previous attacker is dropped as one it cannot attack;
  before `pick_auto_target`, `ai_update_attack_target(U, 0, 1, 0)` returning true ends it.
- **`acquire_auto_attack_target`**: `ai_update_attack_target(U, 0, 0, 0)` and nothing else.
- **Attack Move's retaliation**: after the previous-attacker tests, the result of
  `!ai_update_attack_target(U, 0, 0, 0)`; the previous attacker is kept.
- **`unit_update_attack_target_movement`**: a commanded target it cannot attack prepends no Move;
  out of range, a target the AI cannot reach (`ai_target_is_pathing_unreachable`: a
  ground pather in another ground group, or the reachability query refuses) or a reached
  immovable move target retargets first (`ai_update_attack_target(U, 0, 1, 0)`, true: return),
  else stops and begins the next order; otherwise it pursues as a human's.
- **`attack_unit`'s tail** for a sieged tank with AI whose target is out of range
  (`combat-orders.md` 1.4 step 5): with no attackable enemy in weapon range,
  immediate Tank Mode and a queued tank-mode Attack Unit at the target (`scn-ai-tank-unsiege`);
  else, by `attack_unit`'s fourth argument, `ai_update_attack_target(unit, 1, 1, 0)` (0,
  `scn-ai-tank-retarget`) or the detection request (7.7) (1, built, reports "a computer Siege
  Tank's detection request").
- **Turret Attack's siege decision** (`combat-orders.md` Turret Attack): a
  tank-mode turret whose tank has AI and Tank Siege Mode, its target in the sieged weapon's
  range but not its own, has the tank take Siege Mode with Watch Target queued on the target
  (`scn-ai-tank-siege`). Any AI: a Use Map Settings map guard with no script sieges this way.

## 6. The strength comparison and the attack

Engine `ai/attack.rs`. PlayerAi fields (64 / 32): attack region + 1 (+0x416 / +0x21E), attack
time in elapsed seconds (+0x420 / +0x228), the three countdowns of the spending turn (+0x424 /
+0x22C: 0 the dispatch cooldown, 1 the spell cast, 2 the attack preparation throttle), the attack
force (+0x428 / +0x230, 64 u16). No draw.

### 6.1 `update_ai_player_strength_flags_and_attacks`

From the spending turn (`computer-ai.md` 4.5), all eight players at once. Nothing before 360
elapsed seconds, nor while **any** player has flag 0x20. Over the active unit list, each not
removed or dying, of a player `s` < 8, with `g` its cached ground strength (+0x1D2, u32 sums):

1. `A[s] += g`.
2. Neither worker nor building: `B[i] += g` for each `i` = `s` or with `alliance[s][i] == 2`.
3. `C[i] += g` for each `i` with `alliance[i][s] == 0` or `alliance[s][i] == 0`.

Then `D[i]` = the largest `B[j]` over `j` with `alliance[j][i] == 0` (unsigned). For each
computer `p` (slot type 1), in order: flag 0x200 = `A[p] > D[p]` (set or cleared; the defense
requests read it, 3.1); then if `(B[p] ≥ 6000 or elapsed ≥ 2700)`, `C[p] ≠ 0` and `B[p] > 2·C[p]`
(32-bit): the dispatch (6.2), then `schedule_ai_attack_region_timeout(p, 0)`: an
attack time of 0 becomes `elapsed + 20 − 180`, wrapping (with a non-zero delay `d`, the time
becomes `elapsed + d − 180` whatever it was).

### 6.2 `dispatch_ai_attack_force(p, orders_only)`

With `orders_only` (only `send_suicide` with a non-zero operand, `computer-ai-attacks.md` 1):
each of the player's units in list order, live, not a turret, not a Nuclear Missile or Larva,
shown, and not engaged (`ai_can_target_attack_this(unit, 0)` false), runs
`update_order_target_chase`: a unit that can neither move nor is burrowed does
nothing; the start is its order target when that is an enemy, else the first unit of each enemy
player (by `units_are_enemies` with that unit, players 0 to 7), none: nothing. One draw, modulo
the starts, picks the first start; from it, that player's units onward are searched for the
nearest (squared distance, 32-bit, ties to the first) live one the unit can attack
(`can_attack_unit(unit, x, 1)`; any unit when it cannot attack), the next start after an empty
search, wrapping. Found: `attack_unit(unit, x)`, or a Move (0x06) to it for a unit that cannot
attack; then `ai_remove_unit(unit, 0)`. Witnessed in `c818` and `c900` to their ends
(`aud-818-f5280`, `aud-818-f6000`).

Otherwise:

Nothing while the dispatch cooldown runs. Over the player's unit list in order, each not removed
or dying, with AI, not a transport (`unit_can_transport_units`) and, without flag 0x20, not in a
Bunker:

1. A **guard** (type 1): its parent's AI pointer cleared, `add_military_ai(the region the walked
   unit stands in, parent, 1)` (1.2: the 0x9D order, three draws), the guard's parent cleared
   (the record stays in its list). Then the unit is taken unless its new record's region is in
   state 1, 2, 8 or 9.
2. A **military** record: taken unless its region is in state 1, 2, 8 or 9. Any other type: next.
3. Taken, while no attack is prepared: `ai_attack_clear(p, 0)` (6.4), then
   `ai_attack_prepare(p, x, y, 0, 1)` (6.3) from the unit's position. Failing, the walk goes on
   (the next taken unit clears and tries again). Succeeding, the dispatch cooldown becomes 24,
   and this unit and every taken unit after it leave their records (`ai_remove_unit(unit, 0)`)
   and join the staging region (`add_military_ai(staging, unit, 1)`).

### 6.3 `ai_attack_prepare`

`computer-ai-attacks.md` 2: the region flood, the staging search, state 8, and (from the
dispatch, when even the air passes find nothing) the throttle set to 1. Its second shortcut (an
attack region already set) cannot fire from the dispatch, which has just cleared it. Witnessed:
`atk-413`, `atk-3597`.

### 6.4 `ai_attack_clear(p, clear_time)`

`p` ≥ 8: nothing. The attack force zeroed, the attack region 0, the attack time 0 with
`clear_time` (the opcode `attack_clear` passes 1, the dispatch 0); then
`clear_ai_attack_region_states`: each region 1..n−1 in state 8 (with an id)
leaves it as `change_ai_region_state(0)` (`computer-ai.md` 6.1) from a non-zero state: flag 0x20
cleared, priority add 10, or 40 when flag 0x40 is set and the player has no flag 0x20. State 9 is
kept.

## 7. Under attack

Engine `ai/hit.rs`. "With AI" tests the unit's AI pointer, "a computer's" its player's slot type;
the game uses both.

### 7.1 Callers of `ai_unit_was_hit(V, A, react, skip)`

`unit_was_hit` (`weapons.md` 1.10 step 4; `react` 1), and on a miss for a target with AI and a
bullet parent the whole of `unit_was_hit` with reveal; the Parasite hit with a parent (0, 0); the
Spawn Broodlings hit before `spawn_broodlings`, the caster set and the target alive (1, 0); the
group reaction (7.3; 0, 1); and the search of a disabled unit (7.5; 0, 1).

### 7.2 `ai_unit_was_hit`

No draw of its own. Nothing unless `V`'s player is a computer below 8.

1. A building with AI: the request stamp (+0x41C) = elapsed seconds, its town in battle (+0x36 =
   1). Reacting to a non-worker `A`, incomplete, not dying, with current health (displayed hit
   points plus shields) below a quarter of its maximum (signed, truncated): `cancel_unit` and
   return.
2. The threat `T` = `A` normalized (5.2); in a bunker, the bunker (none: return); passively cloaked
   (status 0x800, not burrowed): the whole map's nearest enemy Arbiter to `V` (the finder's point
   search, `unit-finder.md` 4.4; none: return).
3. Reacting: not needing detection (0x100), a cloaking tech `V` may use: `start_cloaking`. An
   unburrowed Lurker not in 0x74: immediate Burrow.
4. With AI: a military record whose region is in state 1, `V` its parent and not a building:
   region state 2. **Active** = the record's region in 1, 2, 8 or 9. Reacting, a transport
   (`unit_can_transport_units`) that can move: loaded, immediate Unload unless in 0x6F, return
   (`aud-22-f26383` f28994, `aud-277-f17099` f17321); else unless a guard goes home
   (`ai_try_return_home(V, 0)`: immediate 0xA3 to its home, `computer-ai-guards.md` 7),
   `ai_try_retreat_to_nearest_town_region` (4.2) true returns; then **campaign
   transport** = flag 0x20.
5. Unless a campaign transport: unless `skip` the group reaction (7.3); then unless active: the
   regions. `V`'s AI **reacts** unless none, a military record of an active region (read again),
   or a guard under flag 0x20. Reacting, `V`'s region in 4 or 5 goes to 6; then if `V`'s region
   (read again) is not in state 0, `T`'s region is in 0 and more than 60 seconds have passed,
   `T`'s region goes to 5. Unless `skip`: `T`'s region's enemy air then ground strength
   recounted (7.4), and `V`'s region's needed air and ground strengths raised to `T`'s region's.
6. **Always**: `V`'s region flag 0x20 (unsafe; no other setter found).
7. Incomplete, in 0x6A, 0x96 or 0x21, not reacting and casting (0x71, 0x73, 0x77, 0x79, 0x7A,
   0x8E to 0x90, 0x92, 0x93), or a Marine in 0x5C: return. `unint` = status 0x3000. Unless
   `unint`, `ai_spell_cast(V, react)` (reacting skips the countdown) true returns. In 0x42 or
   0x06: return.
8. Reacting: a Carrier with 2 Interceptors or fewer retreats (true returns). `T` immobile and no
   flag 0x20: at most three quarters of its maximum health a Wraith, Mutalisk or Arbiter retreats,
   at most two thirds a Battlecruiser, Scout or Carrier (true returns). An unburrowed Lurker not
   in 0x74 or 0x76 flees (7.6, true returns). Not `unint`, able to move, and unable to path to
   `T` (`unit_can_path_to_position`: a ground pather outside `T`'s region group): flee.
9. `T` already its order target: return. A worker threatened by anything but a worker or
   Zergling flees if reacting and returns (`ai_defenseuse_lists_are_empty` tests the lists'
   addresses, so is false). Reacting, with AI and `T` invisible to its player: detection is
   requested (7.7). `unint`: return.
10. `V` can attack `T`: previous attacker (and its turret's) = `T`, `ai_update_attack_target(V,
    0, 1, 0)`, return. No AI: return. In 0x9F: the flee point (7.6) if not its position: Move
    there, return. Reacting, not a Medic, with no order target or one that cannot attack itself
    (`can_attack_unit(t, t)`, as read): flee.

### 7.3 The group reaction

A border query of half-size 0x240 around a building, 0x120 around anything else (0x120 and 0x60
under flag 0x20); in query order, each other unit of `V`'s player, a worker only against a worker,
never an Arbiter, that can attack `T` or that `T` can attack and is not burrowed. **Active**: only
a military record of an active region, which is called **twice**, as read. A guard only with `T`
within its own layer's weapon range + 0xC0 of its home (weapon 0x82: never). Each call is
`ai_unit_was_hit(i, T, 0, 1)`.

### 7.4 `ai_scan_region_enemy_strength(p, region, air)`

Over the region's units (its rectangle's border query, standing in it), on the asked layer, the
player's enemies: `max(strength row 0, row 1)` (`unit_calculate_strength`, untruncated), summed
in a u32 and stored truncated.

### 7.5 `ai_focus_disabled` and `update_ai_air_focus_for_unit`

Both search around a unit `F` with `ai_focus_nearby_military_unit` over a border
query (`find_unit_in_square_with_callback`, half-size `h`, collected first): each unit `C` with
AI, an enemy of `F`, without a previous attacker, able to attack `F`, and able to move or with
`F` in range: `ai_unit_was_hit(C, F, 0, 1)`. A ground `C` only when the global
`ai_focus_air_units_only` is 0 and `F` is not webbed.

`ai_focus_disabled`: at an order timer of 0: 15. A locked down, maelstrommed or webbed `F`: the
search at 0x280 with the global 0.

`update_ai_air_focus_for_unit`, at every unit's gated step whatever its owner (`orders.md` 1.5
step 5): a unit under 4 acid spores or more is `F`; else the first Interceptor of the frame to
reach its gate makes its Carrier (its hangar parent) `F`, if it has one, and sets
`ai_carrier_focus_updated_this_frame`, which `step_units` clears as it begins
(`reset_ai_air_focus_frame_state`). `F` takes `ai_focus_air`: the
search at 0x280 with the global 0, then at 0x500 with it 1, so a flyer near enough is tested
twice. Witnessed: a Carrier, both passes (`aud-4342-f39290` f39298); a Scout under 4 spores
(`aud-4342-f39545` f39550).

### 7.6 Fleeing

`ai_try_flee_from_unit(U, T)`: not if it cannot move, is unburrowing, a Larva or an
irradiated Lurker. A caster (not a hallucination) or Overlord, or a Carrier with 4 Interceptors or
fewer, retreats (4.2) if it can. Else the flee point; at its own position false; else immediate
Move there. The flee point (`weapons.md` 1.10) asks the reachability flood of `U`'s player
(`computer-ai.md` 2.4) for a ground pather, whatever the player, and an accepted point becomes a
guard's home (`set_guard_ai_home`).

### 7.7 Requesting detection

`ai_request_detection_for_invisible_target(U, T)`, for a unit with AI: the
player's flag 0x100 is set (the flag an attack preparation sets). `U`'s region (a military
record's, or for a guard the player's region at its other home, +0x26/+0x28) with a detector
(+0x38) sends it immediate AI Patrol (0x9F) targeting `U`, and that is all (`aud-4342-f19694`
f32598). Otherwise the player's units in list order, skipping the removed or dying:

- a Science Vessel, Observer or Overlord carrying nothing, not blind, in 0x7A (as read), 0x9C,
  0x9F, 0xA0 or 0xA3: the nearest to `U` (`approximate_distance` of the positions, strictly
  less, from 9999999) is kept;
- a Queen, when `U` can attack `T`, `T` is not a Lurker, it has Ensnare's energy and
  `check_tech_use_requirements(Ensnare, ...)` passes: the nearest is kept;
- a completed Comsat Station, when `U` is a loaded Bunker or armed and not a worker, with a scan's
  energy and not in 0x8B: immediate Scanner Sweep (0x8B) targeting `T`, which ends the request.

Then the detector kept takes immediate Computer Return (0xA3) to `U`'s position and the Queen
immediate Ensnare (0x92) at `T`'s. Witnessed: the flag alone (`aud-4342-f19694` f19695) and a
free Science Vessel (`scn-ai-detection`); a Comsat's scan (`scn-ai-detection-scan`, where a
Queen with Ensnare is passed over). The Queen is built and reported ("an AI Queen ensnaring for
detection"), and `ai_unit_was_hit` never reaches her: it asks only when `unit_is_invisible_to(T,
U)`, the very test `can_attack_unit(U, T, 1)` refuses on. Only `attack_unit`'s tail for a sieged
tank with AI asks with a target `U` may see, and only in mode 1: a sieged tank's
mode-1 retarget that chose a new target out of its range as well (reports "a computer Siege
Tank's detection request"; not staged: it needs `ai_choose_better_attack_target` to cycle,
which `computer-ai-status.md` 1 works through).

## 8. Open questions

- Whether a unit finished by `order_train` is completed at its hook (so every trained Zealot or
  Marine draws three at birth); the engine reads the status bit.
- Whether a dying cached Medic is still first in its player's list at `kill_unit` (it would
  re-cache itself); the engine follows its list.
- The writers of `MilitaryAi` bytes 9 and 0xA (none found; 0 expected).
- The 0x40 decay after an idle-producer request: no capture yet shows a defense priority of 8.
