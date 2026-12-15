# Map initialization

What `init_game_map` builds from the map for a melee game: terrain, the map's
neutral units and sprites, start locations, and the per-player tables set around it. The order
of work here fixes the RNG draws of frame 0. `game-start.md` gives the surrounding sequence;
this spec gives what each step does, and `map-settings.md` what a Use Map Settings game does
differently.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*. Addresses are for that executable; function names are the Binary Ninja database's.
**Witnessed** by the frame-0 comparison (`unit-creation.md`, Status) on every capture enrolled
for it, first on Pole Star twice and Anthem: the melee filters of 3.5 and 3.6, the THG2 sprites
and doodad units, the disabled state, the map unit properties actually present (hit points,
resources and the mineral animation, hallucination), the post-`UNIT` visibility pass, the start
locations, and every tile after creep. Use Map Settings scenarios place units with the other
properties (`scn-hallucinated-hangar`, 3.8; `docs/scenarios.md` 4). Not exercised, as far as the
scenario list shows: lift properties, removal of an unplaceable map unit, and start locations
from several `UNIT` sections.
The resource areas of 3.11 are witnessed on four maps (see there). Unit ids, player types and
flags are in hex as the game uses
them. `G` is the game struct. Player records are 0x24
bytes: +8 type, +9 race, +0xA force.

## 1. Contract

Inputs: the resolved players (from a replay header, or from lobby resolution, `lobby.md`), the
game template, and the map's scenario data (`CHK`). Output: the state `create_starting_units`
and then the two early object steps start from.

- Terrain: tile ids, megatile ids, the per-tile flag word, and the pathing regions.
- Neutral map units: mineral fields, geysers and critters owned by player 11. In melee no other
  map unit is ever created.
- Lone sprites from the map's doodad list.
- Start locations, one per player slot 0 to 7.
- Per-player resources, alliances, vision, unit, tech and upgrade tables, and the trigger
  runtime, including the melee victory triggers.

Map initialization makes RNG draws only by creating units and running iscript (section 3.8).
Terrain, pathing and table set-up draw nothing.

## 2. State

### 2.1 Dimensions and tileset

Read in pass 1 (section 3.1), before `init_game_map`:

- **`DIM`** (`read_chk_dim_section`): the payload must be exactly 4 bytes. Width
  and height in tiles are u16, each at most 0x100, with no minimum. They are stored at `G+0xE4`
  and `G+0xE6`.
- **`ERA`**: the payload must be exactly 2 bytes. The tileset is `u16 & 7`,
  stored at `G+0xEC`. A tileset above 4 needs the Brood War flag `G+0x10350`.

### 2.2 Tile arrays

All three are indexed `y * width + x`. They are allocated at a fixed 256 by 256 capacity by
`init_terrain`.

| Array | Global | Element | Meaning |
|---|---|---|---|
| Tile ids | `tileset_indexed_map_tiles` | u16 | `MTXM` id after substitution (2.3); creep rewrites it in play (`creep.md` 2.1) |
| Megatiles | `vx4_map_tiles` | u16 | `cv5[group].megatile[subtile]`, bit 15 = creep. Display only after load: rewritten only for locally visible tiles (`creep.md` 2.5) |
| Tile flags | `map_tile_flags` | u32 | section 2.4 |

### 2.3 From tile id to megatile

`read_chk_mtxm_section` copies the section's raw bytes into the tile-id array,
then `convert_tileset_tiles_to_megatiles_and_flags` runs for every tile
`i < width * height`.

1. **Decode.** `group = (id >> 4) & 0x7FF`, `subtile = id & 0xF`, and bit 15 is a creep flag.
2. **Bad group.** If `group >= cv5 entry count` (cv5 length / 0x34), the id becomes 0x20
   (group 2, subtile 0). The new id is written back to the tile array, so its creep bit is
   lost.
3. **Megatile.** `megatile[i] = cv5[group].megatile[subtile]`, the u16 at cv5 entry
   `+0x14 + 2 * subtile`.
4. **Flags.** The high 16 bits of the flag word are cleared, then
   `flags[i] |= ((cv5[group].flags & 0xD8FA) << 16) | default_flags[megatile & 0x7FFF]`. The
   low 16 bits are kept.
5. **Creep.** If bit 15 of the id is set: `megatile[i] |= 0x8000` and `flags[i] |= 0x00400000`.

Then, in `read_chk_mtxm_section`, the bottom rows are fixed up. Each rectangle has bits
0x20410000 cleared and 0x00800000 (unbuildable) set, with no clipping:

- `(0, h-2)`, 5 by 2 tiles;
- `(w-5, h-2)`, 5 by 2 tiles;
- `(0, h-1)`, w by 1 tiles.

This uses `clear_map_tile_flags_rect` and `set_map_tile_flags_rect`.
The pathing state is then built (section 3.4).

**Megatile default flags** are built once per tileset by an unnamed function into a u32 per megatile
(`tile_default_flags`). For each of the megatile's 16 vf4 minitile words, only the
low byte is tested. Let W, M, H and V be the number of minitiles with bit 0x1 (walkable), 0x2
(mid), 0x4 (high) and 0x8 (blocks view) set:

| Bit | Set when |
|---|---|
| 0x00010000 walkable | W > 12 |
| 0x00040000 unwalkable | the walkable bit is not set |
| 0x20000000 partially walkable | 0 < W < 16 |
| 0x04000000 high | H >= 12 |
| 0x02000000 middle | not high, and M + H >= 12 |
| 0x01000000 | V != 0 |

**Doodad tile groups** get no special case. There is no group-index threshold in the
conversion. A doodad's tiles act through their cv5 flags and megatiles like any other group.

### 2.4 The tile flag word

| Bits | Meaning | Initial value |
|---|---|---|
| 0x000000FF | player p (bit p) does **not** see the tile | all set |
| 0x0000FF00 | player p (bit 8+p) has **not** explored the tile | all set |
| 0x00010000 | walkable | default flags |
| 0x00020000 | cv5 0x0002 | cv5 |
| 0x00040000 | unwalkable | default flags |
| 0x00080000 | cv5 0x0008 | cv5 |
| 0x00100000 | cv5 0x0010 (cover, by OpenBW's name) | cv5 |
| 0x00200000 | cv5 0x0020 | cv5 |
| 0x00400000 | has creep | cv5 0x0040, or tile id bit 15 |
| 0x00800000 | unbuildable | cv5 0x0080, plus the bottom rows |
| 0x01000000 | some minitile blocks view | default flags |
| 0x02000000 | middle ground | default flags |
| 0x04000000 | high ground | default flags |
| 0x08000000 | occupied | cv5 0x0800 |
| 0x10000000 | creep receding: the tile has a disappearing-creep entry (`creep.md` 2.2) | cv5 0x1000 |
| 0x20000000 | partially walkable | default flags |
| 0x40000000 | displayed creep: creep as the local client draws it ("temporary creep" by OpenBW's name). **Not synced** afterwards: rewritten by local vision (`vision.md` 1.1, `creep.md` 2.5) | cv5 0x4000 |
| 0x80000000 | cv5 0x8000 | cv5 |

**Fog.** `initialize_fog_of_war_renderer`, called from `init_terrain`, zeroes the
array and ORs 0xFFFF into every entry. `MTXM` keeps the low half and melee loads no `MASK`
section, so **every tile starts unseen and unexplored by every player**. The first vision
refresh is the first early object step (`game-start.md` section 4). The fog bits and what that
refresh does are specified in `vision.md` 1.1, 1.2 and 1.10.

### 2.5 Tileset data the simulation reads

Bake only these.

- **cv5** (0x34-byte entries, `tileset_cv5`):
  - `+0x02` u16 flags. Only `& 0xD8FA` reaches state at load. The creep tile-change callback
    recomputes bits 0x00450000 from cv5 flags `& 0xFFFA` and the default flags. Of
    those bits only cv5 0x0040 comes from cv5, so `flags & 0xD8FA` is enough *(inferred from
    the masks)*.
  - `+0x14` u16[16] megatile ids.
  - The entry count.
  - Nothing reads `+0x00` or the edge fields at `+0x04..+0x13`, except render, minimap and
    foliage code.
- **vf4** (u16[16] per megatile, `minitile_data`): only low-byte bits 0x1, 0x2, 0x4
  and 0x8 of each minitile.
  - All four feed the default flags above.
  - 0x1 is read per minitile by `is_walkable_position` when the tile has no creep
    and is partially walkable, and by the pathing grid build.
  - 0x2 and 0x4 are read per minitile by `get_terrain_elevation_at_position`. It
    returns 2 if 0x4, else 1 if 0x2, else 0, and reads the tile's creep-original id if one is
    stored. It feeds miss chance and sight.
  - So 4 bits per minitile is the whole vf4 contract.
- vx4, vr4, the palette and the graphics are not read by simulation.

### 2.6 Creep

- `initialize_creep_system` (from `init_terrain`) allocates the creep-original-tile
  array (u16 per tile, 0 meaning none) and the creep border array (u8 per tile), both zeroed.
- Initial creep is only the 0x00400000 bit from section 2.3.
- In play, creep rewrites the tile id and stores the id it replaced in the creep-original array.
  That original is always the load-time id from 2.3 (`creep.md` 2.1). Restoring it recomputes the
  flags without tile-id bit 15, so creep that came only from bit 15 is lost.
- Creep spread by units is the creep spec's concern. Its draws at map time are listed in 3.9.

### 2.7 Start locations

- **Table.** `G+0xE630`: eight `(u16 x, u16 y)` pixel positions, indexed by player slot.
- **Fill.** The `UNIT` handler fills it from entries of unit 0xD6 (section 3.6). Slot i's start
  location is the 0xD6 entry whose owner byte is i. Nothing permutes it afterwards.
- **Player i builds at entry i.** The lobby moves whole player records between slots instead,
  so for a replay the header's player index is the player slot and also the start-location
  index (`lobby.md` 4.4).
- **Unused slots.** A slot with no 0xD6 entry holds (0, 0). Nothing reads it, because starting
  units are created only for player types 1 and 2.

### 2.8 Per-player state set around map initialization

These run in `init_game` before `init_game_map`, only when no saved game is loaded.

**Player types.** In a game without map settings, `init_game_network` calls
`normalize_standard_map_lobby_slots`, which turns every slot of type 3, 4, 5 or 7
into 6 (open). `finalize_new_game_players` then turns types 6
and 8 into **0** and 5 into 1, for all 12 slots. So in melee
**player 11 is type 0**, never 7: its units get the human idle order, not 0xA2
(`unit-creation.md` 4.3), as the melee captures show. A Use Map Settings game keeps the map's
type 7.

**Resources.** `initialize_player_starting_resources` reads the game template.
- If `resource_type` is 1 (fixed), then for all 12 players: minerals `G+0x00` and cumulative
  minerals `G+0x90` (u32[12] each) are set to the template's `mineral_value`. Gas `G+0x30` and
  cumulative gas `G+0x60` are set to 0.
- Any other `resource_type` zeroes all four.
- The template's gas value is never read.
- The value itself is data from `Templates\templates.lst`, and a replay carries the whole
  template in its header (from 0x81; `game-start.md` 3.1 step 5). `resource_type` (header 0x8A)
  is 1 and `mineral_value` (header 0x98) is 50 in the first five captured replays (melee, one on
  one and Top vs Bottom), as in every well-formed melee template of the corpus (`game-start.md`
  2.1).

**Alliances and vision.** `reset_trigger_alliance_matrix`:
- Alliances are `G+0xE544`, u8[12][12]; vision is `G+0xFC`, u32[12].
- The matrix is zeroed, then:
  1. `[i][i] = 1` for i < 8.
  2. Row 11 and column 11 are all 1.
  3. If alliances are allowed (`alliances_allowed`), every ordered pair of type-1
     players is set to 2.
  4. Players of type 3 or 7 get their whole row and column set to 1.
- Vision starts as `vision[i] = 1 << i`.
- **Top vs Bottom** (`is_top_vs_bottom_game`: the template's game type is 0x0F, the
  only simulation reader of that test) adds one pass: for every
  pair `i`, `j` in 0..=10 (signed `< 0xB` loops) whose player record type bytes (+8) are both
  non-zero, `alliance[i][j] = force[i] == force[j] ? 2 : 0` (force is the record's byte +0xA, the
  replay header's team field), and on a match `vision[i] |= 1 << j`. The diagonal of an active
  player therefore becomes 2, enemies become 0 even if step 3 set them, and row and column 11
  keep 1. The game's sub type and `allies_enabled` are not read here. No draws. Witnessed: the
  2v2 Fighting Spirit capture (forces 1, 0, 0, 1) matches at `init` and after both early steps,
  the alliance matrix and shared vision included.
- A human melee game therefore starts with every pair of players unallied and vision self-only.

**Availability, tech and upgrades.** `initialize_map_dat_overrides`, inside
`init_game_map` before the sections:

| Table | Location | Size | Initial value |
|---|---|---|---|
| Unit available | `G+0x18C` | [12][228] | 1 |
| Tech available | `G+0xDD34` | [12][24] | 1 |
| Tech available, BW | `G+0xFF60` | [12][20] | 1 |
| Tech researched | `G+0xDE54` | [12][24] | 0 |
| Tech researched, BW | `G+0x10050` | [12][20] | 0 |
| Upgrade max level | `G+0xDF98` | [12][46] | upgrades.dat max repeats |
| Upgrade max level, BW | `G+0x10188` | [12][15] | upgrades.dat max repeats |
| Upgrade level | `G+0xE1C0` | [12][46] | 0 |
| Upgrade level, BW | `G+0x1023C` | [12][15] | 0 |

- It also zeroes `G+0x10140` (0x48 bytes) and `G+0x102F0` (0x60 bytes): the researching bits
  (6 bytes per player, bit per tech) and the upgrading bits (8 bytes per player, bit per
  upgrade), `production.md` 1.1.
- The BW tech-researched and upgrade-level tables are written during play only when the Brood
  War byte `G+0x10350` is set (`production.md` 1.1).
- Melee loads none of the map's `UNIS`, `UPGS`, `TECS`, `PUNI`, `UPGR`, `PTEC` or their `x`
  variants, so these defaults stand.

**Derived acquisition range.** `init_units`, inside `init_game_map` after the
tables above, reloads `orders.dat` and `units.dat` and then runs `compute_unit_max_weapon_range`
(the name misleads). For each type `i` in 0..0xE3, in increasing order, with `s` =
units.dat subunit 1 of `i` if it is not 0xE4, else `i`:

`acq[i] = max(acq[s], max_range[gw(s)] >> 5, max_range[aw(s)] >> 5)`, stored as a byte, where a
weapon counts only if its id is below 0x82 and the shift is unsigned.

- Every stock turret id is its parent's + 1, so a parent reads its turret's raw value and its own
  raw value is discarded (Goliath 5 → 6, from its turret's 0, 192 and 160 pixels).
- Marine 0 → 4, Siege Tank 8, sieged tank 12; SCV 1, and Probe and Drone 0 → 1 (32-pixel
  weapons).
- The same loop writes the wireframe type (presentation only).
- `combat-orders.md` 1.1 reads the result.

**Trigger runtime.** `initialize_trigger_runtime` zeroes:
- the countdown `G+0xE604`, the elapsed time `G+0xE608`, and the per-player victory state
  `G+0xE610` (u8[8]);
- the wait flags and timers.

It also sets:
- `G+0xE618` to 1, and each active player's trigger-active flag;
- the elapsed-time and leaderboard tick timers to 15;
- the trigger execution timer to 1.

**Not found:** where supply used, provided and maximum, unit counts and score are reset. They are
not reset in `init_game`, `init_game_map` or `init_units`. That the game struct is
zeroed earlier and supply accrues from the starting units is *(inferred)*. The counter functions
only add (`production.md` 1.1: every caller of `player_unit_counters_apply_a` and `_b` is a
creation, completion, transform, death or owner change), so they need a zero start. Both are set by
`count_team_race_slots`: it zeroes `G+0x2CF4..G+0x3234` (scores
and supply) and the 0xAB00 bytes of unit counts from `G+0x3234`, then, outside a live shared control
game, sets every race's supply maximum (`G+0x30B4` Zerg, `G+0x3144` Terran, `G+0x31D4` Protoss) to
400 for all twelve players (`game-start.md` 3.1 step 5 has the live shared control values).

## 3. Ordering and RNG

### 3.1 Two passes over the map

- **Parsing.** `parse_chk_sections` first lists every section in file order, with
  no de-duplication. Section sizes are signed.
- **Handlers.** For each handler of a table, in table order, it calls the handler **once per
  section with that tag, in file order**.
- **Failure.** A handler that returns 0 fails the load. A required tag that is absent also
  fails the load.

Each map version has its own tables: `VER` selects entry `i` of a table (0x50 bytes per entry), via
`get_chk_version_index`. Versions 0xCD and 0xCE also need the Brood War flag.

**Pass 1** runs from `init_map_from_path`, before `init_game`, for replays as well
(on the copy stored in the replay). For version 0xCE its table is:
- VER, DIM, ERA, OWNR, SIDE, STR, STRx, SPRP, FORC, VCOD, TRIG, CRGB;
- STR, STRx and CRGB are optional.

What each section does in melee:
- **Used:** DIM, ERA and VER (above).
- **Overwritten by the player set-up:** OWNR, SIDE and FORC. They feed the lobby slots, and a
  replay overwrites them with its header's players (`copy_replay_players`).
- **TRIG** only sets an EUD flag (`read_chk_trig_section`). The map's triggers are
  never run in melee.
- **No simulation effect:** SPRP, VCOD, CRGB and STR.

**Pass 2** runs in `init_game_map` via `load_current_map_scenario`. A replay
uses `load_replay_scenario_chk` on its stored copy. Melee uses the entry's melee
table; Use Map Settings uses a longer one.

| Map version | Melee pass 2, in order |
|---|---|
| 0x3B, 0x3F | STR, MTXM, THG2, UNIT |
| 0xCD | STR, MTXM, THG2, UNIT, COLR |
| 0x40 | STR, STRx, MTXM, THG2, UNIT |
| 0xCE | STR, STRx, MTXM, THG2, UNIT, COLR |

- STR and STRx are optional in version 0xCE.
- COLR must be exactly 8 bytes and sets colors only.
- Melee never reads MASK, the unit, tech and upgrade settings (`UNIS`, `UPGS`, `TECS`, `PUNI`,
  `UPGR`, `PTEC` and the x variants), UPRP, MRGN or TRIG.

### 3.2 `init_game_map`

1. Screen messages and the AI state are initialized, then **terrain** (`init_terrain`): tile arrays, flags with fog bits set, tileset data and creep arrays.
2. **Pools**: images, sprites, lone and fog sprites, flingies, bullets, orders. The lone sprite
   set-up (`init_lone_and_fow_sprite_free_lists`, after the image and sprite pools)
   creates the **cursor marker**: lone sprite record 0, sprite 0x13E at (0, 0) for player 0, the
   game's first sprite, then hidden (flag 0x20, visibility 0). It is the head of the lone sprite
   list, so the map's lone sprites follow it. Its creation makes no draw (the RNG matches on every
   frame-0 capture).
3. With no saved game: team race-slot counts, then the pylon power field mask, then the
   availability tables of 2.8, then units (`init_units`), then the sync hash state.
4. **Map sections** (pass 2), in the table order of 3.1. A failure aborts with "map failed to
   load".
5. `rebuild_map_tile_and_foliage_state`. It does the minimap snapshot, terrain
   atlases and foliage, and touches no simulation state.
6. **Starting units** (`initialize_starting_units_and_camera`, then `create_starting_units`;
   `unit-creation.md` 5.2).
7. `rebuild_ai_pathing_state`: `reset_ai_regions(true)`, then the resource areas
   (3.11), the last statement of `init_game_map`. No draws.

### 3.3 Strings

`STR` and `STRx` load the string table. Nothing simulated reads it.

### 3.4 Tiles (`MTXM`)

- **Size.** More than 0x20000 bytes fails the load. Otherwise the raw bytes are copied into the
  tile-id array, with no truncation to `width * height`.
- **A short section** leaves the rest of the array as it was: an earlier `MTXM`'s data where
  one reached that far. An odd size overwrites only the low byte of the last tile. When no
  section reaches `width * height` tiles, the engine cannot know the tiles past them, and it marks
  the run inexact at the start.
- **Then** section 2.3 runs, and the **pathing state is built**: `build_map_pathing_state`, then `build_pathing_state`. That is the minitile grid, the tile
  region seeds and the regions. It happens inside this handler, so before any doodad or unit
  exists.
- **Each `MTXM`** section repeats all of this.

### 3.5 Doodads (`THG2`)

`read_chk_thg2_section`.

- **Size.** The payload must be a multiple of 10 bytes, or the load fails and nothing is
  created.
- **Entry layout:** u16 id, u16 x, u16 y, u8 owner, an unread byte, u16 flags.
- **Order:** entries are handled in file order.

**Sprite entry** (`flags & 0x1000`): `create_lone_sprite(id, x, y, owner)`. No
check is made on the id. The position is tested before sprites.dat is read
(`initialize_sprite_from_dat`), so the all-0xFFFF padding entries many maps carry
fail quietly (witnessed: `mapspr-zero`); the engine marks an id past the table at a point on the
map.

- **Free list.** It takes the head of the lone-sprite free list. If the list is empty it
  silently does nothing.
- **Sprite.** It takes a sprite from the pool. The sprite fails if `x >= map width` or
  `y >= map height` in pixels (unsigned 16-bit), before anything is written.
- **Fields.** player = owner, flags 0, visibility 0xFF and elevation 4. A sprite that sprites.dat
  does not start visible gets flags 0x20 and visibility 0.
- **Image.** Its image is created, and its **Init iscript runs inline**, with any draws it makes.
- **Linking.** On success the lone sprite is linked after the head of the active list, so N of
  them end up in the order 1, N, N-1, ..., 2. On failure it is returned after the head of the
  free list.

**Unit entry** (bit 0x1000 clear):

- **Doors.** Ids 0xCD to 0xD0 get owner 11.
- **Melee filter.** The unit is created only if the game uses map settings, or the owner is 11.
  In melee, **only owner-11 entries** are created. Others are ignored with no effect.
- **Creation.** Through `create_chk_unit` (3.7).
- **Disabled.** If the unit exists and `flags & 0x8000`, `unit_apply_disabled_state`
  runs. It does nothing if the unit is already disabled or under lockdown, stasis
  or maelstrom. Otherwise:
  - unit flag 0x400 is set;
  - animation **0x0F** is forced on every image that runs a full iscript, which can draw. In the
    stock numbering 0x0F is AlmostBuilt, not Disable (0x18); the doors on Pole Star (`runA`) show
    animation 15 at `init`;
  - unit flag 0x200000 is set;
  - for 0xCB and 0xCD to 0xD1, the sprite elevation becomes 1;
  - for 0xCB and 0xD1 to 0xD5, the cloak bits become 3, detection 0x80000000 and the
    secondary order wait 0.

`THG2` never writes tile flags.

### 3.6 Units (`UNIT`)

`read_chk_unit_section`. The payload must be a multiple of 0x24 bytes, or the load
fails. The entry layout:

| Offset | Field |
|---|---|
| 0x00 | u32 instance id |
| 0x04 | u16 x |
| 0x06 | u16 y |
| 0x08 | u16 unit id |
| 0x0A | u16 link flags (never read) |
| 0x0C | u16 valid state flags |
| 0x0E | u16 valid elements |
| 0x10 | u8 owner |
| 0x11 | u8 hp % |
| 0x12 | u8 shield % |
| 0x13 | u8 energy % |
| 0x14 | u32 resources |
| 0x18 | u16 hangar |
| 0x1A | u16 state flags |
| 0x1C | u32 unused |
| 0x20 | u32 related instance id |

Entries are handled in file order.

1. **Start location** (unit 0xD6): if owner < 8, a temporary 8-slot table (zeroed) gets
   `[owner] = (x, y)`. Owners of 8 or more are dropped. The camera is also set here, which is UI
   only. **No unit is created.**
2. **Owner filter.** If owner < 8, its type is read from the player record. The entry proceeds
   only if owner >= 8 or the type is 1, 2, 3, 4 or 7.
3. **Melee filter.** If the template's starting units (a template byte) is not "map default"
   (0), which is every melee game, the entry proceeds only if **owner == 11 and** the unit is a
   mineral field (0xB0 to 0xB2), a geyser (0xBC) or a critter (0x59, 0x5A, 0x5D, 0x5E, 0x5F or
   0x60; bit mask 0xF3 over 0x59..=0x60).
   - Every player-owned preplaced unit is therefore skipped in melee, whatever the player's
     type, with no draws and no other effect.
   - So is every other neutral unit.
4. **Map settings filter.** With map settings, an entry for a slot whose race the user picks is
   skipped unless units.dat group flags mark the type neutral (bit 7). This does not apply in
   melee.
5. **Creation** through `create_chk_unit` (3.7).
6. **Properties.** If the unit exists: `apply_unit_properties` with the entry's
   bytes 0x0C to 0x1B.
7. **Pairing records.** If the related id is non-zero, a record (instance, related, unit) is
   **prepended** to a list:
   - a nydus list for nydus canals;
   - an add-on list for any landed Terran building.

**After all entries:**

1. **Start locations.** The temporary table, all 32 bytes, replaces `G+0xE630`. Each `UNIT`
   section therefore replaces the whole table: a later section with no 0xD6 entries zeroes it.
2. **Nydus pairs.** Walking the list from its head (last-created first), each record A searches
   the records after it for the first B whose **related id equals A's instance id**.
   - On a match the two canals are made each other's partner and both records are removed.
   - Otherwise only A is removed.
   - The link flags at entry +0x0A are never consulted.
3. **Add-on pairs.** The same walk over the add-on list. Of a matched pair, the add-on and the
   other are found by type. They are linked (`link_building_to_addon`) only if the add-on's
   parent type equals the other unit's type.
4. **Visibility.** Every unit on the active list, in list order, gets `update_unit_visibility`.
   This sets its sprite's visibility mask and may create fog sprites, which use the fog sprite
   pool. No draws *(inferred from its callees)*.
5. **Pylon power.** The pylon-refresh flag is set. The refresh itself happens in the object step.

### 3.7 One map unit: `create_chk_unit`

1. **Brood War-only skip.** If the unit's units.dat availability flags (the table) have 0x200 (Brood War only) and `G+0x10350` is 0, return nothing, with no
   draws. `G+0x10350` is the Brood War flag *(inferred)*, so this never fires in SC:R
   *(inferred)*.
2. **Create.** `create_unit(id, x, y, owner)`: all the draws of `unit-creation.md` section 2,
   steps 1 to 6. On failure an error message shows and nothing is returned.
3. **Creep.** If the type spreads creep on creation, or has units.dat flag 0x20000, its creep is
   set up now: `initialize_unit_creep_spread`. Each spread step that places a
   tile draws once with source 0x1A; the last step places nothing and draws nothing
   (`creep.md` 3.3). No melee map unit qualifies.
4. **Finish.** `finish_unit`, with draws as in unit-creation.md steps 7 to 9. If placement
   fails, an error message shows and the unit is **removed without a death animation**. Draws
   already made stay made, and nothing is returned.
5. **Guard AI.** On success, `add_guard_ai_to_unit` runs. It does nothing unless the owner is a
   computer (type 1).

### 3.8 Unit properties: `apply_unit_properties`

Applied after finishing, in this order. "Element n" is bit n of the valid-elements word.
Divisions are unsigned 32-bit, and products wrap at 32 bits.

1. **Hit points** (element 1): `hp = units.dat hp (1/256 units) * hp% / 100`, or 1 if that is
   0. It is clamped to the maximum, signed. It is stored through `unit_set_hp` whenever the
   element is valid, so for a completed unit the strengths are recomputed (`unit-timers.md` 3.6)
   and a building with a damage overlay updates its overlays, which can create images, even when
   hp is unchanged. Witnessed: a building the map places damaged starts with its flames
   (`mapdmg-zero`).
2. **Shields** (element 2): `points = max_shields * shield% / 100`, clamped to `max_shields`.
   Shields become `points << 8`.
3. **Energy** (element 3): `points = (max energy >> 8) * energy% / 100`, then truncated to u8,
   then clamped to the maximum. Energy becomes `points << 8`.
   - Without this element, the creation value stands (a quarter of maximum).
4. **Resources** (element 4), only for a resource container (units.dat flag 0x2000): the amount
   is the **low 16 bits** of the u32 field.
   - A mineral field then sets its animation: 0x14 if amount >= 750, 0x0F if >= 500, 0x0E if
     >= 250, else 0x0D. The animation runs, because the stored value starts at 0.
   - Without this element, the amount stays 0. The 1500/5000 defaults belong to a different
     creation path.
5. **Hangar** (element 5), if the type has a hangar unit: `min(hangar byte, capacity)` fighters
   are created at the parent's position. Each is a full `create_unit` with its draws, completed
   without placement and added to the hangar.
6. **State flags.** Each needs the valid bit (low word) and the state bit:
   - Cloaked (bit 0x1): if the unit's cloak tech passes `check_tech_use_requirements`, the unit
     is cloaked.
   - Burrowed (bit 0x2): if tech 0x0B passes, the following runs:
     - animation 0x0E is forced;
     - a spider mine is hidden;
     - the unit is cloaked and its "normal" flag is set;
     - order 0x75 is issued.
   - Lifted (bit 0x4): if order 0x48 passes `check_order_requirements`, the following runs:
     - the shadow is offset by 0x2A;
     - animation 0x0D is forced;
     - collision tracking is ended, movement is reset;
     - elevation is set to 12 and the unit is made air;
     - collision tracking is started again.
   - Hallucinated (bit 0x8): `mark_unit_and_children_hallucinated`:
     1. the all-units and completed counters are removed (`unit-timers.md` 3.10; adding them
        back is a no-op once the unit is a hallucination);
     2. buttons 0xF4, status 0x40000000;
     3. in a replay, or for the local player, `sprite_set_hallucination_draw_mode`:
        every image whose draw function `& 0xEF` is 0 gets 0x10 with parameter 0;
     4. a subunit type stops here;
     5. otherwise the death timer is shortened to 0x546 (`unit_get_default_death_timer`:
        set if 0 or longer), the secondary order becomes 0x95 if it differs, the
        subunit is marked, and hangar children are marked (reaver family) or cleared.
     6. The hangar was filled first (step 5), so the children exist. A Reaver's Scarabs inside
        are each marked the same way, from the head for the stored inside count: uncounted,
        buttons 0xF4, draw function 0x10, timer 1350, secondary order 0x95. A Carrier's
        Interceptors are not: `unit_clear_hangar_children` (`death.md` 1.6) kills
        those inside, orphaned, so a placed hallucinated Carrier starts with an empty hangar and
        its Interceptors in Die at `init`.

     Witnessed on Pole Star's five Kakarus (death timer 1350, secondary order 0x95), and on a
     hallucinated Carrier and Reaver with hangar counts (`scn-hallucinated-hangar`).
   - Invincible (bit 0x10).
7. **Broodling.** Unit 0x28 gets its death timer shortened to the default.

Animations here go through `unit_set_iscript_animation`, which steps iscript and
can draw.

### 3.9 Draws, in order, for a melee game

1. **`THG2`** in file order:
   - each lone sprite: its image's Init iscript;
   - each owner-11 unit: the creation draws (0x0E, Init, image step, 0x0F, construction Init,
     subunit), then the finish draws (finished image and Built, direction 0x24 if the rules say
     32, repulse 0x25 for air);
   - then the draws of the forced animation 0x0F if flagged disabled.
2. **`UNIT`** in file order, for each mineral field, geyser and critter owned by player 11:
   - the creation and finish draws;
   - then the animation draws from its properties: the mineral amount animation, hit-point
     overlays, and fighters if any.

   Mineral and geyser scripts make no draws in practice *(inferred)*.
3. **Starting units**, players 7 down to 0 (`unit-creation.md` 5.2). Their creep set-up draws
   too (source 0x1A once per tile grown, `creep.md` 3.3).

No section handler, terrain step or pairing step draws.

### 3.10 Melee victory

After `init_game_map`, `initialize_game_victory_triggers` runs.

- **AI.** With a restriction byte of 1 or 3 in a game that does not use map settings (melee), it
  starts each computer slot's race script, `ZMCx`, `TMCx` or `PMCx`, around its start location;
  in a human-only melee game it does nothing. Any other game starts no script and sets AI flag
  0x20 on all eight players (`computer-ai.md` 3.4).
- **Trigger file.** For victory condition melee (1) or one-on-one (7) it loads
  `triggers\Melee.trg` (`load_builtin_victory_trigger_file`). That first clears
  every player's trigger list, then copies each record to:
  - its player (0 to 7);
  - every active player (17);
  - or every active player of a force (18 to 21).

The file is data, not code: two 2400-byte trigger records with no header, read from the game's
storage (`triggers/melee.trg`). Both run for All Players (group 17), have no flags and no
Preserve Trigger action:

1. Current Player (group 13) **commands at most 0 of unit 231 ("Buildings")**: Defeat.
2. Current Player has **at most 0 Opponents** (condition 14): Victory.

Unit 231 is **Buildings**. An earlier draft called it "Factories" from an assumed id list; the
binary settles it: `trigger_unit_count` returns for 0xE7 the cache copied from
game +0x2E44, which `player_unit_counters_apply_b` increments for units.dat group flag 0x10
(buildings); Factories is 0xE8 (+0x2F94, group flag 0x20). So melee defeat is "no buildings,
incomplete ones included". The exact counts, the Opponents condition, resolution, elimination
and departure are in `death.md` 1.8 to 1.11. Free for all, top-vs-bottom and one-on-one use the
same file; the other files in that folder are for capture the flag, slaughter, greed and sudden
death.

**Each frame**, `step_triggers` runs with the RNG enabled.

- **When.** The execution timer is a u16. It is post-decremented, and the triggers run only when
  its old value was 0, after which it is reset to 30. From the initial 1, they first run on the
  second call, then every 31 calls. Witnessed on Pole Star (runA, runB): the timer reads 30
  after frame 95's step and 29 to 21 after frames 96 to 104, so the runs fall on frames 2, 33,
  64 and 95, and the dumps show no other change from the runs while both players have buildings.
- **Two per-frame countdowns**, not read from the binary but witnessed on the same captures,
  where they and the execution timer are the only state the trigger step changes (diff of every
  dumped range between each frame's `objects` and `frame_end` dumps, frames 96 to 104):
  - `trigger_elapsed_time_tick_timer` (u16): if 0, reload 15, else decrement; it starts at 15
    at `init`. On each reload the u32 at **game +0xE608**, the elapsed game seconds, increments
    (5 to 6 in frame 96's trigger step, so a game second is 16 frames). This is the field
    `commands.md` 4.5 tests against 0x258 (600 seconds).
  - `leaderboard_refresh_timer` (u16): the same cycle and start, with no other effect seen.
  - Both tick once per frame in a replay played at whatever speed it was captured, so the frame
    delay `step_triggers` is passed does not change their step; it feeds the trigger waits
    (`live-vs-replay.md` C4).
- **The run:**
  1. The per-player victory flags are cleared.
  2. Each active player's list runs (`execute_player_triggers`).
  3. The victory states are resolved (`update_trigger_victory_states`).
- **Command condition**: "at most" counts **all** units, incomplete included;
  other comparisons count completed units. Group 231 counts buildings (`death.md` 1.9).
- **Opponents condition** (`trigger_opponent_count`): the active players not in
  mutual allied victory with the current player or with one of its mutual allies (`death.md`
  1.9). The related group "non-allied victory players" is the active players p other than the
  current player where either direction of the alliance is not 2.
- **Victory and Defeat actions.** Victory sets state 3. Defeat sets state 2, unless the state is
  already 3 or 4. Only human and computer players are affected.
- **Resolution:**
  - If any active player has state >= 3, every active player still at 0 gets 2. If all are at
    >= 3, all get 5.
  - A new state is stored in `G+0xE610[p]`. State 2 eliminates the player
    (`eliminate_defeated_player`): type 1 becomes 0x0B, type 2 becomes 0x0A, and
    in melee every unit of the player is made neutral.
  - In multiplayer, a player whose state is not 0 or 4 has its trigger list cleared; a replay
    is not multiplayer, so it keeps them. What a run writes into each trigger, the result-check
    timer and the current player are in `death.md` 1.10.
- **Departing players** (`handle_game_player_departure`) get state 1 (reason
  0x40000006, "was dropped") or 2 (any other reason), lose their list, and are eliminated as
  above (`death.md` 1.11).
- **RNG.** Neither path draws.

### 3.11 Resource areas

`rebuild_resource_areas`, from `rebuild_ai_pathing_state` after the starting units.
It is computer-AI data (`gathering.md` 2.5), but it writes each resource's **resource area** byte
(unit +0x138), which the captures hold: every mineral field and geyser ends with a nonzero area.
No draws anywhere in its call tree, and nothing else writes +0x138 before the first object step.

**Witnessed** first on Pole Star (runA, runB and polestar-long), Anthem, Dragon's Lair and
Fighting Spirit 2v2: the byte of every resource container at init (Pole Star 142, Anthem 148,
Dragon's Lair 120, Fighting Spirit 122) and the whole table (count, centers, counts, amounts,
start and occupied flags, AI fields zero, the countdown 0) equal
`crates/broodling-core/src/resource_areas.rs`. Every capture's comparison holds the byte at
every dump, and the table at every dump of a game with a computer (`computer-ai.md` 4.3).
Single changes to the implementation show what the captures pin: the geyser pass running
first, ties in the seed choice going to the earlier candidate, the seed weights and the
region-center sum of the path distance each change bytes; the occupied flag
changes only the table. Not pinned by any capture: the representative (taking the seed instead
changes nothing on these maps, since the box center and the members come out the same), its tie
rule, and three-region path sums (treating them as direct changes nothing; routes of four or more
regions are pinned).

**Afterwards nothing rewrites the byte.** It is written by this function and
`build_resource_areas_from_unit_classes`, and both run only here (`rebuild_ai_pathing_state`'s
one caller is `init_game_map`). No other writer was found, though the byte shares its offset with
the worker view of the union, so field cross-references cannot list them exhaustively; the
captures stand in for that. The other users of the table, `find_unit_resource_area`'s second
caller `find_enemy_expansion_attack_regions` (AI only) and
`step_resource_area_statistics` (`gathering.md` 2.5), read the byte and never write
it; the statistics step rewrites only the table. A geyser becoming a gas building is
`transform_unit` on the same slot (`construction.md` 2.5), which keeps the resource fields. In
polestar-long's dumps, geysers have become a Refinery by frames 3800 and 7900 and an Assimilator
by 4600, each keeping its area; a mineral field dies at 3157; and no resource's byte changes
through frame 14500. A gas building dying back into a geyser runs the same
`transform_unit` (`death.md` 1.5 step 8), so the byte is inferred to survive it *(not captured)*.

**State.** `resource_areas`, 0x2EE8 bytes: 250 records of 0x30 bytes, then
`resource_area_count` (u32) and the statistics countdown (u32). All
three are zeroed first. Index 0 is unused; areas are 1-based, at most 249, and **an area's index
is exactly the byte written to +0x138**. A record: i16 center x, i16 center y (+0), u8 mineral
field count (+4), u8 gas count (+5), u8 is start location (+6), u8 flags, bit 0 occupied (+7), u32
mineral amount (+8), u32 gas amount (+0xC); +0x10 to +0x2F are AI fields left at 0. Positions are
sprite positions; the amount is the unit's u16 resource amount (+0x128).

**Tests.** With `C` a center, `u` a unit and "mineral" meaning unit 0xB0 to 0xB2:
- `approximate_distance`: `dx`, `dy` absolute, `M` the larger, `m` the smaller; `M`
  if `M >> 2 >= m`, else with `w = m + (m >> 1)`: `(w >> 2) + M + (w >> 7) - (M >> 6) - (M >> 4)`,
  signed 32-bit.
- **Region and group**: the region at a pixel from the pathing tile grid (`get_region`;
  split tiles by minitile, as `pathfinding.md`), its group the region's u16 at +2.
- **Elevation** (`get_terrain_elevation_at_position`): the tile's creep original id,
  or its tile id if that is 0; its megatile from cv5; the vf4 minitile under the point: 2 if bit
  0x4, else 1 if bit 0x2, else 0.
- **Path distance in tiles** (`get_path_distance_tiles`) from `p1` to `p2`: same
  region, `approx(p1, p2) / 32`; different groups, 9999; otherwise the region search of
  `pathfinding.md` 1.4 with no unit (fails: 9999; at most 2 regions: `approx(p1, p2) / 32`),
  else `approx(p1, center(ids[1])) + Σ approx(center(ids[k-1]), center(ids[k]))` for `k` in
  `2..=n-2`, `+ approx(center(ids[n-2]), p2)`, all `>> 5` (unsigned). Region centers are the
  24.8 values `>> 8`, as i16.
- **`matches(u, C, B)`**: resource container (units.dat 0x2000), area byte 0, the
  position inside the rectangle `B` (inclusive, signed), the same group and the same elevation as
  `C`, `approx(C, u) <= 0x280` for a mineral or `0x380` otherwise, and the path distance from `C`
  at most 20 for a mineral or 28 otherwise.

**Algorithm.**
1. **Start locations.** For slots 0 to 7 in order, every start location (2.7) that is not (0, 0)
   gets the next area, centered on it, flagged as a start location, and occupied if the slot's
   type is 1 or 2. (The binary maps an observer id `0x80..=0x83` to slot `id - 0x80 + 0xC`
   first, which slots 0 to 7 never are.) An unplayed slot with a start location still gets one,
   so on a 4-player map areas 1 to 4 are the bases.
2. **Classify** the active list in order (index `i` counts every unit; at most 0xD48). A unit with
   no sprite, order 0x00 or no resource container flag gets class 0 and its byte is not touched.
   Otherwise the byte becomes 0 and the class 1 (mineral) or 2 (anything else); then
   `find_unit_resource_area` takes the first start area `a` in order with
   `approx`, group, elevation and path distance as in `matches` (no rectangle); if found, the
   amount and count are added to `a`, the byte becomes `a` and the class 3 or 4.
3. **Geyser areas, then mineral areas**: `build_resource_areas_from_unit_classes`
   with class 2, then with class 1:
   1. Candidates: every unit of that class, in list order, with bounds `pos ± 0x3C0` (i16, wrapping)
      and a score (`score_resource_area_seed`): 1 plus, over the units the border
      query (`unit-finder.md` 4.1) returns for the bounds that pass the `matches` tests with the
      seed's position as `C` (the seed included), `min(amount / 500 + 1, 4)` each.
   2. As many times as there are candidates: take the highest score (strictly greater, so ties go
      to the earlier candidate) and set it to 0. With its seed `S` and bounds `B`, sum the
      positions of every unit with `matches(u, S, B)` (no class test). If none, go on. If 249
      areas exist, end this pass (the mineral pass after a full geyser pass then ends at its
      first match too). Otherwise create area `a`, and pick a representative
      (`find_resource_area_representative_unit`): among the units of class 1
      (unassigned **minerals**, in both passes), the one with the smallest path distance from
      the centroid `(Σx / n, Σy / n)` (u32 division), at most 20, the **later** one in list order
      on a tie; or `S` if there is none. Its path distance is an inline copy of
      `get_path_distance_tiles` from the centroid with the same result. The representative `R` is
      the area's center, with bounds `B' = R ± 0x3C0`. (The game also writes `R` and `B'` back
      into the spent candidate, whose score is already 0, so nothing reads them.)
   3. Every unit with `matches(u, R, B')` and class 1 or 2 becomes class 3 or 4, is added to the
      area's count and amount, gets byte `a`, and widens a bounding box started at `R`. Units of
      other classes are skipped. The area's center becomes the box's middle, `(min + max) / 2`
      per axis with signed division.

   So an area can be created with no unit assigned to it (only the centroid pass needs a match),
   and the geyser pass also takes unassigned minerals.

## 4. Observability

- **Tile flags.** The high half is read by walkability, placement, building, creep and vision.
  The low half is the per-player vision and explored state, rewritten by every vision refresh.
- **Megatile array.** Read by walkability and creep (the creep bit, and the megatile for
  minitile lookups).
- **Tile-id array.** Read by elevation, through creep originals, and by creep.
- **Pathing regions** are fixed from the end of `MTXM` until buildings change the collision
  data.
- **Start locations** are read by starting units and the computer AI. Unused entries are never
  read in a human melee game.
- **Lone sprites from `THG2`** occupy lone-sprite and sprite pool slots and step their iscript
  every frame. Only their pool use and draws are observable.
- **Fog sprites** made by the post-`UNIT` visibility pass occupy the fog sprite pool. That
  matters only when that pool is near full.
- **Visibility of the map's units** before the first vision refresh is whatever the
  post-`UNIT` pass set, against a map nobody sees yet.
- **Victory state** `G+0xE610` and player types 0x0A/0x0B are read by `next_active_player_id`
 . An eliminated player stops being active for triggers.
- **No simulation effect:** strings, COLR, CRGB, SPRP, the minimap, foliage and atlases.

## 5. Limits and failure

These fail the whole load:

- `DIM` not 4 bytes, or a dimension above 0x100;
- `ERA` not 2 bytes, or a Brood War tileset without the Brood War flag;
- `MTXM` above 0x20000 bytes;
- `THG2` not a multiple of 10 bytes, `UNIT` not a multiple of 0x24, or `COLR` not 8 bytes;
- a missing required section.

These fail one entry:

- **Map unit creation fails:** only an error message, and the 0x0E draw is spent. For example,
  the extents leave the map or the pool is full.
- **Placement fails:** the unit is removed with no death animation after all its draws.
- **Lone sprite pool empty:** that `THG2` sprite is silently dropped. A position outside the
  map drops it after taking and returning the slots.
- A sprite whose row is 256 or more is leaked, as in `unit-creation.md`.

Values out of range are not checked:

- Tile ids with an out-of-range group become 0x20.
- Map unit ids are not range-checked in the handlers. A `UNIT` id with no row in units.dat at a
  position off the map makes one draw and no unit; on the map the engine marks it, as it does
  such an id in a doodad. Melee only creates the listed neutral types.
- Resource amounts are truncated to 16 bits. Hit-point products wrap at 32 bits.

## 6. Differences from OpenBW (1.16.1)

1. **Creep bit.** A tile id with bit 15 set starts with creep (flag 0x00400000, megatile bit
   15). OpenBW's test is always false.
2. **Bad cv5 group.** The binary substitutes 0x20 and writes it back. OpenBW uses id 0 and
   writes nothing.
3. **`MTXM` size.** Above 0x20000 bytes fails the load, where OpenBW truncates. A short section
   keeps old contents, where OpenBW zero-fills.
4. **Bottom-row rectangles.** They are 5 by 2 at the corners, where OpenBW has 5 by 1. The final
   flags are the same.
5. **`THG2`:**
   - The binary does not skip sprite id 0xFFFF.
   - It applies the disabled state, where OpenBW errors.
   - It rejects a size that is not a multiple of 10.
   - It has the Brood War-only skip.
   - It silently removes a unit it cannot place, where OpenBW errors.
6. **`UNIT` filter in melee.**
   - OpenBW creates an entry if the owner is 11 **or** the type is a mineral, geyser or
     critter. The binary needs owner 11 **and** one of those types. An owner-11 doodad unit
     such as a neutral building is created by OpenBW and not by the game.
   - OpenBW makes a draw (source 14) for an id of 0xFFFF. The binary skips it in melee with no
     draw.
7. **`UNIT` properties.**
   - OpenBW applies hit points, shields, energy, resources and hallucination. It does not clamp
     shields, does not truncate energy to u8 or resources to u16, and does not set the mineral
     animation.
   - It ignores the hangar, cloaked, burrowed, lifted and invincible flags.
   - It does not pair nydus canals or add-ons.
8. **Start locations.** OpenBW stores any owner below 12 and keeps entries across sections. The
   binary keeps owners below 8 and replaces the whole table per section, zero where absent.
9. **Unchanged:** the megatile flag rules, the cv5 mask 0xD8FA and the all-unseen fog.

## 7. Design notes

- **Terrain is per map, not per game.** The tile ids after substitution, the megatile array, the
  high half of the flag word and the regions can be computed once per map and shared. Each game
  owns only the low (vision) half and later changes such as creep and buildings.
- **Baked tileset data** is cv5 `flags & 0xD8FA`, the 16 megatile ids per group, and 4 bits per
  vf4 minitile. Better still: one u32 of default flags per megatile, plus a packed walk and
  height mask per minitile.
- **Melee map content reduces to a small list:** owner-11 minerals, geysers and critters with
  their properties, the `THG2` sprites and neutral doodad units, and eight start locations.
  Parsing can produce exactly that list in file order. Only the draw order of creation must
  follow the game.
- **Melee victory can be fixed code:** the 31-frame cadence, the two conditions of 3.10, and
  elimination making units neutral. Both conditions are read (`death.md` 1.9): no buildings of
  any completion state means defeat, no opponents means victory. The engine builds the two
  triggers in code and tests them equal to the baked `Melee.trg` (`triggers/program.rs`).
- **The start location is not a player input.** Slot i uses the map's 0xD6 entry with owner i.

## 8. Open questions

- The eight bytes of 3 written at `G+0xE628` (by an unnamed function).
- Whether `G+0x10350` is always set in SC:R, which would make the Brood War-only skip dead.
- Whether any mineral, geyser or damage-overlay script draws during map initialization.
- How many fog sprites the post-`UNIT` visibility pass creates, and whether that ever matters.
- Which caller runs pass 1 for replay playback. Candidates are `start_single_player_game_with_map` and
  `load_map_and_start_game`.
- The obfuscated tail of `init_game`, after the victory
  triggers. It is not shown to make no draws.
