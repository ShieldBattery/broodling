# Computer AI

The computer players: the AI's state, how a game starts it, its part of the object step and
each player's view of the map's regions. The script interpreter is in `computer-ai-scripts.md`;
towns, spending and the orders of computer-owned units in `computer-ai-towns.md`; building
placement in `computer-ai-placement.md`; a unit's own abilities and transports in
`computer-ai-abilities.md`; military records, defense, the army's orders and the strength
comparison in `computer-ai-military.md`; attacks in `computer-ai-attacks.md`; guard AI in
`computer-ai-guards.md`; spell casts in `computer-ai-spells.md`; what is built, witnessed and
still marked in `computer-ai-status.md`. The trigger engine that starts scripts in a Use Map
Settings game is `map-settings.md` 6.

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
| `ai-2906` | melee | Zerg | ShieldBattery | every dump to frame 312 |
| `ai-4138` | melee | Terran | ShieldBattery | every dump to frame 381 |
| `ai-3027` | melee | Protoss | ShieldBattery | every dump to frame 439 |
| `ai-262` | melee | Zerg | stock | every dump to frame 687 |
| `ai-1536` | Top vs Bottom | Terran | stock | every dump to frame 550 |
| `ai-2495` | melee | Protoss | stock | every dump to frame 1162 |
| `ai-2604` | Use Map Settings | one Terran | stock | every dump to frame 337 |
| `ai-5105` | Use Map Settings | four | stock | the AI state at frame 0 and the early steps (to frame 2; `aud-5105-f0` goes on to 60) |
| `ai-832` | Use Map Settings | one Zerg | ShieldBattery | every dump to frame 80 |

The melee captures are dumped every frame to 30, then every 10, and match at every dump to
their last. They witness the melee opening: the scripts' first opcodes, `start_town`, region
activation with the choke search, the region step and its recount, the spending turns, the heap,
the towns' requests and supply, worker AI and mining, larvae and town halls training workers,
and the Overlord's patrol draws. Settled by them in particular: a town's mineral and gas regions
are marked by `mark_ai_region_for_town_unit` (`ai-2906` frame 70); every deposit adds to its
player's AI budget (`ai-2906` from frame 160); a failed requirement check keeps or drops a
request by its error code, a Hatchery polling a Drone request failing with 0x19 and keeping it
(`ai-262`); with alliances allowed every computer is allied for victory with every other (3.4;
`ai-5105`). The region priority rule (6.4) is witnessed separately over 183 captures. Not
witnessed here: combat, military, guard AI in play (`computer-ai-guards.md` 9), and anything
`computer-ai-status.md` 2 lists.

A **sparse audit** of short computer replays (`aiaudit-<n>`: dumps every 100 frames and at the
last frame; chosen at random, all races, stock and ShieldBattery playback) witnesses what the
games reach beyond the openings: expansion, the reachability flood, region states 3 and 7, town
recycling. **All 28 match the real game at every dump to their last frame.** `aiaudit-2715`,
`2716`, `4018` and `918` witness the move hook's reachability flood (`computer-ai-towns.md` 3.8);
`aiaudit-2840` (Protoss) and `aiaudit-4457` (Terran) a worker with AI setting its gathering flag
in its build order (`computer-ai-towns.md` 3.9; every frame of the window in `ai2840-f1168`).
`aiaudit-2317` and `2324` witness the computers' alliance (3.4), `aiaudit-4457`'s counters the
target-ignore request of a dying building (4.4).

**The corpus.** Every computer replay of the owner's corpus that starts (a few are refused at start
for the local player's Transmission or Center View under stock playback) matches the real game at
every dump to its last frame on the 64-bit client, 1816 replays, and none stops at a mark
(`docs/audit.md`, "The whole corpus on the 64-bit client").

## 1. Contract

Inputs: the game's players (slot types and races), its template, the map, and every frame's
state. Outputs: the AI's synced state (section 2), the orders it gives computer-owned units, the
requests it spends on, and the RNG draws of section 7. No command writes AI state; a computer
acts only through the step and the hooks in the unit code.

The AI exists in two parts. The **script pool** is in every game, because a trigger may run a
script for any player (`map-settings.md` 6). **Everything else** (`AiState`) exists only when a
slot of 0 to 7 is a computer (type 1) at start, and stays when the last computer is eliminated
(type 0x0B, `death.md`), as the game's memory does (`aud-4196-f9238`); a human-only game pays one
discriminant for it and runs none of it. Slot type 5 ("computer controlled") is refused at start: the AI starts nothing for
it and nothing says what else the game does with one. A live game (`LiveGame::start`) refuses a
computer player by name (`StartError::LiveComputer`).

What the engine does not build marks the game inexact with the part's name
(`computer-ai-status.md` 2); no replay of the corpus reaches one.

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
center 0x24 / 0x2C (x, y, i32), town 0x2C / 0x38, flags 0x30 / 0x40 (32 / 64). Flags: 1 the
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
| placement failed (u8) | 0x211 | 0x409 | `computer-ai-placement.md` 4.1 |
| nuke rate minutes, attack count (u8) | 0x212, 0x213 | 0x40A, 0x40B | 0x213: `set_attacks` |
| previous nuke timer (u32) | 0x214 | 0x40C | |
| flags (u16) | 0x218 | 0x410 | below |
| panic script pos (u16) | 0x21A | 0x412 | `panic` |
| max region strength need (u16) | 0x21C | 0x414 | `max_force`; 0 none |
| attack region + 1 (u16) | 0x21E | 0x416 | 0 none; `computer-ai-military.md` 6 |
| pending unit + 1 (u16) | 0x220 | 0x418 | `train`, `wait_force`, `do_morph` |
| default min strength (u8) | 0x222 | 0x41A | 100 at start; read only under flag 0x20 |
| defense priority (u8) | 0x223 | 0x41B | 9 each turn, −1 per decay (`computer-ai-military.md` 3.2) |
| request stamp second (u32) | 0x224 | 0x41C | written only by `ai_unit_was_hit` |
| attack time (u32) | 0x228 | 0x420 | elapsed seconds; `computer-ai-military.md` 6.1 |
| three countdowns (u8) | 0x22C..0x22E | 0x424..0x426 | decremented each turn: the dispatch cooldown, the spell cast, the attack preparation throttle |
| difficulty (u8) | 0x22F | 0x427 | always 1 |
| attack force (u16[63] + 0) | 0x230 | 0x428 | unit + 1 |
| defense lists (u16[8][20]) | 0x2B0 | 0x4A8 | unit + 1; lists 0..3 build, 4..7 use |
| build limits (u8[228]) | 0x3F0 | 0x5E8 | `define_max`: 0 none, 0xFF never |
| cached Medic | 0x4D4 | 0x6D0 | `computer-ai-military.md` 4.5 |
| gencmd area (Rect32) | 0x4D8 | 0x6D8 | |

Only the live part of the heap (its first `request count` entries) is state: a pop leaves the
rest behind, and the comparison ignores it.

**Flags.** 0x1 set at each spending turn and cleared by a military request without `preserve`
(`wait_secure` waits on it); 0x2 started (`start_town`); 0x4 no default army from idle
producers (set by `defaultbuild_off`, cleared by `default_build`); 0x8 transports off; 0x10
`farms_notiming`; **0x20 not melee**: set on all eight players when the game starts no melee
script (3.4), and by `start_campaign` (the engine names it `CAMPAIGN`); 0x40 set by every
military request made, cleared only by the defense priority's decay, so a request between turns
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
Behavior: `computer-ai-towns.md` 1.

### 2.4 Regions

Each player has an array of `AiRegion`, one per pathing region (`ai_regions`, eight pointers),
0x34 / 0x50 bytes:

| Field | 32 | 64 | |
|---|---|---|---|
| id (u16) | 0x00 | 0x00 | the region's index |
| target region (u16) | 0x02 | 0x02 | state 7: region to reinforce; 8: attack target |
| player, state (u8) | 0x04, 0x05 | same | state 0 to 9 |
| defense priority add (u8) | 0x06 | 0x06 | set by every state change |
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
choice, cleared at every region step), 0x10 turret wanted (0x02 and 0x10:
`computer-ai-placement.md` 5), 0x20 unsafe (cleared by every state
change; set by `ai_unit_was_hit`, `computer-ai-military.md` 7.2), 0x40 important (needed
strengths do not decay).

`reset_ai_regions(false)` allocates 2500 entries per player, each `{id, player}`
with every other field 0, and `rebuild_ai_pathing_state` cuts each array to the
map's region count after the map is built. The engine allocates the map's count at once: the
result is the same.

Next to the arrays, the **reachability cache** of `ai_regions_are_reachable`:
per player a byte per region slot (8 × 2500), a tick (u32[8]) and
a source region (u32[8]), dumped as `ai_region_reachability` and compared. Asked whether
region D is reachable from S, it answers at once for S == D (yes), another group (no), D an
available neighbor of S (yes) or S's region having an air target with an air weapon (yes);
otherwise, unless the player's cache is under 10 elapsed seconds old and from the same source,
it floods from S over ground neighbors, a region with an air or ground target reached but not
expanded, and answers whether D was reached. **The cache is state**: a query within 10 seconds
reuses a flood that no longer reflects the targets. `reset_ai_regions` zeroes the bytes and the
ticks, not the sources. Its callers: the expansion choice
(`computer-ai-towns.md` 2.13) and the move hook `ai_prepare_moving_to` for every ground move of a
unit with AI within its ground group (`computer-ai-towns.md` 3.8; `ai_refuses_move`,
`ai/transports.rs`). The melee openings never flood; a later move does (four of the `aiaudit-*`
captures). A failed query leads to the transport fetch
(`computer-ai-abilities.md` 4), whose Pick Up, its retargeting and the early unload flood again.

### 2.5 Counters and cursors

| Global | 64-bit | Init | Use |
|---|---|---|---|
| spending countdown | | 60 | 4.5 |
| target-ignore countdown, second, request | | 15, 6, 0 | 4.4 |
| region step player, region | | 0, 0 | 4.2 |
| spending player | | 0 | 4.5 |
| expansion player | | 0 | 4.5 |
| call/return slot | | 0 | `computer-ai-scripts.md` 5.3; not dumped |
| choke list (u32 count, u16 ids) | | empty | 6.4; not dumped |

The choke list is one list for all players, a scratch that persists between its writers
(`activate_ai_regions_around_town`, `ai_calculate_chokes_for_placement`) and its reader
(`select_ai_choke_region_needing_defense`). The engine bounds it at 64 ids *(inferred bound)*; the
reader's arrays hold 24, and more is marked (`computer-ai-placement.md` 5).

### 2.6 The resource area table

`resource_areas` (250 records of 0x30 bytes, record 0 unused) and its recount
countdown: built at map initialization (`map-init.md` 3.11) and recounted every 451
frames (`gathering.md` 2.5). The AI reads the center, mineral field and geyser counts, mineral
amount and the flags byte (+7): bit 0x1 occupied, rewritten by every recount, and bit 0x2
**reserved** (`ResourceArea::reserved`, compared), set by the expansion choice
(`computer-ai-towns.md` 2.13) and `allies_watch` on the area they claim and cleared
only when the claiming town is recycled; "free" is `(flags & 3) == 0`, and a reservation hides
the area from every computer. No code references bytes +0x10 to +0x2F; they stay 0. The engine
keeps the table only in a game with a computer (`AreaTable`); each resource's area byte is kept
in every game.

### 2.7 Unit fields

- **AI pointer** (+0x134 / +0x1C8), 2.1. `initialize_unit` clears it, so a new
  unit in a reused slot holds no AI whatever the slot last held. A record left naming a slot
  can still give AI to the slot's next unit, of any player (a town's migration of its building
  records, `computer-ai-towns.md` 3.10); where the AI then reads that player's own data (a
  building's request progress, a patrol target, a Spider Mine position) for a player past 7,
  the game is `NonStock` ("AI of a unit of a player past 7").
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
   wait 0, the player; the area is copied and the center is its midpoint, `left + (right -
   left) / 2` with signed division truncating toward 0, or all zero without an area; then
   **flags &= 7** and no town. Bits 1 and 2 survive from the slot's last script: a slot freed
   while killable makes the next script killable, and one freed while killed makes the next one
   be freed at its first step without running.

The files are the game's, decoded at generation time (`crates/broodling-rules/src/aiscript/`,
`generated/aiscript.rs`): every instruction reachable from a directory entry, a `panic`
position or a jump-type operand becomes a typed instruction beside its byte offset. A script's
position is synced state, so it stays that byte offset; the interpreter finds the instruction
at it and derives the next position from the following instruction's offset or a jump's
target. The generator fails unless every decoded instruction re-encodes to the file's bytes and
reachable code neither runs off its file nor overlaps other code (`computer-ai-scripts.md`
5.2). The game bounds-checks positions against the size it loads a file into, `(len + 0x6000)
& ~3`; no stock script reads past its file.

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
(i16). So script k is the k-th computer, its center exactly the start location, and the active
list runs from the highest slot down. In a human-only melee game this does nothing.

A Use Map Settings game starts no script: a computer runs only what its map's Run AI Script
triggers start. Flag 0x20 is set on all eight players whatever their type, and turns many AI
paths to their campaign form, which the sections give beside the melee one.

**Alliances.** `reset_trigger_alliance_matrix`, in the start before the map:
when `alliances_allowed` (the template allows allies and is not a tournament; its
matchmaker tests read the viewer's session, which a replay has none of), every pair of distinct
computers (type 1), players 0 to 11 against players 0 to 7, is allied for victory (2) both ways,
whatever their forces, in melee as in Use Map Settings. The force and Top vs Bottom passes come
after and may overwrite it. With allies off the computers stay enemies (`aiaudit-192`, stock;
corpus audit 4342, ShieldBattery); allied in `ai-5105`, `aiaudit-2317` and `2324`.

## 4. The frame step

### 4.1 `step_ai_frame`

In the object step after the receding creep and before the vision refresh and the units
(`kernel.md` 3.1 step 2), every frame:

1. `step_ai_scripts`, in every game (`computer-ai-scripts.md` 5.1).
2. With AI state, and in this order: the region step (4.2), `step_resource_area_statistics`
   (4.3), the target-ignore reset (4.4) and the spending turn (4.5). In a game
   without a computer they write nothing observable but their own counters. The game runs them
   in every game; the engine keeps the AI state only for a game that starts with a computer or
   with a neutral slot (type 7) among players 0 to 7, which Neutral (0xA2) turns into a
   computer mid-game (`death.md` 1.2), its regions then stepped from counters the game has been
   advancing since the start.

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
`order_open_door`, whatever the door's owner; the scenario `door-ai-reset`) and
`..._for_building`, which the death of a building requests (`death.rs`; witnessed
by `aiaudit-4457`'s counters). Only the AI sets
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
 does nothing before 360 elapsed seconds (`computer-ai-military.md` 6).

## 5. Scripts

In `computer-ai-scripts.md`, under the same numbers: 5.1 `step_ai_scripts`, 5.2
`step_ai_script`, 5.3 its leaks, 5.4 the opcodes.

## 6. Regions

Nothing in this section draws. `flag20(p)` is player `p`'s flag 0x20, clear in melee.

### 6.1 `change_ai_region_state(region, s)`

Every state write goes through it.

```
if region.id == 0: return
if region.state == 0:                                  // leaving state 0 reinitializes
    local and all strengths = 0; targets, slowest, detector = none
    d = flag20(p) ? default_min_strength : 0
    walkable(id) ? (needed_ground, needed_air) = (d, 0) : (0, d)
    enemy strengths = 0
    if s != 7: target_region = 0
old = flags; flags = old & ~0x20; state = s
defense priority add =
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
S = region at (x, y); c = center of S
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
and unless it is in the choke list recurse into its ground neighbors in list order at depth + 1.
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
the two regions' centers (`calculate_path`); no route or an incomplete one is 2; a
route of `c` regions (at most 50) with `c < min`, or `hi = min(c - 2, max_index) < min`, is 4;
otherwise the route region at indices `min..=hi` with the highest non-zero **priority**, the
later of equals, is the result (0), or none (3).

`temporarily_remove_choke_region(x)`: for each region in `x`'s list in order, `x`
is deleted from that region's list (later ids shift left) and both its neighbor counts drop by
one, the walkable count even when `x` sat past it. The restore undoes them newest first, so the
graph is unchanged afterwards; only the searches of the one call see the edits. The engine leaves
the map's shared graph untouched and reads the edited lists through an overlay (`ai/chokes.rs`,
sized once at start so a query allocates nothing).

Region adjacency is symmetric, so the deletion always finds `x`. Orthogonal steps are mutual. A
diagonal is added whenever either region is unwalkable. Between two walkable regions it needs the
same four 2x2 minitile blocks around the shared corner from either side. Each region in `x`'s list
therefore names `x` once, so the removal always has an entry to delete. When `S` is walkable every route region is
walkable and sits in its neighbors' walkable prefix, so the walkable count's decrement is exact.

**Region priority** (PathingRegion +0x20 / +0x28), written at the end of `build_pathing_state`
(the store) over the finished regions: the number `d` of distinct
groups among a region's **unwalkable** neighbors (its list after the walkable ones, region 0
included) with at least 4 tiles; priority `0` if `d < 2`, else `min(d, 5)`. Witnessed against
the init dumps of 183 captures on 38 maps, 82,240 regions, no mismatch
(`terrain/regions/build.rs`). Nothing else writes it; only this query reads it.

### 6.5 `initialize_ai_town_choke_regions(p, x, y)`

The same enemy walk from the town's position itself (not its region's center, so it may pick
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
states 1, 2:   follow the attack target (computer-ai-attacks.md 5)
states 8, 9:   gather, launch or retarget (computer-ai-attacks.md 4)
```

The state-6 floor goes to the air need for a walkable region as read (twice in the disassembly);
a melee town region spends 45 sweeps in state 6 and then falls to 5 with flags 0x41.

**Update strength**: the region's military list, skipping units in a bunker, sums
air and ground strength into `all`, and into `local` those standing in the region (u16
wrapping). Under flag 0x20 the game also walks the border query 0x100 pixels around the
region's center (`accumulate_ai_region_friendly_strength`): every unit of the player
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
wins. A Dropship, Overlord, 0x39 or Shuttle adds 100 a slot its passengers take
(`transport_used_space`, units.dat space required; `c4711` to its end). The region's military is
then ordered at the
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

**States 3 and 7** (`ai/reinforce.rs`). State 3 (`step_ai_region_request_reinforcements`):
strength and target; without a target and flag 0x40, decay; unless a neighbor is
already in state 7 for it, one neighbor (ground ones if walkable, else the available ones) goes
to state 7 for this region: of those without a target, in state 0, 4 or 5 (not 0 under flag
0x20) and with a safe route from the newest town's region (`ai_path_between_regions_is_safe`:
no interior route region in state 3, with a target or unsafe), the runner-up by
tile count, or the best when there is none (the best is never demoted to runner-up). Its own
state does not change. State 7 (`step_ai_region_send_reinforcements`): an unsafe
region (flag 0x20) first tries the abandon rule above; its defense priority add becomes 50 when
neither it nor the target has a target; with a non-critter target, state 6; otherwise it waits up
to 10 steps unless its local strengths already cover the target's needs; then the target goes to
state 6 and takes the region's detector if it has none, its military (but units in a bunker
without flag 0x20; `computer-ai-military.md` 1.3), and every guard-AI unit of the player standing
in the target within 0x100 of its center (`reassign_guard_ai_unit_to_region`,
`computer-ai-guards.md` 6); the region returns to 5 and the target's timer is 5.

### 6.7 Removal of a unit from every region

`ai_remove_unit_military`, the first step of `ai_remove_unit`
(`computer-ai-towns.md` 3.10), for every unit: for each computer player, every region 1 and up
forgets the unit as its air or ground target, slowest military or detector; then if the unit is
an enemy of that player, its region subtracts the type's base air and ground strength from the
needs, saturating at 0. Then a military record goes (`computer-ai-military.md` 1.3: a unit
killed outside its region may put the region in state 3).

### 6.8 Script tests on the map

- `groundmap_jump`: `any_enemy_building_can_path_to_position` at the script's
  center: an active landed building of an enemy, not removed or dying, that flies (pathing flag
  1 clear) or stands in the center's ground group. No path search.
- `race_jump`: `find_nearest_enemy_building_to_region`: of the active landed
  buildings of enemies, the nearest (`approximate_distance`, the first of equals) to the center
  of the town position's region; its owner's race (0 Zerg jumps to the second operand, 1 Terran
  the first, 2 Protoss the third, another falls through), Terran when there is none.

### 6.9 `propagate_ai_town_region_coverage(p, single_pass)`

Only caller `capt_expand` (`single_pass` 0). Nothing for `p` ≥ 8. Two passes, the first over
every region, the second only over regions of at most 10 tiles (PathingRegion +0x4); each with
the marks cleared:

1. Each region 1..n−1 the pass visits, in index order: flag 0x01 cleared (0x40 too under
   `flag20(p)`); in state 4 to 9, each of its **available** neighbors (the list less the
   ignored count, for every region, no walkable special case) marked.
2. Then each region 1..n−1, whatever its size: marked and in state 0, `change_ai_region_state(4)`
   and flag 0x01 set (0x40 too under `flag20(p)`).

So the second pass activates the neighbors of small regions, including those the first just
activated. Pass 1 clears flag 0x01 of **every** region, whatever its state, and only regions
newly moved from 0 to 4 get it back: a town region in state 5 or 6 keeps it off until
`mark_ai_region_for_town_unit` (6.3) sets it again. The engine's marks are the activation
flood's scratch.

### 6.10 A point's region

The AI looks up the region (`get_region`) of points no unit stands on: the Order
trigger's destination (a guard's new home, and `ai_prepare_moving_to`, which runs before the move
target is clamped), a script's center (`value_area`, `move_dt`, `groundmap_jump`), a town's
position (`start_town`'s center, `start_areatown`'s middle of its area), and what is later
derived from them. Such a point may be off the map.

- Off the map but within 0 to 8191 in both axes, the point is in region 0, the unwalkable bottom
  row (group 0x4000): `build_pathing_state` fills a 256 by 256 tile table with 0
  and writes only the map's cells. An Order there is not refused for a transport and its move
  target is clamped as any; the guards take the point itself as home and AI Guard keeps sending
  them to the edge. `value_area` there raises region 0's needs to 200 and sets no state (6.1
  writes none for region 0). A guard with that home asks for its unit with its prerequisites in
  region 0. `scn-ai-offmap`: the point (3000, 500) on a 64 by 64 map.
- Any other point is `NonStock` ("an off-map point past the region table") and is taken as
  region 0.

The engine's lookup is total (`table_region`). `groundmap_jump` and `move_dt` look the point up
only for a unit that needs it (a ground-pathing building, a Dark Templar), as the game does.

## 7. RNG

Every draw the AI makes or causes:

| Draw | Where | When |
|---|---|---|
| `random_jump`, source 0x34 | `computer-ai-scripts.md` 5.4 | once per execution, taken or not |
| the patrol choice, source 0x37, `% size` | `choose_ai_patrol_target_position` (`computer-ai-towns.md` 3.7) | an Overlord's leg in 0x9F state 2, or its 0x9C turn as a building AI, when a neighbor in state 4 or 5 exists |
| Guard, source 0x1D | `order_guard` | each computer unit passing through Guard: a finished or hatched worker, or one whose queue a reset order emptied |
| `order_larva`, source 0x14 | 0x9C for a larva | each time a larva's 0x9C timer lets it act |
| the military order, source 0x38, three draws, `& 8`, `& 0x7F`, `& 0x7F` | `ai_issue_military_order` (`computer-ai-military.md` 2) | a complete unit with military AI, free to take an order and not loaded, sent to a point its region reaches: joining a region, or its 0x9C turn outside its region |
| the Queen's Parasite choice, source 0x2A, low byte `== 1` | `ai_spell_cast` (`computer-ai-spells.md` 2.3) | a campaign AI's Queen at each spell cast, reacting or not, once its player's spell mark allows |
| the engine's own | every order the AI gives | movement, iscript and orders draw as for a human |

Three more draw: a Vulture's Spider Mine position, three (`computer-ai-abilities.md` 1); a
campaign AI's choice among attack candidates, one (`computer-ai-attacks.md` 2.2); and each unit
a `send_suicide` with a non-zero operand sends, one (`computer-ai-military.md` 6.2). Nothing
else draws: start-up, the region step and its recount, chokes, towns, spending, the heap, the
planner, worker AI, placement, the defense training and the other spell casts make no draw.
`set_randomseed` writes the seed the game started from, not the synced LCG state, so it reseeds
nothing.

## 8. Not built

What is not built, and what is built and witnessed, is in `computer-ai-status.md`.

## 9. Corrections to the first reading

A survey of the binary made before the AI was built got these wrong; each is a plausible
misreading, so the correct form is kept here:

- The military pool is **one pool of 1000 shared by every player**, not one per player (2.1).
- The spending turn comes every **8** frames, every **38** once **4500 elapsed seconds** have
  passed: the countdown reloads 7 or 37 and is read before its decrement, and the threshold is
  game +0xE608, seconds, not frames (4.5).
- Overlords get **building AI** from their town, not military AI; no Overlord goes through
  `ai_issue_military_order`.
- The economy **does draw**: an Overlord's patrol leg through `choose_ai_patrol_target_position`
  (one draw a leg, not four, when a neighbor is in state 4 or 5), `random_jump`, the Guard draw of
  every computer worker and the larvae's wander (7). A Zerg computer draws from its first patrol
  leg.
- `rebuild_ai_pathing_state` **computes no chokes**: it cuts the region arrays to the map and
  rebuilds the resource areas. Chokes are found per town at `start_town` and for placement (6.2,
  6.5; `computer-ai-placement.md` 4.2).
- `set_randomseed` does not reseed the synced generator (7).
- An idle military unit does not act every 3 frames: its 0x9C timer of 3 sits behind the 9-frame
  gate, so it acts every 9 frames while it stays in 0x9C; standing in its region it stops without
  a draw, outside it takes the military order to its region's center, with three draws when that
  region is reachable (`computer-ai-military.md` 2, 4.1, 4.3).

## 10. Open questions

- What the error path and `fatal_error` do after their message is in obfuscated code, unread.
- Which game templates carry a restriction byte other than 1 or 3 and so skip the melee scripts
  in a game that does not use map settings.
- `ai_target_expansion` past its first test and `find_enemy_expansion_attack_regions`, which only
  the unbuilt `target_expansion` arms.
- The reachability cache's sources are never reset by a game's start; taken as 0, as in a fresh
  process.
