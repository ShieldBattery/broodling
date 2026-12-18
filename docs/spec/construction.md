# Construction

Construction is how a building comes to exist and how it changes shape afterwards: the placement
validity test, each race's build orders, the growth of an incomplete building, completion, repair,
add-ons, lift-off and landing, Zerg building morphs and canceling a Zerg building. Training, unit
morphs, research, the economy counters and the requirement programs belong to `production.md`;
creating a unit to `unit-creation.md`; creep to `creep.md`.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*. **Witnessed** by `tests/replay_run.rs` on the whole Pole Star replay
(`polestar-long`, exact through frame 14500; dense captures `polestar-f1290` and `polestar-f3300`):
the Build command and placement validity with a passing result (1.1, 1.1.6) for a Supply Depot
(frame 1295) and two Barracks (2032, 2055); the SCV's 0x1E arrival, payment, 0x96 queueing and
building creation (1.3.1); 0x2C's milestones (1.3.2); the whole 0x21 loop with its wander draws,
turn-to-face timer draws and growth to completion and the done path (1.3.3); the Probe's 0x1F
through placing two Pylons (frames 3308 and 3490, 1.4.1), the warp anchor, and 0x30 state 0
(1.4.2). Further, on `polestar-long` and the dense captures `polestar-f3700`, `polestar-f3800` and
`polestar-f4395`: a Refinery from its geyser (frame 3776, 2.3, 2.5), canceling a building under
construction (3970, `production.md`), and an Assimilator warping in over its geyser (4523,
1.4.1, with the `[0xD3, 0x158, 0x15A]` list and its warp draws), and a Barracks lifting off
(4563, 1.7.1), a Factory's Machine Shop (the Build command's add-on path, 0x24, the add-on's
growth through secondary 0x25 and the link, from frame 6324; `find_matching_addon` finding
nothing at a Factory's completion, 5141), and the Barracks landing again (touchdown between 5100
and 5200, 1.7.2). Power, repair and the Zerg bodies are witnessed in their own sections (1.4.3,
1.3.4, 1.5). Addresses are for that executable; function names are the Binary Ninja database's,
corrected in place where they mislead. Unit ids, order ids and flags
are hex as the game uses them; order names follow `crates/broodling-rules/src/generated/orders.rs`.
Divisions written `/` are signed and truncate toward zero, as the binary computes them; `>>` on a
non-negative value is the same. `pw`, `ph` are a type's units.dat placement width and height in
pixels; `M` is units.dat hit points (raw, 1/256 units); `bt` is units.dat build time.

Iscript animation ids used below: 0x8 GndAttkToIdle, 0xC WalkingToIdle, 0xD SpecialState1, 0xE
SpecialState2, 0xF AlmostBuilt, 0x11 Landing, 0x12 LiftOff, 0x13 IsWorking, 0x15 WarpIn, 0x18
Disable, 0x1B Enable. Starting one (`unit_set_iscript_animation(u, anim, 1)`) steps it inline and can
draw (`iscript.md`).

## 1. Contract

### 1.1 Placement validity

`update_building_placement_state(builder, player, tx, ty, type, slot, also_invisible,
include_invisible, force)` is the **only synced placement test**. It returns 0 for
"may build" and a nonzero code otherwise. `check_building_placement`, which
`placement.md` 1.11 names, is UI only: its single caller is
`initialize_building_placement_special_overlays`.

`(tx, ty)` is the footprint's top-left tile; `tw = pw / 32`, `th = ph / 32` its size. `player` is
the builder's owner at every synced caller. `slot` selects a row of a 2 × 8 × 6 byte scratch array
(`placement_tile_state_0`) that records a code per tile for the UI; it is rewritten on every call
and read back only within the same call (1.1.5), so it is not state.

**Fog bits.** `NV = get_player_visible_tile_flag(player)` and
`NE = get_player_explored_tile_flag(player)` are `1 << player` and
`1 << (player + 8)`: the tile bits that mean "not visible" and "not explored" (`vision.md` 1.1).
**Both are 0 unless the player's record type (`player + 0x8`, stride 0x24) is 2 (human)**, so for
any other player type every fog test below passes. Observers map to slot `(p & 0x7F) + 12`.

**Steps, in order.** The first that fails returns its code.

1. **Bounds** → 3: `tx < 0`, `ty < 0`, `tx + tw > map width in tiles` or `ty + th > map height in
   tiles` (game + 0xE4, + 0xE6). There is no bottom margin.
2. **Reachability** → 7: only with a builder that is neither a landed building nor an air unit:
   `unit_can_path_to_position(builder, tx * 32, ty * 32)` (the footprint's top-left pixel; region
   groups, `placement.md` 1.6 step 3) must hold.
3. **Gas buildings** (`unit_id_is_gas_building`: 0x6E, 0x95, 0x9D) return
   `check_gas_building_placement` (1.1.3) at once. Nothing below runs for them.
4. **Power** → 6: a type with units.dat flag 0x80000 (requires psi) needs
   `unit_type_has_pylon_power_at(type, tx * 32 + pw / 2, ty * 32 + ph / 2, player)` (1.1.4).
5. **Tiles** (1.1.2): one of three tile passes, giving `T`.
6. **Units** (1.1.5), giving `U`. The builder passed is the global `ai_building_placement_worker`
   when it is set (computer AI scratch; null in a human-only game *(inferred)*), else `builder`.
7. Return `max(T, U)`.

#### 1.1.1 Result codes

| Code | Meaning (as read) | From |
|---|---|---|
| 0 | may build | |
| 1 | an invisible unit is in the way (only with `include_invisible`) | 1.1.5 |
| 2 | a resource container is too close to a town hall tile | 1.1.2 |
| 3 | footprint outside the map | step 1 |
| 4 | unbuildable terrain, an occupied tile, or a visible unit in the way | 1.1.2, 1.1.5 |
| 5 | creep missing (requires-creep types, Nydus exit) | 1.1.2 |
| 6 | no power | step 4 |
| 7 | the ground builder cannot reach the footprint's region group | step 2 |
| 8 | no Vespene Geyser at a gas building's spot | 1.1.3 |
| 9 | Nydus exit tile not visible (`also_invisible` only) | 1.1.2 |
| 0xA | a footprint tile is unexplored | 1.1.2, 1.1.3 |

Simulation callers only test for 0. `handle_build_placement_result` maps the code to
a status string for the local UI and returns `code == 0`.

#### 1.1.2 Tile passes

All three walk the footprint row by row (`ty..ty + th`, then `tx..tx + tw`) and take the maximum
code over tiles (unsigned bytes). `F` is the tile's flags word.

**A. Nydus exit** (the builder's type is 0x86): per tile, `F & NE` → 0xA; else `also_invisible`
and `F & NV` → 9; else no creep (`F & C == 0`) → 5, where `C` is 0x00400000, or 0x40000000 with
`also_invisible` (`creep.md` 4.1). Creep is required on every tile, visible or not. The pass is
chosen by the **builder**, so it also runs for the Build command a canal sends (1.1.6). Witnessed:
`nydus-f27150` (27284), `nydus3-f18445` (18452).

**B. Requires creep** (units.dat flag 0x20000; every Zerg building but Hatchery and Extractor):
per tile, `F & NE` → 0xA; then, if `force` or `also_invisible` or `F & NV == 0` (visible), no creep
(`F & C == 0`) → 5. **Unbuildable and partially walkable tiles are not tested** in this pass.

**C. Everything else** (`check_building_placement_tiles`). The mask `K` is
0x20800000 (partially walkable | unbuildable) for a Zerg type (units.dat group flag 1), and for any
other race 0x20C00000 (also creep), or 0x60800000 with `also_invisible`. Per tile:

1. `F & NE` → 0xA.
2. Else if (`also_invisible` or `F & NV == 0`) and `F & K` and (the type is not 0xC2..=0xC7, the
   beacons, or `F` bit 31 is clear) → 4. **A fogged tile skips the terrain test.**
3. Else, for a resource depot type (units.dat flag 0x1000): with
   `x0 = (tx + col + 4) * 32 - 0xE0` and `y0 = (ty + row + 4) * 32 - 0xE0` (16-bit), a border query
   (`unit-finder.md` 4.1, `find_first_unit_in_rect_matching`) over
   `[x0, y0, x0 + 0xE0, y0 + 0xE0]`, that is `[tile_x - 96, tile_y - 96, tile_x + 128,
   tile_y + 128)` per border-query inclusion, for a unit with units.dat flag 0x2000 (resource
   container, `placement_resource_container_predicate`) → 2. With `also_invisible` the
   fog-sprite version (`find_fow_resource_footprint_at_tile`) is consulted first. This runs on
   fogged tiles too, against real units.
4. Else 0.

#### 1.1.3 Gas buildings

`check_gas_building_placement(tx, ty, player, also_invisible)`. It always uses the
**Vespene Geyser's** (0xBC) placement size, whatever the gas building, and the point
`(x, y) = (tx * 32 + pw_geyser / 2, ty * 32 + ph_geyser / 2)`.

1. For a human player: any footprint tile with `F & NE` → 0xA (tiles walked bottom-right to
   top-left; only the result matters).
2. For a human player: if **no** footprint tile is visible, return 0 without looking for a geyser
   (with `also_invisible`, the geyser fog sprite 0x113 must sit exactly at `(x, y)`, else 8).
3. `find_units_containing_point_by_position_search(x, y)` (`unit-finder.md` 4.1); the first unit of
   type 0xBC whose position's tile equals `(x / 32, y / 32)` → 0. None → 8. This is the area
   query over the one-point rectangle (units whose box contains the point), not the border query:
   a border query over a point finds nothing here (witnessed, frame 3764: with it the SCV's Build
   became a harvest).

No terrain, power or unit test applies to a gas building.

#### 1.1.4 Power

`unit_type_has_pylon_power_at(type, x, y, player)`: true at once for a type without
flag 0x80000. Otherwise walk the **pylon list** from its head (`kernel.md` 3.4: a pylon is linked
at the head by its 0xA4 body, `orders.md` 1.6.9, and unlinked when it dies). For a pylon `P` owned
by `player`, with `HW`, `HH` the field half-size in pixels:

- `|P.x - x| < HW` and `|P.y - y| < HH`; and
- `mask[(HW + x - P.x) / 32 + (HW / 32) * 2 * ((HH + y - P.y) / 32)]` is nonzero.

**The mask** is built once at game start (`initialize_pylon_power_field_mask`), which
also clears the pylon list head, the refresh flag and the aura-visibility flag.

- **Source.** The GRP of **image 0x248** (`thingy\Juice01.grp`, the psi field's upper-right
  image): the code reads `image_grps[0x248]` (the per-image GRP pointer table,
  8 bytes per image) and takes **frame 0's header** at GRP + 6. In the
  file that is: a 6-byte GRP header (`u16` frame count, width, height), then per frame `u8` x
  offset, `u8` y offset, `u8` width `FW`, `u8` height `FH`, `u32` offset of the frame's line table.
  The line table holds one `u16` per row, the offset of that row's RLE data **from the start of the
  line table**. (In memory the game holds the line-table offset as a 64-bit pointer; the layout is
  otherwise the file's.) The frame's x and y offsets and the GRP's own width and height are not
  used.
- **Size.** `hw = (FW + 15) >> 5`, `hh = (FH + 15) >> 5` (unsigned). `HW = hw * 32`,
  `HH = hh * 32`.
- **Sample** (`pylon_power_source_sample`) for quadrant cell `(i, j)`, `i < hw`,
  `j < hh`, at `cx = 16 + 32 i`, `cy = 16 + 32 j`: 0 if `cx >= FW` or `cy >= FH` (unsigned).
  Otherwise walk row `cy`'s RLE from its start with `n = cx`: read a control byte `c`; bit 7 set:
  skip `c & 0x7F` transparent pixels; else bit 6 set: a run of `c & 0x3F` copies of the next byte
  (one data byte follows); else `c` literal pixels (`c` data bytes follow). Subtract the count from
  `n` and repeat while `n > 0`. The cell is 1 when the last control byte read has bit 7 clear. So
  the pixel actually tested is **`(cx - 1, cy)` = `(15 + 32 i, 16 + 32 j)`**: opaque gives 1.
- **Mirroring.** The mask is `2 hw` columns by `2 hh` rows, row-major. Cell `(i, j)` is written to
  columns `hw + i` and `hw - 1 - i` of rows `j` and `2 hh - 1 - j`. So the frame's left edge is the
  field's center column and its top row is the field's top row: the frame is the field's top-right
  quadrant, mirrored left-right and top-bottom.
- **Lookup**: as above, column `(HW + x - P.x) / 32` and row `(HH + y - P.y) / 32`, both in
  `0..2 hw` and `0..2 hh` once the range test passes; index `column + 2 hw * row`.

**The result**, computed with this algorithm from the extracted `Juice01.grp` (frame 0 is 252 by
154, so `hw = 8`, `hh = 5`, **`HW = 256`, `HH = 160`**). The mask lives on the heap, so it cannot
be read from the database; the algorithm above was confirmed instruction by instruction. 16 by 10
cells, rows top to bottom, columns left to right:

```
0000011111100000
0011111111111100
0111111111111110
1111111111111111   (four rows)
0111111111111110
0011111111111100
0000011111100000
```

Its bottom-right quadrant equals OpenBW's 8 × 5 `psi_field_mask`, indexed by `|dx|` (minus 1 when
negative) and `|dy|` the same way, which is equivalent to this lookup. The engine keeps the mask as
a constant (`crates/broodling-core/src/power.rs`).

#### 1.1.5 Unit pass

`check_building_placement_unit_collisions`. The query is a **border query**
(`find_unit_borders_rect`, `unit-finder.md` 4.1) over the new building's **collision** box at
`(cx, cy) = (tx * 32 + pw / 2, ty * 32 + ph / 2)`: `[cx - left, cy - top, cx + right,
cy + bottom]` from the type's extents, 16-bit. The footprint tiles are then tested against that
one result list. A unit whose finder box covers footprint tiles but has no x edge inside the
collision-box range is never seen (the border-query gap).

Per footprint tile `(X, Y) = ((tx + col) * 32, (ty + row) * 32)`, skipped unless its tile code
from 1.1.2 is 0 and (`force` or `F & NV == 0`):

1. **Occupied** (`F & 0x08000000`): code 4, unless the builder exists, is a landed building, is not
   a Nydus Canal (0x86), is not hidden, and its finder box overlaps the tile (`L < X + 32`,
   `R > X`, `T < Y + 32`, `B > Y`). In that case go on to 2. (This lets an add-on's builder
   validate its own footprint.)
2. **Units**: the first result unit `u` (border-query order) that blocks gives code 1 if `u` is
   invisible to the builder, else 4. `u` blocks when:
   - the type being placed is not an add-on (units.dat flag 0x2), or `u` lacks the can-move unit
     flag (0x20000); and
   - `u` is not the builder, not an air unit, not a landed building, not 0xCA (Dark Swarm) or 0x69
     (Disruption Web), not hidden; and
   - `u` is not invisible to the builder (`unit_is_invisible_to`: flags & 0x300 and
     the builder's owner bit clear in `u.detection_status`), or `include_invisible` is set; and
   - `u`'s finder box overlaps the tile: `L < X + 32`, `R > X`, `T < Y + 32`, `B > Y`, on the
     stored finder coordinates. Note `R > X`: a unit whose inclusive right edge is exactly `X`
     does not block that tile, while one whose `L` is `X + 31` does.

Nothing is told to move. Larvae, eggs, critters and burrowed units have no exemption: they block
like any ground unit, subject to the invisibility rule.

#### 1.1.6 Who calls it, with what

| Caller | slot | also_invisible | include_invisible | force | Tiles from |
|---|---|---|---|---|---|
| Build command (`execute_build_command`), not an add-on | 1 | 0 | 0 | 0 | command tile |
| Build command, add-on: the add-on, then the builder (`commands.md` 4.5) | 1, 0 | 0 | 0 | 0 | command tile; tile − add-on offset |
| SCV arrival (`validate_build_placement_at_order_target`) | 0 | 0 | 1 | 0 | order target − `pw/2, ph/2`, / 32 |
| Probe arrival (`try_start_probe_building`) | 0 | 0 | 1 | 0 | likewise |
| Drone Land (0x46), Drone Build (0x1A) | 0 | 0 | 1 | **1** | likewise (0x1A: the drone's position) |
| Building Land (0x47) | 0 | 0 | 1 | 0 | likewise, own type |
| Place Add-On (0x24) | 0 | 0 | 1 | 0 | add-on center (1.6.1) |
| Build command, Nydus exit (`issue_build_order`: immediate 0x2E at the point, no cost) | 1 | 0 | 0 | 0 | command tile |
| Nydus exit (0x2E, 1.5.7) | 0 | 0 | 1 | 0 | order target − the canal's `pw/2, ph/2`, / 32 (signed, toward zero) |

So at command time invisible units never block and fogged tiles skip terrain, creep and unit tests;
on arrival invisible units block; a Drone also tests creep and units on fogged tiles. The
resource-distance, power and explored tests run on every call.

### 1.2 Growth arithmetic

Computed in `initialize_unit_type` (`unit-creation.md` 3.2 step 2), so at creation and at every type
change, from the unit's type at that moment:

- **Build hp gain** (`u16`, unit + 0xEC; `unit_update_heal_increment_from_build_time`):
  `gain = u16((bt - 1 + M - M / 10) / bt)` in unsigned 32-bit (`M / 10` unsigned); `bt == 0` or
  `gain == 0` gives 1. This is OpenBW's `hp_construction_rate` truncated to 16 bits, with OpenBW's
  zero rule.
- **Build shield gain** (`u16`, + 0xEE): only for a type with shields **and** units.dat
  flag 0x1 (building). First **shields = `(S << 8) / 10`** (unsigned), overriding the full shields
  set just before; then `gain = u16(((S << 8) - shields) / bt)`, 0 → 1, `S` the units.dat shields.
  A non-building keeps full shields and the field is not written.
- `unit_type_build_time` is the raw units.dat value for ids below 0xE4.
- Effective gains (and the shield twin) are multiplied by 16 under the
  "operation cwal" cheat (`cheat_flags & 2`); never in a melee replay.

A new building's hp is `M / 10` (`create_unit`, `unit-creation.md` 3.2 step 5); a building made by
transforming a unit sets the same (2.4, 4.2).

**Hp writes.** `unit_add_hitpoints(u, g)`: `hp += g` (`i32`), then if `hp > M`
(signed) `hp = M`. No lower clamp. Damage flames and strength are updated only for a completed unit.
Armor and damage during construction are the combat spec's; nothing here changes them.

### 1.3 Terran

#### 1.3.1 SCV Build (0x1E, every frame) — `order_scv_build`

The build command issues 0x1E immediately at the building's center with the type in the build queue
(`commands.md` 4.5).

- **State 0**: with an order target unit, the order target position becomes that unit's position.
  `set_unit_move_target_position(target)`; on success state 1.
- **State 1**: `r = unit_move_target_reached_state` (0 unless position equals the move
  target; then 2 if unit flag 0x80000, else 1). 0: nothing. 2: activate the next order
  (`unit_begin_next_queued_or_idle_order`). 1:
  1. `approximate_distance(exact position, target << 8) >> 8 <= 128`
     (`unit_position_in_range`), else next order.
  2. `type = build_queue[current_build_slot]`;
     `check_unit_resources_and_supply(player, type, 1, 1)`, else next order.
  3. Placement (1.1.6), else next order (and a UI notification).
  4. `spend_cached_resources(player)` (production spec).
  5. The SCV loses its ground-unit flag (unit flag 0x100000; 0x96 sets it back); sprite
     elevation = units.dat elevation + 1.
  6. With an empty queue: append 0x96, then the return-to-idle order. Otherwise insert 0x96 before
     the queue head.
  7. Not a Refinery: `create_unit(type, target, player)` (all of `unit-creation.md` 2 and 3). A
     Refinery: the geyser is the order target unit if it is 0xBC, else
     `find_unit_of_type_at_point_in_same_tile(0xBC, target)` (point query, first 0xBC
     whose position tile equals the target's); it is converted (2.5).
  8. `build_queue[current] = 0xE4`.
  9. No building: activate the return-to-idle order immediately; stop. (0x96 is still queued.)
  10. `building.related = SCV`; **the SCV's order is written raw: 0x21, state 3, target unit =
      building** (no activation, flags untouched, the target position left as the build point);
      the building is issued 0x2C immediately.

#### 1.3.2 Build Self, Terran (0x2C, every frame) — `order_terran_build_self`

Only animation milestones; growth comes from the SCV (1.3.3). `k M / 5` is computed as unsigned
32-bit `(k * M) / 5` and compared with the signed hp:

| State | Test | Then |
|---|---|---|
| 0 | `hp > M / 5` | state 1 |
| 1 | | anim 0xD, state 2 |
| 2 | `hp > 2M / 5` | state 3 |
| 3 | | anim 0xE, state 4 |
| 4 | `hp > 3M / 5` | state 5 |
| 5 | | `switch_construction_image(unit, false)`, anim 0xF, state 6 |
| 6 | `hp > 4M / 5` | issue 0x17 (Nothing) immediately |

One step per frame. The building is still incomplete after 0x17 until the SCV finishes it.

#### 1.3.3 Constructing (0x21, every frame) — `order_constructing_building`

`B` = order target unit. If `B` is null or completed: the **done** path (below). Otherwise by state.
"**Progress**" is `complete_building_construction`:
`step_train(B, effective build hp gain of B, false)`, then if `B` completed, the done path.

| State | Action |
|---|---|
| 0 | `set_unit_move_target_unit(SCV, B)`; on success state 2 and fall into state 2 this frame. No progress. |
| 2 | `r` as above. 0: nothing. 2: next order. 1: let `R = B.related`; if `R` is null, the SCV itself, or `R`'s order target unit is not `B`: **claim** (`B.related = SCV`, ground flag off, elevation + 1, `issue_order(0x96, clear=false)`, `issue_order(return-to-idle, clear=false)`, move target = `B`'s position, on success state 3). Else next order. No progress. |
| 3 | When at the move target: state 4. No progress. |
| 1 | Progress only. |
| 4 | Wander target (below, **2 or 4 draws**); when the move target is set, state 5 and progress; else nothing. |
| 5 | State 6; progress. |
| 6 | If within 20 (`unit_position_in_range(SCV, 0x14, order target)`): `stop_moving`; facing target = `B`'s position; order target = position + the 20-pixel components of `xy_direction(position → facing target)` (`flingy_direction_speed_components`); state 7. Progress either way. |
| 7 | Turned when the facing target equals the position, or `min(d, 256 - d) <= attack angle` of the SCV's ground weapon, `d = (facing_direction - xy_direction(position → facing target)) mod 256`. Turned: **order timer = `(rand(source 0xA) & 0x3F) + 30`**, anim 0xF, state 8. Progress either way. |
| 8 | Order timer (`step_unit_timers` lowers it) not 0: progress. 0: anim 0x8, state 4, progress. |
| > 8 | Progress. |

**Wander target (state 4).** With `sw`, `sh` the building sprite's width and height bytes
(`sprites.md` 2: GRP size clamped to 0xFF), `pw`, `ph` the building's placement size, and the SCV's
collision extents `l, t, r, b`, all 16-bit:

- sprite box: `sx0 = B.x - (sw >> 1)`, `sx1 = sx0 + sw - 1`; `sy0 = B.y - (sh >> 1)`,
  `sy1 = sy0 + sh - 1`;
- placement box: `px0 = B.x - pw / 2`, `px1 = px0 + pw - 1`; same for `py0`, `py1`;
- inner box: `ix0 = max(px0 + l + 1, sx0)`, `ix1 = min(px1 - r - 1, sx1)`;
  `iy0 = max(py0 + t + 1, sy0)`, `iy1 = min(py1 - b - 1, sy1)` (signed 16-bit comparisons).

1. `x = rand_between(sx0, sx1, source 9)`, then `y = rand_between(sy0, sy1, source 9)`
   (`kernel.md` 3.5 ranged draw). Clamp to the map for the SCV's type
   (`clamp_unit_type_position_to_map_bounds`); store as the order target.
2. If `unit_pathing_blocks_movement_delta(SCV, target - position)` (`pathfinding.md` 1.8.3,
   called directly, **not** through the movement wrapper `unit_movement_is_blocked_by_terrain`
   that sends non-ground units to the map-bounds test: the SCV has lost its ground flag here, yet
   the clearance rect test runs and may recompute and store the SCV's cached clearance rect;
   witnessed, `polestar-f3300` frame 3341):
   `x = rand_between(ix0, ix1, 9)`, then `y = rand_between(iy0, iy1, 9)`, clamp, store.
3. `set_unit_move_target_position(target)`; on success state 5 and progress. On failure (only the
   computer hook) return without progress.

**`step_train(B, g, false)`**: `unit_add_hitpoints(B, g)`; then if
`remaining_build_time != 0`, decrement it (16 under cwal, floored at 0) and return; otherwise
complete (`complete_unit_without_placement`, `unit-creation.md` 4.1 and 4.3: hp and shields to
maximum, construction image to finished, "Built", completed flag and counters, first order). Then a
completed Terran landed building runs `find_matching_addon` and adopts what it finds (1.6.3). So a
building needs `bt + 1` progress calls: hp is added on every one, the completion on the last.

**Done path**: anim 0xC on the SCV; if `B` exists: `B.related = null`, a UI notification, then if
`B` is a completed gas building this SCV may harvest (or a mineral field) issue 0x4F targeting `B`
immediately, else activate the next order. The queued 0x96 is not interruptible, so an immediate
0x4F strips only the interruptible tail and activates the queue head: 0x96 runs first and then
hands over to 0x4F (`orders.md` 1.3, 1.6.7).

**Halting and resuming.** 0x21's `interruptible` column is 1 and the raw write in 1.3.1 step 10 leaves
unit flag 0x1000 clear, so any command replaces it; the same queue mechanics run 0x96 first.
`B.related` keeps pointing at the departed SCV. The building's 0x2C keeps running but gains nothing.
A right-click by an SCV gives 0x21 state 0 when `B` is an own, incomplete, Terran, non-add-on
building whose `related` is null or not targeting it (`commands.md` 4.2 action 5); state 2's claim
test then takes it over.

#### 1.3.4 Repair (0x22, every frame) — `order_repair`

Witnessed from frame 6547 of `tvz-long` (exact through 9100): SCVs repairing Terran buildings,
paying and adding hit points. Read again: the stop tests run in the order null,
damaged, stasis, (computer) movable, in a transport, mechanical, completed; then a non-Terran
target (`unit_race`, Terran only without the Zerg and Protoss group bits) ends the order without the
related clear. States 6 to 8 end with the tick; other states only tick.

`T` = order target. **Stop** (anim 0xC, next order, then `T.related = null` unless `T` is in a
transport) when `T` is null, or hp is not below maximum, or stasis, or (computer owner only) a
movable `T` not targeting this SCV, or `T` in a transport, or not mechanical, or not completed. A
non-Terran `T` stops the same way without the `related` clear.

| State | Action |
|---|---|
| 0 | Cost basis computed and affordability tested, result ignored; state 1; repair timer (`u16`, unit + 0x120) = 0; then state 1's action this frame. |
| 1 | `T` incomplete: issue 0x21 targeting `T` immediately (resume construction). Else `set_unit_move_target_unit(T)`; on success order target = `T`, state 6. |
| 6 | Not at the move target: follow `T` (`unit_update_move_target_unit_if_ready`). At it: within 5 (`unit_is_within_distance_of_unit`: approximate distance between the two collision boxes, gaps clamped at 0) else state 1 and return; facing target = `T`, state 7, **tick**. |
| 7 | Within 5 else state 1 and return; face `T`; turned (as 1.3.3 state 7) → anim 0xF, state 8; **tick**. |
| 8 | Face `T`; not within 5 or `T.order == 0x4A`: anim 0x8, state 1; **tick** either way. |

**Tick**: `t = timer; timer = t - 1` (`u16`). If `t == 0`: cost basis `(m, g, c)` of `T`; if the
player cannot afford `m` minerals and `g` gas, anim 0xC and next order; else timer = `c`, minerals
−= `m`, gas −= `g`. Then `unit_add_hitpoints(T, T's build hp gain)`; at maximum, stop (as above).

**Cost basis** (`compute_build_cost_basis`) from `T`'s units.dat mineral cost `m0`
and gas cost `g0`, `G` = `T`'s effective build hp gain, `H = M * 3` (`i32`), `M` the units.dat hit
points (already in 1/256, `unit_max_hitpoints_fixed`):

- `L = max(m0, g0)` if either is 0, else `min(m0, g0)`. `L == 0`: `(0, 0, 0xFFFF)`.
- `c = i16(H / (G * L))` (signed). If `c != 0`: `L == m0` gives `(1, g0 / m0, c)`; otherwise
  `(m0 / g0, 1, c)` (unsigned divisions).
- `c == 0`: `m = max(1, G * m0 / H)` if `m0 != 0` else 0; `g` likewise from `g0`; `c = 1`.

No draws.

### 1.4 Protoss

#### 1.4.1 Probe Build (0x1F, every frame) — `order_probe_build`

`d` = 88 when the queued type is 0x9D (Assimilator), else 70.

- **State 0**: move target = order target; on success state 1. A computer's Probe
  unloaded short of an island expansion is refused again (`computer-ai-towns.md` 3.8): Pick Up
  (0x60) is current by then and stays in state 0 (seed 3001 f11731).
- **State 1**: within `d` (`unit_position_in_range`): `stop_moving_and_reset_target_waypoint`,
  state 2. Else, when at the move target, set the move target again.
- **State 2**: nothing while flingy flag 2 (moving) is set. Out of range: as state 1's else. In
  range: `try_start_probe_building` (resources and supply, then placement 1.1.6 at
  tile `((x - pw/2) >> 5, (y - ph/2) >> 5)`, halving truncating, shift flooring, then
  `spend_cached_resources`; failure: a UI notice and the next order, the build queue untouched).
  Then `create_unit(type, target, player)`, or for an Assimilator `build_refinery(probe, 0x9D)`
  (2.5); `build_queue[current] = 0xE4` (before the null test); no building: next order. Otherwise
  **replace all the building's images with image 0xD3** (warp anchor, facing 0; below). For an
  Assimilator, `sprite_insert_image_into_list(sprite, 0x158, 0, 0)` links image 0x158 **directly
  after the main image** (the anchor); its Init (`playframtile 0; imgul 0x15A; wait 15`) adds the
  shadow 0x15A after it, so the list is `[0xD3, 0x158, 0x15A]`, and its later steps run
  `creategasoverlays` and `waitrand 5 50`, which **draw** every few frames during the warp. Then
  order target unit = building; `add_building_ai` (computer AI only); issue 0x30 to it
  immediately; state 3.
- **State 3**: if the target is an Assimilator and the queue is empty, issue 0x52 targeting it
  immediately, else activate the next order; then anim 0xC.

**0x20** (gated, `issue_probe_build_order`) writes order 0x1F, state 2 and runs the body
inline: no approach move.

The Probe keeps its collision and ground flag throughout and is not linked to the building.

**Replacing a sprite's images** (`clear_sprite_selection_indicators(sprite, image, facing)`,
misnamed; also used by 1.4.2 and the Zerg morphs): the selection circle, health bar
and team circles (separate pools, UI) are removed first and re-added afterwards. Every image is
freed in list order, `next` read first, by `free_image` (as `End`: the second position of the
image free list). The list is then empty, so the new image (`allocate_image`, `initialize_image`
at offset (0, 0), `initialize_image_draw_state`) becomes the only element and the main image; if
allocation fails the sprite keeps a stale main image. `initialize_image_draw_state` sets the
header and starts animation 0, **stepping Init inline** (so the new image's Init runs and may
draw). Then `image_set_direction_index(image, 0)` and, for every image of the sprite,
`image_set_facing_direction(image, facing)` (special offset refresh, then the turning direction;
a no-op for a fresh image at facing 0). The warp anchor 0xD3 runs script 0xBF (`playfram 2;
wait 2`, then frames 3 to 13 and a loop over 8 to 13), draw function 9, no draws. A Pylon's
`[0xBD, 0xBF]` becomes `[0xD3]`. Witnessed: the Pylons placed at Pole Star frames 3308 and 3490.

**`switch_construction_image`**: the cloak draw state is saved, the images
replaced, the draw state restored (and the detected family if the local view detects the unit),
then **every active status effect is reapplied** before the flame state is reset. An egg
hatching while irradiated or ensnared therefore keeps its overlays (scenario `egg-twin-effects`).

#### 1.4.2 Build Self, Protoss (0x30, every frame, before the disabled test)

"**Grow**": `step_remaining_build_time` (decrement if not 0, by 16 floored at 0
under cheat flag 2; its result is ignored); `unit_add_hitpoints(gain)`; then
`shields = min(S << 8, shields + shield gain)`.

| State | Action |
|---|---|
| 0 | Build time not 0: grow. At 0: anim 0xD on the warp anchor (stepped inline; the anchor's 0xD script is `playfram 0; wait 2; playfram 1; wait 2; sigorder 1` then a wait loop, and that `sigorder` is the signal state 1 waits for), a local sound, state 1, grow. |
| 1 | Order signal bit 0 (value 1): clear it; replace the images with the sprite's sprites.dat image (facing 0; for a Pylon 0xBD, whose Init adds the shadow 0xBF); run **iscript id** 0xC1 on the main image (`image_run_iscript_c1_then_restore_header`): header = 0xC1's, animation 0, position its Init, wait 0, return 0; one step (`warpoverlay 0; wait 1`); **only the header** is restored to the image's own script (position, wait and animation stay inside 0xC1's code); draw function 0xC (the parameter as `warpoverlay` left it); one more step (`warpoverlay 1; wait 1`). Later frames run `warpoverlay n; wait 1` for n = 2 to 0x12, then `warpoverlay 0x13; sigorder 1` and a `wait 125` loop: that signal moves state 2. State 2. No growth. |
| 2 | Signal bit 0: clear; replace the images again; anim 0x15 (WarpIn, `imgol 0xBE`: the flash); state 3. No growth. |
| 3 | Signal bit 0 (the test is `(state - 2) & signal`): clear; `complete_unit_without_placement`; `mark_overlapping_units_for_collision_recheck`; if the disabled flag is set, anim 0x18; then grow. The building is completed by then, so the grow's `unit_add_hitpoints` moves its damage flames to its hit points at once: a building damaged while warping gets its flames, with their source-8 draws, in this order step (witnessed: a Photon Cannon, Dragon's Lair frame 10721, `dlair-f10695`). Without the signal nothing, and no growth. |
| > 3 | Grow. |

No draws in the body; the scripts above make none either.

The state-3 signal is the warp flash's (`sprites.md` 6.3: draw function 0x11 ORs **1** into the
order signal). So a warping building gains hp and shields only in state 0, `bt + 1` times.

**0xAE Warp In** (`order_warp_in`, every frame before the disabled test): state 0,
on signal bit 0: clear, replace images with the sprite's image at the unit's facing, anim 0x15,
state 1; state 1, on signal bit 0: clear, cloak the unit if its type has flag 0x400000, and
activate the next order clearing flag 0x1000. Who issues 0xAE was not found.

#### 1.4.3 Power

`update_protoss_building_power`, pass 12 of `kernel.md` 3.2, runs only when the
refresh flag is set and clears it. For each active-list unit that is a **landed
building of race 2** whose owner's record type is not 3 (rescuable):

- `was_enabled` = the disabled flag (0x400) was clear.
- Powered if its type lacks flag 0x80000, or a pylon passes 1.1.4 at the unit's position. Powered:
  clear the flag; if completed and it was disabled: anim 0x1B, then if it is building something or
  upgrading (`unit_is_constructing_order_target`: order 0x1F with an incomplete
  target; `unit_is_upgrading`: upgrade not 0x3D; research is not tested) anim 0x13.
  All three animations are forced. Witnessed: a busy building repowered (`power-f5432`).
- Unpowered: set the flag; run to idle (`orders.md` 1.4 step 9); if completed and it was enabled,
  anim 0x18.

An incomplete building also gets the flag, but 0x30 runs before the disabled test so it keeps
warping; at completion it plays 0x18 (1.4.2).

**The refresh flag is set by**: a pylon's 0xA4 body (`order_init_pylon_power`); a pylon's death
cleanup (`cleanup_unit_removal_side_effects`, which also unlinks it); an ownership
change of a unit that is, at that moment, a Protoss landed building (`unit_changing_player`); trigger unit moves, map load, and a site that the engine reads
as the trigger Create Unit path (`create_unit_at_clamped_map_position`, after its `give_ai`;
`triggers/unit_actions.rs`). **Not** by
a building's placement or completion: a building placed in power stays enabled until some refresh.

### 1.5 Zerg

**Witnessed** on `anthem-long` (Anthem ZvP, every dump from game start to frame 2400): a Spawning
Pool from frame 1552 (1.5.1 to 1.5.4 up to state 4, the Drone's placement forced, its transform
and `M / 10` hit points) and an Extractor from frame 1824 (the Drone stepping onto the geyser, the
geyser conversion with the Drone removed, the 0x159 image put back after the construction image,
and state 1 freeing it), then that Extractor canceled at frame 1921 (1.5.6: 75 % refund, the new
Drone given the Extractor's `previous_hp`, which is the geyser's and so clamps to the Drone's
maximum, and the Extractor's death turning
it back into a geyser, `orders.md` 1.6.1 step 5). Completion and morphs are witnessed in 1.5.5,
a non-Extractor cancel in 1.5.6.

#### 1.5.1 Drone Start Build (0x19, gated)

Issue 0x46 at the order target immediately, then queue 0x1A at the same point (`clear = false`).

#### 1.5.2 Drone Land (0x46, gated) — `order_drone_land`

**Fail** below means: a UI notification; remove a queue head of 0x1A; issue the return-to-idle
order immediately.

- **State 0**: move target `(target.x, target.y - 7)`; on success state 1. A computer's Drone whose
  move is refused for a transport (`computer-ai-towns.md` 3.8) has Pick Up (0x60) current by then,
  left in state 0 (`c4342` f60436).
- **State 1**: `r` = reached state; 0: nothing. Placement (1.1.6, `force = 1`) on the queued type,
  at the target less half its placement box, divided by 32 rounding toward 0.
  With nothing queued (a targeted 0x46) the placement is 3 off the map (a tile below 0 or past
  the map's size), 7 off the Drone's pathing group, and otherwise 0; the general test below
  follows. A Drone Build with nothing queued stays marked.
  - **Extractor (0x95) and `r == 1`**: placement nonzero: fail. Else the geyser at the target tile
    (point query as 1.3.1 step 7); found and `unit_is_within_distance_of_unit(drone, 32, geyser)`:
    ground flag off, elevation + 1, `issue_order(0x96)` and `issue_order(idle)` (`clear = false`),
    move target = target, and on success unit flag 0x1000 and state 2. No geyser or too far: the
    general test below.
  - Placement nonzero or `r == 2`: fail.
  - **General**: within 128 of the target (`unit_position_in_range`), else fail. Move target =
    target; on success, or with status flag 0x1000 or 0x2000 set (`unit_is_flag_0x3000_clear`
    false): freeze the shadow
    (`set_last_image_flag4_if_drawfunc10`), unit flag 0x1000, state 2.
- **State 2**, when `r != 0`: shadow y offset 0 and unfreeze. `r == 2`: notification, drop a 0x1A
  head, shadow offset 7, prepend 0x96, activate the next order clearing 0x1000. Else with a 0x1A
  head: `move_unit(target)` and activate it (clearing 0x1000). Otherwise shadow offset 7, prepend
  0x96, activate.

#### 1.5.3 Drone Build (0x1A, every frame) — `order_drone_build2`

**Abort** = shadow y offset 7, prepend 0x96, activate the next order clearing 0x1000.

1. Position not exactly the order target: abort.
2. Placement (1.1.6, `force = 1`) at the drone's own position for the queued type; then x and y
   equality again; then `check_unit_resources_and_supply(player, type, 1, 1)`. Any failure: abort
   (placement failures also notify).
3. `spend_cached_resources`; drop a carried powerup (it is moved back to its origin at the end).
4. **Not an Extractor**: completed counters −1 for the Drone (`player_unit_counters_apply_negative_one(drone, 0)`),
   clear its completed flag, **`transform_unit(drone, type)`** (2.4), computer-AI bookkeeping,
   `initialize_zerg_building_construction` (below).
5. **Extractor**: the geyser conversion (2.5); none: shadow offset 7, freeze, facing target
   `(x, y - 7)`, prepend 0x96, activate (no refund: resources are already spent). Else: AI
   bookkeeping, `kill_unit_without_death_animation(drone)`,
   `initialize_zerg_building_construction(extractor)`, insert image 0x159.

**`initialize_zerg_building_construction`**: stop creep recession at the building
(`creep.md` 3.5); buttons; `switch_construction_image(unit, true)`; **hp = `M / 10`** (unsigned);
issue 0x2D immediately; `build_queue[current] = 0xE4`.

#### 1.5.4 Zerg Build Self (0x2D, every frame) — `order_zerg_build_self`

`Q` = the queued type if it is a morph result (0x84 Lair, 0x85 Hive, 0x89 Greater Spire, 0x90 Spore
Colony, 0x92 Sunken Colony: bits 0x5023 from 0x84), else the unit's own type. "**Step**":
`step_remaining_build_time`, then, unless `Q` is a morph result, `unit_add_hitpoints(gain)`.

| State | Action |
|---|---|
| 0 | `remaining < (bt(Q) * 3) >> 2` (unsigned) → state 1; step. |
| 1 | An Extractor frees one image 0x159; anim 0xD; state 2; step. |
| 2 | `remaining < bt(Q) >> 1` → state 3; step. |
| 3 | anim 0xE; state 4; step. |
| 4 | `remaining == 0` → state 5; step. |
| 5 | anim 0xF; state 6; UI notification; step. |
| 6 | On order signal bit 2 (value 4, from the script): clear it; for a morph: `h = hp`, set the completed flag, completed counters −1, clear it, `transform_unit(unit, Q)`, `hp = max(0x100, M(Q) - M(previous type) + h)` via `unit_set_hp`, build time 0. Then `complete_unit_without_placement`; stop creep recession; anim 0xF; `place_creep_spreading_unit(Q, x, y)` (`creep.md`). No step. |
| > 6 | Step. |

#### 1.5.5 Building morph (0x2B, gated) — `order_building_morph`

`Q = build_queue[current]` (the command put it there, `commands.md` 4.8).
`check_unit_resources_and_supply(player, Q, 1, 1)` failing: `issue_order(return-to-idle,
clear=false)` and return; **0x2B stays the current order and retries at each gate**, queueing (and
trimming) the idle order each time. Passing: spend; clear the completed flag **without** touching
the counters (the old type stays counted as completed until 1.5.4 state 6 settles it); buttons;
`switch_construction_image(unit, true)`; `remaining_build_time = bt(Q)`; issue 0x2D immediately
(activation runs `orders.md` 1.4 step 9 on the old animation); then anim 0xD.

Hp does not grow during a morph; at completion it gains `M(Q) - M(old)`.

The command (`recv_building_morph`) refuses a selection of more than one unit before
anything else. Completion (1.5.4 state 6 on a morph result): `h = hp`; completed flag on,
`apply_a(-1, score 0)`, flag off; `transform_unit(unit, Q)`; `unit_set_hp(max(0x100, M(Q) -
M(previous type) + h))`; build time 0; then the common tail.

**Witnessed** every frame by `anthem-f2700`: a Spawning Pool reaching state 5 at frame 2792,
state 6 at 2793 and completing at 2799 (`complete_unit_without_placement`, AlmostBuilt, no creep
for a type that requires it); a Hatchery's Lair morph from frame 5211 (0x2B, its construction
image, 0x2D without hit point growth) reaching state 5 at 6713, state 6 at 6714 and becoming a
Lair at 6720 with the hit points above, its larva and creep timers restarting and its completion
creep laid. `anthem-long` is exact through frame 9000 around them.

#### 1.5.6 Canceling a Zerg building — `cancel_unit_construction`

Reached from `cancel_unit` for an incomplete Zerg landed building (`production.md` 1.6, which also
covers the Terran and Protoss cancel: 75 % refund, then `kill_unit`). Refunds are
`refund_unit_cost_to_player`, 75 % (`production.md` 1.1).

- **A morph** (incomplete, `Q` a morph result): `refund_unit_cost_to_player(player, Q)`;
  `build_queue[current] = 0xE4`; `h = hp`; completed flag on, completed counters −1, flag off;
  `complete_unit_without_placement` (counters back, finished image, hp to maximum); `hp = h`;
  anim 0xF. The unit stays its old type. Witnessed: a Lair morph canceled, Fighting Spirit 2v2 frame
  10462 (`fs2v2-long`).
- **A new building**: `h = previous_hp << 8` (the Drone's integer hp, 2.4);
  `refund_unit_cost_to_player(player, type)`; the score counters undo the Drone's production:
  unit score (game + 0x2DE4[player]) −= the `u16` read from the Drone's entry
  of the build-score column and units produced (game + 0x2D54[player])
  −= 1 (`production.md` 1.1).
  - **Extractor**: `create_unit(0x29, extractor position, player)`; on success
    `complete_unit_without_placement` (no placement search) and `hp = h`; then `kill_unit(extractor)`
    either way (it becomes a geyser, 2.5).
  - **Otherwise**: lone sprite 0xB6 at the position, elevation + 1, its visibility from the tile
    (`update_visibility_point`); **`transform_unit(unit, 0x29)`** back into a Drone in the same
    slot; `reassign_transformed_building_ai` (a computer's building record goes back
    to its town's pool, the town keeping the unit as main building, and the Drone joins the same
    town, `c4342` by f58040); `complete_unit_without_placement` (the Drone stays at the building's
    center); shadow image y offset 7 (`sprite_set_shadow_image_y_offset`); issue 0x96
    immediately; queue the Drone's units.dat return-to-idle order (`clear` false); `hp = h`; start
    creep recession with the building's type at the Drone's position
    (`add_creep_tiles_in_region(type, x, y, false)`, `creep.md` 3.4). Witnessed at Anthem frame 13347
    (`anthem-long`, exact through 13900).

#### 1.5.7 Build Nydus Exit (0x2E, gated) — `order_build_nydus_exit`

The Build command (`commands.md` 4.5) gives a canal its 0x2E at the exit's center with no cost
test (`issue_build_order`: a Nydus Canal with 0x2E is issued at once). The body:

1. Placement (1.1, row 0x2E of 1.1.6) at the order point less half the **canal's** placement box,
   divided by 32. Nonzero: a local notification and begin next.
2. `create_unit(0x86, order target, canal's player)` (one draw, `unit-creation.md`). Failure: a
   local message and begin next.
3. `switch_construction_image(exit, true)` again (its images are freed and made anew, so image
   slots move), **hp = `M / 10`**, issue 0x2D immediately (1.5.4 builds it like any Zerg
   building), buttons 0xE4, `stop_creep_disappearing_at_building` (`creep.md` 3.5).
4. The two canals' +0x128 point at each other (`unit_set_nydus_partner`), then begin next.

A canal with a partner cannot be canceled (`production.md` 1.6 step 1), so neither can its exit
under construction, and its 0x2E requirement fails (`production.md`, op 0xFF0D). Witnessed by
`nydus3-f18445`: an exit placed at frame 18453, completed at 19061, and the units carried through
it from 22359 (`unit-modes.md` 1.8); and by `nydus-f27150` (an exit placed at 27285).

### 1.6 Add-ons

#### 1.6.1 Place Add-On (0x24, gated) — `order_place_addon`

The command lands the builder at the builder's center for the add-on (`commands.md` 4.5) and records
the add-on type (+0x110).

- **State 0**: if that type is not an add-on (the low byte of its units.dat flags lacks 0x2),
  return (the order stays). The type is the `u16` at +0x110 (`unit_get_build_addon_unit_id`)
  whatever the unit: a building's add-on type, a worker's harvest target x, the low
  half of a Carrier's or Reaver's first child in flight, 0 for other units. A type of 0xE4 or more
  has no row in the flags table: the engine gives the game's answer for the types whose value it
  can know, and marks the rest, a type it cannot know and a unit that is no building passing the
  test. Witnessed with types that are no add-on: scenario `build-0x24`.
  Not landed:
  issue 0x47 at the target immediately, queue 0x24 (`clear = false`), return. Landed but not at the
  target (`unit_position_in_range(.., 0, ..)`): issue 0x48 immediately, queue 0x24, return.
  Otherwise move target = target; on success state 1, **and state 1 runs in the same call**
  (witnessed: Pole Star frame 6325, `polestar-f6295`: a Machine Shop created, paid for, and the
  Factory back in its idle order with order wait 0, one frame after the command).
- **State 1**, at the move target: the order target becomes the add-on's center,
  `x = target.x - pw_b / 2 + pw_a / 2 + ax`, `y = target.y + ph_a / 2 + ay - ph_b / 2`, with `b`
  the builder, `a` the add-on and `(ax, ay)` units.dat's add-on position for `a`. Then resources and
  supply (fail: next order); placement at tile `(x / 32 - pw_a / 64, y / 32 - ph_a / 64)` (1.1.6;
  fail: next order); `create_unit(a, x, y)` (failure: an error message and return, leaving the
  shifted target and state 1: the shift is applied again at the next gate); `spend`; the builder's
  return-to-idle order immediately; secondary order 0x25 if changed, secondary target = add-on;
  issue 0x2C to the add-on immediately; `addon.related = builder`.

#### 1.6.2 Build Add-On (secondary 0x25, every frame) — `order_build_addon`

Nothing while the builder is disabled. With add-on `A`: a landed builder runs `step_train(A, A's
gain, false)` and, once `A` is completed, notifies and links (1.6.3). A lifted builder cancels an
incomplete `A` (`cancel_unit`). Either ending, or no `A`: add-on type 0xE4, the computer AI's init
order for an AI unit, secondary order 0x17.

#### 1.6.3 Add-on links

- `link_building_to_addon(b, a)`: `b.addon = a`; `unit_changing_player(a, b.player)`
  and its subunits; then the sprites of `a` and its subunits go to `b.player` too
  (`apply_to_unit_and_subunit_chain`), even when `b.player` is 11; anim 0x11 on `a` (with the
  iscript unit context `a`, then restored). The tail would hand a Nuclear Silo's missile (+0x128)
  to `b`'s player too, but it tests `b`, not `a`, for the silo type; `b` is never a silo, so the
  missile keeps its owner.
  - What this means: when a player takes a neutral add-on and later leaves it, the add-on is
    neutral again (player 11) but its sprite stays that player's. The game picks a player 11
    unit's side by its sprite's owner (`units_are_enemies`, `combat-orders.md` 1.2), so that
    player's enemies attack the add-on. When a neutral building takes an add-on, the sprite turns
    neutral, and nobody attacks it.
  - Witnessed by capture: a landing. On `muzzle-long` (`tvt-muzzle-flash-b13515.rep` of
    `testdata/games`), a Factory lands beside a map's neutral Machine Shop at frame 5204 and
    takes it, and the Machine Shop's sprite is that player's from then on. The Factory lifts off
    at 7354, and at 7553 the turret of an idle Goliath of that player's enemy goes to Turret
    Attack on the Machine Shop, though no command tells it to.
  - Witnessed in SC:R (no capture):
    - A building finishing beside an add-on. On a test map, a Starport built beside a neutral
      Control Tower takes it; after the Starport lifts off, a computer enemy attacks the tower.
    - A neutral building at map start. On a test map, a player's Control Tower placed beside a
      neutral Starport starts the game neutral; after the Starport is destroyed, that player's
      enemies leave the tower alone. When the Starport is the player's own instead, they attack
      it.
    - A neutral building on a landing. A player's Starport, given to player 11 as it lands beside
      a tower the player had left, takes it; after the Starport is destroyed, the enemies leave
      the tower alone.
    - For contrast, giving a Starport and its tower to player 11 (Give Units to Player) keeps the
      tower's sprite, as `set_unit_player` does: after the Starport is destroyed, the enemies
      attack the tower.
  - The step is in the function itself, so the Create Unit and Move Unit triggers, which also
    call it, take it too *(not witnessed)*.
- `find_matching_addon(b)`: a border query over `b`'s placement box grown by 32 on
  each side (`[x - pw/2 - 32, y - ph/2 - 32, + pw + 64, + ph + 64]`, 16-bit); the first unit that
  is an add-on, owned by player 11, whose type's parent (`find_matching_unit_for_addon`) is `b`'s
  type, and whose placement top-left minus its add-on position lands in `b`'s placement top-left
  tile. Run when a Terran building completes (1.3.3) and when it lands (1.7.2).
- On lift-off the add-on is detached: `cancel_addon_construction_and_make_unit_neutral`
  (cancel its construction if it is building one, owner 11, secondary order 0x17
  unless it is a hallucination), the link cleared, anim 0x12 (LiftOff) on it with the add-on as
  the iscript unit (`order_liftoff`). Witnessed: a Command Center lifting off its
  Comsat Station in a legacy 8-player melee, frame 10879 (`ffa8-long`).

### 1.7 Lift-off and landing

#### 1.7.1 Lift-off (0x48 every frame, then 0x4A gated)

The command issues 0x48 at `(x, y)` and queues the idle order at `(x, y - 42)`
(`commands.md` 4.7). Witnessed on Pole Star (`polestar-f4395`): a Barracks lifting off at frame
4563 and flying through 4598.

**0x48** (`order_liftoff`), **every frame**, for a landed building of a
flying-building type (units.dat special flag 0x20):

1. Detach the add-on (1.6.3), if any. A building that can rally sets its **rally unit** to itself
   (the rally position is untouched).
2. **`end_collision_tracking`**, still landed: finder removal and footprint flag 0x08000000
   cleared.
3. Flags: clear 0x2 (landed), set 0x10000, clear 0x20000 and set it again unless the type is a
   subunit; `reset_unit_movement` (ground pather bit still 1); sprite elevation 12 (the sprite
   byte only); `unit_set_air_flag(1)`: flag 0x4, then `reset_unit_movement` again (pather bit 0).
4. **`begin_collision_tracking`** as an air unit: finder reinsertion; the repulse registration
   returns at once for a building type, so no draw (`unit-finder.md` 2.3 step 4).
5. Freeze the shadow (flag 0x4 on the **last** image if its draw function is 10);
   facing target `(x, y - 42)` (written alone); an Infested Command Center (0x82) starts creep
   recession (`update_creep_spread_for_unit`).
6. **Order = 0x4A, written raw** (state, wait and flags unchanged). `step_order` then reaches its
   order-wait gate and re-reads the order, so 0x4A's state 0 can run in the same frame.

Otherwise (not landed, or not a flying type): queue the idle order if the queue is empty, and
activate the next order clearing 0x1000.

**0x4A** (`order_lifting_off`), gated:

- **State 0**: wait until the facing target equals the position or the movement direction equals
  `xy_direction(position → facing target)`. Then, and in **state 1**:
  `set_unit_move_target_position(x, y + last_image.y_offset - k)`, `k` = 7 for a worker, else
  0x2A (`sprites.md` 5.2; `y_offset` signed; the move target is clamped to the map, the facing
  target is not); state 2.
- **State 2**: anim 0x12 (forced, stepped inline); state 3; lift-off dust (below); top speed
  0x100 and `flingy_set_speed(0x100)` (next and current speed with the velocity; acceleration
  untouched); fall into state 3.
- **State 3**: at the move target and order signal bit 0x10 (`sigorder 16` in the LiftOff
  script): clear it; a non-building type gets its buffed top speed back (**a building keeps
  0x100**); shadow y offset `k` (last image, draw function 10 only); unfreeze; activate the next
  order clearing 0x1000 (the queued idle order at `(x, y - 42)`).

**Lift-off dust** (`resolve_unit_liftoff_dust_overlay`), if images.dat's lift-off
dust column is set for the main image: two passes of `sprite_apply_image_overlay_offsets`
over the main image's lift-off LO table (kind 4, `sprites.md` 5.1): entries 0..=8,
then 0x10..=0x18 flipped. Each entry `i` that is not (0x7F, 0x7F) after the flip negation makes
lone sprite `0x143 + (i - first)` (0x143..=0x14B in both passes) for player 0 at the **sprite's**
position plus the entry, elevation = the building sprite's elevation + 1 (13 at lift-off), its
visibility mask from the tile, and in the second pass every image flipped
(`sprite_set_all_images_horizontal_flip`: per image not yet flipped, flag 0x2 set,
draw function 0x11's parameter set to 0x230, special offset refreshed; no frame recompute). No
draw.

While flying the building runs the Flyer movement state with no repulsion: every repulse step
returns at once for a building type, so a lifted building never draws for repulsion.

#### 1.7.2 Land (0x47, every frame) — `order_building_land`

- **Landed already**: issue 0x48 immediately, then queue 0x47 with the same target and the idle
  order (`clear = false`).
- **State 0**: move target `(target.x, target.y - last_image.y_offset)` (signed byte); state 1.
- **State 1**, at the move target: placement of its own type at the footprint of `target`
  (1.1.6). Fail: notification, remove a 0x24 queue head, activate the next order. Pass: **set the
  occupied flag (0x08000000) over the footprint now** (`set_unit_placement_tile_flag`,
  reserving it), is-landing = 1, move target = target, freeze the shadow, unit flag
  0x1000, top speed and speed 0x100, state 2.
- **State 2**: wait for the facing test of 1.7.1; then anim 0x11, state 3, and fall into state 3.
- **State 3**, at the move target with signal bit 0x10: clear it; clear the reserved flag;
  `end_collision_tracking`; flags: clear 0x10000 and 0x20000, set 0x2; `reset_unit_movement`;
  elevation 4; air flag cleared; `move_unit(target)`; **`begin_collision_tracking`** (landed: sets
  the footprint); shadow y offset 0, unfreeze; landing dust; is-landing = 0. Then:
  1. **Crush pass**: a border query over its collision box
     (`find_first_unit_in_rect_matching`, `landing_kill_footprint_candidate`, which
     always continues): each unit other than itself that is **not an enemy** is killed
     (`kill_unit`) if it is burrowed, or if it has no eligible right-click action and can attack.
     Enemies are never killed here.
  2. **Queue**: a head of 0x06 (Move) or 0x31 (Follow) gets 0x48 inserted before it
     (`insert_order_before_without_target`: no target, fow 0xe4, the AI highlight limit only), so
     the activation in step 4 lifts off again and then takes the move. Otherwise
     every queued order is removed from the tail, except a 0x24 head; an empty queue then gets the
     idle order immediately.
  3. **Blocked pass**: a second border query; any unit other than itself, not dying (order not 0),
     with no eligible right-click action and able to attack (enemy or not) makes it issue 0x48
     immediately and queue the idle order.
  4. Activate the next order clearing 0x1000; adopt a matching add-on (1.6.3).

Details from a second reading: state 0's move target goes through `set_unit_move_target_position`
(so the facing target follows); state 1 runs the placement of 1.1.6 with include-invisible set;
in state 3, `unit_set_air_flag(0)` resets the movement again after the elevation write, the
shadow y offset and unfreeze touch only a last image drawn as a shadow (draw function 10), and
the landing dust is the lift-off dust's chain (1.7.1) with images.dat's landing column, LO kind 3,
the sprite position after `move_unit`, and elevation 4 + 1 = 5. Because state 1 set unit flag
0x1000, the immediate idle order of step 2 is only queued; step 4 activates it.

Witnessed (`polestar-f4595`): the Build command's land path (`commands.md` 4.5) at frame 4598
and states 0 and 1 in flight through 4713; the touchdown frame by frame in `polestar-f5095`
(every frame 5095 to 5200): states 1 to 3, the reservation, the Landing animation and its
signal, the landed flags, elevation, footprint, shadow, landing dust, the queue fix-up and the
idle order (no units under the footprint, no add-on).

## 2. State

### 2.1 Per unit

| Field | Offset | Width | Notes |
|---|---|---|---|
| build hp gain, build shield gain | 0xEC, 0xEE | `u16` | 1.2 |
| remaining build time | 0xF0 | `u16` | 0 means done |
| previous hp | 0xF2 | `u16` | integer hp before the last type change, 0 → 1 |
| previous unit id | 0xCC | `u16` | set by a type change |
| build queue, current slot | 0xDC, 0xE8 | `u16 × 5`, `u8` | 0xE4 empty |
| related | 0xC0 | unit | building ↔ its SCV; add-on → its builder |
| add-on, add-on type being built | 0x108, 0x110 | unit, `u16` | `UnitBuilding` |
| is landing | 0x117 | `u8` | 1 during a landing's descent |
| repair timer | 0x120 | `u16` | SCV only (`UnitWorker1`) |
| order signal | 0x6B | `u8` | values 1 (warp), 4 (Zerg completion), 0x10 (landing, lift-off) |

### 2.2 Global

- The pylon list and the power-refresh flag (`kernel.md`).
- The pylon field mask, `HW`, `HH`: derived once from rules data.
- The placement tile-state array and `ai_building_placement_worker`: scratch.

### 2.3 What a type change keeps

`transform_unit` → `transform_unit_preserving_sprite_state` →
`transform_unit_reinitialize`, in order:

1. If not hidden, `end_collision_tracking` (finder removal, footprint cleared).
2. All-units counters −1 for the old type; completed counters −1 if completed.
3. Save order, order state and order target. `previous_unit_id = old type`;
   `previous_hp = hp >> 8` (0 → 1).
4. Destroy the sprite (if it has images); free the path.
5. **`initialize_unit_type(unit, new type, x, y, player)`**: new sprite and image with Init inline
   (draws), flingy from the rules, **`unit_specific` (0x108..0x127) zeroed**, shields full (then
   1.2), energy a quarter of maximum, elevation and flags from the rules, building tech/upgrade
   bytes 0x114, 0x115 = 0x2C, 0x3D, path and movement state cleared, flame state, remaining build
   time = `bt` (0 → 1), both gains, speed.
6. Clear the disabled flag. **Hp = `((M_new >> 8) * (old hp >> 8) / (M_old >> 8)) << 8`**
   (signed 32-bit), then 0 → 1 (raw); **`M_old >> 8 == 0` gives 0x100** (a turret's, whose
   maximum is under one point; `unit-modes.md` 1.12).
7. Unit flag 0x1000 from the saved order's `interruptible` column; 0x2000 cleared. A landed building
   gets `build_queue[current] = 0xE4`. Order, state and target restored.
8. All-units counters +1, completed counters +1 if completed; selection and draw state restored.
   The draw state includes the old sprite's **visibility mask**, put on the new sprite
   (witnessed: a converted geyser seen only by its builder's player, frame 3777), and the old
   sprite's **player byte**, not the unit's: an Egg given to player
   11 by a leave hatches under its first owner's sprite player (witnessed: fs2v2-f10745 frame
   10802).
9. Back in `transform_unit`: an invisible building drops its invisibility (secondary order 0x17);
   the position is clamped to the new type's extents (`move_unit` if it changed);
   `begin_collision_tracking` if not hidden; the subunit is reinitialized; status overlays
   reapplied.

**Kept**: slot, player, position, order and queue, status timers, `unit_specific2`
(0x128..0x13F: resource amount, hatchery larva side weights, worker gather links). **Cleared**:
`unit_specific` (add-on link, research, larva timer 0x116, creep timer 0x118).

Consequences:

- **Lair and Hive keep the Hatchery's larva weights** (witnessed: the Lair of `anthem-f2700`,
  1.5.5). Their larva and creep timers restart at 0 at morph completion.
- A Refinery, Extractor or Assimilator keeps its geyser's resource amount, and back.
- A Drone that becomes a Hatchery leaves its 0x128 bytes (`UnitWorker2.harvest_target`, a pointer)
  as the new Hatchery's larva weights. They are always zero by then, because leaving mining or
  waiting clears the harvest target before any later order runs (`placement.md` 1.7).

### 2.4 Drone to building

Sequence: completed counters −1 (Drone), completed flag off, `transform_unit` (2.3: footprint and
finder removal as a Drone, reinsertion as the building, which sets the occupied flag; hp scaled,
then `M / 10` in `initialize_zerg_building_construction`), 0x2D. The Drone's supply leaves through
the all-units counters in 2.3 step 2. The Drone's integer hp is kept in `previous_hp` for a cancel.

### 2.5 Gas buildings

`build_refinery(builder, type)`, the Terran path's inline copy doing
the same:

1. The geyser: the builder's order target unit if it is 0xBC, else the point query of 1.3.1 step 7.
   None: return null.
2. Completed counters −1 for the geyser (`apply_negative_one(geyser, 1)`); clear its completed flag.
3. `unit_changing_player(geyser, builder's player)` (counters move between players; no power
   refresh, since the unit is still a geyser), then the sprite player byte of it and its subunit
   chain (`apply_to_unit_and_subunit_chain`), which step 4 then carries over.
4. `transform_unit(geyser, type)` (2.3): same slot, resources kept.
5. Buttons; insert image 0x159; **hp = `M(type) / 10`** (unsigned).

Witnessed for a Refinery (frame 3776) and an Assimilator (4523; its images are then replaced by
the warp anchor and 0x158, 1.4.1).

The reverse, on death, is `orders.md` 1.6.1 step 5. When the dead unit is an Assimilator its
ownership change refreshes power (1.4.3).

## 3. Ordering and RNG

### 3.1 Draws

| Source | Where | When |
|---|---|---|
| 9 | 1.3.3 state 4 | x then y over the sprite box; then x then y over the inner box only if the first point is pathing-blocked |
| 0xA | 1.3.3 state 7 | once per turn-to-face, for the order timer |
| creation | `create_unit` for every new building and the add-on; the Drone on an Extractor cancel | `unit-creation.md` 2 |
| iscript | every animation started above; images created or replaced (warp anchor, 0xC1 script, construction image switches, `initialize_unit_type` on a type change) | per script |
| kill | landing (1.7.2) and the Extractor path kill units | their Death animations |

No draw in placement, power, repair, growth, the Probe and Drone orders, morph or cancel bodies
beyond the scripts they start.

### 3.2 Order within a frame

- A new Terran building's 0x2C activates when the SCV places it; its body runs when the building is
  stepped this frame (a building is inserted at the second position of the active list, so after
  the SCV if the SCV is not the head, `kernel.md` 3.3).
- The SCV's progress runs inside the SCV's order step: a building's hp and time change at the SCV's
  position in the active-list walk, not the building's.
- The 0x96 queued by an SCV or a Drone runs before whatever the worker does next.
- Power is refreshed once per frame at most, after every unit's body (pass 12).

## 4. Observability

- Hp, shields, remaining build time, order state, order timer and both gains are synced; build
  progress is visible in captures through all of them.
- An SCV's wander point and order timer feed movement and the RNG; they cannot be skipped while an
  SCV is constructing.
- The Terran 0x2C body only changes state at four hp thresholds; Protoss and Zerg growth is linear
  with a clamp and only the state transitions need the frame they happen (`subsystems.md` lever 2).
- The disabled flag is read by `step_order` (`orders.md` 1.5) and secondary orders.
- The placement scratch array and result codes other than 0 are UI only.

## 5. Limits and failure

- Placement scratch: a row holds a footprint of up to 8 × 6 tiles, and a larger one has no defined
  result; no stock building is larger.
- A failing `create_unit` after the cost is spent (SCV, Probe) leaves the cost spent; the SCV still
  has 0x96 queued.
- 0x2B retries forever while the player cannot pay (1.5.5).
- 0x24 with a failed add-on creation drifts its target on every retry (1.6.1).
- The build hp gain is truncated to 16 bits; with stock data it never overflows.
- Fog tests are disabled for players whose record type is not 2 (1.1).

## 6. Differences from OpenBW (1.16.1)

- **Synced placement entry** is `update_building_placement_state` with a builder substitution for
  the computer AI; OpenBW has one `can_place_building`.
- **Fog applies only to human-typed players** in SC:R (1.1).
- **Creep on fogged tiles** (pass B): SC:R tests creep on fogged tiles only with `force` (Drone
  orders) and always on visible ones; OpenBW tests always when `check_invisible_tiles` is false and
  only on visible tiles when it is true. The two agree when the footprint is visible.
- **Beacon exemption**: SC:R exempts beacon types 0xC2..=0xC7 from the terrain mask on tiles with
  bit 31 set; OpenBW's condition exempts every other type on such tiles instead. Not melee.
- **Result code 1 versus 4** for invisible blockers: UI only.
- **SCV**: SC:R has no immovable test before building and handles reached-state 2 (flag 0x80000) by
  giving up; OpenBW does the reverse. Otherwise the arrival checks, payment timing, 0x96 queueing,
  the construction loop states, both draw sites and their ranges match.
- **Probe, warping, Zerg build self, morph completion hp** match OpenBW, with SC:R growing in the
  order time, hp, shields.
- **Drone Build** checks placement before the position test (OpenBW the reverse); the failure
  action is the same.
- **Building morph** issues 0x2D (activation, run to idle) before starting anim 0xD; OpenBW starts
  the animation first. Possibly observable *(inferred)*.
- **0xAE Warp In** has a body; OpenBW has none.
- **Gas buildings**: SC:R converts the geyser in place through `transform_unit`, keeping slot and
  resources; OpenBW's `build_refinery` matches in effect *(not compared line by line)*.
- **Lift-off, landing, add-ons, repair, Zerg cancel** were read from the binary only; OpenBW was not
  compared state by state.

## 7. Design notes

- Placement is a pure function of tile flags, the finder, the pylon list and fog bits; it can be one
  function taking the six flags as a small struct.
- Construction growth is linear with a clamp; a Protoss or Zerg building can be represented by its
  start frame and evaluated on read, waking only at the state thresholds. Terran growth is driven by
  the SCV and has to stay eager while one is attached.
- The power refresh is rare; an index of Protoss landed buildings per player avoids walking the
  whole active list.

## 8. Open questions

- What a Terran building's death does to its constructing SCV (the `unit_death_cleanup` worker
  case, `orders.md` 1.6.1) was not read here.
- Which units carry flag 0x20000 (can move) while burrowed, which decides whether burrowed units
  block add-on placement.
- Who issues 0xAE. The engine has no body for it and marks a game that reaches it inexact.
