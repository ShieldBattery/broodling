# Unit finder

The unit finder answers "which units are near here" for every other subsystem. It holds two arrays
of unit edges sorted by coordinate, one for x and one for y, and every spatial query walks them.
The order a query returns units in is the order callers test them in, and many callers take the
first match, so **result order is the contract**. That order depends on how entries with equal
coordinates are arranged, which in turn depends on the history of insertions and moves. The
arrangement of equal entries is therefore persistent game state.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*.

**Witnessed.** `cargo run -p broodling-oracle --bin witness-finder -- <dump dir>` checks these
against full-state dumps of the real game, and all pass on two games (three captures):

- the finder box of section 1, for every unit in every dump;
- that hidden units are outside the finder and every active unit is in it (2.2);
- insertion (3.1): replaying inserts in unit-creation order reproduces both arrays exactly at
  game start, with about 200 equal coordinates per axis; inserting after equal entries, or in
  another order, does not;
- moves (3.3): starting from one dump's arrays and applying each unit's position change
  reproduces the next dump's arrays exactly, for every consecutive pair, including moves that
  land on an equal coordinate from below and from above; the opposite tie rule does not.

Since then every capture compares both arrays and every unit's four indices at every dump
(`crates/broodling-oracle/src/compare/units.rs`), through whole games that stay exact, so removal,
type changes, dying and burrowed units, and the queries' results through everything they decide,
are matched as play reaches them; they were not probed case by case (`docs/unwitnessed.md`). The
generation window of 4.6 has its own witnesses. Function names
are the Binary Ninja database's. Unit ids are given in hex as the game uses them.

## 1. Contract

- A unit is **in the finder** from the moment collision tracking starts on it until it stops
  (section 2.2). Only units in the finder are returned by any query.
- Each unit in the finder has a **finder box**: four coordinates, with `L = x - left`,
  `R = x + right`, `T = y - top`, `B = y + bottom`, where `(x, y)` is the sprite position and the
  extents are the rules' collision extents, read as signed 16-bit and widened to 32. Both edges are
  inclusive: the unit covers `L..=R` by `T..=B`.
- Queries (section 4) return units in an order fixed by the two sorted arrays, never by unit
  index or allocation order.

## 2. State

### 2.1 The arrays

- **X array** and **Y array**, each an array of entries `{unit index + 1: u32, coordinate: i32}`
  (`unit_position_search_x_array`, `unit_position_search_y_array`). Each unit in the finder has
  two entries in each: its `L` and `R` in the x array, its `T` and `B` in the y array.
- **Entry count**, one shared `i32` (`unit_position_search_entry_count`): the number of entries in
  *each* array, so twice the number of units in the finder.
- **Per unit**, four `i32` indices (unit offset 0x1d4): the positions of its `L`, `R`, `T`, `B`
  entries. -1 means "not in the finder". `initialize_unit` sets all four to -1.
- Both arrays are sorted ascending by coordinate at all times. Among equal coordinates the order
  is the history described in section 3.

The coordinates stored in the arrays are maintained by deltas (section 3.3), not recomputed. They
equal the finder box above as long as the unit's type does not change while it is in the finder,
which the game guarantees by removing and reinserting around a type change (`transform_unit`).

### 2.2 Who is in the finder

Insertion is `add_to_position_search`, reached only through
`begin_collision_tracking`. Removal is in `end_collision_tracking`.

- **Subunits (turrets) are never in the finder.** `add_to_position_search` returns at once for a
  subunit type, and `move_unit` does not update a subunit's entries.
- **Buildings** enter at creation, in `initialize_unit` step 9 (unit-creation.md 3.2), while still
  under construction. So a building is in the finder before it is finished.
- **Every other unit** is created hidden and enters when it is shown (`show_unit`).
- **Hidden units are not in the finder.** `hide_unit` removes the unit. Units inside
  transports and bunkers are hidden (`load_unit_into_transport` calls `hide_unit`; unit-modes.md
  1.3); units in hangars too *(inferred from the hide path)*.
- **Burrowed and cloaked units stay in the finder**: the burrow, unburrow, cloak and decloak bodies
  never stop tracking (unit-modes.md 1.9 to 1.14).
- **A unit passing through a Nydus Canal** leaves the finder and returns on every attempt,
  successful or not (`detach_unit_references_and_reset_movement` then `unhide_unit_and_activate`,
  which re-links it at the second position of the active list; unit-modes.md 1.8).
- **Dying units stay in the finder** until `unit_death_cleanup` removes them
  (`death.md` 1.5 step 10). Many query predicates therefore test for the death state themselves
  (placement does: placement.md 1.3). The Die order runs the cleanup in its first body run for a
  unit that plays a death animation; its other branches hide the unit at once (`orders.md`
  1.6.1).

Other sites that start or stop tracking, each pairing an end with a later begin: `transform_unit`
(type change), `order_liftoff`, `order_building_land`, `move_unit_to_unit_position`,
`unhide_unit_and_activate`, `detach_unit_references_and_reset_movement`, `apply_unit_properties`,
`order_ctf_cop_idle2`. Saved-game load also inserts; replays never reach it.

### 2.3 What else collision tracking does

`begin_collision_tracking`, in order:

1. Insert into the finder (section 3.1).
2. For a landed building, set tile flag 0x08000000 (occupied) over its placement footprint
   (placement.md 1.8).
3. Mark overlapping units for a collision recheck (`mark_overlapping_units_for_collision_recheck`):
   a `for_each_unit_in_area` over the unit's collision box (position ± units.dat
   extents), the unit itself not excluded (movement owns the effect). For each unit `c` found
   (in the callback):
   - `c` a landed building: status 0x40000 is set on **the unit**, not on `c`;
   - else `c` an air unit: nothing;
   - else `c` gathering (0x800000) and the unit not a landed building: nothing;
   - else, if the unit is in the finder and the two stored finder boxes overlap (inclusive,
     `units_overlap_in_position_search`): status 0x40000 on `c`.

   So every ground unit shown or created sets its own 0x40000, through finding itself; an air
   unit does not. Witnessed on all three captures (status flags of every unit at `init`).
4. For an air unit only (status 0x4), register it in the repulse field
   (`register_unit_in_repulse_state`). The unit must have the "can move" status
   (0x20000), not be a units.dat building and not be unit 0x49 (Interceptor), else nothing
   happens.
   1. **The source-0x25 draw**, only if the repulse marker (high nibble of unit byte 0x1e4) is 0:
      the draw `r` sets the repulse direction (byte 0x1e5) to `r & 0xff` and ORs into byte 0x1e4
      `(r >> 8) & 0xf0` if `r & 0xf000` is not 0, else 0xf0.
   2. Byte 0x1e4 `&= 0xf8`.
   3. The chunk is the sprite position divided by 48 (signed, truncating), stored as two bytes
      (0x1e6, 0x1e7).
   4. That chunk's count in the repulse grid (a global u8 grid, 171 by 171, index
      `cy * 171 + cx`) is incremented, saturating at 0xff.

   `unregister_unit_from_repulse_state` has the same gates and decrements the
   stored chunk's count if it is not 0. Witnessed on Pole Star's five hallucinated Kakarus
   (repulse bytes and chunks at `init`).
5. For unit 0xb0 to 0xb2 (mineral fields) and 0xbc (Vespene Geyser), mark foliage. Not
   simulation.

`end_collision_tracking`, in order: remove from the finder if the unit is in it; for a landed
building, clear tile flag 0x08000000 over the footprint (done even if the unit was not in the
finder); for an air unit, unregister from the repulse field.

## 3. Ordering and RNG

The finder itself makes no draws. The one draw tied to it is the repulse draw (source 0x25) in
`begin_collision_tracking` (section 2.3, step 4), which happens after the insertion. The queries in
section 4 make no draws; their callers' predicates may.

### 3.1 Insertion

`add_to_position_search`:

1. Insert `L` into the x array at `lower_bound(L)`: the first index whose coordinate is `>= L`.
2. Insert `T` into the y array at `lower_bound(T)`.
3. Entry count + 1.
4. Insert `R` into the x array at `lower_bound(R)`, searching the array that now holds `L`.
5. Insert `B` into the y array at `lower_bound(B)`.
6. Entry count + 1.

Every insertion shifts the entries at and after the insertion point up by one and updates their
units' stored indices.

**Rule: a newly inserted edge goes before every existing edge with the same coordinate.**

The binary search compares `2*c - 1 >= 2*e` (so `e < c`) to move right, which is exactly
`lower_bound`. If a type had `left = right = 0` the `R` entry would land before the unit's own `L`
entry; no queried behavior depends on which of a unit's two entries comes first
*(inferred)*.

### 3.2 Removal

Entries are erased `R` and `B` first, then `L` and `T`, each erase shifting later entries down by
one. Removal never changes the relative order of the remaining entries.

### 3.3 Moves

`update_unit_position_search(unit, dx, dy)`. Nothing happens if the unit is not in
the finder or both deltas are 0. Otherwise:

1. All four stored coordinates are increased by the delta of their axis.
2. **X, moving right (`dx > 0`):** first `R`, then `L`. Each bubbles toward higher indices,
   swapping with its neighbor while the neighbor's coordinate is **strictly less** than its new
   value. It stops before the first neighbor with an equal or greater coordinate.
3. **X, moving left (`dx < 0`):** first `L`, then `R`. Each bubbles toward lower indices while the
   neighbor's coordinate is **strictly greater**, stopping after the first neighbor with an
   equal or smaller coordinate.
4. **Y:** the same with `B` then `T` for `dy > 0`, and `T` then `B` for `dy < 0`.

**Rule: an edge that moves up past equal coordinates lands before them; an edge that moves down
lands after them.** An edge whose coordinate did not change does not move, even if its neighbors
changed around it. So among entries with equal coordinates, an edge that arrived from below sits
first, the ones already there keep their order, and an edge that arrived from above sits last.

### 3.4 When moves happen, relative to the position write

- **Movement step** (`unit_apply_movement_step`): the flingy commit writes the new
  position first, then the finder is updated with the difference between the new and old pixel
  positions. Every movement commit that changes the pixel position updates the finder before the
  unit's movement step continues.
- **`move_unit`**, used by placement, unloading and teleports: the position is
  clamped to the map (x to `left..=W-right-1`, y to `top..=H-bottom-33`), written, the move target
  and facing target are set if the unit is not dying, then the finder is updated by the
  difference (not for subunits), then a unit that is not hidden marks overlapping units for a
  collision recheck. A hidden unit is not in the finder, so moving it changes nothing here; it is
  inserted at its current position when shown.
- **Type change** (`transform_unit`): removed, type changed, position clamped and moved, then
  reinserted (section 3.1 rules), all only if the unit is not hidden.

## 4. Queries

All query functions write their results into one shared result buffer and return a null-terminated
list. The list is complete before the caller looks at it, so a caller that removes or moves units
while walking a result (the starting-building clear does) neither sees nor misses anything because
of it. `release_unit_query_result` pops the buffer.

Rectangles are `{left, top, right, bottom}` of signed 16-bit values. Callers that build them from a
center and radius compute in 16 bits.

### 4.1 Border query (OpenBW `find_units_noexpand`)

`find_unit_borders_rect(rect)`.

- `y_begin = lower_bound_y(rect.top)`; `y_end` = the first index at or after `y_begin` whose
  coordinate is `>= rect.bottom`.
- Walk the x array from `lower_bound_x(rect.left)` while the coordinate is `< rect.right`. For each
  entry whose unit has not been visited by this query, mark it visited, then output it if its `B`
  index is `>= y_begin` and its `T` index is `< y_end`.
- If `y_end == y_begin`, or `lower_bound_x(rect.left)` is past the end, the result is empty.

**Inclusion:** the unit has an x edge with `rect.left <= edge < rect.right`, and `T < rect.bottom`
and `B >= rect.top`. The right and bottom of the rectangle behave differently: a unit whose `L`
equals `rect.right` is excluded, a unit whose `B` equals `rect.top` is included. A unit whose box
contains the whole x range without an edge inside it is **not** found; callers that need it widen
the rectangle (4.3, 4.4). The same gap exists in y in one case: when no y edge of any unit lies in
`rect.top..rect.bottom`, the result is empty even if a unit spans that whole range.

**Order:** each unit at the first of its x edges inside the range, in x-array order.

Wrappers, all with this inclusion and order:

| Function | Use |
|---|---|
| `find_unit_borders_rect_filtered` | Keeps the units a predicate accepts, in order. |
| `find_first_unit_in_rect_matching` | First unit the predicate accepts. |
| `find_unit_in_square_with_callback` | Rect `[x-r, y-r, x+r, y+r]`, first unit the callback accepts. |
| `find_units_overlapping_rect_for_pathing` | Pathing obstacles; filters on move-target state, doors and `unit_blocks_movement_of_unit`. |
| `find_unit_collision_candidates_at_position(mover, x, y)` | The query rectangle is centered on the point and sized by the **largest unit** (`maxW`, `maxH` of section 5), **not** by the mover's box: `[x - maxW/2 - 1, y - maxH/2 - 1, x + maxW/2 + 1, y + maxH/2 + 1]`. Of the units found, it keeps, in query order, those whose stored box `[L, T, R, B]` grown to `[L - mover.right - 1, T - mover.bottom - 1, R + mover.left + 1, B + mover.top + 1]` contains `(x, y)`, all edges inclusive. A query on the mover's own box at the point misses the Hatchery for a larva beside it: anthem's second early step caught that misreading, since the wrong candidate set changed one larva path's "stuck" result and so its immovable flag. |
| `find_units_containing_point_by_position_search` | Rect `[x, y, x + maxW, y + maxH]`, then keeps `L <= x < R` and `T <= y < B` (right and bottom exclusive). |

Other direct callers include `unit_was_hit` (the ally alert, half-size 96 around the victim,
acting on every match in order; `weapons.md` 1.10), EMP, cloaking field, building placement unit
checks (`check_building_placement_unit_collisions`) and several AI and trigger
helpers. A bouncing bullet picks its next target with `find_unit_in_square_with_callback`, half-size
96 around the bullet, first accepted (`weapons.md` 2.2).

### 4.2 Area query (OpenBW `find_units`)

`find_units_intersecting_rect(rect)`. With `maxW` and `maxH` from section 5:

- **Widening.** If `rect.right - rect.left + 1 < maxW`, the x scan end is `rect.left - 1 + maxW`
  (16-bit), and the unit must also have `x - left <= rect.right`. Otherwise the scan end is
  `rect.right` with no extra test. The same in y with `maxH`, `rect.top`, `rect.bottom`. The
  width is compared in 32 bits from the sign-extended edges. The scan end is passed to the
  bound search **zero-extended** from its 16 bits, while the start and the widened test's limit
  are sign-extended: a scan end that is negative as 16 bits scans to the array's end. Only a
  trigger location cut to 16 bits makes one (`map-settings.md` 6).
- Pass 1: for each x entry in `[lower_bound_x(left), lower_bound_x(x end))`, set the unit's mark to
  1 if it passes the widened x test (or no widening), else 0.
- Pass 2: for each y entry in `[lower_bound_y(top), lower_bound_y(y end))`, if the unit passes the
  widened y test and its mark is 1, set it to 3.
- Pass 3: walk the x range again in order; output a unit whose mark is 3; reset every visited mark
  to 0.
- Empty if either range is empty.

**Inclusion, as a rule:** the unit's box intersects the rectangle with both rectangle edges
inclusive (`L <= rect.right`, `R >= rect.left`, `T <= rect.bottom`, `B >= rect.top`) when the
rectangle is narrower than `maxW` (or shorter than `maxH`) in that axis. When the rectangle is at
least `maxW` wide, the x test is "an x edge in `[rect.left, rect.right)`", which differs from the
inclusive test only for a unit whose `L` equals `rect.right` (excluded). The same holds in y. A
unit cannot span such a rectangle without an edge inside it, because no unit is wider than `maxW`.

**Order:** x-array order of each unit's first x edge in the scan range.

Wrappers:

- `for_each_unit_in_area`: calls the callback on each unit in order and stops at
  the first that returns nonzero, returning that unit. Callers that never return nonzero visit all
  of them. Used by splash damage, placement, collision recheck, siege mode, the starting-building
  clear, and triggers. Splash (`weapons.md` 5.3) runs it over the bullet's position plus or minus
  the outer radius: once for ground and lurker splash, twice for air splash, whose first pass
  stops early when it finds the target within the inner radius.
- `find_first_unit_id_in_area`. The Dark Swarm cover test runs it on a target's
  collision box for unit 0xCA (`weapons.md` 1.4, miss chance).
- `find_blocking_unit_or_terrain_at_position`, which returns the blocking unit with
  the **largest** collision area, not the first; ties keep the earlier in this order
  (`docs/spec/pathfinding.md` 1.8.1). Also the drag-select UI.

The pathfinder's short search also walks both arrays directly, without a query, to turn nearby
units into obstacle edges (`add_blocking_unit_edges_for_expansion`,
`docs/spec/pathfinding.md` 1.6.3). It needs indexed access to both arrays, not just a query
result:
- It starts each walk at a binary-searched lower bound of a coordinate
  (`find_position_search_coordinate_bound`).
- It recognizes a unit's `B`, `L`, `T` or `R` entry by comparing the walk index with the unit's
  stored index (`[3]`, `[0]`, `[2]`, `[1]` of Unit +0x1d4), not by coordinate.
- It reads the edge's range from the other array through the unit's other two indices.

It visits entries in array order. Each unit edge is merged with every equal-coordinate edge from
the lower bound on (pathfinding.md 1.6.2). A merged edge is not merged again with its successors,
so the order of equal coordinates can still change the result, but only where three or more
ranges chain together. `crates/broodling-core/src/path` reads the arrays by index through its
`Units` trait, which the engine backs with the finder's own arrays (`movement/pathing.rs`).

### 4.3 Movement sweep

`query_units_for_movement_delta(unit, dx, dy)`. This is what movement.md section 6
calls the sweep. With the mover's stored box `L, R, T, B`:

- A hidden mover gets an empty result.
- **x, `dx > 0`:** start at the first index of the run of entries equal to `R` that contains the
  mover's `R` entry (that is, `lower_bound_x(R)`), and walk up while the coordinate is
  `<= R + dx`. Output each entry's unit, except the mover, whose `B >= T + dy` and `T <= B + dy`.
- **x, `dx < 0`:** start at the last index of the run equal to `L` that contains the mover's `L`
  entry (`upper_bound_x(L) - 1`), and walk down while the coordinate is `>= L + dx`, with the same
  y test.
- **y, `dy > 0` or `dy < 0`:** the same on the y array from `B` or `T`, testing x overlap against
  `L + dx` and `R + dx`.
- The x sweep comes first, then the y sweep, into one list.

**There is no deduplication.** A unit appears once per edge inside the sweep range, and can appear
in both sweeps. Callers take the first acceptable entry, so only the first occurrence matters.
Coordinates are compared as 16-bit values. For a unit with nonzero width, the runs of equal entries
are bounded by the mover's own opposite edge *(inferred)*.

**Inclusion:** units whose box touches or overlaps the mover's box swept by the step along that
axis, including units exactly touching the leading edge.

### 4.4 Nearest unit

`find_nearest_unit_from_search_cursors`, reached through:

| Function | Origin | Area |
|---|---|---|
| `find_nearest_unit_around_unit` | unit position | `[x-r, y-r, x+r, y+r]` |
| `find_nearest_unit_in_area` | unit position | given |
| `find_nearest_unit_around_point` | point | `[x-r, y-r, x+r, y+r]` |
| `find_nearest_unit_in_area_point` | point | given |

**Cursors.** For a unit in the finder: x backward starts at its `R` index - 1, x forward at its
`L` index + 1, y backward at `B` index - 1, y forward at `T` index + 1. For a point, or a hidden
unit (searched from its position): forward cursors at `lower_bound(x)` and `lower_bound(y)`,
backward cursors one below them. The unit itself is excluded from results; a point search
excludes nothing.

**Initial best distance:** `approximate_distance(max(right - x, x - left), max(bottom - y, y - top))`
over the area (movement.md 5.8).

**Rounds.** Each round tries one entry from each live cursor, in the order x backward, x forward,
y backward, y forward. For an entry's unit at sprite position `(ux, uy)`:

- x backward: if `ux < area.left`, kill the cursor. x forward: if `ux >= area.right`, kill it.
  y backward: if `uy < area.top`, kill it. y forward: if `uy >= area.bottom`, kill it.
- Otherwise, if the position is inside the area on the other axis (`>= left`/`top`,
  `< right`/`bottom`), the unit is not the excluded unit, **and the predicate accepts it**, then
  compute `d = approximate_distance` to the origin. If `d` is strictly less than the best, it
  becomes the best.
- Live cursors step one entry outward. A cursor reaching either end of the array dies.

After a round in which the best improved, the area shrinks to the box of half-size `best` around
the origin, side by side, only where that is tighter. The search ends after a round in which every
cursor was dead.

**Consequences.** Ties go to the unit found first in this interleaved order. The predicate runs on
every in-area candidate before the distance test, once per edge, so up to four times per unit;
a predicate with side effects would see that. The test is on the unit's **position**, not its box.
Along a cursor's own axis only the side it moves toward is tested, and entries are ordered by box
edge, so when the origin is within a unit's half-extent of the area's edge, a unit whose position
is just outside the area on that axis can still be accepted.

Further callers wrap these: `find_nearest_unit_with_search_state` (whole map) and
`find_nearest_unit_in_ai_search_bounds`.

### 4.5 Visit marks

`unit_query_scratch_marks`: one `u32` per unit index + 1, zeroed by
`initialize_unit_query_state` when a game sets up its pool. Only the border and area
queries touch them.

- The border query (4.1) increments `unit_border_query_generation` before it looks
  at the arrays, skipping 0 on wraparound, writes it into the mark of every unit in its x range
  and skips a unit whose mark already equals it. The marks stay behind.
- The area query (4.2) writes 0 and 1 in pass 1, turns 1 into 3 in pass 2 and leaves every unit
  in its x range at 0. Pass 2 also reaches units in its y range outside its x range: a stale 1
  there becomes 3 and stays.

### 4.6 The generation window

The generation is a process global: 0 at process start, never reset, not saved. A stale 1 exists
only from the process's first border query, so the marks change a result in one case: **the third
border query skips a unit whose stale 1 an area query turned into 3** and that no border query,
nor an area query's x range, has visited since. From the fourth query on no stale mark can equal
the generation (until it wraps, about 2^32 queries in one process).

Witnessed on `scn-query-third-search` (`scenarios/query-third-search.txt`, generated seed 19
reduced): placing the Observer, `cloak_unit` → `update_cloak_state` →
`find_unit_in_square_with_callback` is generation 1 and marks the Devourer; the Observer's own
`begin_collision_tracking` area query (`mark_overlapping_units_for_collision_recheck`), level with
the Devourer but clear of it in x, turns the mark into 3; placing the Dark Templar is generation 2,
away from the Devourer. At the first early step the Carrier's `unit_pick_hangar_fallback_target` is
generation 3 and finds no Devourer: no Interceptor at frame 0. Without the Observer or the Dark
Templar it is generation 1 or 2 and finds it. The Carrier is incidental: any unit making the third
query can miss a unit so marked, and the detection query of a third permanently cloaked unit placed
can miss a detector. A second witness, `scn-cloaked-scourge-death`: the two Observers' detection
queries at placement are generations 1 and 2, and at the first early step the Arbiter's cloak scan
(`order_cloaking_nearby_units`) is generation 3 and does not cloak a Scourge whose stale mark is 3.

Every game start clears the marks (`init_units` → `initialize_unit_query_state`
zeroes them) but not the generation, whose only writer is `find_unit_borders_rect`
itself. The border queries that can run before the first frame, read from code:

- **During `init_game_map`**, after the marks are cleared: a permanently cloaked
  unit (units.dat flag 0x400000) placed from the map, by the melee start or as a hangar unit or
  larva, queries for detectors (`finish_unit_post` → `cloak_unit` → `update_cloak_state`); then,
  after every placement, `score_resource_area_seed` queries once for each resource
  no start location claims, so a map with expansions uses many generations here and the window
  is usually closed before the early steps. Map placement and unit properties make none of their
  own; area queries at placement (`for_each_unit_in_area`, through `finish_unit`'s placement
  search and `create_starting_main_building`) are what turn stale marks into 3.
- **In the two early steps:** the Arbiter's cloak scan (both steps), the detection query of a unit
  placed cloaked or burrowed and of a map trap, the cloaking of units an Arbiter newly covers, the
  guard orders' target searches (player, tower and turret guard), Disruption Web's search and the
  focus test of units under it, a Rescuable unit's idle search, a power-up's search, the waypoint
  and collision searches of a unit given a move in step 1, and a computer player's AI scripts and
  region strength scans.

Hits, spells, placement checks and trigger actions are not reached before the first frame. The
engine sends every one of these through the finder's border queries, so it follows the
generation from the start's first query whichever of them runs.

broodling follows the generation from game start, taking the game to be the process's first, up
to 3, through the map's placements and the two early steps. Once the frame loop runs, the cursor's
hit test (`decide_cursor_type` → `find_unit_for_click` →
`find_click_candidate_units`) makes border queries the simulation cannot follow, so the
window is closed at the first frame's commands. Witnessed on `scn-query-generation`
(`scenarios/query-generation.txt`): the same layout with the Carrier made by a trigger, its search
the simulation's third border query at frame 3, launches at once. An imported state starts with
the window closed.

What is witnessed and what is assumed:

- **Witnessed:** the window is open through the map's placements and the two early steps
  (`scn-query-third-search`), and closed by frame 3 (`scn-query-generation`).
- **Assumed:** that it is already closed at frames 0 to 2, so that the first frame closes it. That
  rests on the cursor's hit test running every frame whatever the cursor does (off the window, the
  window minimized, a game with no local player); the chain above was read, but not whether it is
  skipped in those cases.
- **Confirmed by the project owner, not witnessed by a capture:** ShieldBattery starts a new game
  process for every game, so its games, and a relay validating them, always start with the
  window open, as the engine models.
- **Read from code, not witnessed:** that a stock client which has played or watched something
  earlier in the same session starts the next with the generation far past 3, so that no query
  misses. A stock replay's frame-0 result can then depend on what its viewer played before
  (`unwitnessed.md`).

## 5. Observability

- **Result order** is observed by every first-match caller and every caller that acts on results
  in order (damage splash order, targeting, placement blocker, movement blocker, AI). The
  arrangement of equal-coordinate entries is therefore observable and must be carried as state.
- **Membership** is observed by every query.
- `unit_query_max_width` and `unit_query_max_height` (`initialize_unit_query_state`):
  the largest `left + right + 1` and `top + bottom + 1` over all 228 unit types, computed in 16
  bits from the rules. They change the area query's widening, and hence the edge cases in 4.2.
  They depend only on the rules, so they are constants for broodling: 256 and 160.
- `units_overlap_in_position_search` compares two units' stored boxes, inclusive on
  all sides.

## 6. Limits and failure

- Each array holds `2 * unit capacity` entries and the result buffer `unit capacity + 1`
  (`resize_unit_pool`). The finder can never overflow: a unit is in it at most once.
- The result buffer is shared by nested queries. A query run while an outer result is still held
  appends after it. An outer result near the capacity plus a nested query that would not fit has
  no defined result. No case is known where this happens in play.
- Nothing bounds nesting depth beyond the saved-index array, whose size was not read.
- The movement sweep keeps duplicates, so its list can hold up to four entries per unit; a list
  that would not fit the buffer has no defined result either.
- The move rule of 3.3 keeps the arrays sorted only for boxes at least one pixel wide and high.
  A zero-size box, whose two edges sit in reversed order (3.1), can leave an array unsorted
  after a move. No unit type in the rules has zero extents on either axis, so it cannot happen;
  `broodling-core` asserts that in a test.

## 7. Differences from OpenBW

- **Eager results.** OpenBW iterates lazily and treats a finder change during a search as an
  error. SC:R builds the whole list first, so callbacks may change the finder. Same units, same
  order.
- **Nearest-unit predicate order.** OpenBW tests `d < best` before calling the predicate; SC:R
  calls the predicate first, on every in-area candidate. Same result for pure predicates. SC:R
  also excludes the searching unit explicitly.
- **Marks.** OpenBW has four per-depth visited flags per unit; SC:R has a generation counter and
  no depth limit.
- **Movement sweep** returns a list with duplicates instead of the first match; the first
  acceptable entry is the same one OpenBW's `check_unit_movement_unit_collision` returns.
- Everything else compared matches: the finder box (OpenBW `unit_sprite_inner_bounding_box`),
  insertion at `lower_bound`, the move bubbling rules and edge order, the border and area query
  inclusion and order, the nearest-unit cursors, rounds and shrinking.

## 8. Design notes

- Any spatial index is acceptable if each query returns the same units in the same order. That
  order is defined by the two sorted arrays, so the simplest exact design keeps them: two arrays
  of `(coordinate, unit)` with per-unit back-indices, updated as above. Moves are short bubbles.
- A faster index must still carry the equal-coordinate order. One way: keep the arrays as the
  order authority and add a coarse grid only to reject empty queries early.
- Results can go into a fixed scratch buffer of `capacity + 1` per nesting level, or be iterated
  directly where the caller provably does not change the finder. `Finder::border_each` walks a
  border query (4.1) that way, reading the marks but writing them only after the walk: a unit's
  first x edge in the range is its left one unless that lies before the range, so its second is
  skipped by index alone. The AI's spell scores run it inside a nearest search's predicate
  (`computer-ai-spells.md` 3.1), so the marks and the generation are cells.
- The marks are `u8`: the generation is kept as 1, 2, 3, then 4 for every later query. Once the
  window is closed (4.6) the border queries neither read nor write marks: no mark can equal the
  generation, and a unit's second x edge in the range is skipped by index as in `border_each`.
  Stale marks left from the window are then read by nothing: the area query's output depends
  only on the marks its own first pass writes. So once the window is closed the area query
  writes no marks either, and decides in one pass over its x range what its three passes
  would: a unit is kept at its first x edge in the range if its `L` passes the widened x test,
  its `T` or `B` lies in the y scan range and its `T` passes the widened y test.
- Each array entry carries a copy of its unit's two coordinates on the other axis (`T` and `B` in
  an x entry, `L` and `R` in a y entry), so a walk along one array tests the other axis without
  an indirection. The copies are written wherever a coordinate is: insertion, a move (both
  copies of the moved axis's coordinates take the same delta) and import. The border query's
  y test on these coordinates is the game's test on indices, since the arrays are sorted: an
  index at or past `lower_bound_y(top)` holds a coordinate at or past `top`, and an index before
  the first one at or past `bottom` a coordinate below `bottom`.
- **Narrow and wide storage** (`finder/entry.rs`): a finder for at most `NARROW_MAX_UNITS` (4095)
  units starts narrow: 8-byte `NarrowEdge` entries (16-bit coordinate, two 16-bit across
  coordinates, and a 16-bit tag holding the 12-bit slot, 1-bit high flag and 3-bit folded
  occupancy key) and a back-index table (`NarrowPos`) of one `[u16; 4]` per unit slot, indexed by
  the slot, holding the array positions of the unit's `L`, `R`, `T` and `B` entries. A finder for
  more units is wide from `Finder::new`: 16-byte `WideEdge` entries and `[u32; 4]` back-indices.
  A narrow finder is widened (`Finder::widen`) when insertion, a move or an import
  (`Finder::from_arrays`) brings a coordinate outside `i16`. A game the engine starts is never
  widened: its unit capacity is at most 3400 and its positions stay inside a map at most 8192
  pixels on a side. An imported state whose coordinates do not fit is widened at import.
- **Area query y fast path** (`finder/query.rs`): once the generation window is closed,
  `area_late` decides each unit in one pass over the x range, testing the y condition on each x
  entry's copy of `T` and `B` (`passes_y`: `T` or `B` in `top..y_end`, and `T` at most the y
  limit when there is one). `Occupancy::heights` holds the least and greatest `B - T` of every box
  ever counted. When the least is at least 0, `top <= y_end` and the greatest is at most
  `y_end - top`, no box spans `top..y_end` without an edge inside it, so `T` or `B` lies in it
  exactly when `B >= top` and `T < y_end`; with a y limit below `y_end`, `passes_y` is `B >= top`
  and `T <= limit`. When that bound (`y_end`, or the limit) fits in `i16`, the walk uses this
  two-compare test instead. `Occupancy::widths` likewise ends the walk early when the x test has
  a limit: a kept unit's first edge in the range is its `L`, at most the limit, or, for an `L`
  before the range, its `R`, at most the greatest width counted past `rect.left`. Debug builds
  compare the two-compare test with `passes_y` on every entry the walk tests, and check that no
  entry between that early end and the full x range would be kept. The property tests
  (`finder/query_tests.rs`) compare the area query once the window is closed with the three-pass
  walk.
- **Band table** (`finder/bands.rs`): per array, for each 32-pixel band of coordinates, the
  index of the band's first entry, so a lower bound (the queries' starts and ends, insertion,
  the short search's unit pass) is a lookup and a search over one band's entries. The table
  depends only on which coordinates are present, not on how equal ones are arranged, so it
  changes exactly where a coordinate does: insertion, removal, a move whose edge crosses a band
  edge, and import, which recounts it. Late border queries also check `Bands::has_entry_in` on
  the y band table first: whenever an intervening band is non-empty or every covering band is
  empty, the y-edge presence test finishes without a binary search or y-array load. Debug builds
  check every lookup and presence test against a full search.
- The movement sweep (4.3) finds its start from the mover's own entry instead of a binary search:
  every entry before the mover's `R` is at most `R`, so `lower_bound_x(R)` is reached by stepping
  back over the entries equal to it, and likewise `upper_bound_x(L)` forward from `L`. Its one
  caller takes the first acceptable entry with a pure test, so `sweep_find` stops there instead
  of building the list. On narrow storage, where 16-bit coordinates are strictly monotonic along
  each array, `sweep_find` scans 8-entry (one cache line) chunks with branchless bitmasks
  combining the sweep bound, across-axis overlap and self-exclusion, stopping on the first chunk
  whose far edge passes the bound; debug builds cross-check every chunk mask against scalar tests.
- **Occupancy counts** (`finder/occupancy.rs`): per 256-pixel cell, a count of the units in the
  finder by key, each unit counted in the cell of its stored `(L, T)`. `may_hold(rect, keys)` is
  false only when no unit of those keys can be in a border query's result: with `w` the least
  and `W` the greatest `R - L` of the boxes ever counted and `H` the greatest `B - T`, such a
  unit has `L` in `left - W..right - w` and `T` in `top - H..bottom`. `may_hold_mask` returns the
  subset of `keys` actually present in those cells, letting keyed border scans skip the full
  16-bit key lookup whenever no bucket-7 key is present, and letting target acquisition return
  before loading weapon, range or attacker-box state when no enemy occupies the area. Every late
  border query is gated by `may_hold(rect, u16::MAX)`, cross-checked in debug builds. The key is
  the unit's player, except that a unit of player 11 whose sprite belongs to another player is
  keyed 12 (`Game::finder_key`), since `units_are_enemies` judges it by the sprite's player. The
  counts change wherever the corner or the key does: insertion, removal, a move crossing a cell
  edge, and a key change of a unit in the finder. Keys are refreshed before every insertion, when
  a unit changes player (`unit_changing_player`), when its sprite's player is set
  (`apply_to_unit_and_subunit_chain`), after a type change's new sprite takes the old one's
  player, and on import. A sprite that goes away turns a key 12 unit's judged player into 11
  without a refresh, which only makes the counts more cautious; debug builds check every frame
  that each key is right or so cautious. Nothing in the game reads the counts; target acquisition
  uses them to skip queries and the keys (folded into 3 inline bits of each `NarrowEdge`, with
  exact buckets for players 0–5 and neutral 11) to drop allied and neutral units inside the scan
  and stream matching candidates without a buffer (`combat-orders.md` 7).
- The occupancy counts are kept per domain as well as per key: each unit is counted as ground
  or air by its `status::FLYING` flag when its key is given (`Finder::set_key_with_domain`).
  The flag changes only between `end_collision_tracking` and `begin_collision_tracking` (lift,
  land, map-start lift, type change), and the latter refreshes the key, so a unit's domain in the
  counts is always its current one; debug builds check that every frame with the keys. Target
  acquisition asks `may_hold_mask_domain` only for the domains its attacker can hit (its weapon
  holder's ground and air weapons, or the fixed rule of the special attackers), so a unit
  with only an anti-air weapon skips the scan when only ground enemies are near, and the
  reverse. Debug builds check an empty answer, and the units a keyed scan leaves out, against the
  unkeyed `border_each` over the same rectangle, which also checks each unit's stored key and
  domain at that moment (`combat-orders.md` 7).
- **Flat-block 2D grid** (`finder/grid.rs`): on narrow storage, a pre-allocated grid of 72 by 72
  cells of 128 pixels indexing each unit by `(L, T)` in 32-byte blocks (13 unit slots per block),
  alongside a box cache of one 8-byte aligned `[i16; 4]` per unit slot (`Box<[Box4]>`) and a
  bitmask of occupied cells per row (`row_bits`, one `u128` per row of cells) so empty cells are
  skipped with `trailing_zeros`. It
  accelerates `Finder::copy_unit_edges` for the short search's four-side expansion window.
  Matching units per side are tagged with their exact finder array index and insertion-sorted so
  emitted obstacle edges preserve exact array order; windows exceeding the cell or per-side hit
  cap fall back to the 1D strip walk, and debug builds cross-check every emitted side against the
  strip walk.
- A nearest search whose caller can list a superset of what its pure predicate accepts
  (`Finder::nearest_among`) replays 4.4 over the listed units' entries alone instead of walking.
  Cursor `k` reaches entry `j` at round `|j - start_k|` unless something killed it on the way,
  and the replay takes those entries in (round, cursor) order with the same best, tie and shrink
  rules. A kill is ruled out by a bound: every entry a forward cursor passes before `j` has a
  coordinate at most `coord_j`, so its unit's position is at most `coord_j` plus the largest
  low-side extent of any unit; when that is inside the current area, the cursor arrives. An
  entry that could improve the best but fails the bound sends the search to the walk. The depot
  search and the patch searches (`gathering.md` 2.3, 2.4) use it. The extent bound is the
  farthest any unit's position has been inside an edge of the box it was inserted with
  (`Finder::extent`, widened at every insertion and for each box of an import), not the largest
  over every type: the temples and other wide special buildings would otherwise double it for
  every melee game. A box moves with its unit, so the bound holds for every unit in the finder;
  debug builds check that before each replay.
- A search whose predicate has no cheap candidate list can take one from the area instead
  (`Finder::nearest_candidates`, used by the spider mine's target search): the walk accepts a
  unit only at a position inside the area across its cursor's axis and short of the far side
  along it, and the cursor passes only edges at or beyond its start (the searching unit's own
  edge or the point), so the unit's box meets the rectangle bounding the area and the four
  starts. A border query walk over that rectangle lists every such box once no unit has been
  as wide or as tall as it (the occupancy's `W` and `H`); otherwise the search walks.

## 9. Open questions

- The size of the saved-index array (maximum nesting depth).
