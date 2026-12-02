# Computer AI

The computer players: the AI's state, how a game starts it, its part of the object step, the
script interpreter, and each player's view of the map's regions. Towns, spending, the orders of
computer-owned units and building placement are in `computer-ai-towns.md`; military records,
defence and the army's orders in `computer-ai-military.md`. The trigger engine
that starts scripts in a Use Map Settings game is `map-settings.md` 6.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*. Addresses are that executable's; names are the Binary Ninja database's, corrected
where they mislead. 32-bit offsets are those the oracle decodes the dumps with
(`crates/broodling-oracle/src/snapshot/ai.rs`), so every captured comparison below also checks
them. Where an earlier reading and a capture disagreed, the capture decided, and the engine
(`crates/broodling-core/src/ai.rs`, `ai/`) follows it.

**Witnessed** at frame 0 and over both early object steps, AI state included (every pool, list,
player record, region, counter and the resource area table, `compare/ai.rs`), by nine captures:

| Capture | Game | Computers | Playback | Frames matched |
|---|---|---|---|---|
| `ai-2906` | melee | Zerg | ShieldBattery | every dump to frame 313 |
| `ai-4138` | melee | Terran | ShieldBattery | every dump to frame 382 |
| `ai-3027` | melee | Protoss | ShieldBattery | every dump to frame 440 |
| `ai-262` | melee | Zerg | stock | every dump to frame 688 |
| `ai-1536` | Top vs Bottom | Terran | stock | every dump to frame 551 |
| `ai-2495` | melee | Protoss | stock | every dump to frame 1163 |
| `ai-2604` | Use Map Settings | one Terran | stock | every dump to frame 337 |
| `ai-5105` | Use Map Settings | four | stock | the AI state at frame 0 and the early steps (the map's cloaked units are not built) |
| `ai-832` | Use Map Settings | one Zerg | ShieldBattery | the AI state at frame 0 and the early steps (the map's Hidden Gun trap is not built) |

The melee captures are dumped every frame to 30, then every 10, and match at every dump to
their last. They witness the melee opening: the scripts' first opcodes, `start_town`, region
activation with the choke search, the region step and its recount, the spending turns, the heap,
the towns' requests and supply, worker AI and mining, larvae and town halls training workers,
and the Overlord's patrol draws. Settled by them in particular: a town's mineral and gas regions
are marked by `mark_ai_region_for_town_unit` (`ai-2906` frame 70); every deposit adds to its
player's AI budget (`ai-2906` from frame 160); a failed requirement check keeps or drops a
request by its error code, a Hatchery polling a Drone request failing with 0x19 and keeping it
(`ai-262`); every computer is allied for victory with every other (3.4; `ai-5105`). The region priority rule (6.4) is witnessed separately over 183 captures. Not
witnessed: combat, military, guard AI in play, and anything section 8 lists.

A **sparse audit** of 30 short computer replays (`aiaudit-<n>`: dumps every 100 frames and at the
last frame; chosen at random from the 1 446 the soak calls exact, all races, stock and
ShieldBattery playback) witnesses what the soak reaches beyond the openings: expansion, the
reachability flood, region states 3 and 7, town recycling. 3 failed to capture; **all 27
compared match the real game at every dump to their last frame**. `aiaudit-2715`, `2716`, `4018`
and `918` matched only once the move hook (`computer-ai-towns.md` 3.8) flooded the reachability
cache; `aiaudit-2840` (Protoss) and `aiaudit-4457` (Terran) only once a worker with AI set its
gathering flag in its build order (`computer-ai-towns.md` 3.9; every frame of the window in
`ai2840-f1168`).
`aiaudit-2317` and `2324` witness the computers' alliance (3.4), `aiaudit-4457`'s counters the
target-ignore request of a dying building (4.4).

**The soak** of the 1 825 computer replays (1 815 start; the other 10 are refused for player 0's
Transmission or Center View under stock playback): 1 536 run exact to their end with no unbuilt
path. Of the 1 470 that start among those under one minute, 1 444 do; the other 26 stop at a
cheat code (19, not the AI), `ai_unit_was_hit` (4), `capt_expand` (2) and order 0xA0 Guard Post
(1).

## 1. Contract

Inputs: the game's players (slot types and races), its template, the map, and every frame's
state. Outputs: the AI's synced state (section 2), the orders it gives computer-owned units, the
requests it spends on, and the RNG draws of section 7. No command writes AI state; a computer
acts only through the step and the hooks in the unit code.

The AI exists in two parts. The **script pool** is in every game, because a trigger may run a
script for any player (`map-settings.md` 6). **Everything else** (`AiState`) exists only when a
slot of 0 to 7 is a computer (type 1); a human-only game pays one discriminant for it and runs
none of it. Slot type 5 ("computer controlled") is refused at start: the AI starts nothing for
it and nothing says what else the game does with one. A live game (`LiveGame::start`) refuses a
computer player by name (`StartError::LiveComputer`).

What the engine does not build yet marks the game inexact with the part's name (section 8);
the parts that a stock melee opening reaches are built.

## 2. Data

### 2.1 Pools

Every AI record lives in a fixed pool. A pool's records are doubly linked into lists, each
headed by its owner; the free records form a LIFO free list that starts in index order, so
record 0 is handed out first. **Every insert is at a list's head and every walk starts there**,
so every list runs newest first, and a freed record is the next one handed out. Both leak: list
order decides iteration order everywhere, and a slot's identity is observable through the dumps
and through fields a new record inherits (the script flags, 3.3). The engine keeps the game's
slots exactly (`ai/pool.rs`): a record is its index, a reference is a slot, never a pointer.

| Pool | Count | Record 32 / 64 | Storage 64 [32] | Lists |
|---|---:|---|---|---|
| Script | 100 | 0x34 / 0x48 | | one active list |
| Town | 100 | 0x1CC / 0x200 | | per player (`player_ai_towns`, 16 B each) |
| Worker AI | 1000 | 0x18 / 0x28 | | per town |
| Building AI | 1000 | 0x2C / 0x50 | | per town |
| Military AI | 1000, shared by all players | 0x14 / 0x28 | | per region |
| Guard AI | 1000 | 0x20 / 0x30 | | per player (16 B each) |

Each free head follows its storage. The dumps name the ranges `*_pool_storage`, `*_free_list`,
`first_ai_script`, `player_ai_towns` and `first_guard_ai` (8-byte entries, the head at +4).

**Script** (`AiScript`): next 0 / 0, prev 4 / 8, pos 8 / 0x10 (u32 byte offset into its file),
wait 0xC / 0x14, player 0x10 / 0x18, area 0x14 / 0x1C (left, top, right, bottom, i32),
centre 0x24 / 0x2C (x, y, i32), town 0x2C / 0x38, flags 0x30 / 0x40 (32 / 64). Flags: 1 the
file is `bwscript.bin`, 2 killable, 4 killed, bits 3 and up a resource area.

**Worker AI** (32 / 64): ai_type 8 / 0x10 (= 2), target_resource 9 / 0x11 (1 minerals; 2, 3, 4
the first, second, third gas), reassign_count 0xA / 0x12, wait_timer 0xB / 0x13, last_update
0xC / 0x14 (elapsed seconds), parent unit 0x10 / 0x18, town 0x14 / 0x20.

**Building AI** (32 / 64): ai_type 8 / 0x10 (= 3), queue kind 9..0xD / 0x11..0x15, parent
0x10 / 0x18, town 0x14 / 0x20, queue context 0x18..0x2B / 0x28..0x4F. The five kind and context
slots shadow the unit's own five-slot build queue, slot for slot (`computer-ai-towns.md` 2.8).

**Military AI** (32 / 64): ai_type 8 / 0x10 (= 4), byte 9 / 0x11, u16 0xA / 0x12, parent 0xC /
0x18, region 0x10 / 0x20 (a pointer into a player's region array); `computer-ai-military.md` 1.

**Guard AI** (32 / 64): ai_type 8 / 0x10 (= 1), times_died 9 / 0x11, parent 0xC / 0x18, unit
type 0x10 / 0x20, home 0x12 / 0x22, other_home 0x16 / 0x26 (i16 x, y each), previous_update
0x1C / 0x2C.

A unit names its record through its **AI pointer** (unit +0x134 / +0x1C8); the record's type
byte tells which pool. The engine holds it as `UnitAi::{Guard, Worker, Building, Military}`.

### 2.2 Per-player AI data

`PlayerAiData[8]`, 0x4E8 bytes in the 32-bit build, 0x6E8 in the 64-bit
(`player_ai` in the dumps). Players 0 to 7, every slot type.

| Field | 32 | 64 | Notes |
|---|---|---|---|
| mineral, gas, supply need (u32) | 0x00, 0x04, 0x08 | same | this turn's requested costs |
| minerals, gas, supply available (u32) | 0x0C, 0x10, 0x14 | same | this turn's budget |
| requests[63] | 0x18, 8 B each | 0x18, 16 B each | max-heap: u8 priority, u8 kind, u16 id, context pointer |
| request count (u8) | 0x210 | 0x408 | |
| placement failed (u8) | 0x211 | 0x409 | `computer-ai-towns.md` 4 |
| nuke rate minutes, attack count (u8) | 0x212, 0x213 | 0x40A, 0x40B | 0x213: `set_attacks` |
| previous nuke timer (u32) | 0x214 | 0x40C | |
| flags (u16) | 0x218 | 0x410 | below |
| panic script pos (u16) | 0x21A | 0x412 | `panic` |
| max region strength need (u16) | 0x21C | 0x414 | `max_force`; 0 none |
| attack grouping region (u16) | 0x21E | 0x416 | |
| pending unit + 1 (u16) | 0x220 | 0x418 | `train`, `wait_force`, `do_morph` |
| default min strength (u8) | 0x222 | 0x41A | 100 at start; read only under flag 0x20 |
| defence priority (u8) | 0x223 | 0x41B | 9 each turn, −1 per decay (`computer-ai-military.md` 3.2) |
| request stamp second (u32) | 0x224 | 0x41C | written only by `ai_unit_was_hit` |
| last attack second (u32) | 0x228 | 0x420 | |
| three countdowns (u8) | 0x22C..0x22E | 0x424..0x426 | decremented each turn |
| difficulty (u8) | 0x22F | 0x427 | always 1 |
| attack force (u16[63] + 0) | 0x230 | 0x428 | unit + 1 |
| defence lists (u16[8][20]) | 0x2B0 | 0x4A8 | unit + 1; lists 0..3 build, 4..7 use |
| build limits (u8[228]) | 0x3F0 | 0x5E8 | `define_max`: 0 none, 0xFF never |
| cached Medic | 0x4D4 | 0x6D0 | `computer-ai-military.md` 4.5 |
| gencmd area (Rect32) | 0x4D8 | 0x6D8 | |

Only the live part of the heap (its first `request count` entries) is state: a pop leaves the
rest behind, and the comparison ignores it.

**Flags.** 0x1 set at each spending turn and cleared by a military request without `preserve`
(`wait_secure` waits on it); 0x2 started (`start_town`); 0x4 no default army from idle
producers *(name inferred; its setter is not traced)*; 0x8 transports off; 0x10
`farms_notiming`; **0x20 not melee**: set on all eight players when the game starts no melee
script (3.4), and by `start_campaign` (the engine names it `CAMPAIGN`); 0x40 set by every
military request made, cleared only by the defence priority's decay, so a request between turns
carries into the next turn (`computer-ai-military.md` 3.2); 0x80 `creep 4`; 0x100 detection wanted; 0x200 an army strength comparison
(written only after 360 s, and only while no player has flag 0x20); 0x400 set at each town
step, cleared only for a flag-0x20 player's upgrade or tech request; 0x800 expansion attack
armed.

**Difficulty is always 1.** `initialize_player_ai` sets each player's byte and the
global `ai_difficulty_global` to 1, and `mark_ai_player_started`
copies the global, which has no other writer. So `if_dif` compares against 1, `easy_attack`
never adds, and the harvest bonus of `gathering.md` 1.5 (difficulty 2) never applies.

### 2.3 Towns

`AiTown` (0x1CC / 0x200 bytes), 32 / 64: next 0 / 0, prev 4 / 8, workers {array 8, head 0xC} /
{0x10, 0x18}, buildings {0x10, 0x14} / {0x20, 0x28}, player 0x18 / 0x30, inited 0x19 / 0x31,
worker count 0x1A / 0x32, worker limit 0x1B / 0x33, resource area 0x1C / 0x34, resource units
not set 0x1D / 0x35, in battle 0x1E / 0x36, a byte 0x1F, position 0x20 / 0x38 (i16 x, y), main
building 0x24 / 0x40, repair SCV 0x28 / 0x48, mineral 0x2C / 0x50, gas[3] 0x30 / 0x58, request
list 0x3C / 0x70: 100 entries of `{u8 count << 3 | kind << 1 | flag, u8 priority, u16 id}`, an
entry below 8 being empty. Kind 0 unit, 1 upgrade, 2 tech; flag 1 counts the unit player-wide.
Behaviour: `computer-ai-towns.md` 1.

### 2.4 Regions

Each player has an array of `AiRegion`, one per pathing region (`ai_regions`, eight pointers),
0x34 / 0x50 bytes:

| Field | 32 | 64 | |
|---|---|---|---|
| id (u16) | 0x00 | 0x00 | the region's index |
| target region (u16) | 0x02 | 0x02 | state 7: region to reinforce; 8: attack target |
| player, state (u8) | 0x04, 0x05 | same | state 0 to 9 |
| defence priority add (u8) | 0x06 | 0x06 | set by every state change |
| state timer (u8) | 0x07 | 0x07 | lowered by every region step |
| flags (u8) | 0x08 | 0x08 | below |
| reinforcement wait (u8) | 0x09 | 0x09 | state 7 |
| ground unit count (u16) | 0x0A | 0x0A | its ground military records; states 1, 2 read it |
| needed ground, air strength (u16) | 0x0C, 0x0E | same | |
| local ground, air strength (u16) | 0x10, 0x12 | same | its military standing in it |
| all ground, air strength (u16) | 0x14, 0x16 | same | all its military |
| enemy air, ground strength (u16) | 0x18, 0x1A | same | the recount (4.2) |
| air, ground target; slowest military; detector | 0x1C..0x28 | 0x20..0x38 | units |
| military list {array, head} | 0x2C, 0x30 | 0x40, 0x48 | |

Region flags: 0x01 owned, 0x02 bunker wanted, 0x04 patrolled this cycle (set by the patrol
choice, cleared at every region step), 0x10 turret wanted, 0x20 unsafe (cleared by every state
change; its setter is not traced), 0x40 important (needed strengths do not decay).

`reset_ai_regions(false)` allocates 2500 entries per player, each `{id, player}`
with every other field 0, and `rebuild_ai_pathing_state` cuts each array to the
map's region count after the map is built. The engine allocates the map's count at once: the
result is the same.

Next to the arrays, the **reachability cache** of `ai_regions_are_reachable`:
per player a byte per region slot (8 × 2500), a tick (u32[8]) and
a source region (u32[8]), dumped as `ai_region_reachability` and compared. Asked whether
region D is reachable from S, it answers at once for S == D (yes), another group (no), D an
available neighbour of S (yes) or S's region having an air target with an air weapon (yes);
otherwise, unless the player's cache is under 10 elapsed seconds old and from the same source,
it floods from S over ground neighbours, a region with an air or ground target reached but not
expanded, and answers whether D was reached. **The cache is state**: a query within 10 seconds
reuses a flood that no longer reflects the targets. `reset_ai_regions` zeroes the bytes and the
ticks, not the sources. Its callers, both built: the expansion choice
(`computer-ai-towns.md` 2.13) and the move hook `ai_prepare_moving_to` for every ground move of a
unit with AI within its ground group (`computer-ai-towns.md` 3.8; `ai_refuses_move`,
`ai/units.rs`). The melee openings never flood; a later move does, and four audit captures
matched only once it did. The transport fetch a failed query leads to is not built.

### 2.5 Counters and cursors

| Global | 64-bit | Init | Use |
|---|---|---|---|
| spending countdown | | 60 | 4.5 |
| target-ignore countdown, second, request | | 15, 6, 0 | 4.4 |
| region step player, region | | 0, 0 | 4.2 |
| spending player | | 0 | 4.5 |
| expansion player | | 0 | 4.5 |
| call/return slot | | 0 | 5.3; not dumped |
| choke list (u32 count, u16 ids) | | empty | 6.4; not dumped |

The choke list is one list for all players, a scratch that persists between its writers
(`activate_ai_regions_around_town`, `ai_calculate_chokes_for_placement`) and its reader
(`select_ai_choke_region_needing_defense`). The engine bounds it at 64 ids *(inferred bound;
the reader's local arrays hold 24)*.

### 2.6 The resource area table

`resource_areas` (250 records of 0x30 bytes, record 0 unused) and its recount
countdown: built at map initialisation (`map-init.md` 3.11) and recounted every 451
frames (`gathering.md` 2.5). The AI reads the centre, mineral field and geyser counts, mineral
amount and the flags byte (+7): bit 0x1 occupied, rewritten by every recount, and bit 0x2
**reserved** (`ResourceArea::reserved`, compared), set by the expansion choice
(`computer-ai-towns.md` 2.13) and `allies_watch` (not built) on the area they claim and cleared
only when the claiming town is recycled (the engine does not clear it there yet, section 10); "free" is `(flags & 3) == 0`, and a reservation hides
the area from every computer. No code references bytes +0x10 to +0x2F; they stay 0. The engine
keeps the table only in a game with a computer (`AreaTable`); each resource's area byte is kept
in every game.

### 2.7 Unit fields

- **AI pointer** (+0x134 / +0x1C8), 2.1.
- **AI-used byte** of a resource (+0xD9 / +0x139): set by a computer worker's Harvest
  (`computer-ai-towns.md` 3.5), cleared on every resource by a town's recycling
  (`computer-ai-towns.md` 3.10); a new unit starts at 0.
- **Target-ignore flag** (status 0x80): cleared on every active unit by 4.4.
- **Strength** (air +0x138, ground +0x13A / +0x1D0, +0x1D2), already kept for every unit
  (`crate::unit::strength`).

## 3. Start

### 3.1 `initialize_ai_state`

First in `init_game_map` (`map-init.md` 3.2), before terrain, after
`initialize_player_starting_resources`. In order: the target-ignore request 0;
`initialize_player_ai` (every record zeroed; spending player 0; each player's available minerals
and gas copied from its starting resources; difficulty 1); the guard pool and lists;
`reset_ai_regions(false)` with the military pool, and each player's default min strength 100;
`initialize_ai_scripts` (the two files read, the script pool emptied);
`initialize_ai_town_pools` (worker, building and town pools, expansion player 0);
then the spending countdown 60 and the target-ignore countdowns 15 and 6. Nothing here draws or
depends on slot types beyond the copy of resources.

### 3.2 Guard AI for map units

`create_chk_unit` calls `add_guard_ai_to_unit` after each map unit
it finishes (`map-init.md` 3.7 step 5). It acts only for a computer owner (0 to 7) and a type
whose units.dat AI flags lack 0x2. It reuses a record of the player's guard list with no parent,
the same type and `other_home` at the unit's position; otherwise it takes the free head,
prepends it to the player's list and sets type 1 and the unit type. Then parent, home and
`other_home` (the position after placement) and `times_died` 0. In melee only player 11's units
are created, so nothing; in Use Map Settings each computer's map units get guard AI in file
order, each player's list ending in reverse file order. Witnessed by the three UMS captures at
frame 0.

The starting units get no AI (`create_starting_units` calls no hook). Each is given
its computer idle order by `finish_unit_post` (`computer-ai-towns.md` 3.1) and joins a town when
its player's script runs `start_town`.

### 3.3 Starting a script

`start_ai_script_by_id(id, player, area)`:

1. An id in `ai_script_ids_without_player_type_gate` (`EnBk EnTr ExTr DWHe PB3F
   +Vi0..7 -Vi0..7`) runs for any player. Any other needs a computer, or a neutral player (type
   7) for `Rscu`; otherwise nothing.
2. `aiscript.bin`'s directory (16-byte entries, offset in the header word): the first entry with
   the id and a non-zero position. Otherwise `bwscript.bin`'s (8-byte entries). Not found:
   nothing.
3. `create_ai_script(player, pos, area, bwscript)`: the free head (a full pool
   drops the script) is **prepended** to the active list; flag 1 is set from the file, pos,
   wait 0, the player; the area is copied and the centre is its midpoint, `left + (right -
   left) / 2` with signed division truncating toward 0, or all zero without an area; then
   **flags &= 7** and no town. Bits 1 and 2 survive from the slot's last script: a slot freed
   while killable makes the next script killable, and one freed while killed makes the next one
   be freed at its first step without running.

The files are the game's (`crates/broodling-rules/src/aiscript.rs`, generated bytes): a
script's position is synced state, so the interpreter runs the bytes. The bounds check uses the
size the game loads them into, `(len + 0x6000) & ~3`.

### 3.4 Melee scripts and flag 0x20

`initialize_game_victory_triggers`, after `init_game_map` and before the victory
triggers load:

```
if template.restriction in {1, 3} and not game_uses_map_settings():
    start_custom_level_ai_for_computer_players // (unnamed)
else:
    for p in 0..8: player_ai[p].flags |= 0x20              // set_ai_player_flag_0x20
```

`start_custom_level_ai_for_computer_players`: for each slot 0 to 7 in order whose type is 1, the
race's script, `ZMCx`, `TMCx`, `PMCx` in a Brood War game (`ZMCu`, `TMCu`, `PMCu` otherwise; no
script for another race), with the area `(x - 1, y - 1, x + 1, y + 1)` around its start location
(i16). So script k is the k-th computer, its centre exactly the start location, and the active
list runs from the highest slot down. In a human-only melee game this does nothing.

A Use Map Settings game starts no script: a computer runs only what its map's Run AI Script
triggers start. Flag 0x20 is set on all eight players whatever their type, and turns many AI
paths to their campaign form; only those a UMS game's first steps reach are built (8).

**Alliances.** At game start every computer is allied for victory (2) with every other
computer, whatever their forces, in melee as in Use Map Settings (`start.rs`; witnessed by
`ai-5105`, `aiaudit-2317` and `2324`; the game's writer was not read).

## 4. The frame step

### 4.1 `step_ai_frame`

In the object step after the receding creep and before the vision refresh and the units
(`kernel.md` 3.1 step 2), every frame:

1. `step_ai_scripts`, in every game (5.1).
2. With AI state, and in this order: the region step (4.2), `step_resource_area_statistics`
   (4.3), the target-ignore reset (4.4) and the spending turn (4.5). In a game
   without a computer they write nothing observable.

No part reads the game speed: AI timing is object steps plus the elapsed seconds (game +0xE608,
one every 16 frames, advanced by the trigger step).

### 4.2 The region step

`step_ai_regions` makes **333 iterations a frame** over a cursor of player and
region slot:

```
repeat 333:
    if region < region_count and players[player].type == 1: ai_step_region(player, region)
    region += 1
    if region == 2500:                       // fixed, whatever the map's count
        region = 1; player += 1
        if player == 8: player = 0; recount enemy strength
        if players[player].type == 1 and !(flags[player] & 0x20): ai_target_expansion(player)
```

So region 0 is stepped only on player 0's first sweep; each sweep costs 2499 iterations however
many regions the map has, a human slot's included; a full cycle of eight players is 19992
iterations, about 60 frames.

**The recount**, at each wrap to player 0: every player's regions 1 and up get enemy air and
ground strength 0; then for each active unit, not removed or dying, with `s = max(air, ground
strength)` non-zero, each computer k other than its owner for which `player_is_enemy_of_unit(k,
unit)` holds (k's alliance with the owner is 0, the owner being the sprite's player for a player
11 unit) adds `s` to its region's enemy air strength if the unit flies, else ground (u16
wrapping).

`ai_target_expansion` does nothing until a script has run `set_attacks` with a
count and `target_expansion` (attack count non-zero and flag 0x800). Not built past that test.

### 4.3 Resource area statistics

Every 451 frames, as `gathering.md` 2.5 gives it. Only in a game with a computer; the table is
compared at every dump.

### 4.4 The target-ignore reset

```
if A != 0: A -= 1; return
A = 300
if B != 0:
    B -= 1
    if R == 0: return
B = 6; R = 0
for each active unit: status &= ~0x80
```

A tick every 301 frames from the 16th call; the clear on every seventh tick, or the first tick
after a request. `R` is set by `request_ai_target_ignore_reset` (from
`order_open_door`) and `..._for_building`, which the death of a building requests
(`death.rs`; witnessed by `aiaudit-4457`'s counters). Only the AI sets
status 0x80, so the engine runs the reset only with AI state.

### 4.5 The spending turn

```
old = M; M -= 1
if old != 0: return
M = elapsed_seconds < 4500 ? 7 : 37
ai_spend_money(); step_ai_expansion_planner(); update_ai_player_strength_flags_and_attacks()
```

Read-then-decrement: the turn comes **every 8 frames**, every 38 once 4500 elapsed seconds
(72000 frames) have passed, the first on the 61st call (the frame counter reads 59, `kernel.md`
3.1). The two callees each keep their own cursor, pre-incremented and wrapping 8 to 0, so
**player 1 is served first** and each player gets a turn every 64 frames; the cursors move
together, so the planner
serves the same player as the spending. Spending acts only for a computer with flag 0x2, the
planner only for a player with a town. `update_ai_player_strength_flags_and_attacks`
 does nothing before 360 elapsed seconds; after, it is not built.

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
killed script keeps its slot until its own wait next reads 0. Freeing clears no field.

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

Without AI state only the opcodes the ungated scripts use run (0x00, 0x02, 0x24, 0x27, 0x29,
0x4A, 0x55 to 0x58, 0x5A, 0x67); any other marks the game non-stock and stops the script.

### 5.3 Leaks

- **One call/return slot for every script**: `call` stores the position after its
  operand there, `return` jumps to it and zeroes it. A nested call overwrites it; a return in
  another script takes it.
- Slot reuse keeps flag bits 1 and 2 (3.3), so the free list's order and its slots' flags are
  state (`compare/ai.rs` compares both).
- `random_jump` draws once each time it runs, taken or not.
- A blocking `train` re-arms the pending unit every 31 frames until it has its count.

### 5.4 Opcodes

All 113 operand layouts match the community table (`b` u8, `w` u16, `u` a unit id u16 below
228, `j` a jump u16, `d` u32, `s` a NUL-ended string). "Town" means a missing town takes the
error path. An opcode not built reads its operands, reports its name (section 8) and continues
as if it did nothing; one built in part runs, and what it does not build reports itself.
Counts: *all* counts incomplete units (game +0x3234), *completed* (+0x5CF4), both
`[unit][player]`.

The built ones, and those built in part:

| Op | Name | Ops | Effect |
|---|---|---|---|
| 00 | goto | j | jump |
| 01 | notowns_jump | u j | all count 0: jump |
| 02 | wait | w | wait |
| 03 | start_town | | `computer-ai-towns.md` 1.1; failing, stop |
| 05 | expand | b j | the town count ≤ b: `ai_script_try_expand` with mode b, `computer-ai-towns.md` 2.13 |
| 06 | build | b u b | town; count ≤ 30: a town request, kind 0 |
| 07 | upgrade | b w b | town; level ≤ 3 and id < 61: a kind 1 request |
| 08 | tech | w b | town; id < 44: a kind 2 request, count 1 |
| 09 | wait_build | b u | town; block (4) while the town has fewer than b completed |
| 0A | wait_buildstart | b u | town; the same, counting queued ones |
| 0B | attack_clear | | attack force, grouping region and last attack second zeroed; then `clear_ai_attack_region_states`, **not built** |
| 0C | attack_add | b u | b < 63: b copies of u + 1 from the first empty slot, to 63 |
| 0F | wait_secure | | town; flag 0x1 clear: block (1) |
| 13..16 | defensebuild_gg, ag, ga, aa | b u | b ≤ 10: b copies of u + 1 into list 0..3 from its first empty slot, to 20 |
| 17..1A | defenseuse_gg, ag, ga, aa | b u | the same into lists 4..7 |
| 1B..1E | defenseclear_gg, ag, ga, aa | | **lists k and k + 4** zeroed (k = 0..3): the build list and the use list |
| 22 | default_min | b | default min strength |
| 24 | stop | | stop |
| 27 | debug | j s | the string is UI only; jump |
| 29, 55, 56 | enter_bunker, enter_transport, exit_transport | | the owner's units (or transports) in the area are found (`map-settings.md` 6); ordering them is **not built** |
| 2B, 2C | transports_off, check_transports | | flag 0x8 set, cleared |
| 30 | random_jump | b j | one draw; its low byte ≤ b: jump |
| 31 | time_jump | b j | elapsed seconds ≥ 60·b: jump |
| 32, 33 | farms_notiming, farms_timing | | flag 0x10 set, cleared |
| 38 | start_campaign | | flag 0x20 |
| 39 | race_jump | j j j | town; 6.8 |
| 3C | groundmap_jump | j | town; 6.8 |
| 3E | wait_force | b u | as train, counting completed |
| 40, 41 | call, return | j; none | 5.3 |
| 43 | creep | b | town; flag 0x80 set if b is 4, else cleared |
| 44 | panic | w | panic script pos |
| 45 | player_need | b u | town; count ≤ 30: a request, kind 0, flag 1, priority 80 |
| 46 | do_morph | b u | as train, counting completed, never blocking |
| 48 | multirun | j | a new script at j for the player, with this one's area, file and town |
| 4A | scout_with | u | nothing (the operand is not range-checked) |
| 4B | define_max | b u | build limit |
| 4C | train | b u | all count (siege pair together) < b: pending unit = u + 1, block (4) |
| 4E | wait_train | b u | completed (pair together) < b: block (4) |
| 54 | resources_jump | w w j | minerals ≥ w1 and gas ≥ w2 (signed): jump |
| 57, 58 | sharedvision_on, _off | b | b < 12; the owner's bit in player b's vision word |
| 5A | harass_location | | nothing (its table entry is the loop head) |
| 5D | enemyowns_jump | u j | an active unit of the type whose owner p is not allied to: jump |
| 5F | if_dif | b b j | mode 0: difficulty < v jumps, else difficulty > v |
| 60 | easy_attack | b u | difficulty 0 only: attack_add |
| 61 | kill_thread | | every active killable script gets flag 4, itself included |
| 62 | killable | | flag 2 |
| 67 | disruption_web | | the owner's idle Corsair with the energy is found; the cast is **not built** |
| 6A | if_owned | u j | all count non-zero: jump |
| 70 | try_townpoint | b j | town count == b: jump |
| 71+ | | | free the script |

**Not built**, with the game's behaviour as read: 04 `start_areatown` (a town of the player's
units in the area, at its first town hall); 0D `attack_prepare` and 0E `attack_do`
(`ai_attack_prepare(p, cx, cy, 1, 0)`; `attack_do` blocks (1) on 0); 10
`capt_expand` (town; `propagate_ai_town_region_coverage(p, 0)`); 11
`build_bunkers`, 12 `wait_bunkers`, 34 `build_turrets`, 35 `wait_turrets` (
the waits block (1) on 0); 1F `send_suicide` b (attack
clear, a suicide attack, region timeout 5); 20 `player_enemy`, 21 `player_ally` (alliance with
the area's owners); 23 `defaultbuild_off`, 36 `default_build`; 25 `switch_rescue`; 26
`move_dt`; 28 `fatal_error` (obfuscated); 2A `value_area`; 2D `nuke_rate` b; 2E `max_force` w
(the max region strength need); 2F `clear_combatdata`; 37 `harass_factor` w; 3A `region_size`
b j (town); 3B `get_oldpeons` b (town; `ai_town_transfer_workers`); 3D `place_guard` u b (town;
`create_guard_ai_at_town_position`); 3F `guard_resources` u (guard AI at each
resource area); 42 `eval_harass` j; 47 `wait_upgrades` (flag 0x400 clear: block (1)); 49 `rush`
b j; 4D `target_expansion` (flag 0x800); 4F `set_attacks` b (the attack count); 50 `set_gencmd`
(the gencmd area); 51 `make_patrol`; 52 `give_money`; 53 `prep_down` b b u (attack_add of
`max(all + pair − a, m)`, signed); 59 `nuke_location` and 6D `nuke_pos` w w (a Ghost nukes the
area or point); 5B `implode` (town); 5C `guard_all` (each own unit through
`mark_ai_region_for_town_unit`); 5E `enemyresources_jump` w w j; 63 `wait_finishattack` (block
(1) while (unnamed) is non-zero); 64 `quick_attack` (attack prepare, region timeout 5); 65
`junkyard_dog`; 66 `fake_nuke`; 68 `recall_location` (an Arbiter recalls to the area); 69
`set_randomseed` d (writes `game_random_seed`, **not** the synced LCG state
(unnamed)); 6B `create_nuke` (a nuke in the first silo without one); 6C `create_unit` u w w;
6E `help_iftrouble`; 6F `allies_watch` b j (a script for resource area b).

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
area (its centre recomputed), file bit and town, and slot flag bits as 3.3.

## 6. Regions

Nothing in this section draws. `flag20(p)` is player `p`'s flag 0x20, clear in melee.

### 6.1 `change_ai_region_state(region, s)`

Every state write goes through it.

```
if region.id == 0: return
if region.state == 0:                                  // leaving state 0 reinitialises
    local and all strengths = 0; targets, slowest, detector = none
    d = flag20(p) ? default_min_strength : 0
    walkable(id) ? (needed_ground, needed_air) = (d, 0) : (0, d)
    enemy strengths = 0
    if s != 7: target_region = 0
old = flags; flags = old & ~0x20; state = s
defence priority add =
    s 0: 40 if (old & 0x40) and !flag20(p), else 10
    s 1, 2: 160, or 70 under flag 0x20;  s 8, 9: 160, or 50 under flag 0x20
    s 3: 10, and flags = old & ~0x21;  s 4: 40;  s 5: 50
    s 6: 110 if p has a worker or building in the region, else 100
    s 7: wait count 0; 110 if p has a worker or building in the target region, else as 6
    s > 9: 10
```

Leaving any other state resets nothing. `ai_player_has_worker_or_building_in_region`:
the finder's border query over the region's rectangle, restricted to units in the
region, any worker or building of the player.

### 6.2 Activation around a new town

At `start_town`, after the town's units are added and unless flag 0x20:
`activate_ai_regions_around_town(p, x, y, depth)`, depth 5 for the player's first
town and 2 otherwise, then `initialize_ai_town_choke_regions` (6.5).

```
S = region at (x, y); c = centre of S
clear the global choke list
for i in 0..8 with alliance[p][i] == 0:                 // in slot order
    u = find_nearest_enemy_unit_to_point(p, i, c)
    if u: for k in 2..=6:
        n = get_choke_point_regions(S, region of u, k, 2)     // 6.4
        if n != 0: add its regions to the list (no duplicates); break
max = list empty ? 2 : depth
activate_from(p, S, depth 1)
```

`find_nearest_enemy_unit_to_point(p, i, point)`: over player `i`'s unit list, not
removed or dying, not a subunit, an enemy of `p`, in a walkable region; the smallest
`approximate_distance`, the first of equals.

`activate_ai_regions_from_source`, **recursive depth-first pre-order**: region 0,
a visited region or a depth past `max` returns; otherwise activate the region, mark it visited,
and unless it is in the choke list recurse into its ground neighbours in list order at depth + 1.
A region is visited the first time the walk reaches it, at whatever depth, so the result depends
on the walk's order and must be reproduced as written, not as a breadth-first flood. Chokes are
activated but not expanded.

`activate_ai_region_for_player(p, r, important)`: only a region in state 0
changes: state 4, flags |= 0x01, and if `important` or flag 0x20, flags |= 0x40, and if
`important` and walkable, needed ground 1000. Melee callers pass false: state 4, priority add
40, flags 0x01, everything else 0.

### 6.3 `mark_ai_region_for_town_unit(p, unit)`

For each building-AI unit a town adds (not workers), and for the resources a town finds
(`computer-ai-towns.md` 2.12; witnessed at `ai-2906` frame 70):

```
reg = p's region of the unit
if reg.state is 0 or 4:
    state 5; flags |= 0x01; if !flag20(p): flags |= 0x40
    for q in 0..8: if !flag20(q) and alliance[q][p] != 0 and q's same region is in state 0:
        q's region to state 4                          // self included; no flags
if the unit is not an active town hall nor the race's town hall type: return
if flag20(p): needed ground = needed air = 6 · default_min_strength; state 6; timer 45
else: state 6; flags |= 0x40; needed ground 1500, air 1000; timer 45
```

The town-hall branch runs whatever the state. A melee main's region ends in state 6, priority
add 110, flags 0x41, needed 1500 / 1000, timer 45 (lowered at once by the sweep `start_town`
runs, 6.6).

### 6.4 Choke regions

`get_choke_point_regions(S, E, max_index, out[4], &status, min_index)` returns up
to three regions every route from `S` to `E` must pass:

```
min = max(min_index, 2)
if S == E or max_index < min or group(S) != group(E): return 0
s = select(max_index, &out[0], min); if s != 0: return 0
n0 = route length
for k in 1..=3:
    temporarily_remove_choke_region(out[k - 1])
    s = select(max_index, k < 3 ? &out[k] : scratch, min)
    if s != 0: break
if s == 0: n = (n0 + 10 >= route length) ? 0 : 3     // still a route after three removals
elif s == 3: n = 0
else: n = k                                          // 2 no route, 4 too short
restore every removed region; return n
```

`select_choke_region_on_path`: the region search of `pathfinding.md` 1.4 between
the two regions' centres (`calculate_path`); no route or an incomplete one is 2; a
route of `c` regions (at most 50) with `c < min`, or `hi = min(c - 2, max_index) < min`, is 4;
otherwise the route region at indices `min..=hi` with the highest non-zero **priority**, the
later of equals, is the result (0), or none (3).

`temporarily_remove_choke_region(x)`: for each region in `x`'s list in order, `x`
is deleted from that region's list (later ids shift left) and both its neighbour counts drop by
one, the walkable count even when `x` sat past it. The restore undoes them newest first, so the
graph is unchanged afterwards; only the searches of the one call see the edits. The engine leaves
the map's shared graph untouched and reads the edited lists through an overlay (`ai/chokes.rs`,
sized once at start so a query allocates nothing).

**Region priority** (PathingRegion +0x20 / +0x28), written at the end of `build_pathing_state`
(the store) over the finished regions: the number `d` of distinct
groups among a region's **unwalkable** neighbours (its list after the walkable ones, region 0
included) with at least 4 tiles; priority `0` if `d < 2`, else `min(d, 5)`. Witnessed against
the init dumps of 183 captures on 38 maps, 82,240 regions, no mismatch
(`terrain/regions/build.rs`). Nothing else writes it; only this query reads it.

### 6.5 `initialize_ai_town_choke_regions(p, x, y)`

The same enemy walk from the town's position itself (not its region's centre, so it may pick
other enemy units), with `k` from 2 to 6 until one finds any: each choke region still in state 0
gets state 4, flags |= 0x41 and, if walkable, needed ground 1000. It writes no global list. It
reaches only chokes the activation did not.

### 6.6 `ai_step_region(p, r)`

Called by the region step and, for a computer, for **every** region right after a successful
`start_town`.

```
flags &= ~0x04; if timer != 0: timer -= 1
state 0:    update strength; decay
state 4, 5: update strength; update target
            a target that is not a critter: state 6
            decay (after any change)
state 6:    update strength; update target
            if timer != 0: return
            if !flag20(p): walkable ? needed_air = max(needed_air, 1000)
                                    : needed_ground = max(needed_ground, 1000)
            no target: state (flag20(p) and no worker or building of p there) ? 0 : 5
            else if no worker or building of p there: abandon if overwhelmed
state 3:    request reinforcements
state 7:    send reinforcements
states 1, 2, 8, 9: not built
```

The state-6 floor goes to the air need for a walkable region as read (twice in the disassembly);
a melee town region spends 45 sweeps in state 6 and then falls to 5 with flags 0x41.

**Update strength**: the region's military list, skipping units in a bunker, sums
air and ground strength into `all`, and into `local` those standing in the region (u16
wrapping). Under flag 0x20 the game also walks the border query 0x100 pixels around the
region's centre (ccumulate_ai_region_friendly_strength): every unit of the player
standing in the region and not in a bunker adds its strengths to both, workers and buildings
included, so the region's military counts a second time (built, `ai_region_friendly_strength`
in `ai/reinforce.rs`). Then each enemy
strength `e` (u32), plus `e >> 1` unless flag 0x20, raises the matching need when greater
(stored as u16); a non-zero max region strength need caps both.

**Update target**: `ai_pick_best_target` with no attacker over the
units the finder returns for the region's rectangle, restricted to the region, once for air and
once for ground (the unit strength table's row 0 and 1). A candidate is an enemy of `p` or a
critter (a critter is dropped under flag 0x20), not invincible, not cloaked or burrowed out of
`p`'s detection, not a damaged hallucination. Score: Larva, Egg, Cocoon, Lurker Egg 0; a critter
1; otherwise the type's strength (a Bunker its passengers times a Marine's), plus energy / 2 for
a spellcaster that is not a hallucination, with Ghost 1000 while nuking, Vulture + 100 a mine,
Siege Mode + a quarter, Medic + a Marine's, Observer + 50; then `(s << 7) / max(current health,
1)` (hit points displayed plus whole shields; a hallucination is dropped below its maximum
health, shields included), 0 becoming 1, or 2 for a unit that can move. The first highest score
wins. Scoring a loaded transport is not built. The region's military is then ordered at the
targets (`computer-ai-military.md` 4.4).

**Decay**, unless flags 0x40: each need loses 300 down to 0; under flag 0x20, 13
above 1000, 6 above 200, 2 above 2, else to 0.

**Abandon if overwhelmed**: nothing while local strengths cover the needs; a melee
region whose first military unit is a Firebat or Zergling holds. Otherwise state 3, or 0 from
states 1, 2, 8, 9 (and under flag 0x20 when the player has a worker or building in or next to
it: built), then its military moves to the regions they stand in (`computer-ai-military.md`
1.3). A melee enemy
scout in a state-6 region with no worker or building of the player's puts it in state 3, priority
add 10, flag 0x01 cleared.

**States 3 and 7** (`ai/reinforce.rs`), built but for guards. State 3 (`step_ai_region_request_reinforcements`):
strength and target; without a target and flag 0x40, decay; unless a neighbour is
already in state 7 for it, one neighbour (ground ones if walkable, else the available ones) goes
to state 7 for this region: of those without a target, in state 0, 4 or 5 (not 0 under flag
0x20) and with a safe route from the newest town's region (`ai_path_between_regions_is_safe`:
no interior route region in state 3, with a target or unsafe), the runner-up by
tile count, or the best when there is none (the best is never demoted to runner-up). Its own
state does not change. State 7 (`step_ai_region_send_reinforcements`): an unsafe
region (flag 0x20) first tries the abandon rule above; its defence priority add becomes 50 when
neither it nor the target has a target; with a non-critter target, state 6; otherwise it waits up
to 10 steps unless its local strengths already cover the target's needs; then the target goes to
state 6 and takes the region's detector if it has none, its military (but units in a bunker
without flag 0x20; `computer-ai-military.md` 1.3), and every guard-AI unit of the player standing
in the target within 0x100 of its centre; the region returns to 5 and the target's timer is 5.
Guards standing in the target (`reassign_guard_ai_unit_to_region`) are reported, not moved.

### 6.7 Removal of a unit from every region

`ai_remove_unit_military`, the first step of `ai_remove_unit`
(`computer-ai-towns.md` 3.10), for every unit: for each computer player, every region 1 and up
forgets the unit as its air or ground target, slowest military or detector; then if the unit is
an enemy of that player, its region subtracts the type's base air and ground strength from the
needs, saturating at 0. Then a military record goes (`computer-ai-military.md` 1.3: a unit
killed outside its region may put the region in state 3).

### 6.8 Script tests on the map

- `groundmap_jump`: `any_enemy_building_can_path_to_position` at the script's
  centre: an active landed building of an enemy, not removed or dying, that flies (pathing flag
  1 clear) or stands in the centre's ground group. No path search.
- `race_jump`: `find_nearest_enemy_building_to_region`: of the active landed
  buildings of enemies, the nearest (`approximate_distance`, the first of equals) to the centre
  of the town position's region; its owner's race (0 Zerg jumps to the second operand, 1 Terran
  the first, 2 Protoss the third, another falls through), Terran when there is none.

## 7. RNG

Every draw the AI makes or causes:

| Draw | Where | When |
|---|---|---|
| `random_jump`, source 0x34 | 5.4 | once per execution, taken or not |
| the patrol choice, source 0x37, `% size` | `choose_ai_patrol_target_position` (`computer-ai-towns.md` 3.7) | an Overlord's leg in 0x9F state 2, or its 0x9C turn as a building AI, when a neighbour in state 4 or 5 exists |
| Guard, source 0x1D | `order_guard` | each computer unit passing through Guard: a finished or hatched worker, or one whose queue a reset order emptied |
| `order_larva`, source 0x14 | 0x9C for a larva | each time a larva's 0x9C timer lets it act |
| the military order, source 0x38, three draws, `& 8`, `& 0x7F`, `& 0x7F` | `ai_issue_military_order` (`computer-ai-military.md` 2) | a complete unit with military AI, free to take an order and not loaded, sent to a point its region reaches: joining a region, or its 0x9C turn outside its region |
| the engine's own | every order the AI gives | movement, iscript and orders draw as for a human |

Nothing else built draws: start-up, the region step and its recount, chokes, towns, spending, the
heap, the planner, worker AI, placement and the defence training make no draw. Not built, with
draws read: the spider mine position (3), a spell cast (1), attack preparation (1). `set_randomseed` writes the seed the
game started from, not the synced LCG state, so it reseeds nothing.

## 8. Not built

A game reaching any of these is marked inexact with the name given (`ai_unbuilt`, or the opcode
name of 5.4).

- **Opcodes**: those 5.4 lists as not built, by name. The area opcodes giving orders: "an AI
  script ordering units"; Disruption Web's cast: "an AI script casting Disruption Web".
- **Scripts and start**: `remove_unassigned_guard_ai` (a first town with guard AI);
  `clear_ai_attack_region_states` (every `attack_clear`); "a campaign AI's town building" (a
  flag-0x20 town adding a building).
- **The frame step**: `update_ai_player_strength_flags_and_attacks` (from 360 s);
  `ai_target_expansion` (once armed).
- **Regions**: "an AI region defending or attacking" (states 1, 2, 8, 9),
  `reassign_guard_ai_unit_to_region` (state 7 with guards in the target), "scoring a loaded
  transport as an AI target", "an AI region's burrowed military at its target".
- **Spending**: `step_guard_ai` (a player with guard AI); "an AI attack force's training" (a region
  in state 8); "an AI defence pass crediting nothing"; "an AI defence list past its end"; "an AI's
  transports and observers" (Terran or Protoss without `transports_off`); "an AI town's bunkers or
  turrets"; "an AI town's upgrade or tech request"; "an upgrade or tech request's cost"; "an AI's
  supply with a disabled unit"; "a rich AI producer's request"; "an AI upgrade, tech, add-on or
  special request"; "an AI producer's default army"; `has_reachable_unassigned_guard_ai`; "an AI
  morph from another unit"; "placing an AI bunker or turret"; "a town hall position without a
  resource area"; `start_ai_expansion_script_for_town` (a trigger while `panic` is set);
  "ai_place_building for an add-on".
- **Military** (`computer-ai-military.md`): "a guard request's trained unit", `add_broodling_ai`,
  "a trained unit's producer without building AI", "a military request without a region", "an
  AI unit leaving a bunker", "a computer sieged tank's military order", "a loaded AI unit's
  military order", "a computer unit entering a bunker", "an AI's spell cast",
  `mark_ai_attack_force_unit_fulfilled`, "an AI unit waiting for a transport retargeting", "a
  computer Wraith scoring a detector".
- **Unit AI**: "an AI town's units migrating"
  (`ai_town_try_migrate_and_recycle` with another town to take them), "a damaged computer machine
  seeking an SCV", "a computer Siege Tank's mode", "a computer unit burrowing", "a computer
  unit's cloak", "a computer Overlord unloading", "a computer unit's special ability", "an AI
  detector's region", "assigning an AI detector", "an AI unit fetching a transport", "a computer
  Comsat or Nuclear Silo", "an AI town's bunker or turret guard request", "an AI unit's burrowed
  preamble" (`do_next_queued_order` for a burrowed unit with AI and a queue), `give_ai` (a unit
  given to a computer).
- **Non-stock** (`Inexact::NonStock`): "an AI script of a player past 7", "an AI script that
  never waits", "an AI script's error path", "an AI opcode in a game without AI data".

**Built in part, and reporting.** The branches of the unit code that other specs own, where a
computer's unit or a unit with AI differs; each marks the game inexact by name when a computer
takes it, and the rest runs as for a human:

- `unit_was_hit` for a computer victim ("ai_unit_was_hit"; `weapons.md` 1.10 steps 3 and 8), the
  same on a miss ("ai_unit_was_hit on a miss"), and from a disabled unit
  ("ai_unit_was_hit from a disabled unit": `ai_focus_disabled`'s search alerts a unit with AI that
  is an enemy within 0x280 of a locked down, maelstrommed or webbed unit; `orders.md` 1.5 step 2);
  `ai_unit_was_hit` also writes the request stamp;
- "update_ai_air_focus_for_unit", only for a computer's unit under four acid spores or more or an
  Interceptor, as read;
- a computer's Carrier ("a computer Carrier's idle order") and Reaver ("a computer Reaver's idle
  order"), its Nuclear Silo ("a computer Nuclear Silo"), its SCV's repair order ("a computer SCV's
  repair"), a transport's unload ("a computer transport's failed unload", "a computer transport's
  early unload") and a unit it parasited ("a computer's parasited unit").

**Built, with no mark.** The combat orders' branches for a unit with AI and the computer's
target-ignore test (`computer-ai-military.md` 5.5). The Arbiter whose AI pointer is set attacks
nothing (`combat.rs`), and a Shield Battery refuses a target with AI in 0x42 or 0x60 or with 0x42 queued
first (`can_shield_battery_recharge`); both are the game's own tests of the AI
pointer. **Taken as false:** `ai_unit_has_assignment_blocking_state` at `start_town`
keeps out an incomplete unit or one in order 0x6A or 0x96 (`computer-ai-towns.md` 1.1); the
unaffordable military request under flag 0x20, which the game keeps and the engine discards
(`computer-ai-towns.md` 2.9).

## 9. Corrections to `docs/scoping-ai-ums.md`

Section 2 of the scoping was written before these readings; its text is corrected in place:

- The military pool is **one pool of 1000 shared by every player**, not one per player.
- The spending turn comes every **8** frames, every **38** once **4500 elapsed seconds** have
  passed: the countdown reloads 7 or 37 and is read before its decrement, and the threshold is
  game +0xE608, seconds, not frames.
- Overlords get **building AI** from their town, not military AI; no Overlord goes through
  `ai_issue_military_order`.
- The economy **does draw**: every Overlord leg through `choose_ai_patrol_target_position`,
  `random_jump`, the Guard draw of every computer worker and the larvae's wander. A Zerg computer
  draws from its first patrol leg.
- `rebuild_ai_pathing_state` **computes no chokes**: it cuts the region arrays to the map and
  rebuilds the resource areas. Chokes are found per town at `start_town` and for placement.
- The Overlord's patrol makes one draw a leg, not four.
- `set_randomseed` does not reseed the synced generator (7).
- An idle military unit does not act "every 3 frames": its 0x9C timer of 3 sits behind the
  9-frame gate, so it acts every 9 frames while it stays in 0x9C; standing in its region it
  stops without a draw, outside it draws three and leaves 0x9C (`computer-ai-military.md` 4).
- `aiscript.bin` and `bwscript.bin` are embedded in `broodling-rules` (generated).

## 10. Open questions

- What the error path and `fatal_error` do after their message is in obfuscated code, unread.
- The `PlayerAiData` fields no opening writes (the nuke fields, attack grouping, cached Medic,
  gencmd area) are aise's, decoded but not yet exercised by a capture. (`MilitaryAi`'s 32-bit
  layout is settled, `computer-ai-military.md` 1.1.)
- Which game templates carry a restriction byte other than 1 or 3 and so skip the melee scripts
  in a game that does not use map settings.
- The setter of region flag 0x20 and of player flag 0x4.
- The writer of the computers' alliance of 2 with each other, in melee and Use Map Settings
  (witnessed, not read).
- Whether the choke list's 24-entry reader arrays (`select_ai_choke_region_needing_defense`)
  ever see more than 24 chokes; the engine keeps 64.
- `ai_target_expansion` past its first test, `find_enemy_expansion_attack_regions`,
  `set_ai_attack_region`, and states 1, 2, 8, 9 of the region step.
- The reachability cache's sources are never reset by a game's start; taken as 0, as in a fresh
  process.
