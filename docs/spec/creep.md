# Creep

Creep is a per-tile property that Zerg buildings spread one tile at a time and that recedes one
tile at a time after they die. This spec covers how creep is set up when a building appears, how it
grows, how it recedes, what a tile change writes, and who reads the result.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*. Addresses are for that executable; function names are
the Binary Ninja database's. Unit ids, orders and flags are in hex as the game uses them. `W` and
`H` are the map width and height in tiles. "Flags" is the per-tile `u32` of `map-init.md` 2.4.
Divisions written `/` are signed and truncate toward zero, as the binary computes them.

**Witnessed.** `cargo test -p broodling-oracle --features captures --test real_creep` runs the
creation set-up of 3.3 for a starting Hatchery on the real map and compares every tile with the
game's own state after game start: the 171 creep tiles, their saved originals, and the walkable,
unwalkable and occupied flags all match, for any seed. The set-up makes 159 draws there (197
ellipse tiles on the map, less 12 under the footprint and 26 occupied by minerals and the geyser),
which the full game-start comparison checks against the real RNG stream. Every capture compares
every tile's flags, creep tile and original, the dcreep lists and timers and each building's creep
timer at every dump, so growth and recession during play are matched wherever the captures stay
exact; 3.4 names the windows that witness recession.

## 1. Contract

- **Two views of "has creep".**
  - The **creep module** (the creep functions and the dcreep code)
    decides creep by the **tile id**: a tile has creep when `(tile_id & 0x7FF0) == 0x10`, that is
    cv5 group 1 (`map_tile_has_creep`). Bit 15 of the id is ignored.
  - **Every other reader** uses flag 0x00400000. A tile change recomputes that flag from the new
    tile id (3.1), so the two agree except in the edge cases of 5.
- **Creep-eligible tile** (`tile_supports_creep_spread`, which returns nonzero for
  "not eligible"): flags `& 0x20800000` (partially walkable or unbuildable) is 0, and, unless the
  tile is in the bottom row (`y + 1 == H`), the tile below has no 0x00800000 (unbuildable).
- **Units never block creep.** Only flag 0x08000000 (occupied, a landed building's footprint,
  `placement.md` 1.8) does, and only where 2.3 says so.
- **No draws** except one per growth step that adds a tile (source 0x1A) and one per recession
  step that removes a tile (source 0x1B). See 3.
- **Pathing regions and contours are never touched.** Creep changes only tile ids, the
  creep-original array, flag bits 0x00010000, 0x00040000, 0x00400000 and 0x10000000, and the
  display-only state of 2.5.

### 1.1 Who spreads creep

`unit_spreads_creep_on_creation(type, completed)`, and the same table inside
`get_creep_spread_area`:

| Type | Spreads |
|---|---|
| 0x83 Hatchery, 0x8F Creep Colony | only when `completed` |
| 0x84 Lair, 0x85 Hive, 0x90 Spore Colony, 0x92 Sunken Colony | always |
| anything else | no |

### 1.2 Creep area of a type at a position

`get_creep_spread_area(type, x, y, out, completed)` returns a tile rectangle, inclusive, and
whether it is an ellipse area. `x`, `y` are the unit's pixel position (`unit.flingy.position`).

- **Ellipse area** (a spreading type per 1.1):
  `left = (x - 320) / 32`, `right = (x + 320) / 32`, `top = (y - 200) / 32`,
  `bottom = (y + 200) / 32`. Clamp: if `left < 0` then `left = 0`, **else** if `right >= W` then
  `right = W - 1`; if `top < 0` then `top = 0` and return (bottom is not clamped), else if
  `bottom >= H` then `bottom = H - 1`. Returns 1.
- **Footprint area** (any other type), with `pw`, `ph` the rules' placement size:
  `left = x / 32 - (pw / 32) / 2`, `right = left + pw / 32 - 1`, and the same for `y` with `ph`.
  Same clamp. Returns 0.

**Ellipse test** for tile `(tx, ty)` against a center `(x, y)`: with `dx = tx * 32 + 16 - x` and
`dy = ty * 32 + 16 - y` (signed 32-bit), the tile is inside when
`(dy * dy << 8) + dx * dx * 100 <= 0x9C4000`. That is `25 dx² + 64 dy² <= 25 * 320²`: an ellipse of
half-axes 320 and 200 pixels through tile centers. `point_is_outside_creep_spread_ellipse`
is its negation.

**Area membership** for receding (`tile_is_in_unit_creep_spread_area`): the type must
have units.dat building flag 0x1 and group flag 0x1 (Zerg); the tile must be inside the type's
area for its `completed` state; and the ellipse test from the unit's position must pass. The
ellipse test is applied **for footprint areas too**; it never excludes a footprint tile of a real
building.

## 2. State

### 2.1 Tiles

| State | Where | Element | Meaning |
|---|---|---|---|
| Tile ids | `tileset_indexed_map_tiles` | `u16` | A creep tile holds `0x10..=0x1C` |
| Creep originals | `creep_original_tiles` (copied to `terrain_creep_original_tiles` by `init_terrain`) | `u16`, `W * H` | The tile id the creep replaced; 0 = none |
| Flag 0x00400000 | `map_tile_flags` | bit | Has creep, recomputed on every tile change |
| Flag 0x10000000 | `map_tile_flags` | bit | Receding: the tile has a dcreep entry |

The creep module keeps its own copy of the tile-id pointer, `W` and `H`, set by `initialize_creep_system` from `init_terrain`.

**The original is always the map's tile id.** Creep is the only thing that changes tile ids in a
melee game, a placement stores the old id only when no original is stored, and a removal restores
it and clears the original. So `original != 0` means "creep was placed here", and the id it holds
is the `MTXM` id after load substitution (`map-init.md` 2.3). Its one reader is
`get_terrain_elevation_at_position`, which uses the original when nonzero, else the
tile id. Since creep tiles are low ground (2.6), **elevation is always the map tile's elevation**.

**The tile id of a creep tile is not synced** (2.6) and nothing in the simulation reads which of
`0x10..=0x1C` it is.

### 2.2 Disappearing creep ("dcreep")

All of it is synced and snapshotted by ShieldBattery's rollback.

| State | Global | Shape |
|---|---|---|
| Entry pool | `dcreep_state_pool` | 1024 entries of 0x28 bytes |
| Lookup | `dcreep_lookup` | 1024 bucket heads |
| Lists | `dcreep_list_begin` | 9 heads, index = creep neighbor count 0..8 |
| Free list head | an unnamed global | the tenth head |
| List sizes | `dcreep_list_size` | 9 × `u16` |
| Free count | an unnamed global | `u16` |
| Recede timer | `dcreep_next_update` | `i32` |
| Retry timer | `dcreep_unit_next_update` | `i32` |

An entry: `+0x00` list next, `+0x08` list prev, `+0x10` bucket next, `+0x18` bucket prev, `+0x20`
`u8` tile x, `+0x21` `u8` tile y, `+0x22` `u8` neighbor count (9 when free). Bucket index is
`(y * 0x11 + x) & 0x3FF`.

**Initial state** (from `init_terrain`): all heads, sizes and buckets zero; the 1024
entries pushed on the free list in pool order (so the head is entry 1023); free count 1024; both
timers 0.

**What leaks**: only each list's order and size, the free count and the two timers. Entry identity
and bucket order are never observable.

**Neighbor count** (`count_neighboring_tiles_with_flag`): the number of the 8
surrounding in-map tiles with creep by tile id. Out-of-map neighbors count as no creep.

### 2.3 Per-building timer

The creep timer is the `u8` at unit +0x118 (`orders.md` 1.6.6). Only secondary order 0x66 reads or
writes it. Its value when 0x66 starts is whatever the field holds: 0 for a unit created as a
building *(inferred from OpenBW zeroing it on creation)*; not traced across a drone morph.

### 2.4 Candidate scratch

`advance_unit_creep_spread` collects candidates in 8 buckets of 240 `(u32 x, u32 y)` pairs in a
static buffer, with counts on its stack. Rebuilt on every call; nothing carries over.

### 2.5 Display-only state (not simulation)

Written during play but never read by simulation. A headless engine drops all of it.

- **Megatiles** (`vx4_map_tiles`): rewritten from the new tile id only when the tile is visible to
  the **local** player (or the replay viewer's vision), and resynced by the on-screen terrain
  refresh. Bit 15 is ORed in by every border update. The simulation reads a
  megatile only in `is_walkable_position` for a partially walkable tile, which can never take
  creep (1), so its megatile never changes.
- **Flag 0x40000000**: set on a creep placement and cleared on a removal, but only while the tile is
  visible to the local player, and resynced by the same screen refresh. It is "creep as this
  client draws it". Its only reader is building placement with `also_invisible = 1`, which only
  the UI preview and overlay paths pass (6).
- **Creep borders** (`creep_tile_borders`, `u8` per tile): edge frames, written through the border
  modifier. A border update (`creep_update_border_for_tile`, also
  reached from `refresh_creep_borders_around_tile` in the local terrain refresh)
  writes only this byte and megatile bit 15, and tests creep through the display flag; it never
  touches tile ids, originals, flags or dcreep state. Growth and removal call it only for tiles not
  visible to the local player.
- The tile-change callbacks are installed by `init_terrain`: tile change, "displayed
  creep" (tests 0x40000000) and "visible to local player".

### 2.6 Creep tile ids

`place_creep_tile_modifier` picks the new id with the **C runtime `rand()`**
not the synced RNG: with `a = rand()`, `b = rand()`, the id is
`0x10 + (6 + b % 7)` if `a % 100 < 4`, else `0x10 + b % 6`, so subtile 0..12.

This is unsynced, but unobservable: in every tileset that has creep, cv5 group 1 has flags 0x0040
and subtiles 0..12 are all-walkable low-ground megatiles (checked against the baked `broodling-tiles`
data). So every choice yields the same flags and the same elevation.

## 3. Ordering and RNG

### 3.1 One tile change

`creep_modify_state(x, y, modifier, 0)` runs a modifier on the tile's id, original
and border; if it returns nonzero, the tile-change callback runs with the new id.

**Place** (`place_creep_tile_modifier`): if the original is 0, store the current id as the
original; set the id per 2.6. Always returns 1.

**Remove** (`remove_creep_tile_modifier`): if the original is 0, return 0 and change
nothing (no callback). Else restore the id from the original, set the original to 0, return 1.

**The callback** (`update_map_tile_visibility`, misnamed), for a place or remove:

1. Display state (2.5), local-vision dependent.
2. `new = default_flags[cv5[g].megatile[s] & 0x7FFF] | ((cv5[g].flags & 0xFFFFFFFA) << 16)`,
   with `g = (id >> 4) & 0x7FF`, `s = id & 0xF`.
3. `flags = (flags & ~0x00450000) | (new & 0x00450000)`.
4. If walkable (0x00010000) is set, clear unwalkable (0x00040000). If none of 0x00450000 is set,
   set unwalkable.
5. Recount neighbors (`reveal_creep_tiles_around_position`, misnamed): for each of
   the 8 neighbors in the order (-1,-1), (0,-1), (+1,-1), (-1,0), (+1,0), (-1,+1), (0,+1),
   (+1,+1), if it is in the map, has creep by tile id and has flag 0x10000000:
   find its entry; if its count differs from the new count, unlink it and push it at the **head**
   of the list for the new count.

So placing creep sets walkable, clears unwalkable and sets creep; removing restores those three bits
to what the original id gives at load, except that tile-id bit 15 no longer adds creep
(`map-init.md` 2.3 step 5). Partially walkable 0x20000000 is never recomputed. Steps 2 to 5 are
synced; they do not depend on vision.

`place_creep_at_tile` and `remove_creep_at_tile` wrap a place or
remove and then a border refresh, which is display only.

### 3.2 Growth step

`advance_unit_creep_spread(type, x, y)`. Returns 1 if it placed a tile, 2 if it
placed nothing but saw an occupied candidate, 0 otherwise.

1. Area per 1.2 with `completed = 1`.
2. Scan rows `top..=bottom`, and in each row columns `left..=right`. A tile is considered if it has
   **no creep by tile id** and is creep-eligible (1). Then:
   - occupied (0x08000000): note "occupied" (result 2) and skip;
   - else `n` = its neighbor count; skip if `n == 0`; for an ellipse area skip if outside the
     ellipse around `(x, y)`; else append it to bucket `n - 1`.
   The occupied test comes before the neighbor count and the ellipse, so any occupied eligible
   tile without creep inside the rectangle sets result 2.
3. Take the **highest** non-empty bucket (most creep neighbors). If none, return the result
   (0 or 2) with **no draw**.
4. **Draw** `r = rand_synced(0x1A)` (15-bit, `kernel.md` 3.5). Pick candidate
   `((r >> 4) % count)` in scan order, unsigned 32-bit.
5. Place creep there (3.1), border refresh, return 1.

### 3.3 When growth runs

**Set-up at creation** (`initialize_unit_creep_spread`, type and position):

1. Footprint: `tx0 = x / 32 - pw / 64`, `ty0 = y / 32 - ph / 64`, `pw / 32` by `ph / 32` tiles,
   row by row. Each creep-eligible tile gets a place (3.1) and a border refresh. **No occupied
   check and no "already has creep" check.** No draws.
2. Then growth steps with the unit's **own** type, repeated while the step returns 1. The step that
   returns 0 or 2 ends it.

Run by:
- `create_starting_main_building`, after `finish_unit`, then the two larvae
  (`placement.md` 1.9);
- `create_chk_unit`, before finishing (`map-init.md` 3.7; no melee map unit
  qualifies);
- the trigger create-unit path (`create_unit_at_clamped_map_position`), for a
  type that requires creep but does not spread it. Melee games never reach it.

**For the starting Hatchery**, the footprint is already occupied (finished) but already has creep
after step 1, so occupied only matters for other buildings: mineral fields and geysers are
buildings (units.dat flag 0x1) and occupy their footprints. **Draws = tiles added by growth**:
every creep-eligible, unoccupied, not-yet-creep tile inside the ellipse that is 8-connected to the
footprint through such tiles, one draw each; the last step draws nothing. On open ground the
Hatchery ellipse holds 200 tiles, 12 of them the footprint, so at most 188 draws; on the map of
the Status witness it is 159.

**Completion** (`order_zerg_build_self`, order state 6 on signal 4): a morph target
is transformed first; then `complete_unit_without_placement`; then the recession stop (4.3) with
the now-completed area; then animation 0xF; then `place_creep_spreading_unit(type, x, y)`:

1. If the type does not spread (1.1, completed) and has units.dat flag 0x20000 (requires creep),
   do nothing.
2. `tx = (x - pw / 2) / 32`, `ty = (y - ph / 2) / 32`, size `pw / 32` by `ph / 32`. **Clear
   occupied** over that footprint.
3. If units.dat flags has 0x80000000 (Hatchery, Lair and Hive among Zerg types): the rectangle
   `(tx - 2, ty - 1)`, size `(pw / 32 + 4)` by `(ph / 32 + 2)`, **without its four corner tiles**
   (`place_creep_rect`). Otherwise the footprint itself.
4. In row order, each tile inside the map (unsigned compare), creep-eligible and not occupied gets
   a place (3.1). No draws.
5. **Set occupied** over the footprint again (a placed footprint is on the map; the engine skips
   any tile off it).

So a Hatchery appears with 8 × 5 - 4 = 36 creep tiles, a Creep, Spore or Sunken Colony with its
2 × 2 footprint, an Extractor (neither spreads nor requires creep) with its footprint, and other
Zerg buildings with nothing.

**Periodic growth**: secondary order 0x66 (`order_spread_creep`; `orders.md` 1.6.6).
Each frame: Hatchery, Lair or Hive first run the larva step. Then if the timer is nonzero,
decrement it and stop; else set it to 15 and run a growth step **with type 0x85 (Hive)** at the
unit's position, so every spreading type grows the same ellipse. One step every 16 frames per
building. A result of 0 switches the secondary order to 0x4E (hatchery family) or 0x17; 1 **and 2**
keep 0x66, so a building with an occupied tile in its rectangle keeps checking forever, drawing
nothing.

### 3.4 Recession

**Registering** (`register_dcreep_entry`, tile `(x, y)`): if the free count is 0,
return 0. Else pop the free head, set x, y and the neighbor count, push it at the **head** of the
list for that count, push it at the head of its bucket, set flag 0x10000000, return 1. No draw.

**Starting recession for a unit** (`update_creep_spread_for_unit`):

1. Area per 1.2 with the unit's type, position and **current** completed state.
2. Mask = 0x10000000 for an Extractor (0x95), else 0x18000000 (receding or occupied).
3. Rows top to bottom, columns left to right. A tile is registered when it has creep by tile id,
   is inside the ellipse for an ellipse area, has none of the mask bits, and is **not sustained**.
4. **Sustained** (`tile_is_in_any_unit_creep_spread_area`): take the
   pixel box `(tx * 32 + 16 - 640, ty * 32 + 16 - 400)` to `(... + 640, ... + 400)`; if
   `left < 0` set it to 0, else clamp `right` to `W * 32 - 1`; the same for top and bottom. Query
   it with `find_unit_borders_rect` (`unit-finder.md` 4.1). The tile is sustained if any unit found
   is a landed building whose area membership test (1.2) passes at its own position and
   completed state.
5. If a registration fails (pool empty), **return 0 at once**. Otherwise set the retry timer to 0
   and return 1.

Callers:
- **Death of a Zerg landed building** (`unit_death_cleanup`, `orders.md` 1.6.1 step
  6), after `end_collision_tracking` has removed it from the finder and cleared its occupied
  footprint. A morphing Zerg building gets its completed flag set first, so it recedes with its
  completed area. On 0, unit flag 0x4000 is set (retry, 4.4).
- **Lift-off of an Infested Command Center** (0x82, `order_liftoff`), after its
  collision tracking ends. Footprint area.
- **Canceling a Zerg building under construction** (`cancel_unit_construction`)
  uses the twin `add_creep_tiles_in_region(type, x, y, completed = 0)` after the
  unit has turned back into a Drone, so with the building's footprint area. A canceled Extractor
  instead dies (Drone created, Extractor killed) and goes through the death path.

**Extractor death** never reaches the above: a visible Extractor becomes a Vespene Geyser
(`orders.md` 1.6.1 step 5), and before that `place_unit_creep_area(0x95, x, y, return_false)`
**removes creep at once** from every creep tile of its footprint: no dcreep, no
sustain test, no draw. It does not touch flag 0x10000000 or the lists.

**The recede step** (`update_dcreep_lists`), **first thing in every object step**
(`kernel.md` 3.1):

1. If the recede timer is nonzero, decrement it and stop.
2. Set the timer to `[1, 3, 5, 6, 7, 8, 9, 9, 9][free_count >> 7]`, using the free
   count before this step's removal.
3. Find the **lowest** non-empty list (fewest creep neighbors). None: stop, no draw.
4. **Draw** `i = rand_between_synced(0, size - 1, 0x1B)`, that is `(r * size) >> 15`. Take the
   entry `i` steps from the list head.
5. Unlink it from its list and its bucket. Clear flag 0x10000000. Remove creep (3.1); if the tile
   has no original (map-placed creep) nothing changes and no neighbors are recounted. Set its count
   to 9, increment the free count, push it on the free head.

So one tile recedes per `lut + 1` frames: every 2 frames while 897 or more entries are in use, every
10 frames while fewer than 256 are. With nothing receding the timer still cycles, period 10; its
phase is state. Confirmed again: with empty lists the timer is the only thing the
step writes, and the nine-list scan returns before any draw (`kernel.md` 3.1 step 1). Nothing
reads that phase until a tile recedes. Witnessed all the same: the dumps hold the dcreep
globals, and the recede timer's phase matches at every dump of `anthem-long` from frame 0, counting
the two early object steps.

**Witnessed** on `anthem-long`: a Zerg building canceled at frame 13347 registers its footprint
(`add_creep_tiles_in_region`, completed 0), and the recession that follows matches at every dump
through 13900: each list's tiles in order, the sizes, the free count, both timers, the tiles' flags
and ids and the draws. Also witnessed: a Zerg building's death receding and a neighbor recount
moving a receding entry between lists (`fs2v2-f10745` 10774 and 10779, every frame), and
stopping recession (3.5) in whole games (`ffa8-long` 14255, `tvb6-long` 17525). The pool
running out and the retry (4.4), which no corpus replay reaches, are witnessed by the scenario
`creep-pool` (`docs/scenarios.md`): nine Hatcheries' creep fills the pool, and a later Hatchery
is held and retried on the shared timer.

**A Zerg building's death** (`unit_death_cleanup`): `unit_race` 0
(Zerg); a morphing building gets flag 0x1 with no counter change; `update_creep_spread_for_unit`;
on 0, unit flag 0x4000. The dying pass then calls `throttled_creep_update` every frame
the flag is set, success or not, since nothing clears it: a failure keeps a spriteless unit
unfreed, a success lets the pass go on. Witnessed by the scenario `creep-pool`.

### 3.5 Stopping recession

`stop_creep_disappearing_at_building(unit)`: area per 1.2 with the unit's current
completed state; for each tile in row order with flag 0x10000000 and inside the ellipse (ellipse
areas only): find its entry; if found, unlink it from its list and bucket, count 9, free count + 1,
push on the free head, clear 0x10000000. The tile keeps its creep. No draw.

Called when:
- a Drone starts a building (`initialize_zerg_building_construction`): not
  completed, so the footprint only;
- a Zerg building completes (3.3), with its completed area;
- a Nydus exit is created (`order_build_nydus_exit`): footprint;
- the trigger create-unit path (twice for a spreading type).

### 3.6 Draws, in order

| When | Source | Count |
|---|---|---|
| Starting Hatchery set-up, inside map init, players 7 down to 0, after the building's finish and before its larvae | 0x1A | one per tile grown |
| Secondary order 0x66, in the body pass of the unit step | 0x1A | at most one per building per 16 frames, only if a tile is placed |
| `update_dcreep_lists`, before the AI and vision steps | 0x1B | at most one per `lut + 1` frames, only if a list is non-empty |

No other creep path draws. The tile-id choice uses the unsynced C runtime generator (2.6).

## 4. Observability

### 4.0 Synced and unsynced state

Comparisons against real-game dumps must use only the synced fields.

**Synced** (the same on every client and in a replay):
- flag bits 0x00010000, 0x00040000, 0x00400000 and 0x10000000;
- whether a tile's id is a creep tile (cv5 group 1), and its creep original (0 or the map id);
- every dcreep field: list order and sizes, free count, recede and retry timers. Entry identity
  (which pool slot) and bucket order are synced too but never observable;
- each building's creep timer (unit +0x118) and unit flag 0x4000.

**Not synced** (exclude from comparisons):
- **the subtile of a creep tile id** (`id & 0xF` in 0..12), chosen by the C runtime `rand()`
  (2.6). Compare only `(id & 0x7FF0) == 0x10`;
- **megatile bit 15**, and the megatile array itself for any tile creep has touched: it follows
  local vision and the screen (2.5);
- **flag 0x40000000** (displayed creep), which follows local vision and the screen (2.5);
- **the creep border array** (`creep_tile_borders`), display only (2.5).

### 4.1 Readers of creep

| Reader | Address | Reads |
|---|---|---|
| Point walkability | `is_walkable_position` | 0x00400000 first: creep is walkable (`placement.md` 1.1) |
| Larva spawn test | `larva_spawn_position_is_walkable` | point needs 0x00400000; outward point needs 0x00410000 and not 0x08000000 |
| Larva order | `order_larva` | 0x00400000 at the target and the larva's own tile; a larva whose own tile has lost creep is killed (`orders.md` 1.6.8) |
| Building placement, requires-creep types (units.dat 0x20000) and Nydus exits | `update_building_placement_state` | every footprint tile needs 0x00400000 |
| Building placement, other non-Zerg | `check_building_placement_tiles` | 0x00400000 forbidden (mask 0x20C00000); Zerg types use 0x20800000 |
| Spider mine targeting (tech 3) | `check_tech_targeting` | tile needs 0x00410000 |
| Terrain elevation (sight, miss chance) | `get_terrain_elevation_at_position` | the creep original, else the tile id (2.1) |
| Growth, recession, sustain | 3.2 to 3.5 | tile id group 1, 0x08000000, 0x10000000 |

Placement visibility rules around these tests are `placement.md`'s. The synced callers
(`execute_build_command` from `recv_build`, `order_drone_build2`,
`try_start_probe_building`, `order_build_nydus_exit`) pass `also_invisible = 0` and so test
0x00400000. Only the UI preview and `check_building_placement` (whose only caller is
`initialize_building_placement_special_overlays`) pass 1 and test the display flag 0x40000000.

### 4.2 Timers

- **Creep timer** (unit +0x118): advances only while the building's secondary order is 0x66.
  Observable through when growth draws happen.
- **Recede timer**: advances every object step, including when nothing recedes. Its phase decides
  the frame of the first removal after a death.
- **Retry timer**: advances only when a dying unit with flag 0x4000 is stepped (4.4).

### 4.3 What a step changes

A growth step changes one tile and possibly re-orders dcreep entries around it (3.1 step 5). A
recede step changes one tile and its neighbors' entries. Nothing re-evaluates sustain after
registration: a building completed later stops recession only through 3.5, and only for tiles in
its own area.

### 4.4 Dying units held by creep

In the dying-list pass (`step_units`; `kernel.md` 3.2 pass 5), a unit with flag 0x4000
calls `throttled_creep_update`: if the shared retry timer is nonzero, decrement it and
report failure; else set it to 3 and rerun 3.4 for the unit (tiles already registered are skipped by
the mask). On failure the unit is not freed this frame. On success the timer becomes 0. The timer is
global, so several waiting units each decrement it.

### 4.5 Zerg buildings without creep

No code was found that damages, disables or removes a Zerg building whose creep recedes. Losing
creep only affects the readers in 4.1, most visibly larvae dying and placement failing
*(inferred from the absence of other readers)*.

## 5. Limits and failure

- **Pool**: 1024 dcreep entries. A full pool stops a death's registration midway (4.4).
- **Candidate buckets**: 240 per neighbor count. The scan rectangle is at most 21 by 14 tiles, so
  a bucket would need over 240 candidates with the same count, which has no defined result; not
  reachable on real maps *(inferred)*.
- **Area clamp**: when `left < 0`, `right` is not clamped, and when `top < 0`, `bottom` is not. Only
  a map under 20 tiles wide or 12 tall can have an area hang off both sides, which the engine
  cannot follow, so it marks such a map at the start.
- **Map-placed creep** (a group-1 tile id from `MTXM`, no original): growth treats it as creep;
  recession can register it but the removal changes nothing, so it never recedes and its entry is
  spent with a draw.
- **Tile-id bit 15 creep** on a tile that is not group 1: the flag says creep, the creep module
  does not. Growth may place creep on it; a later removal restores the id but not the creep flag.
- **Tile id 0**: an original of 0 is indistinguishable from none, so creep placed on tile id 0 can
  never be removed.
- **Installation tileset**: cv5 group 1 is empty (flags 0, megatile 0), so creep placed there
  would clear the creep flag and set unwalkable while the creep module sees creep. Read from the
  data and the code; whether this is ever reached is open.
- **Receding flag without an entry** (only from cv5 flag 0x1000 at load, `map-init.md` 2.4):
  `reveal_creep_tiles_around_position` finds no entry there, which has no defined result; the
  engine skips that neighbor.
- A creep tile is never unwalkable on real tilesets, but a fully unwalkable buildable tile that
  takes creep becomes walkable without any region change.

## 6. Differences from OpenBW (1.16.1)

1. **Creep identity.** SC:R's creep module tests the tile id (group 1); OpenBW tests flag 0x40.
   SC:R also rewrites the tile id and keeps an original; OpenBW only toggles the flag.
2. **Map creep never recedes** in SC:R (no original to restore). OpenBW clears its flag.
3. **Removal recomputes** walkable, unwalkable and creep from the original id; OpenBW clears only
   the creep flag. Same result on real tilesets, except tile-id bit 15 creep, which SC:R loses.
4. **Retry after a full pool.** SC:R keeps the dying unit and retries every fourth call (4.4).
   OpenBW sets the flag and never retries (`update_dead_unit: fixme`).
5. **Extractor removal** does not reset the retry timer in SC:R; OpenBW resets its
   `check_dead_unit_timer`.
6. **Sustain query** uses the border query (`unit-finder.md` 4.1); OpenBW uses
   `find_units_noexpand`. Equal unless inclusion at the box edge differs.
7. **Footprint origin** at completion is `(x - pw / 2) / 32`; OpenBW uses `x / 32 - pw / 32 / 2`.
   Equal for building positions on the tile grid.
8. **Flag 0x40000000** is SC:R's per-client displayed creep, read only by UI placement. OpenBW
   names it "temporary creep" and never writes it.
9. **Bucket hash** `(y * 0x11 + x) & 0x3FF` over 1024 buckets; OpenBW `(y * 7 + x) % 0x200`.
   Unobservable.
10. **Tile subtile choice** with the C runtime `rand()`: SC:R only, unobservable.
11. **Unchanged**: the eligibility rule, the 320 by 200 ellipse and its arithmetic, the 640 by 400
    sustain box and its one-sided clamp, the scan order, the bucket-by-neighbor-count choice with
    `(r >> 4) % n` and source 0x1A, Hive type for periodic growth, the 16-frame period, the
    0x80000000 rectangle without corners, the recede table `1 3 5 6 7 8 9 9 9`, lowest list first,
    `rand_between(0, size - 1)` with source 0x1B, head insertion, neighbor re-filing on every
    change, and the Infested Command Center lift-off.

No ShieldBattery `LogicFix` touches creep; its rollback snapshots the dcreep state, the originals
and the borders.

## 7. Design notes

- **Per map, shared**: eligibility, the ellipse and sustain geometry, elevation (always the map
  tile's), the megatile array, and the scan order of every area.
- **Per game, history-dependent**: which tiles have creep during growth (draw-driven), each list's
  order (head insertion, re-filing), the free count, the recede and retry timers, and each
  building's creep timer phase.
- **Store less than the game**: one creep bit and one "placed" bit per tile replace the tile id,
  original, megatile, border and display flag. The flag word's 0x00450000 bits follow from
  (map tile, creep bit) through a per-map table.
- **The draw count of a growth is order-independent** (one per tile of the reachable closure, unless
  buildings change occupancy midway), but the tiles chosen are not, and readers see them.
- Dcreep lists can be small arrays or intrusive lists; only head insertion, unlink and "i-th from
  head" are needed. The bucket table is just a tile-to-entry index.
- **Growth scan fast path (`creep.rs`)**: `CreepMap::advance_unit_creep_spread` clamps the
  area's rectangle to the map and, for a spreading area, takes each row's interval of columns
  inside the ellipse from the precomputed `ELLIPSE_MAX_DX` table (the largest `|dx|` for each
  `|dy|`), so no tile pays for the ellipse test. It counts a tile's creep neighbors with
  `neighbor_count_interior` away from the map border, and keeps the first 32 candidates of the
  best count so far in a stack buffer, rescanning the rectangle for the pick only when the pick
  falls past them. The result 2 (3.2) reports an eligible, occupied tile without creep anywhere
  in the rectangle, inside the ellipse or not, since the occupied test comes before the ellipse
  test; so the row segments outside the ellipse are still scanned for such a tile
  (`row_has_occupied`) until one is found. Debug builds recompute the best count, the candidate
  count, the occupied result and the chosen tile with a plain per-tile scan of the rectangle
  (`CreepMap::candidate`).

## 8. Open questions

- The creep timer's value when 0x66 first runs on a drone-built or morphed building.
- Whether the Installation tileset's empty creep group is reached in practice, and what the game
  shows.
- The full set of callers that write unit flag 0x4000 and whether anything else reads it.
- Which secondary order a building has when it completes (that 0x65 is reached through the idle
  order is from `orders.md`; not re-read here).
