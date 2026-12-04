# Computer AI: guards

Guard AI keeps a unit at a place: a record per place, filled by a unit or waiting for one, which
the spending turn asks the producers to replace. The pool and its layout are `computer-ai.md`
2.1; map units' records at the start are `computer-ai.md` 3.2. The engine is
`crates/broodling-core/src/ai/guard.rs`, with the hooks in the files named below.

**Status.** Read from the 64-bit 13515 executable (32-bit offsets checked in the 32-bit one).
"Elapsed" is the game's elapsed seconds (game +0xE608). Witnessed by the captures of section 9.

## 1. The record

| field | 64 | 32 | |
|---|---|---|---|
| next, prev | 0x00, 0x08 | 0x00, 0x04 | |
| ai_type u8 | 0x10 | 0x08 | 1 |
| times_died u8 | 0x11 | 0x09 | |
| parent | 0x18 | 0x0C | the unit filling it |
| unit_id u16 | 0x20 | 0x10 | as given: a sieged tank (0x1E) is not stored as the tank |
| home i16 x, y | 0x22 | 0x12 | where the unit stands and returns to |
| other_home i16 x, y | 0x26 | 0x16 | the post: requests and the safety test use it |
| previous_update u32 | 0x2C | 0x1C | elapsed seconds of the last request |

**One free list serves every player**, LIFO; every insert is at a list's head. **No allocator
writes `previous_update`**: a fresh slot has 0 (requested at the next turn), a recycled one keeps
its last value. A freed record keeps every field, and a unit's AI pointer, or a train queue
slot's context, still naming it writes through it later (the engine keeps slots, so it does the
same): a hallucination's record (2) and a request's record freed before its unit is trained.

**Freeing** (step 2, 6): off the player's list, onto the free head, nothing else touched.

## 2. `step_guard_ai(p)`

From `ai_spend_money` after defense priority 9, before the military training: each spending
turn of a started computer. Each record from the head, its successor taken first, stopping
once the list is empty:

1. Under flag 0x20, a record whose unit died three times is freed.
2. A record with a parent: freed if the parent is a hallucination (the unit keeps naming it).
3. Unassigned: due when `previous_update` is 0, or elapsed is past (strictly) `previous_update +
   5 + build_time / 15` (`times_died` 0) or `previous_update + 300`. The build time is the
   unit's (a sieged tank's as the tank's), plus a Mutalisk's for a Guardian or Devourer, a Dark
   Templar's for a Dark Archon, a High Templar's for an Archon, a Hydralisk's for a Lurker. Due,
   and `ai_region_is_safe` at `other_home` (state not 3, no air or ground target, flag 0x20
   clear): a Zergling or Scourge guard first takes the nearest of the player's military units
   of its type (`find_reassignable_ai_military_unit`: player-unit order, ties to the
   first; not dying; its region not in state 1 or 7 to 9, and its all-ground strength less the
   unit's ground strength still above the region's needed ground strength, signed): the unit
   leaves its AI (`ai_remove_unit(u, 0)`), home = `other_home`, it fills the record and takes
   immediate 0x9C; `previous_update` is kept. Otherwise `ai_request_guard_unit`, then
   `previous_update` = elapsed, **even when the request was suppressed**.

`ai_request_guard_unit(p, g)`: nothing within 30 seconds (unsigned) of the stamp a
hit on one of the player's buildings with AI writes (`computer-ai-military.md` 7). Else the
cost (the tank form) joins the needs, a **kind 2** request at **0x32** with the record as
context, and the prerequisites at 0x31 as military requests for the region of the record's
**home** (`ai_enqueue_unit_prerequisites`, shared with `ai_request_unit`).

## 3. Records from scripts and buildings

The allocation they share (`add_guard_ai_request`): nothing for a player past 7 or
a full pool; else the free head heads the list, type 1, no deaths, no parent, the unit as given,
home = `other_home` = the point.

- **`place_guard`** (0x3D, unit then position kind; the town is tested before the operands):
  `create_guard_ai_at_town_position` at `get_ai_town_guard_position`:
  0 the town's position, 1 its mineral (none: nothing), else its first gas building in state 3,
  else in state 2 (none: nothing). No duplicate test.
- **`guard_resources`** (0x3F, unit): for each resource area 1 to the count whose flags hold
  neither occupied nor reserved (an area past 249 counts as free, at 0, 0), a record at its
  center unless one of the player's records (any, those just added included) has its **home**
  within 0x120 (`approximate_distance`, inclusive).
- **`guard_all`** (0x5C): no records; `mark_ai_region_for_town_unit` for every unit of the
  player in player-list order, dying ones included.
- **`add_building_ai`** (`computer-ai-towns.md` 1.3), after the unit joins the town: a **Bunker**
  after 60 elapsed seconds asks for a Siege Tank (5) then a **Ghost (1)** at its position (the
  Ghost's record heads the list; witnessed in `c4152`'s dumps); else a **Missile Turret**, when
  the town's workers then buildings count four turrets or more (each turret one, any other unit
  what its queue holds, `unit_build_queue_search_for_type`), a Ghost.
- **`give_ai`**, a unit given to a computer, or one a trigger creates for it
  (`create_unit_at_clamped_map_position`; `aud-818-f6246`): a type without AI flag
  0x2 takes guard AI exactly as a map unit does (`computer-ai.md` 3.2).

## 4. Filling a request

The producer starts a kind-2 request as a kind-1 one (`computer-ai-towns.md` 2.9), the queue
slot keeping kind 2 and the record. When the unit is trained, `add_trained_nonworker_ai`: kind
2 with a record **without a parent**: `attach_guard_ai_to_unit` (home =
`other_home`, parent and the unit's pointer set, nothing else, no order: the unit keeps the
Guard that `finish_unit_post` gave it, whose next turn draws and becomes 0xA0). With a parent,
the slot becomes kind 1 for the region the unit stands in (written back, into the producer's
freed record for a hatched unit), and the unit joins it as military.

**Morphs.** A Guardian or Devourer request morphs the first Mutalisk of the player's, a Lurker's
the first Hydralisk (`find_ai_mutalisk_for_morph`, `find_ai_hydralisk_for_morph`):
alive, no previous attacker, no order target, and a guard, or military in a region
in state 0, 4 or 5; failing that the last military one seen; none: the request is discarded.
The race, requirement, cost and limit tests run on that unit as for a producer; then
`prepare_build_unit` on it, `ai_remove_unit(it, 0)`, kind 2 attaches it to the record, any
other kind adds it as military (forced) to the context region; the request completes and it
takes immediate 0x2A. A meld (Archon, Dark Archon) is `computer-ai-military.md` 3.3.

## 5. Before the first town, and an idle producer

`remove_unassigned_guard_ai`, from `start_town` with no town yet: every unassigned
record freed in list order (the last freed heads the free list). The town then takes only units
without AI, so filled map units' records stay and their units never join it.

`ai_request_unit_for_idle_producer` with a pending unit `u`, before the 0xE4 test:
`has_reachable_unassigned_guard_ai` (an unassigned record whose type is exactly
`u`, safe at `other_home`) then `expedite_unassigned_guard_ai_for_unit_type` (
every unassigned record with `previous_update` non-zero and its tank form equal to `u` gets
`previous_update` 1). So a pending sieged tank finds its record and expedites nothing. The
producer then asks for its **default army**, as with 600 minerals and 300 gas and no flag 0x4:
by producer, the first unit not blocked (`ai_unit_request_is_blocked`: requirements
failing or the defined maximum reached; some only the maximum), as a military request at the
given priority for the producer's region, preserving flag 0x1, **not** bypassing flag 0x200:

| producer | first | then |
|---|---|---|
| Larva | Hydralisk | Mutalisk |
| Barracks | Marine (maximum only) | Ghost |
| Factory | Vulture | Siege Tank |
| Starport | Wraith (maximum only) | Battlecruiser |
| Robotics Facility | Reaver | |
| Gateway | Dragoon | Zealot (maximum only) |
| Stargate | Scout (maximum only) | Carrier |

## 6. Losing the unit

`ai_remove_unit` (death or a change of owner): parent cleared, `times_died` + 1 up to 100; the
record stays. State 7 handing its military to its target (`computer-ai.md` 6.6) then walks the
square of 0x100 around the target's center (`find_unit_in_square_with_callback`, finder order):
each unit with guard AI out of a bunker, of the region's player, standing in the target, leaves
it (`ai_remove_unit(u, 0)`) and joins the target's military, forced
(`reassign_guard_ai_unit_to_region`).

## 7. Orders

- **Guard (0x02)** of a computer's unit with guard AI becomes **AI Guard (0xA0)**
  (`computer-ai-towns.md` 3.2).
- **AI Guard (0xA0)** (`order_ai_guard`), gated: at timer 0, timer 15; a spell
  (`ai_spell_cast(u, 0)`) or a target (`ai_update_attack_target`) ends it; an Observer stays; no
  guard AI, or standing exactly on home: immediate 0x9C; else a sieged tank queues Tank Mode, a
  queued Computer Return (0xA3) to home, and the queue's next order begins.
- **Computer Return (0xA3)** (`order_ai_return`), gated, no timer: a target ends it;
  a Medic runs its idle order and continues only while still in 0xA3; state 0 sets the move
  target (refused: retry) and goes to 1; no AI: it stays; other AI: immediate 0x9C; arrived
  (`unit_move_target_reached_state`): **home is where it stopped**, immediate Guard.
- **The guard's 0x9C turn**: its units.dat computer idle order, immediately; so Guard, a draw,
  0xA0 again.
- `ai_try_return_home(u, 0)` (`computer-ai-military.md` 5): a guard off home (outside home's
  region and 0xC0 of it, not a damaged Terran machine, no previous attacker, its target out of
  range, no Patrol queued) takes immediate 0xA3 to home. Called by `ai_unit_was_hit` (a
  transport, `computer-ai-military.md` 7), by **Attack Unit (0x0A)** for a computer's unit whose
  target is not a building (the return ends the turn; `combat/attack.rs`), and by a tank
  guard's special ability (not built: "a computer unit's special ability").

## 8. Not built

Bunkers and turrets being placed ("placing
an AI bunker or turret"); a Siege Tank's or other unit's special ability, a damaged Dropship
("a damaged computer Dropship"). A transport unloading is built (`computer-ai-abilities.md` 1).

## 9. Witnessed

| Capture | Shows | Matched through |
|---|---|---|
| `aud-900-f0` | map units' guards: Guard, 0xA0, 0x9C and the units.dat idle order; a Dropship guard retreating to a town region; a player's guards losing their units to a change of owner (`times_died` 1) | frame 20 (then `send_suicide`) |
| `aud-5105-f0`, `ai-5105` | map units' guards at frame 0 to 2 | frame 2 (then `start_areatown`) |
| `aud-4152-f5455`, `aud-4151-f5451`, `aud-4151-f5000` | `place_guard` of two Medics at a town | 5455, 5460, 5460 |
| `aud-4152-f5460` | every spending turn requesting both Medic guards (kind 2 at 0x32), the Barracks' pending Medic expediting them to `previous_update` 1, and the cycle again | 5810 (then an upgrade request) |
| `aud-661-f4600` | two Lurker guards from `place_guard` (Zerg, ShieldBattery): their requests with the Hydralisk prerequisite every 76 seconds, and (frames 7139, 7140) the morph path finding no Hydralisk and discarding the request | 7508, the whole game |
| `scn-ai-guard-replace` | a melee Terran's map Marine guard killed by Wraiths (397: parent cleared, `times_died` 1); the next turn (443) asks for a Marine, kind 2 at 0x32 with the record, `previous_update` 27, beneath the unaffordable Firebat defense requests; a Barracks discards those and starts it (490); a pending Marine then expedites the record to 1 (491); trained (851), the Marine fills the record (parent, home = `other_home`) and keeps its Guard, 0xA0 (852), Computer Return to home (861), arrives (974: Guard, home written, the same point) | 1098, the whole game |
| `scn-ai-guard-return` | a Use Map Settings computer's map Marine attacking a Vulture in its home region (37); hit (81: previous attacker), the attacker forgotten as it runs (113); chased 210 pixels out of its home's region, Attack Unit sends it home (176: immediate 0xA3 to home); arrives (240: Guard, home written, the same point), 0xA0 (241) | 300, the whole game |

Both returns arrive exactly at home, so no capture yet shows home moved to a different stopping
point.
