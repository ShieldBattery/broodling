# Placement

Placement decides where a unit appears: a trained or map unit leaving its hidden state, a unit
unloaded from a transport, a larva next to its hatchery. It also covers the tile footprint a
building marks, and the starting-location clear. Every search here is deterministic and makes no
draws, but its result depends on unit finder order (unit-finder.md), on tile flags and on terrain.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*. Function names are the Binary Ninja database's.
**Witnessed** by the frame-0 comparison (`unit-creation.md`, Status) on three captures: the
near-point and ring search for every starting worker and the Overlord, the jump of 1.6 on the
right side, the larva position (1.7), the footprints (1.8), the start-location rectangle (1.9) and
showing (1.10). Later captures witness the weights (1.7, `anthem-long`), the start-location clear
(1.9, `ffa7-long`), a failed placement at a Nydus exit (scenario `nydus-no-room`) and powerups
(scenarios `ctf`, `powerups`), and every capture's exact unit positions exercise the searches as
play reaches them. Unit ids and flags are given in hex as the game uses them. `W` and `H` are
the map width and height in pixels.

## 1. Contract

### 1.1 Terrain fit

`unit_type_can_fit_at_position(type, x, y)`, with `x`, `y` signed 16-bit and the
type's collision extents `left, top, right, bottom` signed 16-bit:

1. **Bounds.** Fails unless `x >= left`, `x + right < W`, `y >= top` and `y + bottom < H`. There is
   no 32-pixel margin at the bottom here, unlike the other checks below.
2. **Point walkability** at `(x, y)` (`is_walkable_position`), from the flags of the
   tile `(x / 32, y / 32)`:
   - creep (0x00400000): walkable;
   - else partially walkable (0x20000000): the walkable bit (bit 0) of the minitile
     `((x / 8) & 3, (y / 8) & 3)` of the tile's megatile;
   - else the walkable flag (0x00010000).
3. **Clearance.** The type's box centered at `(x, y)` must not cross a terrain contour
   (`dynamic_pathing_position_is_clear`, after
   `set_pathing_collision_bounds_for_unit_id_or_size`). This is a binary search into
   each of four sorted contour-edge arrays, one per box side, testing the edges that could reach the
   box. `docs/spec/pathfinding.md` owns the contour data (1.1) and has the exact test (1.8.2). The
   arrays are built at map load (`build_map_pathing_state`, called only from
   the MTXM reader) and nothing writes them afterwards (pathfinding.md 1.1), so this step never
   sees buildings or other units.

### 1.2 Playable box

Several steps below ask whether a unit's collision box at a candidate position is inside the
**playable area**: `box.left >= 0`, `box.right < W`, `box.top >= 0` and `box.bottom < H - 32`, with
`box = (x - left, y - top, x + right, y + bottom)`, inclusive edges.

### 1.3 Blockers

`unit_blocks_placement_candidate(candidate, placed)` decides whether a unit already
on the map blocks the unit being placed:

1. **Never** if the candidate has no sprite, or its order is 0x00 (Die) with order state 1, or
   either unit has status flag 0x200000 (no collision).
2. **A powerup being placed** (units.dat special flag 0x800) is blocked only by landed buildings
   and other powerups.
3. **Otherwise**, production buildings block the air units they make, even though they are ground
   units:
   - 0x72 (Starport) blocks 0x08, 0x09, 0x0B, 0x0C and 0x3A;
   - 0x9B (Robotics Facility) blocks 0x45 and 0x54;
   - 0xA7 (Stargate) blocks 0x3C, 0x46, 0x47 and 0x48.
4. **Otherwise** the candidate blocks if both are air units or both are not (status flag 0x4).

The unit being placed is not excluded, so it would block itself if it were in the finder. Every
caller read places a hidden unit, which is not in the finder.

**"Free of units" at a position** means: `for_each_unit_in_area` (unit-finder.md 4.2) over the
unit's collision box at that position, with the predicate above, returns nothing. When it returns
something, the **blocker** is the first unit in area-query order that blocks.

### 1.4 Near-point search

`find_unit_placement_near_point(unit, origin, out, bounds, fallback, extra)`. It
returns 1 with `out` set, or 0 with `out` untouched. All coordinates are signed 16-bit.

1. **Bounds.** If none are given they are `(x - 128, y - 128, x + 127, y + 127)` around the origin.
   They are then clamped, in place (a caller's rectangle is modified): `top < 0` becomes 0,
   `bottom >= H - 32` becomes `H - 33`, `left < 0` becomes 0, `right >= W` becomes `W - 1`.
2. **Origin blocker** = the blocker (1.3) of the unit's box at the origin.
3. If there is one: **ring search** (1.5) with the blocker radius.
4. Else if the box at the origin is not playable (1.2): ring search with radius 8.
5. Else an **air unit** takes the origin.
6. Else a ground unit takes the origin if the terrain fits there (1.1).
7. Else, with `fallback` set, ring search with radius 8; with it clear, **fail**.

`extra` would run a further check on an accepted point, but the function it calls
(`return_false`) always answers "not blocked", so the argument has no effect.

On failure the game sets the "exit blocked" error message for the UI and returns 0.

### 1.5 The ring search

**Starting half-sizes.** `rx = ry = 8`. With an origin blocker `b` and the placed unit `u`,
`rx = b.right + u.left + 2` and `ry = b.bottom + u.top + 2` from the rules' extents, each used only
if it is greater than 8. These are extents, not the blocker's position: the first ring is sized as
if the blocker were centered on the origin.

**Rings.** Repeat:

1. **Stop and fail** if the ring is outside the bounds on all four sides at once:
   `x - rx < bounds.left`, `x + rx > bounds.right`, `y - ry < bounds.top` and
   `y + ry > bounds.bottom`.
2. Search the ring's perimeter (1.6) with corner `(x - rx, y - ry)`, width `2 * rx` and height
   `2 * ry`. The first acceptable point wins.
3. `rx += 16`, `ry += 16`.

### 1.6 One ring's perimeter

`find_unit_placement_on_rect_perimeter`, with the ring corner `(px, py)`, size
`(w, h)`, and `cw = u.left + u.right + 1`. In signed 16-bit arithmetic, `& ~7` clearing the low
three bits:

- `Lx = max(px & ~7, bounds.left)`
- `Rx = min((px + w + 7) & ~7, bounds.right)`
- `Ty = max(py & ~7, bounds.top)`
- `By = min((py + h + 7) & ~7, bounds.bottom)`
- The bottom side starts at `Bx = Lx + ((cw + 7) & ~7)` if `w > 2 * cw`, else at `Bx = Lx`.

The candidates are unit **centers**, visited in this order:

| Side | Fixed | Moving | From | To (inclusive) | Direction |
|---|---|---|---|---|---|
| 1. Bottom | `y = By` | `x` | `Bx` | `Rx` | right |
| 2. Right | `x = Rx` | `y` | `By` | `Ty` | up |
| 3. Top | `y = Ty` | `x` | `Rx` | `Lx` | left |
| 4. Left | `x = Lx` | `y` | `Ty` | `By` | down |

A side whose start is already past its end is skipped. Corners can be visited twice: the
bottom-right by sides 1 and 2, the top-right by 2 and 3, the top-left by 3 and 4.

**Each candidate**, with `box` the unit's collision box there:

1. Box not playable (1.2): step 8.
2. A blocker `b` (1.3) with collision box `bb`: **jump past it**, by a step `s` that clears the
   blocker, then, if the coordinate it lands on is not a multiple of 8 (`landing & 7` is not 0),
   adds `8 - (landing & 7)` to `s`. The correction is the same on every side, so it lands on a
   multiple of 8 only when moving right or down:
   - bottom side: `s = bb.right - box.left + 1`, landing `x + s`, moving right;
   - right side: `s = box.bottom - bb.top + 1`, landing `y - s`, moving up;
   - top side: `s = box.right - bb.left + 1`, landing `x - s`, moving left;
   - left side: `s = bb.bottom - box.top + 1`, landing `y + s`, moving down.

   The right side is witnessed on Anthem (`anthem-zvp`): the fourth starting drone, blocked at
   (3872, 3872) by the drone before it, lands on (3872, 3842), a step of 23 plus 7, not 24. The
   top side is assumed to work the same way; it is not witnessed.
3. A ground pather (pathing flag 1) whose current region's group differs from the candidate
   point's region group (`unit_can_path_to_position`): step 8. The "current region"
   is the region at the unit's sprite position, which for a hidden unit is wherever it was last
   moved.
4. An air unit takes the candidate.
5. A ground unit takes it if the terrain fits (1.1), else step 8.

The steps are taken in the side's direction. The side ends once the moving coordinate passes its
end.

### 1.7 Larva position

`find_larva_spawn_position(hatchery)`, used for starting larvae and by
`order_spawning_larva`. It makes no draws and **ignores units entirely**. When a
hatchery spawns during play (which frames, the count of three and the timers) is in `orders.md`
1.6.6.

**Weights.** Each hatchery holds four signed 16-bit side weights at unit offset 0x128: left, top,
right, bottom, in that order. They are zeroed with the rest of that field range when the unit is
created. A Lair or Hive morph keeps them: a type change zeroes only unit bytes 0x108..0x127
(`construction.md` 2.3). A Hatchery built from a Drone also keeps the Drone's bytes there, its
`harvest target` (`gathering.md` 2.1), since nothing on the morph path (`order_drone_build2`,
`transform_unit`, `initialize_zerg_building_construction`) clears them; they are
zero by then, so its weights start at 0. A worker holds a harvest target only while mining or
waiting, and the way out of either clears it before any later order runs: the 0x58 or 0x59 at
the queue head (`release_resource_gathering_and_wake_waiter` zeroes +0x128; 0x59,
zeroes +0x128..+0x13F), 0x53's release on exit, or the resource's death
(`gathering.md` 2.1).

**Test** (`larva_spawn_position_is_walkable`) for a point `p` and an outward offset
`o`, with unit 0x23 (Larva) for the bounds:

- `p` must be unchanged by clamping to the larva's move-target bounds (x to
  `left..=W - right - 1`, y to `top..=H - bottom - 33`), and its tile must have creep
  (0x00400000);
- `p + o` must also be unchanged by that clamp, and its tile must have walkable or creep
  (0x00410000) and not occupied (0x08000000).

**Search.** With `box` the hatchery's collision box, `(x, y)` its position, `hw` and `hh` half its
collision width and height (`(left + right + 1) / 2`, signed, truncating), and `best = 101`:

1. **Phase 1**, in order, each accepted only if its weight is strictly below `best`, which it then
   becomes:
   - bottom: `(x, box.bottom + 10)`, offset `(0, 22)`;
   - left: `(box.left - 10, y)`, offset `(-22, 0)`;
   - right: `(box.right + 10, y)`, offset `(22, 0)`;
   - top: `(x, box.top - 10)`, offset `(0, -22)`.
   If any side was accepted, the last accepted point is the result.
2. **Phase 2**, only if phase 1 found nothing. Each side tries its first point, then its second:
   - bottom: `(x - hw, box.bottom + 10)` then `(x + hw, box.bottom + 10)`, **with no weight
     test**; if either passes, `best` becomes the bottom weight;
   - left: `(box.left - 10, y - hh)` then `(box.left - 10, y + hh)`, if the weight is below `best`;
   - right: `(box.right + 10, y - hh)` then `(box.right + 10, y + hh)`, likewise;
   - top: `(x - hw, box.top - 10)` then `(x + hw, box.top - 10)`, likewise.
3. Nothing found: no position, no larva.

Ties go to the earlier side: bottom, then left, right, top.

**Weight updates** (`hatchery_update_larva_spawn_side_weights`), called from
`order_return_resources` when a worker returns cargo to a Hatchery, Lair or Hive
(`unit_is_morphing_hatchery`, despite its name true for the whole family): every nonzero
weight is decremented, then one side gains 25 if its weight is below 100. The side is the worker's
position against the hatchery's collision box: top if `y < box.top`, else bottom if
`y > box.bottom`, else right if `x >= box.left`, else left. Spawning a larva does not change the
weights. The box is the hatchery's collision rect at its position and the point the worker's
position (`unit_collision_rect`). Witnessed with the larvae that follow on
`anthem-long` (Drones returning to the Hatchery from frame 192, every dump to frame 1500).

**Starting larvae** (`try_spawn_starting_larva`): find a position; create unit 0x23
there; finish it without a placement search (`complete_unit_without_placement`, which
runs `finish_unit_pre` and `finish_unit_post`); link it to the hatchery; set its parent side in
its order state (`larva_set_parent_edge`: 0 if `x < box.left`, else 1 if
`y < box.top`, else 2 if `x > box.right`, else 3); register it with the hatchery's AI if there is
one. Both starting larvae get **the same position**, since nothing they test changes in between.

### 1.8 Building footprints

`begin_collision_tracking` and `end_collision_tracking` (unit-finder.md 2.3) set and clear tile
flag 0x08000000 (occupied) for a **landed building** over its placement footprint:

- `tx = x / 32 - (pw / 32) / 2`, `ty = y / 32 - (ph / 32) / 2`, size `pw / 32` by `ph / 32` tiles,
  with `pw`, `ph` the rules' placement width and height. Signed divisions, truncating.
- The flag is OR-ed in and AND-ed out with no count. Clearing one building's footprint clears
  tiles shared with another *(inferred: the write is a plain AND)*. A landed building's footprint
  is on the map; the engine skips any tile off it.
- Set when a building is created (under construction), shown or landed, or after a type change;
  cleared on removal, hiding, lift-off and before a type change. End clears the tiles even if the
  unit was not in the finder.

Readers of the flag include the larva test above, building placement and creep: creep growth
skips occupied tiles, the completion creep clears and resets the building's own footprint
around its placement, and recession skips occupied tiles (`creep.md` 3.2 to 3.4).

### 1.9 Clearing a start location

`create_starting_main_building`, for unit 0x83 (Hatchery), 0x6A (Command Center) or
0x9A (Nexus) by race. With `hw = pw / 2` and `hh = ph / 2` (signed, truncating) and the start
location `(sx, sy)`:

- `left = (sx - hw) & 0xFFE0`, `top = (sy - hh) & 0xFFE0` (16-bit);
- the cleared rectangle is `left..=left + 2*hw - 1` by `top..=top + 2*hh - 1`;
- the building is created at `(left + hw, top + hh)`.

The clear is `for_each_unit_in_area` (unit-finder.md 4.2, area-query inclusion) with
`kill_unit_in_starting_building_area`, which passes each unit to
`kill_unit_without_death_animation` and always continues. So **every unit in the finder whose box
meets the rectangle is removed, in area-query order**, the list being fixed before the first
removal. Hidden units are not in the finder and survive. Witnessed: five neutral map units
(types 0xB2, 0x5F, 0x59) standing in start footprints on a 13515 seven-player melee map, removed
at frame 0 and gone by the first capture (`ffa7-long`).

Then the building is created and finished. If the type spreads creep or requires it (units.dat
flag 0x20000), creep is set up and `try_spawn_starting_larva` runs twice.

### 1.10 Showing a hidden unit

`show_unit`, which `finish_unit_post` calls for a finished hidden unit that is not a
scanner sweep, map revealer or hangar child, and `finish_unit_pre` calls for a map
trap or door (0xCB to 0xD5) before any placement, so those are never placed (`unit-creation.md` 4.1):

1. Nothing if the unit is not hidden.
2. Clear the hidden flag on its sprite, and on its subunit's sprite.
3. **Vision**, unless the unit is 0x0E (Nuclear Missile) or its owner is 8 or above and it is not
   parasited: reveal fog around its position for its sight range (`reveal_fog_area`), with a
   player mask defined in `vision.md` 1.5 (range 1.4, shape 1.6).
4. `update_unit_visibility`.
5. `begin_collision_tracking` (unit-finder.md 2.3): finder insert, footprint, collision recheck
   marks, then **the repulse draw (source 0x25)** for an air unit.
6. `reset_unit_movement` on the unit, then on its subunit (movement.md 7.1).
7. Unlink from the hidden list, link into the active list at the second position (`kernel.md`
   3.4).

`hide_unit` is the reverse: drop references, selections and bullets' targets, end
collision tracking, reset movement, move from the active to the hidden list, hide the sprites.

### 1.11 Other placement entry points

The callers of the searches above, and the build placement test. Where one is specified
elsewhere, its row says where.

| Entry | How it differs |
|---|---|
| `finish_unit` | Only if the unit is still hidden after `finish_unit_pre` (traps and doors are not): near-point from the unit's own position, default bounds, no fallback; then `move_unit` and the subunit is counted, completed, given its type's hit points (units.dat, which a map's `UNIx` may raise; a turret otherwise keeps the 1/256 it was created with) and moved too. |
| `step_train` | A trained unit finishes through `finish_unit`; its origin is its own position, the producer's sprite position where `order_train` created it. A failed placement is not retried: the unit is canceled with a full refund (`production.md` 1.3). |
| `find_transport_unload_position` | Moves the passenger onto the transport, then near-point from there, default bounds, no fallback; specified in `unit-modes.md` 1.4. |
| `order_unload` | Also calls near-point directly; specified in `unit-modes.md` 1.5.5. |
| `find_gas_harvest_exit_position` | Three near-point call sites for a worker leaving a gas building; specified in `gathering.md` 1.6. |
| `drop_powerup` | Near-point for a dropped powerup (powerup blocker rule); specified in `special-units.md` 1.13. |
| `order_hallucination` | Near-point for each hallucination; specified in `spells-protoss.md` 1.8. |
| `move_unit_to_unit_position` | Near-point after ending and before restarting collision tracking; specified in `spells-protoss.md` 1.9 (Recall). |
| `spawn_broodlings` | Near-point for each broodling; specified in `spells.md` 3.6. |
| `order_infest3` | Near-point for the unit leaving the infested building; specified in `spells.md` 3.7. |
| `teleport_unit_through_nydus_canal` | Near-point at the exit; specified in `unit-modes.md` 1.8. |
| `trigger_move_unit_callback` | Trigger Move Unit; specified in `map-settings.md` 6. |
| `order_spawning_larva` | The larva search of 1.7 during play; `orders.md` 1.6.6. |
| Build command validity | Specified in `construction.md` 1.1: `update_building_placement_state` is the only synced test, called from the build command through `execute_build_command`, for the building and, for an add-on, again for the builder (`commands.md` 4.5), and from the build, land and add-on orders. The synced callers pass `also_invisible = 0`, so creep tests read flag 0x00400000; `check_building_placement` itself is called only from `initialize_building_placement_special_overlays` (UI) and passes 1, which tests the display-only flag 0x40000000 instead (`creep.md` 4.1). Its parts: tiles (`check_building_placement_tiles`), units (`check_building_placement_unit_collisions`, which uses the **border** query, unit-finder.md 4.1), gas (`check_gas_building_placement`). |

## 2. State

- The larva side weights, four `i16` per hatchery (1.7).
- Tile flag 0x08000000 (1.8), owned by terrain, written here.
- Everything else placement reads (unit finder, tile flags, regions, contours) is owned elsewhere.
  The searches keep no state between calls.

## 3. Ordering and RNG

- No placement function makes a draw.
- Showing a unit makes the repulse draw inside `begin_collision_tracking`, after vision and before
  the movement reset (1.10). It is the only draw on that path.
- The starting-location clear removes units in area-query order before the building is created,
  so the building's creation draws follow any draws made by the removals.

## 4. Observability

- **Where a unit appears** is observed by everything. It depends on finder order (through which
  blocker is found first), tile flags, walkability, contours and region groups.
- **Larva weights** are read only by larva placement.
- **The occupied flag** is read by larva placement, building placement and creep.
- The "exit blocked" message is UI only.

## 5. Limits and failure

- The ring search always terminates: the ring grows by 16 per step until it is past all four
  bounds. With default bounds that is at most nine rings (half-sizes 8 to 136).
- A ground unit whose origin is free and playable but does not fit the terrain fails outright
  when there is no fallback, as `finish_unit` passes. It stays hidden and unfinished.
- Arithmetic is 16-bit throughout. Maps are at most 8192 pixels across, so the ring and bounds
  arithmetic does not wrap *(inferred)*.
- A building's footprint is inside the map by construction *(inferred)*, so footprint writes stay
  on the map; the engine skips any tile off it.

## 6. Differences from OpenBW

- **The origin's playable test** in OpenBW (`is_in_bounds`) allows `box.right == W` and
  `box.bottom == H - 32`. SC:R rejects both and goes to the ring search. Inside the ring both use
  the strict test.
- **The `extra` argument** and its stub check have no OpenBW counterpart and no effect.
- **The repulse draw on showing** lives in `begin_collision_tracking`, so it happens whenever an
  eligible air unit starts collision tracking, not only on finishing.
- Everything else compared matches: the bounds clamp, the blocker predicate including the
  production-building pairs, the blocker radius, the ring termination, the perimeter corners,
  side order, offset of the bottom side, jump arithmetic, the region-group check before the
  air/terrain check, terrain fit, both larva phases and tie order, the weight update, the parent
  side, the footprint formula, and the start-location rectangle.

## 7. Design notes

- Everything here is a pure function of state owned by other subsystems, plus the larva weights.
  The searches can be written directly from this spec.
- The ring search tests at most a few hundred candidates and each test is one area query, so it
  needs no index of its own. Its cost matters only for mass unloads and broodlings.
- A larva position never depends on units, so it can be cached per hatchery and invalidated on
  weight changes, creep changes and occupied-flag changes, if profiling ever asks for it.

## 8. Open questions

- Why `hatchery_update_larva_spawn_side_weights` also has a reference from code Binary Ninja
  attributes to `order_train_fighter`; probably a mis-split function.
