# Kernel: the object step, lists, pools, RNG and order timers

Everything else in the simulation runs inside the structure described here, so its ordering rules
are the ones every subsystem inherits.

**Status.** Every rule below was read from the 64-bit 1.23.10g (build 13515) executable. Rules
marked *(inferred)* were reasoned from partial evidence.

**Witnessed.** `cargo run -p broodling-oracle --bin witness-kernel -- <dump dir>` checks these
against full-state dumps of the real game, and all pass on a capture of one Terran against
Protoss replay (21 dumps, initialization to step 106):

- the free list's initial order and allocation from its head (5.1), by replaying the
  allocations through `broodling-core`'s unit pool;
- use counters of 1 on first use and 0 on unused slots (5.3);
- list consistency, and the unit count against the lists (3.4);
- the vision, main and secondary countdowns, by stepping `broodling-core`'s timers (3.6, 3.7);
- the frame counter reading the object step count minus 2 (3.1);
- the RNG formula: each dump's seed is a whole number of draws after the previous one's (3.5).

The frame-0 comparison (`broodling-oracle` `tests/frame0.rs`, `unit-creation.md` Status) also
witnesses, on every capture enrolled for it, creation order and list order at `init`
for every list: the free list, the active list (second-position insertion of buildings at
creation and of units when shown), the hidden, dying and revealer lists, all twelve player lists
(push at the head), and the lone sprite list, together with the pool use counts.

The early-step comparison (`broodling-oracle` `tests/early_steps.rs`) witnesses, on every capture
enrolled for it, the whole state after each of the two early object steps, with the draw counts
equal (564 and 564 draws from the seed on Pole Star, 503 and 504 on Anthem): the pass order of
3.1 and 3.2 as far as these units reach it (vision refresh on step 1 and its reset of every tile,
the movement pass before the visibility pass before the body pass, then the lone sprites); the
order gate (3.7) on every unit, including activation's wait of 0 and the wait of 8 after a body; the
first Guard bodies; and one list change inside a walk: a larva created by its Hatchery's body in
pass 9 is inserted at the second position of the active list and, the walk having chosen before
the step, is not visited that frame (its first body runs in step 2).

The opening comparison (`broodling-oracle` `tests/opening.rs`) witnesses, on Pole Star (runA and
runB), the frame loop (commands, counter increment, object step, trigger step; `subsystems.md`
"Frame pipeline") and 104 frames of the object step on one game: the whole state after the object
step and after the trigger step of every frame 96 to 104 equals the real game's, with the draw
counts equal (637 draws from the seed at frame 96, 644 at frame 104). That covers the main order
timer walk on step 10 (and its effect on every later gate), a unit created in pass 9 by a
building's secondary order going to the hidden list and being stepped by pass 10, and the bullet
pass, including freed bullet slots and their reuse order (5.1).

Whole replays played from the start and compared at every dump (`tests/replay_run.rs`,
`docs/subsystems.md` rung 5) take in what these do not: subunits, freed and reused unit slots, the
secondary walk at step 150, and walks during which units die or change lists. No check isolates
each rule of 3.3. Function names are the Binary Ninja database's; where a name there is
misleading, the note says so.

## 1. Contract

The kernel guarantees to the other subsystems:

- the order in which objects are stepped within a frame, and what each walk does when an object
  is added, removed or moved during it;
- which slot a newly created object gets;
- that every random draw comes from one sequence, in the order the passes below imply;
- when a unit's main and secondary order bodies are allowed to run.

## 2. State

Carried between frames:

- The RNG seed (one `u32`).
- For the unit pool: the free list, as an ordered sequence of slots.
- For each other pool (sprites, images, bullets, orders, lone sprites, fog sprites): how many
  slots are free. Which slots they are does not matter (section 4).
- The unit lists, each an ordered sequence: active, hidden, dying, revealers, invisible, pylons,
  and one per player. Subunits (turrets) are on no main list (active, hidden, dying, revealers)
  until they die: only on their player's list and in their parent's subunit link. Witnessed:
  `polestar-windows` frame 14200, Goliath 2992's turret 2991 is on player 0's list and on neither
  the active nor the hidden list (likewise every tank and Goliath turret in `polestar-long` frame
  14500).
- Per unit slot, surviving the slot being freed: a 5-bit use counter, the last occupant's move
  target, its repulse marker and its type id. `unit-creation.md` section 7 says how each is
  observed.
- The unit count.
- Three countdowns: main order timer walk, secondary order timer walk, vision refresh.
- Per unit: the main order wait and the secondary order wait.

Derived, not state:

- The per-source draw counters and total draw count beside the seed. They are debug counters.
- The initial seed, kept beside the live one. It is an input (see 3.5).

## 3. Ordering and RNG

### 3.1 The object step

`step_objects` runs once per frame, after the frame's commands and the frame
counter increment. The RNG is enabled for its whole duration.

**Object steps are not the same count as frames.** A capture shows two object steps completing
while the frame counter still reads 0, with units moving between them; from then on each step
advances the counter by one. So after the Nth object step the counter reads N - 2. The countdowns
in 3.6 and 3.7 count object steps: the first vision refresh is on the first step, and the first
main order timer walk on the 10th, when the counter reads 8. The two extra steps are made at game
start, before the frame loop; see `game-start.md`.

1. Disappearing-creep update (`update_dcreep_lists`). With empty lists it writes
   only its recede timer (`dcreep_next_update`): decremented, or reloaded from the
   a table in the executable indexed by `free_count >> 7` when it reaches 0 (9 with an empty pool).
   The scan of the nine lists finds nothing and returns before any draw (`creep.md` 2.2).
   Witnessed: 0 at init, then 9, in every capture's early steps (`anthem-zvp`, `polestar-long`),
   and in agreement on every single step of every capture.
2. Computer AI step (`step_ai_frame`). It first runs the AI scripts, which with no
   slot of type 1 exist only when a trigger's Run AI Script started one (`map-settings.md` 6).
   Otherwise, with no slot of type 1 it writes no unit, sprite or RNG state except one: a countdown
   (reload 300) and a second one (reload 6, a request flag) clear unit flag 0x80 on every active
   unit about once every 7 × 301 steps, or sooner on request. Flag 0x80 is read only by
   `ai_should_ignore_target` for computer attackers. Everything else it touches (scripts, regions,
   the resource-area statistics, spending, expansion, strength flags) is AI data or needs a type-1
   slot. In every game `step_resource_area_statistics` rewrites the resource-area table every 451
   calls, and every cargo deposit adds to the player's AI available-resource counters, human players
   included (`gathering.md` 2.5, 1.5); nothing a human-only game reaches reads them, and no draw was
   seen in them. Only the AI sets flag 0x80 (`computer-ai.md` 4.4), so the engine runs everything
   after the scripts only in a game that keeps AI state (`computer-ai.md` 4.1).
3. Vision refresh countdown (see 3.6). On a refresh frame: refresh visible terrain tiles (local
   display only), then reset tile visibility: the visible byte of every map tile `|= 0xFF`,
   skipped under the single-player vision cheats (`vision.md` 1.2).
4. Unit step (3.2).
5. Bullets (`step_bullets`): the active bullet list from the head. Its tail
   sets the iscript flingy and bullet contexts to null.
6. Non-unit flingies (`step_flingies`). One with no sprite is moved to its free
   list.
7. Lone sprites, then fog sprites (`update_lone_sprite_visibility`; despite the
   name it steps them). The fog sprite half is *(inferred)*.

### 3.2 The unit step

`step_units`, in order:

1. Main order timer walk, if due (3.7).
2. Secondary order timer walk, if due (3.7).
3. Active list: clear the disruption-web flag (unit flag 0x8000), unconditionally, on every unit
   that is on the ground or already has it, and on its subunit or, for a unit that can carry
   units, its passengers. Air transports without the flag are skipped, passengers included.
4. Disruption webs: if player 11's completed count of 0x69 is not 0, walk player 11's unit list
   from the head and, for each 0x69, border query (`unit-finder.md` 4.1) over its collision box:
   every ground unit found gets the flag, with its passengers (transport) or subunit. Air units
   are never flagged. The flag is the only source of bit 0x8000 (`spells-protoss.md` 1.5).
5. **Dying list.** Per unit, the next chosen first: a hidden unit that still has a sprite has it
   destroyed; then its sprite is stepped (a sprite left with no images is dropped); then it is
   kept while it has a sprite, and freed (`free_unit`) once it has none
   (`death.md` 1.12). A kept unit reveals range 1 on a vision refresh frame (human slots only)
   and has its visibility updated every frame (`vision.md` 1.3, 1.7). A unit with flag 0x4000 (its creep
   recession could not register, pool full) first retries it (`throttled_creep_update`);
   while that fails it is not freed (`creep.md` 4.4).
6. **Active list, movement** (`step_active_unit_frame`), with the iscript unit and
   flingy contexts both set to the unit first. A walk animation the movement starts
   runs inline (`image_set_iscript_animation` steps the script), so its order signals land on the
   moving unit: a Valkyrie's Walking sets its order signal 0x40, witnessed at frame 8354 of
   `tvz-f8295`. An attached subunit's movement switches only the unit context to the subunit and
   back.
7. On a vision refresh frame: revealer list, reveal each unit's area.
8. **Active list, visibility**: update each unit's visibility, and for units with invisibility
   flags (0x300) zero the invisibility effect count, then run the secondary order wait (3.7;
   `vision.md` 1.8, 1.9).
9. **Active list, body** (`step_active_unit_body`): timers (`unit-timers.md`), main
   order, secondary order, subunit, then the unit's own iscript step (`orders.md` 1.5). During the
   subunit's body the iscript unit context is the subunit, but the flingy context stays the
   parent.
10. **Hidden list** (`step_hidden_unit_frame`). A unit with invisibility flags
    (0x300) first has its invisibility effect count zeroed (`vision.md` 1.9).
11. Invisible list: refresh cloak states.
12. Pylon power update (`update_protoss_building_power`), only if flagged as needed
    (`construction.md` 1.4.3). The call is unconditional; the flag test is the
    function's first line, and it clears the flag at its end, also with an empty active list. The
    flag is set by a pylon's 0xA4 body, a pylon's death cleanup, an ownership change of a Protoss
    landed building, trigger unit moves and map load; not by a building's placement or
    completion.
13. Lurker hit ring: advance one frame (`advance_lurker_hit_tracking_frame`, called
    unconditionally).
14. **Revealer list, body**: the same `step_active_unit_body` as pass 9, timers included, on each
    revealer. Revealers get their order step last.

So every active unit moves before any active unit's order body runs, and an order body sees
every unit's position after this frame's movement.

### 3.3 How a walk reacts to changes

Each walk steps along a linked sequence. What it does when the sequence changes under it depends
on whether it picks the next unit before or after running the current unit's step.

| Walk | Next unit chosen |
|---|---|
| Active list, web flag clear (pass 3) | after the step |
| Player 11's list, webs (pass 4) | after the step |
| Active list, movement (pass 6) | after the step |
| Active list, visibility (pass 8) | after the step |
| Active list, pylon power (pass 12) | after the step |
| Every other unit walk (passes 5, 7, 9, 10, 14), bullets, flingies, lone sprites | before the step |

Passes 3, 4 and 12 change no list membership, so for them the choice is unobservable. Read at
`step_units` and `update_protoss_building_power`. After pass 14 the
iscript unit and flingy contexts are set to null.

Consequences, which are observable:

- A walk that chooses before the step is unaffected by the current unit being removed.
- If a step moves the already-chosen next unit to another list, the walk continues along that
  other list.
- A unit inserted at the second position of a list (3.4) while a walk is on that list:
  - is never visited by a walk that chooses before the step, since the next unit was already
    chosen;
  - is visited by a walk that chooses after the step only if the walk is at the head when the
    insertion happens.
- A walk that chooses after the step follows whatever the current unit's link is once its step
  has finished, so a unit that moves itself to another list drags the walk with it.

### 3.4 List insertion

Units and pool slots share one insertion helper, "insert after the head"
(`insert_order_after_list_head`; the name is misleading, it is generic). Into an
empty list the new element becomes the head. Otherwise it becomes the **second** element.

| List | Insertion | When |
|---|---|---|
| Active | second position | a landed building is created; a hidden unit is shown |
| Hidden | second position | any other unit is created; an active unit is hidden |
| Revealers | second position | a scanner sweep or map revealer completes |
| Dying | second position | a unit dies; a dying subunit is inserted directly |
| Pool free lists | second position | a slot is freed |
| Per-player | head | a unit is initialized |
| Invisible | head | a unit gains its first invisibility effect |
| Pylons | head | a pylon's power is initialized |

Removal is an in-place unlink. A unit that dies is unlinked from whichever of revealers, active
or hidden it is on. That transport loading goes through hide is *(inferred)*.

### 3.5 The RNG

- **Draw** (`rand_synced`): `seed = seed * 0x015A4E35 + 1`, wrapping at 32 bits;
  the result is `(seed >> 16) & 0x7FFF`.
- **Ranged draw** over `min..=max`: `((r * (max - min + 1)) >> 15) + min`, with the product
  wrapping at 32 bits before the shift.
- **Source ids** passed to a draw only feed debug counters and never change the result.
- **Disabled draws.** When the RNG is disabled a draw returns 0 and does not advance the seed, so
  a ranged draw returns `min`. The RNG is enabled only during replay command execution, the
  object step and the trigger step.
- **Seed.** A replay supplies it in its header. A new game takes the wall-clock time in seconds
  and records it there.
- **Unsynced randomness.** The C runtime's generator is seeded from the same value. One user is
  known: the creep tile's subtile choice (`place_creep_tile_modifier`), which has
  no simulation effect (`creep.md` 2.6). Other users have not been traced.

### 3.6 Vision refresh cadence

The countdown starts at 1. Each object step: if it is 0 it becomes 100; it decrements; the frame
is a refresh frame if it is now 0. So refreshes fall on steps 1, 101, 201 and so on. Optical
flare sets the countdown to 1, forcing a refresh on the next step.

### 3.7 Order timers

**Main order gate.** A unit's main order runs through `step_order`. Orders that
run every frame are handled first. Then: read the unit's order wait, decrement it, and return
unless the value read was 0. If it was 0, set the wait to 8 and run the main order body. A unit
left alone therefore runs its main order body every 9 frames.

- The wait is 0 when a unit is created and whenever a queued order becomes the active one.
- Disabled units skip the gate without decrementing. Hidden units use the same gate.
- Individual orders also write the wait: `orders.md` 3.3 lists every writer found.
- Orders that run every frame fall through to the gate afterwards, so they count the wait down
  too. A hidden unit whose order is Nothing (and a few others) returns before the gate, so its
  wait does not count down.

**Main order timer walk.** A countdown starts at 10. Each unit step it is read and decremented,
and the walk runs when the value read was 1, so first on the 10th step. The walk assigns order
waits 0, 1, ..., 7, 0, 1, ... to the active list in list order, then sets the countdown to 150.

**Secondary order timer walk.** The same shape: the countdown starts at 150, the walk assigns
secondary order waits 0 to 29 cyclically in active-list order, then sets the countdown to 300.

**Secondary order wait.** It counts down only for units with invisibility effects, in pass 8.
When it reaches 0 the unit's cloak state is updated and the wait is set to 30.

## 4. Observability

Who reads what, which is what decides where work can be skipped.

- **List order** is read by every walk above and by the two timer walks, which turn list
  position into a phase. It cannot be recomputed from other state.
- **Unit slot identity** is read through unit tags in commands and stored targets.
- **Sprite, image and order slot identity does not leak** in a game without EUD. Every
  reference to each pool's storage was traced to its function:
  - Sprite slot indices are used only as keys for drawing and skins, as a drawing tie-break, and
    in saving and loading.
  - Images are indexed directly only by drawing, the placement preview and saving.
  - Orders are indexed only by initialization, saving and loading. The low-order-pool check
    depends on the count alone.

  So these pools need only a free count. One image record does leak, through a pointer rather
  than an index: a sprite's main image pointer after the main image ended names the freed
  record, and cloak inheritance reads it (`sprites.md` 3.4). Which image holds that record follows
  from the allocations and frees since the `End` alone, so the engine follows it per sprite and
  still keeps no image free-list order.
- **Bullet slot identity leaks**, through a record's stale contents rather than through an
  index. A freed bullet keeps its bytes, and creation does not clear the slot it takes.
  `initialize_flingy` (inlined) zeroes the flingy flags
  and then, only if the spawn point differs from the slot's existing move target, sets the move
  target and next waypoint to the spawn point, clears the move target unit and sets flingy flag
  0x1. So flag 0x1 and, where they are not rewritten, the move target fields depend on the
  previous occupant of the slot. Witnessed: on Pole Star at frame 96 (runA and runB) the three
  harvest sparks show flingy flags 0x09, 0x09 and 0x08 (0x8 from `initialize_bullet`), and the
  engine reproduces them only with the game's slots. Bullets therefore keep the game's free
  list (5.1). The earlier reading (indexed only by initialization, saving and loading) was
  right about indices and missed the stale record.
- **Non-unit flingies** (iscript opcode 0x12, `step_flingies`) are *(inferred)* to go through the
  same `initialize_flingy` and so to leak the same way; their creation path was not read (8).
  The engine does not model opcode 0x12 and reports a run that reaches it as inexact; no stock
  script uses it (`iscript.md` 5.3). The cursor marker still consumes a sprite slot, so it
  has to be counted; fog sprites cannot be (5.1). The result also rests on no walk ever stepping
  into a freed image, which holds for melee games (`iscript.md` 7.3). Two limits on this result: the search did not cover pointer
  comparisons used as an ordering, and EUD maps do expose sprite indices and addresses to
  triggers.
- **Order within a sprite's image list** does matter and is independent of slot: an overlay is
  inserted directly before the image that created it, an underlay directly after.
- **Order of sprites within a tile row** is read only by drawing and by the native sync
  checksum, which combines with XOR and so does not depend on order. The core does not need the
  row lists.
- **Order wait** is read once per unit per frame by the gate. Between restagger walks it is a
  plain countdown, so it can be stored as the frame on which the body next runs, as long as
  every writer in 3.7 converts.
- **Draw counters** are read by nothing in the simulation.

## 5. Limits and failure

### 5.1 Free lists

Every pool initializes its free list the same way: slot 0 first, then each further slot inserted
after the head in index order. The list is therefore `0, N-1, N-2, ..., 1`.

- Allocation takes the head.
- A freed slot is inserted at the second position. Read directly for every pool. Witnessed for
  bullets on Pole Star (runA): the free list reads `0, 399, 398, ...` at `init`; slot 397 freed
  between frames 97 and 98 gives `396, 397, 395, ...`, and slot 0 freed before frame 104 gives
  `396, 0, 397, ...`. A later reading of `release_active_bullet_to_free_list` as a push at the
  head is contradicted by these dumps; the second position is right.

So a fresh game hands out slots `0, N-1, N-2, ...`, and a freed slot is reused after exactly one
other allocation.

Health bars, selection circles and placement images come from pools of their own and do not
consume the main image pool. At game start the cursor marker takes lone sprite slot 0 plus a
sprite and its one image, before any doodad, so it stays at the head of the active lone sprite
list (witnessed; `sprites.md` 7.1). It is hidden after creation, though sprites.dat marks it
visible. Every pylon's aura takes a sprite and its images, in sync.

**Fog sprites break the rule that pool use is synced.** A building that leaves the local
player's vision gets a frozen copy, which takes a sprite slot and image slots from the shared
pools (`sprites.md` 8.2). How many are free therefore depends on who is watching. It changes
nothing until a sprite or image allocation fails, so the engine counts synced users only and
reports a run as inexact from the first creation that some viewer's fog sprites could make fail
(`sprites.md` 8.2). A capture shows them: Pole Star (`polestar-long`)
has four fog sprites at frame 1200, so the game's free sprite and image counts are below the
engine's by those four sprites and their images. The oracle adds each fog sprite's sprite and
images back to the game's free counts before comparing, and does not compare the fog pool.

### 5.2 Running out

No pool has a reserve and none evicts. Allocation from an empty pool yields nothing.

**Units** (`create_unit`):

1. One draw (source 14) happens **before** allocation, so a failed creation still advances the
   RNG. That its value becomes the initial direction is *(inferred)*.
2. Creation fails if the unit count equals capacity, or the collision box is out of bounds, or
   initializing the slot's flingy or sprite fails. In the last case the slot stays at the head
   of the free list.
3. On success, a second draw (source 15) sets the wireframe seed.
4. If the unit needs a subunit and that allocation fails, the parent is destroyed at once
   (`destroy_unit`, its subunit link null) and creation fails; both draws and the use counter
   are spent, and the slot is freed by the next dying pass. A producer's `order_train` keeps its
   queue and refunds nothing: it clears its secondary target and tries again every frame, so with
   the pool one short each frame takes the slot, destroys the body and frees it again. Witnessed
   by the scenario `turret-no-slot`. (A turret cannot fail to fit where its body fits: every
   turret's bounds are 1 by 1.)

**Bullets** (`create_bullet`; `weapons.md` 1.4): refused, in this order, on an
empty free list; for weapon 0x67 (Halo Rockets) when the active count is not below
`trunc(capacity * 0.8f)`, which is 80 for the legacy pool and 320 for the extended one; when the
parent cannot attack and the weapon is not a spell; or when flingy initialization fails, leaving
the slot at the head of the free list. No refusal draws from the RNG.

### 5.3 Unit tags

A tag is `(use_counter << s) | (slot + 1)`, where `s` is 11 when the unit capacity is at most
1700 and 13 otherwise (`unit_unique_id`).

- The use counter is per slot, 5 bits, and becomes `(counter + 1) & 0x1F` on every successful
  initialization of that slot. It is zeroed only at game start, so a slot's first unit has 1.
- Looking a tag up rejects a slot whose unit is removed or dying, or whose counter differs.
- With the larger capacity a tag no longer fits in 16 bits.

## 6. Differences

- **1.16.1 (OpenBW).** Not yet compared pass by pass. OpenBW shows the same broad shape: dying
  units, movement, visibility, body, hidden, cloak refresh, revealers last. It has no computer
  AI step.
- **ShieldBattery.** No logic fix touches the kernel.

## 7. Design

Kept apart from the contract on purpose: these are the engine's choices, not the game's. All are
built except the order wait as a wake frame.

- **Lists as index links.** The walk rules in 3.3 are defined in terms of following links during
  mutation. Reproducing them with another structure would mean simulating the links anyway, so
  unit lists are doubly linked by slot index. They cost a few bytes per unit and nothing per
  frame.
- **The unit free list is index links too**, because 5.1's reuse order is observable through
  tags.
- **The bullet free list is index links too**, with records that survive a free, because the
  slot a bullet takes decides what `initialize_flingy` finds there (4). The active list's order
  is the step order and is a real list as well.
- **Every other pool is a counter.** Sprites, images, lone sprites and orders can then be stored
  however suits their owners. The engine keeps each in fixed-capacity storage whose free slots
  are a plain stack (`arena.rs`); only the count against the limit has to match.
- **A copy moves only the slots a game has used.** A fresh pool hands its slots out in a fixed
  order (5.1 for units; the counter pools take freed slots first and then unused ones in index
  order), and a slot is only named once the pool has handed it out, so every record past the
  slots handed out still holds what a fresh pool holds there. Each pool keeps that mark (the
  counter pools' `fresh`; for units the lowest slot other than 0 handed out, or the free list's
  head, which a creation writes before it commits), and a snapshot, restore or fork
  (`recopy.rs`) copies the records up to it and resets only what the destination itself had used
  beyond it. A tag naming a slot never handed out finds no sprite there and is refused, so no
  command reaches past the mark either. The records stay full-size and slot-indexed: storing
  only the used prefix would make the memory in use follow the game too, but every read would
  pay a test (and every unit read a remapping of its slot, since units are handed out from the
  top), which costs more step time than the memory is worth.
- **Order wait as a wake frame**, if the writer list in 3.7 proves complete. Not built: the
  engine stores the game's countdown, except for a deep sleeper (below), whose order wait is the
  value it parked with advanced by the steps it has slept.
- **Pass 3 is skipped while no unit can hold the web flag.** Pass 4 is the only source of
  flag 0x8000 (3.2), so while no unit has it, pass 3 writes nothing. `web_flags_possible` is set
  when pass 4 finds a completed web and by an import holding a flagged unit, and cleared after
  pass 3 once no completed web exists and no hidden unit still holds the flag (e.g. a passenger of
  an air transport).
- **Pass 6 and Pass 8 skip permanently movement-inert units when nothing changed.**
  `Units::active_movers` keeps the subsequence of active units that are not uncloaked `LUMP`,
  `FAKE_FLYER` or `HIDDEN` units with no subunit (with an on-map placement box spanning at most
  2x2 8x8 vision blocks), in exact active-list order, updated in O(1) on active-list insertions
  and unlinks and rebuilt only when an already-active inert unit has its movement, position, type
  or cloak state changed. Inert active units are bucketed by top-left 8x8 vision block in
  `Units::inert_blocks`, reusing `mover_links` (unused while off `active_movers`). Pass 6 walks
  `active_movers` on non-refresh frames with a tight register-hoisted inner scan over consecutive
  quiet `DORMANT` units (combining the `facing_target == position && position == move_target.pos`
  checks without loading the sprite), moves rare inert-mover parking out of line, and dispatches
  moving non-subunits directly to `step_unit_movement`. `VisionStamps` tracks a 1024-bit dirty
  visible-block mask per step; on non-refresh frames Pass 8 dilates dirty blocks by (-1, -1) to
  visit only inert units whose 2x2 block neighborhood changed, plus `active_movers`. `TileSamples`
  stores each cached 32x32 tile-box region's origin `(min_x, min_y)` directly so both stationary
  and intra-tile moving units hit with a single read-only check and no writeback. Any mid-pass
  list or mover-state change falls back to `ChooseAfter` over the main links.
- **Pass 9 deep-sleeps quiet `NOTHING_FAST` and `DISABLED_FAST` units.** When no computer AI is
  active, a `NOTHING_FAST` active unit (idle `NOTHING` with an empty queue or unarmed `NEUTRAL`
  with no previous attacker, `order_wait <= 8`, no AI spell mark) or a `DISABLED_FAST` active unit (disabled flag
  alone, no subunit, `effects.cycle < 8`) whose sprite is absent or has at least 16 remaining
  drawing walks is unlinked from `Units::active_body` into `Units::deep_sleepers` (reusing
  `Units::body_links`), and its unit slot is stored in the sprite's 8-byte `Sleep::sleeper` field.
  While deep-sleeping, `effects.cycle` (mod 8), `move_target_update_timer` (saturating),
  `order_timer` (saturating for `NOTHING_FAST`; reloading to 15 at 0 with period 15 for
  `DISABLED_FAST`), `order_wait` (mod 9 for `NOTHING_FAST`; unchanged for `DISABLED_FAST`), and
  `Sleep::{left, slept}` advance lazily by `dt`. Deep sleepers are materialized lazily on
  `wake_unit`, `wake_player_units`, sprite catch-up or wake (via `Sleep::sleeper`), sprite-sleep
  expiry (tracked by `Units::next_deep_wake`), unit removal or type change,
  `Game::export`/`Game::digest`/`Game::state_hash`, and oracle accessors; `restagger(8)` catches
  up `NOTHING_FAST` timers, `cycle`, and sprite sleep in place and resets `order_wait` without
  waking. Mid-Pass-9 wakes resolve whether the woken unit sits before or after the current unit in
  `active` order, and if `ChooseBefore`'s saved next unit leaves `active` mid-pass, all deep
  sleepers detach with their exact `dt`, Pass 9 finishes over `Units::links`, and `active_body` is
  rebuilt.

  While a unit is parked, its record's `order_timer`, `order_wait` (for `NOTHING_FAST`),
  `move_target_update_timer` and `effects.cycle` are stale. Each is stored as a one-byte
  `DeferredU8` whose read is crate-private, so outside crates cannot read a stale value from
  `Game::units` and must use the accessors (`Game::unit_order_timer`, `unit_order_wait`,
  `unit_move_target_update_timer`, `unit_status_cycle`) or `Game::unit` (which returns a settled
  copy). Crate-internal code that writes one of them on a unit that may be parked materializes it
  first (`wake_unit`, `materialize_deep_sleeper`), or the write would be aged by the steps slept
  before it. Debug builds keep each sleeper's fields as they stood when it parked and check at
  every Pass 9 that its record still holds them.
- **The unit walks leave the game's last unit in the iscript contexts.** Each step of the game's
  movement and body walks (passes 6 and 9) sets both contexts to its unit, and whatever changes
  them inside a step restores them, so after either walk both name the last unit the walk
  visited. A script started before the next walk sets them reads that unit, and a signal it
  raises lands on it: between the walks, the revealers' refresh and the visibility pass; after
  the body walk, when the hidden walk visits nobody, the invisible refresh, the pylon power update
  (a Disable or Enable animation) and the lurker ring. The engine skips units in both walks, so
  it sets the contexts at each walk's end. When Pass 6 ends without falling back to `ChooseAfter`,
  no step changed `active` (every change advances `Units::active_version`, which it checks after
  each stepped unit) and a skipped unit's step changes nothing, so the game's walk reached the
  whole list: the contexts are its tail. Pass 9 keeps the last unit it iterated and, when that
  unit's step changed the lists, the successor `ChooseBefore` had chosen. Every unit from that
  successor on (from the head, if nothing was iterated) is a deep sleeper, whose quiet step
  changes no list, so the game's walk runs through them to the tail: the contexts are the tail,
  or the last unit iterated when there is no successor. A fallback walk sets them unit by unit as
  the game's does, and an empty active list leaves them as they were. The quiet FAST step sets
  them only in debug builds, for its cross-check; the end of the walk sets them alike in both.
  Debug builds assert that Pass 6 ended with `active_version` unchanged, and that every unit
  Pass 9 passes over between two units it iterates, and after the last, is a deep sleeper.
- **The RNG is one `u32`.** The enable flag is a property of which phase is running, so it does
  not need to be state: nothing outside the three enabled phases should be drawing.

## 8. Open questions

- Is any pointer comparison used as an ordering in simulation code? This is the gap left in the
  slot identity result.
- Do non-unit flingies (iscript opcode 0x12) and any other pool whose records are initialized in
  place rather than cleared make their slots observable the way bullets do (4)? The flingy pool's
  creation path was not read; sprites and images were traced and do not.
- Does unlinking a unit clear its own links, or leave them pointing at its old neighbors? It
  matters only if a unit can be unlinked during the movement or visibility walk without being
  inserted into another list in the same step. The implementation clears them.
- What does the unsynced C runtime generator feed?
