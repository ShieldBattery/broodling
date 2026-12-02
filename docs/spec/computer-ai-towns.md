# Computer AI: towns, spending and units

The economy of a computer player: its towns and their members, the spending turn and the heap
of requests, the units that act on the heap, the orders computer-owned units run, the hooks the
unit code calls for them, and building placement. The data, the start, the frame step, the
scripts and the regions are in `computer-ai.md`, whose status, conventions and section 8 (what is
not built) apply here.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*. Witnessed by the six melee captures of `computer-ai.md` as far as their openings
reach (313 to 1163 frames): towns, the heap, supply, worker AI, mining with the AI's
round trip, larvae and town halls training workers, the planner's resource marking and the
Overlord's patrol. Placement is unit-tested against this reading (`ai/placement/tests.rs`,
`grid_tests.rs`); which capture first places a building was not recorded here. The sparse audit of
`computer-ai.md` (25 of 27 captures exact to their last frame) witnesses what the openings do not
reach: expansion and its reservation, the worker transfer, the reachability flood from the move
hook, SCV repair and town recycling. Its two divergences are in `computer-ai.md` 10.

## 1. Towns

### 1.1 `start_town`

The opcode (handler (unnamed)) calls `aiscript_start_town` with the script's
player, centre and the resource area in its flags (`flags >> 3`, 0 for a melee script):

1. A player with no unit: none; the script stops.
2. If the player has no town yet: `remove_unassigned_guard_ai` (`computer-ai-guards.md` 5).
3. `allocate_ai_town`: the town pool's free head, **prepended** to the player's
   town list; player and position; `inited`, resource area, worker limit, main building, repair
   SCV, mineral, the three gas slots and the request list zeroed. The worker count, `in battle`
   and the two list heads **keep what the slot last held** (zero in a fresh pool).
4. Resource area = the argument; `resource units not set` = (area != 0).
5. Every unit of the player, in the player's unit list order, that is not removed or dying, has
   no AI, and is not in an assignment-blocking state (`ai_unit_has_assignment_blocking_state`:
incomplete, or in order 0x6A or 0x96): `add_town_unit_ai` (1.2). A worker still
   in training when an expansion's script starts its town stays out of it (`a2-194-f800`, f868).
6. Unless flag 0x20: region activation around the town and its chokes (`computer-ai.md` 6.2,
   6.5).

**Always a new town**, never one reused. Then the opcode stores the town in the script,
`mark_ai_player_started` (flag 0x2, difficulty from the global byte, 1), and for a computer runs
`ai_step_region` over **every** region of the map at once. A melee computer runs this in its
first object step, before any unit's body, so no starting unit ever acts without AI.

### 1.2 `add_town_unit_ai(town, unit)`

**A worker** (units.dat flag 0x8): the worker pool's free head, prepended to the town's workers;
type 2, target resource 1, parent, town, last update = elapsed seconds, reassign count and wait
timer 0; the unit's current harvest target cleared; the unit's AI = it; worker count + 1.

**Otherwise only a unit that can have building AI** (`unit_can_have_building_ai`: a
building other than the Vespene Geyser 0xBC, or a Larva 0x23, Egg 0x24 or Overlord 0x2A): the
building pool's free head, prepended to the town's buildings; type 3, parent, town, the five
queue kinds and contexts zeroed; the unit's AI = it. Then:

1. A **completed** Hatchery, Lair or Hive: immediate order 0x9C and secondary 0x66 (Spread
   Creep, if changed).
2. Unless flag 0x20: `mark_ai_region_for_town_unit` (`computer-ai.md` 6.3). With flag 0x20 the
   game marks only landed buildings other than 0x7C, 0x7D, 0x8F, 0x90, 0x92, 0x9C and 0xA2 (not
   built).
3. A town not yet `inited` becomes so, with no mineral and no gas.
4. The race's town hall, or an active town hall: the main building, **only if there is none**.
   Else the race's gas building or a geyser: the first empty gas slot, and with a resource area
   `resource units not set` = 1.

So a melee Zerg town starts with its four Drones (the worker list reversed from the player's
list) and, as buildings, the Hatchery (main building, turned to 0x9C), its three larvae and the
Overlord. Overlords are town members, and `build N overlord` counts them.

### 1.3 Joining and leaving

| Event | Function | Effect |
|---|---|---|
| a larva spawned by a Hatchery with AI | `order_spawning_larva` → `add_building_ai(hatchery, larva)` | joins the Hatchery's town, after its own 0x9C was issued |
| a unit trained or hatched for a computer | `add_ai_to_trained_unit` (3.9) | worker or Overlord: the trainer's town |
| a Drone starts a building | `order_drone_build2` → `transform_unit` → `unit_reset_worker_ai_town_membership` | for a computer owner: its worker AI freed, worker count − 1, then `add_town_unit_ai` as a building (an incomplete Hatchery gets no 0x9C) |
| a Drone starts an Extractor | `build_refinery`, `add_building_ai(drone, extractor)`, then the Drone is killed | the Extractor joins; the Drone's death removes its worker AI |
| an SCV places a building | `create_placed_building_and_start_construction` → `add_building_ai(scv, building)` | after the building's 0x2C |
| a Probe warps a building | `order_probe_build` → `add_building_ai(probe, building)` | before its 0x30 |
| a building places its add-on | `order_place_addon` → `add_building_ai(parent, addon)` | after the add-on's 0x2C, before its link to the parent; when the add-on completes, a parent with AI takes immediate computer idle (`order_build_addon`) |
| death, change of owner | `ai_remove_unit` (3.10) | the record leaves its town |

`add_building_ai(trainer, unit)`: only for a computer trainer with worker or
building AI; the town is the trainer's record's (+0x14 / +0x20 in both kinds). When the trainer
is the unit itself (an egg hatching), the towns forget it as a resource (3.10 step 2) and its own
building AI is freed (and the town forgets it as repair SCV or main building). Then
`add_town_unit_ai`. A Bunker after more than 60 s, or the town's fourth Missile Turret, then asks
for guards (`computer-ai-guards.md` 3).

### 1.4 Counting a town's units

The town step (2.4) and `wait_build` count what a town has of a type over its **workers, then its
buildings**; a building also counts the type's Zerg morph results: Hatchery 0x83 counts Lair 0x84
and Hive 0x85, Lair counts Hive, Spire 0x8D counts Greater Spire 0x89, Creep Colony 0x8F counts
Sunken 0x92 and Spore 0x90. A unit counts 1 if it is of the type, else what its build queue
holds of it (`unit_build_queue_search_for_type`):

- a worker: 0 while constructing (order 0x1E, 0x21 or 0x22 with a target, or secondary 0x26 or
  0x3F with one); else 1 if its current queue slot holds the type and its order is 0x19, 0x1A,
  0x1E, 0x1F or 0x46 (on its way to build it);
- an Egg, Cocoon 0x3B, Lurker Egg 0x61, or a unit in order 0x2B or 0x2D: 1 if its current slot
  holds it;
- anything else: each of its five slots holding it.

`wait_build` counts only completed units of the type *(inferred)*; `wait_buildstart` and the
town step count as above.

### 1.5 Worker capacity

`get_resource_area_worker_capacity(area, p)`: areas outside 1 to 249 give 0;
`f` = the area's mineral fields, `b` = its minerals / 500; if `b` is at least the mineral fields
of all the player's towns' areas (`get_ai_player_mineral_field_count`), `cap = min(b, 2f)`, else
`f`; plus 3 a geyser. `get_resource_area_mineral_worker_capacity` is the same
without the geysers. A standard eight-field main of 1500 each: `b` = 24, capacity 16, 19 with its
geyser.

### 1.6 The request list

`insert_ai_unit_request(town, kind, count, id, priority, flag)`, from `build`,
`upgrade`, `tech` and `player_need`: nothing unless the town's player is a computer; otherwise
the first empty entry (below 8) of entries 0 to 98 gets `count << 3 | kind << 1 | flag`, the
priority and the id; **entry 99 is never written** (the scan returns at it), and a full list drops
the request. **Each execution appends**; nothing merges an entry with an earlier one. `upgrade`
takes levels up to 3 and ids below 0x3D (kind 1), `tech` ids below 0x2C (kind 2, count 1).
`upgrade 0 x` writes byte 0x02, still empty: the town step stops there and the next insert
overwrites it.

## 2. Spending

### 2.1 The turn: `ai_spend_money`

For the player the cursor serves (`computer-ai.md` 4.5), a computer with flag 0x2:

1. Placement failed and the three countdowns are each decremented if non-zero.
2. Flag 0x1 set. **The heap is emptied** (count 0) and the three needs zeroed: requests not taken
   by the next turn vanish.
3. Available minerals and gas = the player's, less what is committed (2.2); available supply =
   the race's supply provided (capped at its maximum) less used, in half units, for the race's
   worker type (`get_player_unit_type_supply_available`).
4. Defence priority 9; `step_guard_ai` (`computer-ai-guards.md` 2).
5. From 10 elapsed seconds, `ai_train_military` (2.3).
6. `step_ai_towns` (2.4).

### 2.2 Committed resources

`subtract_ai_committed_resources`: over the player's towns and their workers in
list order, each worker in order 0x19, 0x1A, 0x1E, 0x1F or 0x46 (on its way to build) for which
`check_unit_resources_and_supply(player, current queue slot's type, supply, 1)` passes has that
type's minerals and gas taken off the budget.

**Deposits add to the budget.** `deposit_worker_resource_cargo` calls
`add_ai_available_resources`: every deposit adds its amount to the depositor's
available minerals or gas, whoever the player, between turns as well (witnessed in `ai-2906`
from frame 160).

### 2.3 `ai_train_military`

Built: `computer-ai-military.md` 3. Over the player's regions 1 and up in states above 3, each
defence region reassigns units of its use lists or requests its build lists until its need is
covered, at the defence priority plus the region's priority add, then decays the defence
priority (one less after each region whose requests set flag 0x40). A pass over an empty list
credits 999, so with every defence list empty it requests nothing, which is the melee opening
(the scripts fill the lists only after it) — **but it still writes**: with flag 0x40 set on
entry (a request between turns, as the idle producer's) the first defence region's decay leaves
the priority at 8 and clears the flag. Then, unless flag 0x8 (`transports_off`, run by every
melee script at once), the tail, by the race byte:

- **Protoss**: with fewer than two Observers (all count), `2 − count` requests of **kind 8** for
  the Observer at 0x50 with no context, each cost added
  (`ai_request_unit_without_prerequisites`); then Shuttles (0x45).
- **Terran** with a completed Control Tower: Dropships (0x0B).
- The transports: with a region in state 4 or 5 served (the last in index order), up to 5 (2
  under flag 0x20) by the all count, at 0x50 if there is none else 0x32, as military requests of
  that region (`ai_request_unit(p, region, id, priority, 1, 1)`). Not built ("an AI's transport
  requests", marked only when one would be asked for).

### 2.4 `step_ai_towns`

Flag 0x400 set. Then for each town, newest first:

**(a) Extra queue slots.** Each building AI of the town whose unit is the town's player's:
`cancel_queued_unit(unit, k)` (`production.md` 1.6) for relative slots k = 1, 2, 3, 4 in that
order, refunding each non-building in full and closing the queue up, the slots' kinds and
contexts moving with their entries (`copy_extended_build_queue_slot`; the slot left
empty keeps its stale kind). `[A, B, C]` becomes `[A, C]`, `[A, B, C, D, E]` becomes
`[A, C, E]`. What a producer queued behind its current item is refunded at the next turn.

**(b) Workers.** With a worker in its list (the head, not the count), remember whether the count
is over the limit. With none and other
towns, `ai_town_transfer_workers(town, 1)` (2.13), unless its main building is an
incomplete Hatchery.

**(c) The request list**, entries in order up to the first empty one:

1. **What the town has**: an **upgrade** (bits 1–2 = 1), the player's level plus each of its
   live units in order Upgrade (0x4C) on it (the maximum level is not read); a **tech** (2 or 3),
   1 when researched (Medieval Man not counted) or some live unit of the player's is in order
   Research (0x4B) on it, else 0; a unit with flag 1, the player's all count; a unit with flag 0
   (`build` always gives 0), the town count of 1.4.
2. Unit entries are skipped while `in battle` is non-zero; upgrades and techs never are.
3. `need` = the entry's count, **capped at the worker limit whenever the id is the race's worker
   id** (Terran 7, Zerg 0x29, else 0x40), whatever the kind: a Terran's Infantry Weapons and
   Irradiate (both 7) are capped too. **The limit is 0 until the planner first sets it**, later in
   the same turn, so a new town asks for no worker on its first turn.
4. `need − have` requests, each at the entry's priority, except **0x96 for the race's town hall
   when the player has under 600 minerals** (not under flag 0x20); each through 2.5. Under flag
   0x20 an upgrade or tech request is stepped down instead: a counter local to the town step (0
   at its start, carried across entries and towns) gives `priority − counter` and grows by one
   while it is at most the priority, else 0; each such request clears flag 0x400 (set at the
   step's start; `wait_upgrades` waits on it). So an `upgrade 3 x` at level 0 asks three times
   in one turn, each at the level-0 price.

**(d) Gas.** For a town with more than one worker, or one with a main building when the race's
gas building is the Extractor, and when the spending percentages (2.6) give gas a share or the
town has no mineral: with no usable gas building (state 3) in its slots, the first raw geyser
(state 1) in slot order asks for the race's gas building at **0x5A**; with one, a remaining raw
geyser asks at **0x50** when the worker count has reached the limit or 15 and the player has 500
minerals.

After the towns: if a town was over its limit and there is more than one town, a transfer of one
worker into each town with a completed main building under its limit (2.13). Then **on the oldest town**: `ai_maintain_supply` (2.7), and the bunker and turret
requests of regions flagged 0x02 or 0x10 (not built).

### 2.5 The heap

**From a town.** `ai_enqueue_town_spending_request`: kind 1 becomes **5**
(upgrade), 2 becomes **6** (tech), a unit **4** if a worker, **7** if an add-on, else **3**; then
the cost and the enqueue. `ai_enqueue_town_unit_spending_request`, for gas and
supply: dropped while the request stamp is set and less than 30 s old, unless the gas building or
priority 0x8C (the stamp is written only by `ai_unit_was_hit`, so never in an untroubled game).
Other kinds: 1 military, 2 guard, 8 special (the Observer).

**Costs.** `add_ai_spending_request_cost` adds the request's cost to the needs:
units.dat minerals and gas and the supply required, doubled for a two-per-egg type
(`get_unit_ai_cost`); an upgrade the price of its next level at the player's level
now (`get_upgrade_ai_cost`, 16-bit), a tech its techdata cost, neither with supply.
**The cost is added even when the enqueue then drops the request.** The release recomputes the
top's cost the same way, so an upgrade finished in between releases the next level's price.

**`ai_enqueue_spending_request(p, kind, id, priority, context)`**:

1. Kinds 1, 2, 4 and 8 with an id below 228 are dropped when the unit limit is reached
   (`ai_unit_limit_reached`: limit 0 never, 0xFF always, else the all count, with
   Siege Mode for a tank, at or past it). So `define_max` caps workers and military, not
   buildings.
2. Slot = count, count + 1; **a full heap of 63 overwrites slot 62** and keeps the count.
3. Sift up: swap with the parent `(i − 1) / 2` while strictly greater; an equal priority never
   rises.

**`pop_ai_spending_request`**: the last entry moves to the top and sifts down,
taking the right child unless it is past the end or the left is strictly greater (**ties go
right**), while the child is strictly greater.

**Complete and discard**: `release_ai_spending_request_cost`
 then the pop. The release takes the top's cost off the needs, saturating at 0, and
when completing also off the budget (wrapping); for ids 0x2C, 0x3E, 0x3F, 0x44 and 0x67, whatever
the kind, it releases nothing.

Units read only the top: its kind is 0 for an empty heap.

### 2.6 Spending percentages

No gas need: gas 0 %. Else no mineral need: gas 100 %. Else with `dm = mineral need − minerals`
and `dg = gas need − gas` (signed): `dm > 0, dg ≤ 0` gives 0 %, `dm ≤ 0, dg > 0` 100 %,
otherwise `gas need · 100 / (mineral need + gas need)`. Read by the town's gas (2.4 d) and the worker
sharing (2.12).

### 2.7 Supply: `ai_maintain_supply(town)`

The supply unit is the Overlord, Supply Depot or Pylon; `avail` is 2.1's supply available.

1. A disabled unit of the player's in a safe region (`ai_has_disabled_unit_in_safe_region`;
never while a Pylon is incomplete): another rule (not built).
2. `avail ≥ 13`: nothing. Used + 13 within the town hall's supply: nothing. Else `want = (used +
   13 − the hall's supply) / supply per unit + 1`.
3. `avail` non-zero under flag 0x10 (`farms_notiming`, which the melee scripts set at once):
   nothing.
4. `have` = the town count of the supply unit (1.4) summed over the player's towns. If `want >
   have`, one request at **0x8C when `avail ≤ 8`**, else 0x78, through the town-unit enqueue.

So under `farms_notiming` supply is asked for only when it has run out.

### 2.8 Producers: `ai_try_progress_spending_request(unit)`

A unit with building AI runs this from its 0x9C turn (3.3); true reloads its timer to 45, false
to 3. An Overlord first takes a patrol leg when it stands at its move target (3.7); a Comsat or
Silo has its own branch (not built). A rich player (over 1500 minerals and gas) first asks an
idle producer for a unit (not built). Then, by the top request's kind. **A retry after a
discard never gives the result**: the call that discards returns its own value.

- **Empty**: the idle producer's request (2.9); if the heap then holds one,
  `ai_try_start_unit_spending_request` with retry suppressed gives the result, else true. So a
  pending unit the producer cannot start leaves it waiting 3 frames (`a2-603`, `a2-296`: a
  Supply Depot asked for a Marine; `a2-1666`, `a2-2791`: a larva).
- **1, 2** (military, guard): `ai_try_start_unit_spending_request` (2.9).
- **3** (a town's building or Overlord): unaffordable: false. An Overlord: a larva
  `prepare_ai_build_unit`s it (kind 3, the town) and, if that succeeds, takes immediate 0x2A and
  completes the request; false either way. Lair, Hive, Greater Spire, Spore or Sunken, for this
  town: wrong race or requirements failing go to `handle_failed_ai_spending_request(p, unit, 0,
  0)` (discard on a discarding code (2.10), the race's 0x19 included, then retry);
  false. `prepare_build_unit` failing: false. Else immediate 0x2B, complete; true. **Any other
  building: false: only workers build those** (2.11).
- **4** (a worker): for another town or race, requirements failing (**never discarded**) or
  unaffordable: true. Limit reached: discard; true. Else `prepare_build_unit` (it spends at
  once); if it succeeds, a larva immediate 0x2A, another producer secondary 0x26 (Train, if
  changed), then complete; true. **Nothing checks that the producer is idle**: a town hall already
  training queues a second worker, paid for, which the next turn refunds (2.4 a).
- **5, 6** (upgrade, tech): no town, race or producer test: every building AI of the player
  that polls it runs `check_upgrade_requirements` or `check_tech_research_requirements`, which
  picks the producer. Failing: on a discarding code (2.10) a discard and the retry; any other
  code keeps it at the top, **blocking every lower request until the next turn** (0x19 another
  building's, the usual case; 5 the right one busy; 0xC already in progress, so the second of a
  multi-level `upgrade` blocks the rest of the turn; 0xE at its maximum, re-asked every turn).
  Then affordable (`check_upgrade_resources` / `check_tech_resources`: the player's minerals and
  gas, signed, then the budget, no supply) and `start_upgrade` / `start_research`
  (`production.md` 1.5): immediate 0x4C or 0x4B, complete. **True in every case.** Medieval Man
  makes every tech fail with 0xD, discarded by the first building that polls it.
- **7** (add-on): for this town only. Race or requirements (the add-on's units program makes the
  parent) failing: the discard test; unaffordable: nothing. Placement: the add-on beside the
  parent where it stands (4.2), else under flag 0x20 a remembered search near it at radius 0x40.
  Found: complete (for the town's player), immediate 0x24 Place Add-On at the spot, the build
  queue cleared (`clear_build_queue`), the add-on type written. Not found: discard and retry.
  **True in every case.**
- **8** (the Observer): no town test. Race or requirements failing: the discard test; false.
  Unaffordable: false. Limit reached: discard; false. `prepare_ai_build_unit` **with slot kind 5**
  and no context failing: false. Else secondary 0x26 (if changed), complete; true.

**Affordable** (`ai_can_afford_unit_request`): the engine's
`check_unit_resources_and_supply(p, id, supply, 1)` on the player's real resources and supply,
then the cost (supply doubled for two per egg) within this turn's budget, all unsigned.

`prepare_ai_build_unit(unit, id, kind, context)`: `prepare_build_unit` (`commands.md`
4.4: the first empty slot from the current one, supply checked only for the current slot, spent
unless a building) and, on success, that slot's kind and context. When a trained unit finishes,
`clear_extended_build_queue_slot` zeroes its slot's kind and context.

### 2.9 Military requests and the pending unit

**`ai_request_unit_for_idle_producer(p, producer, 0x32)`**, with an empty heap:
only for a producer not in an assignment-blocking state (1.1) and in secondary order 0x17.
With no pending unit: over 600 minerals and 300 gas and without flag 0x4 the producer's default
army (`computer-ai-guards.md` 5); else nothing. With one, it is taken and cleared; an
unassigned guard of the type is brought forward and the producer asks for its default army
instead (`computer-ai-guards.md` 5); 0xE4 does nothing. The request
(`ai_request_unit`, preserving flag 0x1, bypassing flag 0x200): flag 0x40, the cost,
**kind 1 at priority 0x32 for the producer's region**, with the prerequisites of a Guardian,
Devourer, Archon, Dark Archon or Lurker (`computer-ai-military.md` 3.1). It returns whether the
heap's top kind is non-zero; it does not try the request itself (2.8 does).

**`ai_try_start_unit_spending_request(p, producer, suppress)`**: **true only when
it starts the unit.** A Guardian, Devourer or Lurker morphs another unit of the player's
(`computer-ai-guards.md` 4); the melds (Archon, Dark Archon) are not built. Wrong race (`unit_matches_requested_race` sets code 0x19) or
requirements failing: on a discarding code, discard and, unless suppressed, retry; false.
Unaffordable: false, after a discard and, unless suppressed, a retry, **unless flag 0x20** (a
campaign AI keeps it). Limit reached: discard; false. `prepare_ai_build_unit` with the request's
kind and context failing: false. Else complete, then a Larva, Mutalisk or Hydralisk takes
immediate 0x2A, another producer secondary 0x26; true.

In a melee opening this runs for `ZMCx`'s early pool (`random_jump 0x20`): its `train 6
zergling` arms the pending unit each time it runs; the next idle larva asks for a Zergling, whose
requirement check fails with code 8 while the pool is unfinished, so it is discarded.

### 2.10 Requirement errors

`check_unit_requirements` keeps the error code of its failure in a global,
reset to 0 first. `handle_failed_ai_spending_request` and the same
test inlined elsewhere **discard a request only for codes 2, 7, 8, 13, 21 and 23** (`0xA02184 >>
e & 1`); any other keeps it at the top until the turn empties the heap.

| Code | Cause |
|---|---|
| 1 | producer not the player's |
| 2 | type unavailable to the player (discards) |
| 3 | producer's queue full, hangar full |
| 4 | add-on condition |
| 5 | producer busy (constructing, researching, upgrading, burrowed) |
| 7 | producer must be landed (discards) |
| 8 | a required unit missing (discards) |
| 9 | a required tech |
| 0xA | producer disabled |
| 0xC | upgrade or tech already in progress |
| 0xD | tech already researched (discards) |
| 0xE | upgrade at its maximum level |
| 0x10 | unit id out of range |
| 0x11, 0x12 | tech, upgrade id out of range |
| 0x14 | producer incomplete |
| 0x15 | op 0xFF22 (discards) |
| 0x16 | hallucinated producer |
| 0x17 | no program: never available (discards) |
| 0x19 | wrong producer or race (also `unit_matches_requested_race`) |
| 0x1A | Brood War op outside Brood War |

The up-front tests, in order: id 0xE4 or more 0x10, another owner 1, incomplete
0x14, disabled 0xA, unavailable 2, queue slot 4 holding a unit 3, hallucination 0x16; no program
0x17. In the program a group that sums to 0 with its empty-fail flag set fails with **8, even
with a "current unit is" mismatch pending**; only the end of the program turns a
pending mismatch into 0x19. Under the legacy rule (`production.md` 1.2: a replay before build
6342, or one with no `GCFG`) a mismatch leaves the empty-fail flag set unless the player has a
completed unit of the named type, so **a Marine asked of a Supply Depot before the Barracks is
done fails with 8 and is discarded** (`a2-296-f2400`, f2457; under the current rule 0x19, kept).
Op failures: 0xFF05 7, 0xFF07 to 0xFF0B, 0xFF11, 0xFF26 5, 0xFF0E, 0xFF10 3, 0xFF22 **0x15**,
0xFF23 0x17, 0xFF24 0x1A, 0xFF25 9; 0xFF04 and 0xFF0C 4, or with a mismatch pending the code the
check began with, 0. Witnessed: a Hatchery polling a Drone request fails with 0x19 and keeps it
(`ai-262`).

`check_upgrade_requirements`: id 0x3D or more 0x12, another owner 1, incomplete
0x14, disabled 0xA, at the maximum level 0xE, in progress 0xC, no program 0x17.
`check_tech_research_requirements`: id 0x2C or more 0x11, then 1, 0x14, 0xA,
unavailable (unless Medieval Man) 2, in progress 0xC, researched or Medieval Man 0xD, no program
0x17. Both reset the code to 0 first. The generic interpreter (`check_dat_requirements`)
fails an empty group with 8 whatever op left it empty, a pending mismatch at a
group's end with 0x19, and after the record a hallucination without 0xFF1E with 0x16.

### 2.11 Workers build: `ai_worker_try_start_town_building(town, worker)`

From `unit_ai_worker` (3.5). Nothing unless the top request is kind 3, for this worker's town
(any town's for a Supply Depot), and the worker has been reassigned fewer than 3 times; its race,
requirements (any failure) and affordability must pass. The position:

- **the race's gas building**: the first raw geyser among the town's gas slots, at its position,
  with no search; none: nothing;
- Bunker or Missile Turret: not built;
- **a Hatchery for a town that has a main building**: the search centred on
  `get_resource_area_town_hall_position` (4.3); a town with no resource area: not built;
- **anything else**: the search centred on the town's position, first refreshing the choke list
  for a Creep Colony or Photon Cannon (`ai_calculate_chokes_for_placement(p, region, 4)`, 4.2).

The search is `ai_place_building_near(worker, id, centre, remember, 0x40)` (4.1). Failing, the
request is discarded (`discard_ai_worker_building_request`) and its retry,
`ai_try_progress_spending_request(worker)`, does nothing for a worker: **one request is
discarded per failed placement**, the next top waits for the next worker's turn
(`aud-28-f8500`). Succeeding, the request **completes**,
then the worker takes immediate 0x1E (SCV), 0x19 (Drone) or 0x1F (Probe) at the position (another
type: nothing more), its queue is cleared and `prepare_build_unit` puts the type in it (no spend
for a building).

### 2.12 The expansion planner: `step_ai_expansion_planner`

For the player the planner's cursor serves, if it has a town; for each town, newest first:

1. Count the towns, and those with a gas building in state 3 or a raw geyser.
2. A town not `inited`, or with no main building or an incomplete one: not ready.
3. `update_ai_town_worker_saturation(town)`, below.
4. With a resource area, its mineral capacity (1.5) is summed; `in battle` is lowered.

Any town not ready: done. Otherwise it expands when the capacity is non-zero and under 16, or
over one town with capacity under 20 or fewer than two gas towns; or with no capacity, over one
town and fewer than two gas towns; or rich (2000 to 4999 minerals, 1000 to 2999 gas, flag 0x200,
fewer than 24 fields). Expanding is `start_ai_expansion_script_for_town`, which does
nothing until a `panic` position is set; the engine reports it once one is. A standard main
(capacity 16) does not trigger.

**Saturation**, for an `inited` town:

1. No resource area, or its units not set: the area (if none, `find_nearest_resource_area`:
**a melee AI measures from its start location over areas 1 to 8**, under flag
   0x20 from the town over all; the least `approximate_distance`, the later of equals); the gas
   units of the area (`find_resource_area_gas_units`: non-mineral resources of the
   area in active-list order, a fourth or later replacing the third, then ordered by distance
   from the area's centre, equals keeping their order) into the three slots; `not set` = 0; each
   one's region **marked as a town unit's** (`computer-ai.md` 6.3; witnessed at `ai-2906` frame
   70).
2. No mineral: `find_resource_area_mineral_field`, the first live mineral field of
   the area in the active list, and its region marked likewise.
3. With an area: **worker limit = the area's worker capacity** (1.5).
4. Worker sharing. Preferred resource 2, fallback 1; with a usable or depleted gas building, the
   fallback becomes 2 when the town has no mineral; with none, the preferred becomes 1. A budget
   of `worker count · gas % / 100`, capped at 4 a geyser of the area, or, uncapped and with the
   player under 800 gas, raised to 4, 3, 2, 1 at 20, 15, 10, 5 completed workers. Then each
   worker in list order: in order 0x21, 0x60 or 0x1A, or loaded, its last update = now; else one
   not updated for **60 elapsed seconds** takes immediate 0x9C, wait timer 10, reassign count + 1,
   last update = now, and a transfer of one worker to its town (2.13). Its target resource becomes
   the preferred while the budget lasts, else the fallback; each fourth gas assignment moves the
   preferred and fallback on (above 4 back to 2).

### 2.13 Expansion

`ai/expand.rs`. The `expand n, t` opcode (handler (unnamed)) runs `ai_script_try_expand(s, t,
mode n)` while the player has n towns or fewer: nothing when rich (5000 minerals and
3000 gas, without flag 0x20) or when the script's town has no resource area (a melee main has
none before its first planner visit); else `ai_choose_expansion_resource_area(p, area, mode)`
 and, for a non-zero result, `spawn_ai_script_for_resource_area`.
The planner's trigger (2.12) passes mode 2 through `start_ai_expansion_script_for_town`, which is
not built.

**The reservation.** Bit 1 (0x2) of the area's flags byte, beside the occupied bit 0 (the
recount of `gathering.md` 2.5 rewrites only bit 0): an area is free when `flags & 3` is 0, and
the bit is global, so one computer's reservation hides the area from every computer. The engine
keeps it as `ResourceArea::reserved`, and the oracle compares it. The choice sets it on the area
it returns; `allies_watch` (not built) sets it by `try_reserve_resource_area`;
`release_resource_area_reservation` clears it, from a town's recycling (3.10). It
leaks when the script pool is full, when the new script's `start_town` fails, or when the town
is never recycled.

**The choice.** For each free area in ascending id, `consider` it in category 8 (any), and in one
of 0 to 7 by its last recount: with more than 1000 gas, 0, 3 or 5 for more than 2000 minerals,
some or none; else with a geyser, 1, 4 or 7; else 2 or 6, an area with neither only in 8.
`consider_ai_expansion_resource_area`: reachable from the source area
(`ai_positions_are_reachable`, which asks `ai_regions_are_reachable`, the cache of
`computer-ai.md` 2.4, between the two centres' regions) by a route whose interior regions are all
safe, or by an unsafe one when the player has no transport (a completed Shuttle or Dropship, or
an Overlord with Ventral Sacs): the area competes on `get_path_distance_tiles` from the source's
centre; otherwise, with a transport, on straight distance; unreachable without a transport, not at
all. Each category keeps its least of each kind, the later id of equals. Then a row of the
priority table: row 0 (8, 0, 1, 3, 2, 5, 4, 6) for mode 1; row 1 (0, 3, 5, 1, 2,
4, 7, 6) when minerals exceed gas by more than 500; else row 2 (0 to 7). The first category in
the row with a path winner, else a straight winner, gives the area, which is **reserved**.

**The new script** (`spawn_ai_script_for_resource_area`): no free script slot, nothing (the
reservation leaks); else the free head is prepended at position t, wait 0, the player, the file
bit, flags `old & 6 | area << 3`, the area `(x − 1, y − 1, x + 1, y + 1)` around the area's
centre and the centre itself, no town. Then `activate_ai_region_for_player` on the centre's
region (not important) and, unless flag 0x20, `initialize_ai_town_choke_regions` there. The
stock blocks it runs start with `start_town` (the town gets the area and `resource units not
set` = 1, depth 2), ask for the town hall, and wait for it: the new town has no units until a
worker is transferred to it, which then builds the hall around the town's position.

**`ai_town_transfer_workers(town, n)`**, from `step_ai_towns` (2.4), the planner's
worker sharing (2.12) and a stale worker: nothing while the town is in battle; with a non-zero
worker count, n is capped at its limit less its count. The player's towns are walked oldest
first; a donor is skipped if it is the town itself, has one worker or none, or has no active town
hall as main building, or, when the town's worker count (read afresh for each donor) is
non-zero, has no more than its own limit. Each donor's workers in
list order that are completed and not in order 0x19, 0x1A, 0x1E, 0x1F, 0x21, 0x46, 0x53, 0x57 or
0x58 leave it (`ai_remove_unit`) and join the town (`add_town_unit_ai`) until n have moved.

## 3. Computer-owned units

### 3.1 Idle orders

`finish_unit_post` gives every finished unit of a computer (slot type 1) the
units.dat **computer idle order**: Guard (2) for SCV, Drone, Probe and Egg; 0x9C for Larva, the
Command Center, Nexus and most buildings; **0x9F (AI Patrol) for the Overlord**; 0x65 for the
Hatchery, 0xA4 for the Pylon (both end in 0x9C once the unit has AI, 3.8). A unit given to a
computer takes it too.

### 3.2 Guard (0x02) for a computer

`order_guard`, gated: the order timer = `rand_between(0, 15)` (source 0x1D) for
every owner; then for a computer only the **order id** changes, with no activation: AI Guard
(0xA0) for a unit with guard AI, Player Guard for a hero (units.dat flag 0x40) without AI,
otherwise **0x9C** (`aud-4225-f0`: a computer's map heroes). The gate has just set the wait to
8, so the 0x9C body first runs a gate later and meets the drawn timer.

### 3.3 Computer AI (0x9C): `order_computer_ai`

Gated, then its own test of the **order timer** (+0x54 / +0x70, the timer `step_unit_timers`
lowers): non-zero, nothing; else the timer = 15 and:

1. A Larva first runs the ordinary larva body (`order_larva`, a draw); a larva that died stops.
   So an AI larva wanders only when this timer lets it act. **A Medic**, with AI or without,
   takes its own branch here and ends the turn (`computer-ai-military.md` 4.1).
2. **No AI**: immediate computer idle order (so a unit without AI loops back to its idle order).
3. A special ability (3.4) that acts ends the turn.
4. Worker AI: `unit_ai_worker` (3.5), the timer left at 15. Building AI: the timer = **45 if
   `ai_try_progress_spending_request`** (2.8) returns true, else **3**. Military AI:
   `unit_ai_military`, then the timer = 3 (`computer-ai-military.md` 4.3). Guard AI: immediate
   computer idle order.
5. The race tails (3.4).

With the 9-frame gate (wait 8), a reload of 15 acts every 18 frames, 45 every 45 and 3 every 9.

### 3.4 Special abilities and race tails

`ai_try_special_ability_by_unit_type`: a cloakable unit in secondary 0x6D, an
Overlord carrying units, Vultures, tanks, Arbiters, Carriers, Reavers and Shield Batteries have
their own branches (not built). A Dropship at full hit points (displayed) and a Shuttle go to the
nearest town region (`ai_try_retreat_to_nearest_town_region`, true ends the turn), else unload
if loaded (not built), else have none; a damaged Dropship follows a unit in its AI search bounds
(not built; witnessed for the full one in `aud-900-f0`, frame 0). Missile Turret, Spore and Sunken Colony and
Photon Cannon take immediate 0x12 (Tower Guard) and end the turn; every other type has none.

Then the tails, as read: a damaged mechanical non-worker of a Terran type (`unit_race`, not its
owner's race), not in an AI attack region, that can move, unplagued and unirradiated, looks for
an SCV (not built); a Siege Tank picks its mode (not built); a burrowable
unit other than a Drone, not burrowed, in 0x9C or 0x02 at its move target with Burrowing
researched, burrows (not built). Drones, larvae, Overlords and buildings reach none.

### 3.5 Worker AI: `unit_ai_worker`

1. A non-zero wait timer is lowered and ends the turn.
2. Last update = elapsed seconds.
3. A Terran **worker** (`unit_race` of its type, not its owner's race: `aud-3955-f500` has a
   Zerg computer's SCVs, `aud-4154-f500` a Terran computer's Drones and Probes): repair
   (`ai_scv_repairs`, `ai/units.rs`). Over the town's buildings, those with no related unit and
   in a safe region (`ai_unit_is_in_safe_region`: its region not in state 3,
   without a target, not unsafe): the first incomplete one, else the most damaged (strictly, the
   first of equals) is repaired (immediate 0x22, the building's related unit = the SCV). Else the
   town's repair SCV (the first SCV to get here) repairs the nearest unit within 0x800 that
   follows it (`find_nearest_unit_around_unit`, `unit-finder.md` 4.4): the player's, not a
   worker or building, its order target this SCV, in its group, repairable (filter (unnamed):
   `check_order_targeting` for 0x22). The Repair order itself reports when it fails on the
   computer's path ("a computer SCV's repair", `orders/repair.rs`).
4. `ai_worker_try_start_town_building` (2.11); done if it started one.
5. Nothing more unless the main building is an active town hall.
6. **The resource.** Target resource 1: a worker whose current harvest target is a mineral field
   keeps it, with no fallback. Otherwise the town's mineral unless its **AI-used byte** is set,
   else the AI's search (3.6) from the worker's position, avoiding marked fields while the town
   has 12 workers or fewer, falling back to the town's mineral; the fallback is the first gas
   building in state 3, else 2. Target 2, 3, 4: the first of gas in state 3 at that ordinal, then
   state 3 at ordinals 1, 2, 3, then state 2 at 1, 2, 3; the fallback is the town's mineral.
7. `ai_worker_gather_from_resource`: carrying minerals, immediate 0x5A; gas, 0x54.
   Else the preferred resource, or the fallback when it is missing, a geyser or incomplete; if
   that one is usable, **immediate 0x4F (Harvest) at it, and its AI-used byte = 1**.

Gas states (`get_ai_gas_resource_state`): 0 none or removed, 1 a geyser, 3 the race's
gas building with gas left, 2 one run dry. `get_ai_town_gas_resource_by_state`
takes the n-th of the three slots in a state.

So the first workers of a fresh town (no mineral until the first planner visit, harvest targets
cleared) each search, marking field after field; once the town's mineral is set, the first worker
to come takes it if unmarked. The mark is cleared only by a town's recycling, so in an opening it
sticks for the field's life.

### 3.6 The AI's mineral search

`find_mineral_field_without_active_gatherer_near_point(worker, point, avoid)`: none
if player 11 has no completed mineral field of the three types; else the nearest unit within
**512 pixels when avoiding, 256 otherwise** passing `mineral_field_point_filter` (`gathering.md`
2.3, with a path limit of twice the radius), with no active gatherer, and, when avoiding and the
**worker's owner is a computer**, with its AI-used byte clear (filter (unnamed)).

### 3.7 AI Patrol (0x9F): `order_ai_patrol`

Gated, then the order timer as 0x9C (reload 15):

- **State 0**: following a target unit, move to it and stay. Else a unit that is some region's
  detector, or one the player wants (flag 0x100), goes to state 1 (not built); otherwise state 2.
- **State 1**: the detector's region (not built).
- **State 2**: detection wanted: not built. Else, **standing at its move target**, a leg:
  `choose_ai_patrol_target_position` and a bare move-target update to it; the order stays 0x9F.

A finished Overlord's 0x9F has no target: its first turn goes to state 2 without moving, its
second (18 frames later) finds it at its own position and picks a leg.

**`choose_ai_patrol_target_position`**: the unit's region's neighbours less the
trailing ones path searches skip, in list order, each whose AI state is **4 or 5** sorted into
four buckets of up to 16 by its region flags: owned and not patrolled, owned and patrolled,
neither, patrolled only. From the first non-empty bucket, `bucket[rand(0x37) % size]`; all empty:
**no draw**, the unit's own region. If that region is not in state 4 or 5, the nearest region
(centre distance, strictly less, lowest id first) that is replaces it. That region gets flag
0x04, and its centre is the target. Before `start_town` every state is 0 and an Overlord drifts
to its own region's centre without drawing.

### 3.8 Hooks in the order machinery

Two tests decide a computer branch, and they differ: the owner's **slot type**, and the unit's
**AI pointer**.

| Where | Test | Effect |
|---|---|---|
| `unit_begin_next_queued_or_idle_order`, empty queue; `..._at_position_if_queue_empty`; `order_spread_creep_init` (0x65) | AI pointer | 0x9C in place of the return-to-idle order, whoever owns the unit |
| `do_next_queued_order` step 8 | AI pointer | a unit with AI keeps its previous attacker |
| `do_next_queued_order` preamble | AI pointer | a burrowed unit with a queue: not built |
| `finish_unit_post`, a change of owner | slot type | the computer idle order (3.1) |
| `order_guard` | slot type | 3.2 |
| move-target updates, after the unchanged-target return | AI pointer | `ai_prepare_moving_to` may refuse the move (below) |
| `order_return_resources` (`gathering.md` 1.3) | AI pointer | no depot: immediate 0x9C; arrival: 0x9C, not 0x51 or 0x55, is prepended at the harvest target, then the deposit |
| the deposit | AI state exists | the depositor's budget (2.2) |
| the mineral search | slot type | 3.6 |
| the harvest bonus (`gathering.md` 1.5) | AI pointer, difficulty 2 | never: difficulty is 1 |

**The return trip.** At the depot a computer worker prepends 0x9C targeting its field and
activates it (the queue holding the 0x97 of the gathering entry), deposits, and at the next
frame's gate, if its order timer is 0 (the mining timer has long run out), `unit_ai_worker` keeps
its field and issues 0x4F, which queues behind the uninterruptible 0x97; 0x97 re-queues itself
behind it and 0x4F becomes 0x55. One frame more per trip than a human's, plus the mark and the
last update.

**`ai_prepare_moving_to(unit, point)`**: true (refused) in order 0x60. False for a
flyer, a subunit, a move to its own position, a unit that cannot move, an SCV repairing an air
unit, an unwalkable target region. Within the same ground group, false when the unit is in an AI
attack region or `ai_unit_can_reach_position` holds (a Reaver 960 pixels or more away excepted).
That test asks `ai_regions_are_reachable` *(inferred from two readings)*, whose flood writes the
reachability cache (`computer-ai.md` 2.4) for a destination past the region's neighbours.
Otherwise the game looks for a transport (`find_available_transport_for_unit`); with one it
queues the order and 0x60 and refuses, without one it lets the move through. The engine
(`ai_refuses_move`, called from both move-target setters for a unit with AI) asks the query for
every ground move within the group, so the cache is written as the game writes it; it refuses
only in order 0x60, lets every other move through, and reports a move the query rejects, or one
to another group, when the player has a Dropship or Shuttle ("an AI unit fetching a transport").
Witnessed: `aiaudit-2715`, `2716`, `4018` and `918` matched only with the flood. The Reaver
exception and an SCV repairing an air unit are not modelled *(unchecked against a capture)*.

### 3.9 Training, morph and build hooks

`add_ai_to_trained_unit(trainer, unit)`, for a computer trainer: a Medic is cached;
a worker joins the trainer's town (`add_trained_worker_ai`, dropping an egg's own
building AI first); an Overlord gets building AI (`add_building_ai`); a Broodling is not built;
anything else gets guard or military AI by its producer's slot kind
(`add_trained_nonworker_ai`, `computer-ai-military.md` 4.5): **Observer, Archon, Dark Archon,
Lurker, Guardian, Devourer and the Nuclear Missile get none**, a hallucination military AI in
its own region. Its callers:

- `order_train`, a finished child: the child's idle order first (`finish_unit_post`),
  then this hook, the rally, `clear_extended_build_queue_slot`, the slot emptied;
- `order_unit_morph`: an egg becoming a Drone or Overlord, at the transform, before
  Zerg Birth;
- `order_zerg_birth`: a twin, and the unit itself unless a Drone or Overlord; the
  idle order is queued behind the uninterruptible 0x29, so **a hatched Drone gets Guard (a draw,
  then 0x9C) and a hatched Overlord 0x9F**.

`create_hallucination_copy` and `spawn_broodlings` also call it in the game; the engine does not,
as no computer casts.

**A worker with AI building.** Each time the body of SCV Build (0x1E, `order_scv_build`),
Probe Build (0x1F, `order_probe_build`) or Drone Land (0x46,
`order_drone_land`) runs for a unit with AI, it first sets the unit's gathering flag
0x800000 (`unit_set_gathering_flag(unit, 1)`; a human's worker never gets it there). A mining
worker the AI sends to build passes through the 0x97 reset, which clears the flag, and its build
order sets it again on its next body, so the flag stays set while the worker walks to the site
and builds. Witnessed by `ai2840-f1168` (every frame from 1168 to 1176: the Probe sent to build a
Pylon), by `aiaudit-2840` and `aiaudit-4457` to their last frames, and under stock playback by
`ai-265` (an SCV sent to build; every fourth frame from 820 to its last, 1301), which diverges
without the rule: it is the game's, not one of ShieldBattery's logic fixes.

### 3.10 Removal: `ai_remove_unit(unit)`

Called by `kill_unit` (after the Die order activates), by `unit_death_cleanup`
(after `remove_references`) and by `unit_changing_player`. **A killed
unit passes twice**: the second pass finds no AI but repeats the region pass.

1. The region pass (`computer-ai.md` 6.7), for every unit.
2. `clear_ai_town_resource_references`: for a resource, every town of every player forgets it as
   its mineral or a gas slot, and **every town with a resource area** gets `resource units not
   set` = 1, matched or not.
3. By the record: a worker leaves its town (worker count − 1); a building AI leaves its town;
   either way the town forgets the unit as repair SCV or main building, then
   `ai_town_try_migrate_and_recycle` (below). A guard AI keeps its record with no parent and
   `times died` + 1, capped at 100. A military record goes first, right after step 1
   (`computer-ai-military.md` 1.3).
4. `refresh_ai_medic_cache` (`computer-ai-military.md` 4.5), then the unit's AI pointer is
   cleared.

**A change of owner** (`unit_changing_player`, for any owner change, a gas
building's geyser included: `build_refinery` gives the geyser to the builder's
player before it becomes the building) removes the unit's AI first, so **a geyser taken by a gas
building leaves every town's gas slots**, and every town with an area gets `resource units not
set` = 1, before the new building joins its town (`a2-267-f3600`, f3607: an Extractor). After the
counters, `give_ai(unit)`: nothing for players 8 and above; a Medic is cached; a
type with units.dat AI flag 0x2 joins a computer's newest town (`add_town_unit_ai`; a geyser,
which can have no building AI, joins nothing); any other unit of a computer gets guard AI as a
map unit does (`computer-ai.md` 3.2). Every step acts only in a game with a computer.

`add_building_ai` and `add_trained_worker_ai`, when trainer and unit are one, clear the unit's
resource references (step 2) whatever AI it has, then free its own building AI.

**`ai_town_try_migrate_and_recycle(town)`** (`ai/units.rs`), built except the
migration, which reports itself ("an AI town's units migrating"); guarded against re-entry. A town with any building other than an Overlord is left alone. One with only Overlords
or only workers **migrates** if the player has another town: every building then every worker
goes, by `ai_remove_unit` and `add_town_unit_ai`, to the nearest other town (town positions,
strictly less, so the newer of equals); with no other town nothing happens at all. A migrated
town, or one left with neither buildings nor workers, is **recycled**: its scripts are freed at
once (active-list order, no flag change), **every resource container on the map gets AI-used
0**, its area's reservation is released, and it goes to the town pool's free head with its fields
as they were (so `in battle` and the worker count carry into the slot's next town). No draw. The
engine recycles a town left with neither buildings nor workers; for one left with Overlords or
workers and another town of the player's it reports the migration and does not move them; with
no other town it does nothing, as the game does. Recycling releases the area's reservation. The
soak's frame-2 stops on defence maps reach it
*(inferred)*: a computer starting without a town hall is defeated at the first trigger run and
its units go to player 11, each removal changing nothing until the last, which recycles the
town.

## 4. Placement

The AI's own search, separate from `placement.md`'s ring search. Code: `ai/placement.rs` (the
filters) and `ai/placement/grid.rs` (the grid, scoring and masks). No path here draws.

### 4.1 `ai_place_building_near(worker, id, centre, remember, radius)`

A remembered search fails at once while the player's `placement failed` byte is set, and sets it
when it fails; the spending turn counts it down, so one failure stops the player's placements
until its next turn. A Missile Turret searches radius 0x28.

### 4.2 `ai_place_building`

A 64 × 64 grid of candidate **top-left tiles** `(ctx − 32 + col, cty − 32 + row)` around the
centre's tile (signed division by 32, truncating toward zero). Per type first: town halls skip
the corridor filter; a Bunker, or a Creep Colony without flag 0x80, aims at the choke region
`select_ai_choke_region_needing_defense` picks, without corridors; a Pylon is
re-centred on the player's disabled unit nearest the centre (whole-map finder search *(bounds
inferred)*), without corridors. Then the grid (4.4), the corridors, and the scoring.

**An add-on** (units.dat flag 0x2), the worker being its parent: first the spot beside the
parent at the centre, `tx = ax/32 + cx/32 − pw/64` (and `ty` likewise; `(ax, ay)` the units.dat
add-on position, `pw` the parent's placement width), tested as `order_place_addon` tests it
(`update_building_placement_state(parent, p, tx, ty, id, 0, 0, 1, 0)`); free, the result is the
parent's tile-aligned centre, `(tx − ax/32) · 32 + pw/2`: the add-on is built in place. Taken,
the search runs for the parent's type (Command Center, Starport, Science Facility or Factory)
with the corridors on, so the parent lifts off and lands where an add-on fits; the result is the
parent's footprint centre. Witnessed: `aud-391-f4780` (a Machine Shop in place). The scoring:

- For each non-zero cell in row-major order, `d = get_path_distance_tiles(target tile's top-left
  pixel, cell tile's top-left pixel)`; the first cell with the least `d` within `radius` wins,
  else the first with the least beyond it. The beyond-radius best carries over between passes.
- The result is the footprint's centre, `tx · 32 + w / 2`.
- Distances never exceed 9999, so **the search fails exactly when the grid is empty**; the second
  pass (towards the original centre, with a choke only) never finds more.

`select_ai_choke_region_needing_defense`: of the global choke list, none when empty, the one when
one; else the choke farthest by path tiles from the player's Bunkers, Creep Colonies and Sunken
Colonies (the first of equals; the first of all with none).

`ai_calculate_chokes_for_placement(p, region, max)`: the global list rebuilt as in
activation (`computer-ai.md` 6.2) from the region's centre, taking for each enemy the first `k`
whose choke count is non-zero and at most `max`.

### 4.3 `get_resource_area_town_hall_position(area)`

Outside 1 to 249: nothing (the game leaves its outputs as they were). Else the area's farthest
resource from its centre (active list, the last of equals); none: the centre. Else the point
192 pixels from it toward the centre (the direction table scaled to 0xC0), or the centre if that
would overshoot.

### 4.4 `ai_update_building_placement_state`

In this order; "undone if empty" puts the grid back when a step leaves no cell:

1. **Build check** over the band of rows and columns `32 − radius / 2` up to (not including)
   `32 + radius / 2`:
   a cell is set when `update_building_placement_state(null, p, tx, ty, id, 0, 0, 1, 0)`
   (`construction.md` 1.1) passes with the worker as the unit pass's builder: no reachability
   step, every fog test passes, the worker never blocks and every other ground unit does,
   invisible ones included. A Command Center, Factory, Starport or Science Facility also needs a
   Missile Turret to fit at `(tx + 4, ty + 1)`.
2. **Group**: cells whose sample pixel (`centre − 1024 + 32 · (col, row)`) lies in another region
   group than the centre's are cleared.
3. **Safety**, except for town halls and Pylons: cleared where the sample's region has a
   neighbour (less the skipped trailing ones) in state 3, with a target or flagged unsafe.
4. **Path distance**: cleared beyond `radius` path tiles from the centre; empty here ends the
   search (no undo).
5. **Elevation**: cleared where the sample's elevation differs from the centre's; undone if empty.
6. **Walkable margin**: every map tile of the 64-tile window without the walkable flag clears the
   cells whose footprint grown by 1 meets it; undone if empty.
7. **Resource margin**, except for town halls: the player's active town halls and own resource
   containers, then (not for a Bunker) every neutral resource, each clear the cells whose
   footprint grown by 2 meets its footprint; undone if empty.
8. **Add-on space**: for each of the player's Command Centers, Factories, Starports and Science
   Facilities, the two columns 2 and 3 tiles right of its tile, over `bh + 1` rows up from the
   row below it; undone if empty.
9. **By type**: Turret and Photon Cannon, static defence spacing; Bunker, the same without a
   choke; Creep Colony, the same with flag 0x80 or without a choke; **Pylon**: cleared where a
   Photon Cannon would already have power (undone if empty), and no building spacing; any other
   type but a town hall, building spacing.
10. **Corridors** (applied by 4.2): the grid columns 27 to 33 and rows 28 to 33 cleared one line
    at a time in the table's order; a line that empties the grid undoes them all.

**Static defence spacing**: around each of the player's colonies, and each of its own Turrets,
Bunkers or Cannons of the type being placed, a disc of 17, 13, 9 or 5 cells (the largest that
leaves a candidate) is cleared, its top-left at `(unit − centre) / 32 − size / 2 + 31` (the
offset in pixels).
**Building spacing**: Barracks, Bunkers and Creep Colonies clear a margin of 1, Factories,
Turrets, Robotics Facilities, Gateways and Cannons of 2; then for Barracks, Factory, Robotics
Facility and Gateway only cells away from the grid's edge whose eight neighbours were all set
before those margins stay; undone if empty.

The masks, the corridor table and the arithmetic are in `ai/placement/grid.rs`; the per-building
table of which steps apply is the scratch reading's (r8 5) and follows from the list above.

## 5. Open questions

- `wait_build`'s completed count is inferred (1.4).
- The Reaver exception and the repairing-SCV exception of `ai_prepare_moving_to` (3.8).
- Which melee capture first places a building, and so witnesses 4: the depot, barracks, pylon,
  gateway and pool positions, the corridor cross, the two-tile resource margin, the first-cell
  tie order.
- `get_resource_area_town_hall_position` with area 0 has no defined result; the engine reports it.
