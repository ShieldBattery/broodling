# Pathfinding

Pathfinding turns a unit's move target into the next waypoint movement walks to. It owns the path
pool, the region-level search, the waypoint search inside the local area, the terrain step tests
movement uses against the contours, the search for a legal position when a unit stands somewhere it
must not, and FixCollision's choice of response. Regions and contours are built at map load by the
terrain code (`crates/broodling-core/src/terrain/`); this spec covers everything that uses them
afterwards.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*. Function names are the Binary Ninja database's.
`W` and `H` are the map width and height in pixels. "Signed" and "unsigned" refer to the
comparison the code makes; positions are signed 16-bit unless stated. The result of 1.1, that
nothing writes the contours or regions after map load, rests on the database's field indices:
strong evidence, not proof. A capture would confirm it: compare the contour arrays in the
oracle's static dump at game start with a later dump from the same game after buildings have been
placed, lifted off and landed.

**Witnessed.** `crates/broodling-oracle/tests/real_paths.rs` checks the implementation in
`crates/broodling-core/src/path` against the 42 state dumps of runA and runB (a TvP replay on Pole
Star: init, the first steps, frames 96 to 104):

- the pool at game start, record for record, with head record 1 and record 0 unused (1.2);
- the free list's structure: links, own indices, and that free and owned records partition records
  1 to 1023;
- the four live records (probes walking to a mineral, made at frame 75), field by field. The
  checks: source and destination are on the map, the cursors are below the counts, the counts fit
  the trim, the next waypoint is the one at the cursor and is the unit's own, and the region at
  the cursor is the source's;
- each record's region route and waypoints, recomputed from its source, destination and the map:
  144 of 144 exact (4 records in 36 dumps). This holds under two conditions. First, the search
  target is the target unit's position, because the dump shows the move target after 1.3 step
  5's substitute. Second, unit edges are merged as 1.6.2 states; the earlier reading failed
  record 8 in every dump;
- every unit's clearance rect (1.8.3) is a recomputation at some point: 288 of 288.

`crates/broodling-oracle/tests/early_steps.rs` then witnesses the module **through the engine**,
running movement from game start, on both early object steps of runA, runB and anthem: every one
of the 1024 pool records byte for byte (free records included), the free-list head, and every
unit's path slot and clearance rect. On anthem's second step two larvae path for real
(AnotherPath, `make_path` from scratch): one route reaches its target unchanged; the other ends
short beside the Hatchery, so its endpoint (3808, 3865) replaces the move target (3818, 3856)
through 1.7.3, with "stuck" clear, and both records match byte for byte. The workers' CheckIllegal
runs 1.10's first test (1.8.1) and finds them free, with no draws.

`crates/broodling-oracle/tests/opening.rs` then runs the engine from game start through frame 104
of runA and runB with the replay's commands, and every one of the 1024 records (free ones byte for
byte), the free-list head and every unit's path slot and clearance rect equal the game's after the
object step and after the trigger step of each frame 96 to 104. Over those frames eight workers
built paths when ordered to their minerals (StartPath, with the commanded unit's user action
flag) and to new patches, and freed them on arrival (AtMoveTarget), so the records reused and the
stale bytes left in freed ones (1.2) are witnessed cumulatively, though not a single allocation
between two dumps. One Probe met a unit in FollowPath at frame 65 and went through FixCollision
(1.11) into WaitFree, then FaceTarget, matching through frame 104 (`movement.md`).

The stored destination (1.3 step 5) is witnessed on Polypoid (`mix-f0001`, frame 1): a Bengalaas
standing in an unwalkable region wanders to (3117, 810), over unwalkable tiles. The build nudges
the target to (3125, 778) and the short search does not reach it; the game's record keeps (3117,
810) as the destination and leaves flingy flag 0x40 clear. Storing the nudged endpoint, as the
engine first did, set 0x40.

Later captures witness single behaviors where they are cited: the legal-position search
(`anthem-f2900`, `movement.md` 4.3), a slide (`polestar-f4395`, `movement.md`), the segment
test's convex exemption (1.8.3) and a loaded target unit (1.5). Beyond those, dense captures
stepped dump to dump (`tests/step_conformance.rs`) and whole replays (`tests/replay_run.rs`),
both comparing every path record and the draw count, exercise the rest: allocations and frees a
frame apart, the short search among moving units, the legal-position draws and FixCollision's
responses, though no check isolates each.

**The headline.** Nothing changes the regions or the contours after map load. Buildings and other
units are obstacles only inside one search, as edges copied into a scratch workspace from the unit
finder; the global contour arrays are written by the map-load builder alone (1.1). The algorithms
match OpenBW's closely; section 6 lists the differences, three of which change region routes.

## 1. Contract

### 1.1 Static terrain data (who writes what)

| Data | Writers | When |
|---|---|---|
| Contour arrays (`DynamicPathingState`: four edge arrays, counts, growth limits) | `build_dynamic_pathing_edge_arrays`, with `grow_` and `shrink_dynamic_pathing_edge_arrays`, called only from `allocate_and_build_dynamic_pathing_state` ← `build_pathing_state` ← `build_map_pathing_state` | Map load |
| Tile region table, split table, region records (walkability, group, tile count, neighbors, center, area) | `build_pathing_regions` and its helpers (`rebuild_pathing_region_neighbors_and_groups`, `flood_fill_pathing_region_group`, `merge_small_pathing_regions`, `compact_pathing_regions_and_remap_ids`, `build_split_pathing_regions`), all under `build_pathing_state` | Map load |
| Same, from a saved game | `deserialize_pathing_state` | Save load only; replays never reach it |
| Region `priority` (+0x28; +0x20 in the 32-bit dump layout) | The tail of `build_pathing_state` (the store, relative to a cursor on the ground neighbor count, which the field index misses), after `build_pathing_regions` and the contours: the distinct groups among the region's unwalkable neighbors of at least 4 tiles, 0 under 2, else at most 5 (`computer-ai.md` 6.4) | Map load |
| Region neighbor lists and both neighbor counts | `temporarily_remove_choke_region`, restored before return by `get_choke_point_regions` | Inside one computer-AI query (callers: `initialize_ai_town_choke_regions`, `ai_calculate_chokes_for_placement`, `activate_ai_regions_around_town`) |
| Region `search_scratch` (+8) | The region search (1.4) and the short search (1.6) | Inside one search; cleared before it returns |
| `DynamicPathingState.collision_bounds` | `set_pathing_collision_bounds_for_unit_id_or_size` | Before every clearance test; a scratch, not state |

These were found through the database's field indices on `DynamicPathingState.arrays`,
`.array_counts`, `.edge_array_growth_limits`, `PathingState.tile_regions`, `.split_regions` and
`PathingRegion.group_id`, `.priority`, `.search_scratch`. Those indices missed at least one reader
(`is_unit_in_same_pathing_group_as_position` reads `group_id` and is not listed) and the priority's
writer, so "no other writer" is strong evidence, not proof.

**Consequences.**

- Region groups, reachability and the contours are pure functions of the map. Building, landing,
  lift-off, creep and doodads change none of them. Creep changes tile flags, which the terrain fit
  of placement.md 1.1 step 2 reads directly; the contours do not see creep.
- Units, buildings included, block paths only through the short search's per-expansion obstacle
  edges (1.6.3) and the unit tests (`find_blocking_unit_or_terrain_at_position`, 1.8.1). The terrain
  fit of placement.md 1.1 does not see buildings.
- The AI's choke query mutates the neighbor lists and restores them in one call. The removal
  decrements **both** the walkable and the all-neighbor counts even when the removed neighbor was
  not walkable; the restore increments both and copies the saved list back, most recent first, so
  the net effect is nil. Only computer players run it.

### 1.2 `make_path` and the path record

`make_path(unit, target)`. Its callers are the movement states (`step_unit_movement`, six sites, and
`step_unit_movement_follow_path`); the target is the
unit's move target *(inferred from the call sites)*.

1. **Keep test** (`unit_can_keep_current_path_waypoint`). If it passes, return 1 with
   no other effect.
2. **Not a ground unit** (status 0x100000 clear): set the move target to `target` through
   `unit_update_move_target_position` (movement.md 7.1), then reallocate the path: push the current
   path, if any, on the free list, pop the head (so a unit that had a path gets its own slot back),
   and fill a single-step record: source = position, next waypoint = destination = `target`, one
   waypoint (`target`), counts 1/1/1, cursors 0, flags 0, delay 0. The start frame, dodge unit,
   saved speed and slide direction are **not** written, and nor is the region word after the
   waypoint. If the pool is empty the unit has no path and `make_path` still returns 1.
3. **Ground unit**: `update_unit_path_waypoint` (1.3). On failure return 0 (the unit then has no
   path). On success set the next waypoint (`set_flingy_next_move_waypoint`: facing
   target and next waypoint both become the point; if the next waypoint changed, set turn pending,
   flingy flag 1) and return 1. A second call to the keep test follows; its result is discarded and
   it has no side effects.

**Keep test**, for a unit with a path, with `p` the unit's position and `n` the path's next
waypoint. Keep (1) if any of these holds, tested in order; otherwise 0:

1. No path, or `p == n`: **not** kept (0).
2. `n` equals the move target (both words): keep.
3. The flingy's movement control is not 0: keep.
4. `d = approximate_distance(p, n)` (movement.md 5.8) `> 16`, signed: keep.
5. `2 * d >= circular_direction_distance(movement_direction, target_direction)`: keep.
6. The waypoint cursor is before the last waypoint: not kept.
7. The region at `p` differs from the path's region word at index `waypoint_count * 2 +
   current_region_index` of `route_data`: keep. Otherwise not kept.

**The record** (`Path`, 128 bytes):

| Offset | Field |
|---|---|
| 0x00 | Source point (x, y), i16 each |
| 0x04 | Next waypoint (x, y) |
| 0x08 | Destination (x, y) |
| 0x0C | Start frame, u32 |
| 0x10 | Dodge unit (unique id), u32 |
| 0x14 | Saved speed, u32 |
| 0x18 | Flags: bit 0 "move target changed" (read by movement's U) |
| 0x19 | Delay (movement's ScoutPath countdown) |
| 0x1A | Slide direction |
| 0x1B | Total region count of the full route, u8 |
| 0x1C | Region count stored, 0x1D region cursor (signed byte) |
| 0x1E | Waypoint count, 0x1F waypoint cursor |
| 0x20 | 48 words: `waypoint_count` (x, y) pairs, then `region_count` region ids |

The 32-bit build's record is the same 128 bytes at the same offsets (witnessed). The unit's path
pointer is at Unit +0x188 in the 64-bit build and +0x100 in the 32-bit one. That offset was found
by scanning every unit record of the dumps for pointers into `path_array`; no other offset holds
one, and BWAPI's 0xFC is wrong for this build.

**The pool** holds 1024 records (`path_array`, head `first_free_path`). At game start
(`initialize_path_pool`) the pool is zeroed and each record `k` gets a link of `k + 2`
at +0 and `k + 1` at +4; the last link is 0. The head is then set to record **1** (`first_free_path`
is advanced by 0x80), so record 0 is never handed out and 1023 records are usable,
handed out 1, 2, 3, ... (witnessed at init). Allocation (`allocate_path_slot`) reads
only the link at +0 and writes nothing into the record. Freeing (`release_path_to_pool`,
`free_unit_path`, and inline in `update_unit_path_waypoint`) writes
only the first eight bytes: the free-list link at +0 (the old head's index + 1, 0 at the tail) and
the record's own index + 1 at +4. Every other byte keeps the previous owner's data. Allocation pops
the head (last in, first out). **Stale fields are observable**: the dodge unit and saved speed
are never reset on allocation, and the region word after a single-step path's waypoint is read by
keep-test step 7. OpenBW reproduces both.

### 1.3 Advancing or recomputing the waypoints

`update_unit_path_waypoint(unit, target, out)`:

1. Clear flingy flag 0x40 and set 0x10 (the path-end hints).
2. **Advance**: if the unit has a path, increment its waypoint cursor. If it is still below the
   waypoint count, go to step 6.
3. **Extend**: copy the old route (destination, waypoints, regions, cursors, total count) into a
   search record with the unit's position as the start, and free the old path. The
   path is freed before the test below, so it is freed even when no extension is attempted. If
   `region_cursor + 1 < region_count` and (`total == region_count` or `region_cursor + 4 <
   region_count`), run `recalculate_unit_path_waypoints`: it fails at once if start
   equals the old destination, otherwise it resets the search outputs and runs the waypoint build
   (1.5) on the copied region list. If it succeeds with nonzero region and waypoint counts, go to
   step 5.
4. **Fresh**: if the unit still has a path, go to step 6. That never happens here, because step 3
   freed any path. Otherwise search from the position to `target` (`calculate_unit_path_waypoints`:
   region search 1.4, then the build 1.5). Fail (return 0) if it fails or yields zero
   regions or waypoints.
5. **Store**: if the search reached its final endpoint (1.5) and that
   endpoint differs from `target`, apply the substitute (1.7.3) and set the immovable flag (0x80000)
   to the search's "stuck" flag. Then trim and allocate (below); the unit's path is set to the
   result before the null test, so on an empty pool the unit has no path and the call returns 0.
   Then write, in order:
   - delay 0, start frame = the current frame, flags 0;
   - the waypoint count and waypoint cursor 0, the region count and the total;
   - the region cursor = min(cursor, region count), a **signed 8-bit** compare of the search's
     cursor's low byte with the count byte, so -1 stays -1;
   - the waypoints, then the regions at word `2 * waypoint_count`;
   - source = position and destination = the endpoint if the search reached its final endpoint,
     else `target`. An
     endpoint the build moved without reaching it, such as a nudge (1.7.2), is not stored; on an
     extension the destination is `target`, not the old record's.

   The next waypoint (+4) is written only in step 6. The dodge unit, saved speed and slide
   direction are not written.
6. Read waypoint `cursor` into the next waypoint and `out`. If it equals the move target, clear
   flag 0x10; else if `approximate_distance(next, destination) < 16`, set flag 0x40. Return 1.

**Trim** (`allocate_path_for_route_counts`; the preamble before the arithmetic is
anti-tamper code with no effect on state *(inferred)*): with `w` waypoints and `r` regions, if
`((r + 2w) * 2 + 35) & 0xFFFC > 128`: when `w < 24`, `r = (24 - w) * 2`; otherwise `w = 23` and
`r = 1`. The first `w` waypoints and first `r` regions are kept. The search can hold 50 of each.

### 1.4 Region search (the long path)

`calculate_path`, A* over regions. `S` and `E` are the start and end regions (the
regions at the start and end points, `get_region`), `src_group` is `S`'s group.

**Nodes and heap.** Up to 350 nodes (40 bytes each, on the stack) and a 1-based binary min-heap of
at most 125 entries keyed on `total` (signed 32-bit), with a sentinel of total -1 at index 0.

- *Push*: append, then sift up while the parent's total is **greater than or equal to** the new
  node's. A pushed node rises above parents with an equal total.
- *Pop*: take index 1, decrement the size, move the old last entry to
  1. Then sift down while `i <= size / 2`, with `c = 2i`. The right child `c + 1` is read only if
  `c < size`, and is taken only when its total is strictly smaller. Stop when the moving node's
  total is **less than or equal to** the child's. The pop on hitting a limit and the
  short search's heap (1.6.1, its own inline copy) use the same code.
- *Decrease key*: find the node by scanning from the last index down, then sift up as for a push.

The node array starts empty for every pass: the root is always the array's first node (written at
the start), so the 350-node limit and the fallback's scan count one pass only.

**Positions**. A node's point is:
1. the start point (24.8, `x << 8`) if its region is `S`;
2. else the region's center (24.8) if its region is not the pass's **end region**;
3. else the end point.

The end region is `E` on the first pass and the substitute `G` on the retry. In the backward pass
the root `E` therefore sits at the end point, and on the retry `G` sits at the end point while `E`
sits at its center.

**Search** from `root` toward `goal`, heuristic target `T`:

1. The root node has heuristic `0x400000`, cost 0, total `0x400000`, no parent; it is pushed and its
   region's scratch points at it.
2. Pop `cur`. If its region is the goal, stop: found.
3. Mark `cur` closed. Its neighbors are the first `ground_neighbor_count` (+0x06) ids of its list
   if its group is `src_group`, else all `all_neighbor_count` (+0x07) ids, in list order.
   The all-neighbor count includes region 0, listed last. The region's
   ignored-neighbor byte (64-bit +0x29, 32-bit +0x21) is not read here, so the region search can
   visit region 0.
4. For each neighbor `r`, with `c = approximate_distance(point(cur), point(r))` doubled if `r`'s
   group is not `src_group`:
   - **New**: create a node: parent `cur`, `h = approximate_distance(point(r), T)`, `g = g(cur) + c`,
     `total = h + g`, open; push. Then stop expanding `cur` if the heap holds 125 entries
     or 350 nodes exist.
   - **Existing** whose node is `cur`'s parent: skip. This is tested before any cost is computed
    .
   - **Existing**, `g(cur) + c >= g(n)`: skip. Otherwise set parent and `g`; if `n` was closed,
     reopen it with the new total and push; if it is open and its total changed, update it in
     place. Either way, then stop expanding `cur` if the heap holds 125 entries. There
     is no 350 test here, since no node was created.
5. After expanding: if the heap holds 125 or 350 nodes exist, the result is the **heap top**
   (popped). Otherwise, if the heap is empty go to 6, else go to 2.
6. **Unreachable fallback**: flag "region path incomplete"; the result is the node with the
   smallest `h`, scanning in creation order with a strict `<`, starting from the root with its `h`
   recomputed as the distance from **its region's center** to `T`. Ties go to the earliest node.

All distances are `approximate_distance` on 24.8 values in signed 32-bit.

**Direction and retry.**

- Same group: search forward, `root = S`, `goal = E`, `T` = end point.
- Different groups, first attempt: search **backward**, `root = E`, `goal = S`, `T` = start point.
  If the result is `S`, done (reversed). Otherwise clear every node's region scratch, make the
  result's region `G` the new goal and the pass's end region, and search **forward**
  from `S` to `G` with `T` = the original end point (`T` is `search_forward ? end : start`);
  in this pass `G`'s node point is also the original end point.

**Output.**

- Forward: count the chain from the result to the root; if it is longer than 50, drop nodes from
  the result end so the 50 nearest the root remain; write them root first.
- Reversed: walk from the result (the `S` node) toward the root, writing regions while their group
  is `src_group` (stop at the first that is not), at most 50 written; the count runs on to the stop.
- `total_region_count` = the counted length as a **u8**, `region_count = min(total, 50)` (16-bit
  before truncation), region cursor = -1. Clear every node's scratch. Succeed if the count is
  positive.
- `S == E` skips the search: one region, cursor -1, total 1.

`unit_can_path_to_position`: 1 for a unit without pathing flag 1, else whether the
group of the unit's region (`get_unit_pathing_region`) equals the group of the point's region.

### 1.5 From regions to waypoints

`build_unit_path_waypoints`, run after every region search and every extension:

1. Region cursor + 1. Scan forward from it for the start region (the region at the search's start
   point); fail if absent. The cursor becomes its index `i`.
2. **Target point.** If `region_count - i <= 3`, use the endpoint ("near"). Otherwise the center of
   region `i + 2` (`center >> 8`, arithmetic, per axis), not near.
3. **Target region.** Region `i + 1` if there is one. At the last region: none (0x1FFE), and if the
   start region is not the end region, move the endpoint into the start region (1.7.1), set "stuck"
   and treat as near. The target point chosen in step 2 is not updated. The end region is taken to
   be the region at the endpoint (an assumption of the implementation, not read).
4. **Target unit** (only when near): the unit's move-target unit; if none, the first candidate of
   `find_unit_collision_candidates_at_position(unit, endpoint)` (unit-finder.md 4.1) that
   `unit_blocks_pathing_for_unit` (1.6.3) accepts. A beacon is dropped.
5. With a target unit: its collision box (`unit_collision_rect`: position less and
   plus the type's extents, not its finder box) grown by the mover, `L - right - 1`,
   `R + left + 1`, `T - bottom - 1`, `B + top + 1`. A target unit loaded into a transport has no
   finder box but keeps its position, so units following it stop on that box's border
   (witnessed: a 2021 replay at 24876, `turret30-f24870`). If the start point lies on that box's border (x on the left or
   right edge with y in range, or y on the top or bottom edge with x in range, inclusive), the
   result is one waypoint at the start, and the endpoint becomes
   the start point too. "Reached final endpoint" is set and "stuck" is clear. Done,
   without a search.
6. Without one (only when near): the target box is (-32000, ...) and the target point is nudged
   (1.7.2); if the nudge moves it, the endpoint becomes the nudged point too.
7. Run the short search (1.6) toward the target point. On failure, fail.
8. With `last` the last waypoint: if the search reached its goal, then if not near and `last` is the
   target point, clear "reached" and finish; otherwise the endpoint becomes `last`. If it did not
   reach and there is no target region, set "reached" and "stuck" and the endpoint becomes `last`.

### 1.6 The short search

`search_unit_path_waypoints(search, target, target_region)`. Read in full, including
the per-node expansion (1.6.2), the obstacle edges (1.6.3) and the coverage map (1.6.5).

#### 1.6.1 Setup and the main loop

- `penalize` = the target region is below 2500 and walkable (not 0x1FFD). The goal-neighbor region
  is the target region, or the region at the endpoint when there is none. Its ground neighbors,
  except the start region, are marked (region scratch = 1).
- Up to 250 nodes (`pathfinder_nodes`) and a heap of 150 (`pathfinder_open_set`), with the same
  push, pop and decrease-key rules as 1.4. The root is the start point
  in the start region, with all eight directions allowed, heuristic `0x400000`, cost 0, depth 0, no
  parent. Its "in target region", "in marked region" and goal flags are 0, so it is in neither
  pending count. Both counts start at 0.
- `h` = `approximate_distance` from the node's point to the target point, 24.8. Step cost =
  `approximate_distance` between the points, doubled when `penalize` and the node's region is
  neither the target region nor the start region.
- Loop: pop `cur`.
  1. If `cur` is a goal node, stop: "reached final endpoint".
  2. Mask `cur`'s directions by the coverage map (`mask_pathfinder_node_directions_by_coverage`)
     if any remain.
  3. **Tired** (sticky): becomes set if nodes are pending in the target region, no goal candidate
     has been seen, and not (target point == endpoint and fewer than 150 nodes exist). Also set if
     nodes are pending in marked regions, no goal candidate has been seen, and at least 200 nodes
     exist. The node counts include the root (they compare byte offsets, 0x1770 and 0x1F40, against
     the node array's used size).
  4. If `cur` is in the target region and tired: the result is `cur`.
  5. Close `cur`; decrement the target-region and marked-region pending counts for it. If it is in a
     marked region and tired, go to the fallback.
  6. If a goal candidate was seen, or tired, or `cur` has no directions: next pop. Otherwise
     expand `cur` (1.6.2), add the expansion's areas to the coverage map, and process its
     candidates in order:
     - A non-goal candidate with directions has them masked by coverage; skipped if none remain.
       A goal candidate sets "goal seen". This is the first thing done for each candidate.
     - Look up an existing node with the same point (creation order, first match). The scan
       starts at node 1, so the root is never matched.
     - **New**: create it (depth + 1, `g`, `h`, flags: in target region, in marked region, goal),
       closed if it has no directions and is not a goal, else pushed and counted in the pending
       counts. Stop the candidate loop if the heap holds 150 or 250 nodes exist.
     - **Existing**: skip if it is `cur`'s parent. If the new cost is strictly lower: reparent,
       depth, cost; if closed, reopen with the candidate's directions and goal flag and push, and
       count it pending; if open, update in place. Then stop if the heap holds 150. If not lower and
       the node is open: AND its directions with the candidate's.
  7. If the heap holds 150 or 250 nodes exist, and no goal was seen and nothing is pending in the
     target region: go to the fallback. If the heap is empty: the fallback. Else next pop.

  "Goal seen" in steps 3, 6 and 7 is a local of the main loop.
  It is set only by candidates the loop reaches, so a candidate loop that stops at a limit before
  a goal candidate leaves it clear. The workspace's own "goal seen" flag (workspace +0x9A) is set
  by `add_pathfinder_expansion_candidate`, before its 32-candidate check, and by the area-goal
  append, but nothing reads it.

#### 1.6.2 Expansion

Before each expansion the workspace's edge arrays are reset to the global contours
(`restore_pathfinder_dynamic_arrays`) and the per-side buffer counts, the candidate
list and the "goal seen" flag are cleared (`reset_pathfinder_expansion_state`). The
mover's offsets come from its **type's** extents
(`set_pathing_collision_bounds_for_unit_id_or_size`):
inner `o = [top, -right, -bottom, left]` and outer `O = [top + 1, -right - 1,
-bottom - 1, left + 1]`. For an edge `e` on side `s`: `e.pos'` = `pos + o[s]`, `e.from'` = `from +
o[flags & 3]`, `e.to'` = `to + o[(flags >> 2) & 3]`; `e.pos"`, `e.from"`, `e.to"` the same with `O`.
Direction bits: NE 0x01, SE 0x02, SW 0x04, NW 0x08, N 0x10, E 0x20, S 0x40, W 0x80. `(x, y)` is
the node's point and `d` its directions after coverage masking.

**Area and local edges** (`prepare_pathfinder_node_expansion`):

1. `minx, miny, maxx, maxy = x - 64, y - 64, x + 64, y + 64` (16-bit); `miny = 0` if `y - 64 < 0`,
   `minx = 0` if `x - 64 < 0`, `maxy = H - 1` if `y + 64 >= H`, `maxx = W - 1` if `x + 64 >= W`.
   Then `miny = y` if `d & 0x19 == 0`, `maxx = x` if `d & 0x23 == 0`, `maxy = y` if `d & 0x46 == 0`,
   `minx = x` if `d & 0x8C == 0`.
2. Copy the contour edges that can reach the area into four buffers of 128, by side, in array order
   (`copy_dynamic_pathing_edges_for_expansion`): side 0 from the lower bound of `miny -
   o[0] - 1` while `pos <= y - o[0] - 1`; side 1 from the upper bound of `x - o[1]` while `pos <=
   maxx - o[1] + 1`; side 2 from the upper bound of `y - o[2]` while `pos <= maxy - o[2] + 1`; side 3
   from the lower bound of `minx - o[3] - 1` while `pos <= x - o[3] - 1`. An edge is kept if its
   inner range meets the area on the other axis (`from' <= max`, `to' >= min`).
3. Add unit edges (1.6.3). Both use the insert-or-merge rule below.
   `prepare_pathfinder_node_expansion` runs the terrain copy, then the unit pass
  . The two passes share each side's edge count, zeroed by
   `reset_pathfinder_expansion_state`, so unit edges go into the same buffer after the terrain
   edges.
4. Nearest edge per side, `ne[s] = find(s, v, a, b, limit)`, and shrink the area: `ne[0] =
   find(0, y, x, x, miny - 1)`, then `miny = ne[0].pos' + 1`; `ne[1] = find(1, x, y, y, maxx + 1)`,
   `maxx = ne[1].pos' - 1`; `ne[2] = find(2, y, x, x, maxy + 1)`, `maxy = ne[2].pos' - 1`; `ne[3] =
   find(3, x, y, y, minx - 1)`, `minx = ne[3].pos' + 1`.
5. Prune: clear NE if `miny == y` and `maxx == x`; if `maxy == y`, clear SE when `maxx == x` and SW
   when `minx == x`; clear NW if `miny == y` and `minx == x`; clear N, E, S, W when `miny`, `maxx`,
   `maxy`, `minx` respectively equals the node's coordinate.
6. Cardinals, in order: N set: `d |= 0x09`, add `(x, miny)` with `ne[0] ? 0xA6 : 0xBF`. E set: `d |=
   0x03`, add `(maxx, y)` with `ne[1] ? 0x5C : 0x7F`. S set: `d |= 0x06`, add `(x, maxy)` with `ne[2]
   ? 0xA9 : 0xEF`. W set: `d |= 0x0C`, add `(minx, y)` with `ne[3] ? 0x53 : 0xDF`.
7. Quadrants NE, SE, SW, NW for each of `d`'s bits 0x01, 0x02, 0x04, 0x08, in that order
   (`expand_pathfinder_node_directions`). Each could stop the rest by returning nonzero,
   but all four always return 0.

**`find(s, v, a, b, limit)`** (`find_{south,west,east,north}_pathfinder_obstacle_edge`):
side 0 starts below the upper bound of `v -
o[0]` and walks down while `pos >= limit - o[0]`; side 3 the same with `o[3]`; side 1 starts at the
lower bound of `v - o[1]` and walks up while `pos <= limit - o[1]`; side 2 the same with `o[2]`. It
returns the first edge with `max(from', a) <= min(to', b)`, or none. Binary searches compare
doubled 16-bit values (`2 * key ± 1` against `2 * pos`), so they are lower and upper bounds.

**Insert or merge** (`insert_or_merge_pathfinder_obstacle_edge`). The scan starts at a
cursor the caller passes in, and the function never resets it. The callers use it differently:
- **Terrain copy:** keeps one cursor per side. It is set to the buffer's start once, before that
  side's loop, and carries over from call to
  call.
- **Unit pass:** sets the cursor to the buffer's start **before every edge**.

From the cursor:
- skip edges with a smaller `pos`;
- at an edge with a larger `pos`, insert before it;
- at an equal `pos` whose `to'` is below the new `from'`, skip;
- at an equal `pos` with `to' >=` the new `from'`: insert before it if its `from' - 1 >` the new
  `to'`, else **merge**. In a merge its raw `from` becomes the smaller raw `from` and its raw `to`
  the larger raw `to`; its flags are unchanged.
- At the buffer's end, append.

The cursor moves to the inserted or merged edge. A merge returns at once: a widened
edge is not merged again with the edges after it. There is no capacity check (5). So a unit edge
is compared with every edge of its `pos`, from the lower bound of that `pos`, whatever the finder
order. A terrain edge is compared only from the last insertion on, which is equivalent because the
contour arrays are walked in sorted order.

**Candidates** (`add_pathfinder_expansion_candidate`): ignored if it is the node's
point. A goal if, with a target unit, it lies on the target box's border (x on its left or right
edge with y inside, or y on its top or bottom edge with x inside, inclusive), or if it equals the
target point; a goal takes directions 0xFF and sets "goal seen". Ignored when 32 candidates exist.
A non-goal at the point of an earlier candidate ANDs its directions into that one; otherwise it is
appended.

**Areas** (`add_pathfinder_destination_candidate_if_in_area`,
`record_pathfinder_expanded_area`): `area(x1, y1, x2, y2)` normalizes the corners; if
the target point lies inside (inclusive) it appends a goal candidate at the target with no count
check and no de-duplication; then the area is recorded for the coverage map (at most 8 per
expansion, of room for 40).

**Quadrants.** `add` is a candidate, `prev`/`next` the neighboring edge in the side's buffer (the
loop ends at the buffer's end), comparisons signed. `minx, miny, maxx, maxy` are updated where
shown and carry from a quadrant's first half to its second.

```
NE: if x < maxx:
      xv = maxx; yv = miny; ey = miny
      if ne[1]: ey = ne[1].from' - 1; yv = max(yv, ey)
      m = 0x3B; e = find(0, y - 1, x, xv, yv - 1)
      if e: yv = e.pos"; m = xv == e.to" ? (e.flags & 0x20 ? 0x33 : 0) : xv < e.to" ? 0x22 : m
      if ne[1]: m &= 0xFD; if ey < yv: m &= 0xDE
      if yv >= y: m |= 0x44 else add(xv, y, 0xE7)
      add(xv, yv, m); if yv == miny: add(x, yv, 0xDD)
      if e:
        if xv > e.to": add(e.to", e.pos", 0x11)
        loop: if e.from" < x: maxx = x; break
              maxx = e.from"; add(e.from", e.pos", 0x18)
              e = prev(e) or break; if e.pos" != yv or e.to" < x: break
              if e.to" <= xv: add(e.to", e.pos", 0x11)
      area(x, y, xv, yv); y = yv
    if y > miny:
      xv = maxx; yv = miny
      if ne[0]: ex = ne[0].to' + 1; xv = min(xv, ex)
      m = 0x3B; e = find(1, x + 1, yv, y, xv + 1)
      if e: xv = e.pos"; m = yv == e.from" ? (e.flags & 0x10 ? 0x39 : 0) : yv > e.from" ? 0x18 : m
      if ne[0]: m &= 0xF7; if ex > xv: m &= 0xDE
      if xv <= x: m |= 0x84 else add(x, yv, 0xDD)
      add(xv, yv, m); if xv < maxx: add(xv, y, 0x01)
      if e:
        if yv < e.from": add(e.pos", e.from", 0x21)
        while e.to" <= y:
          add(e.pos", e.to", 0x22); e = next(e) or break
          if e.pos" != xv or e.from" > y: add(xv, y, 0x21); break
          if e.from" >= yv: add(e.pos", e.from", 0x21)
      area(x, y, xv, yv)

SE: if x < maxx:
      xv = maxx; yv = maxy; ey = maxy
      if ne[1]: ey = ne[1].to' + 1; yv = min(yv, ey)
      m = 0x67; e = find(2, y + 1, x, xv, yv + 1)
      if e:
        if x < e.from": add(e.from", e.pos", 0x44)
        yv = e.pos"; maxx = e.from"
        while e.to" < xv:
          add(e.to", e.pos", 0x42); f = next(e) or break
          if f.pos' - 1 != yv or f.from' - 1 >= xv: break
          e = f; if e.from" <= xv: add(e.from", e.pos", 0x44)
        m = xv == e.to" ? (e.flags & 0x20 ? 0x63 : 0) : xv < e.to" ? 0x21 : m
      if ne[1]: m &= 0xFE; if ey > yv: m &= 0xDD
      if yv <= y: m |= 0x18 else add(xv, y, 0xBB)
      add(xv, yv, m); if yv == maxy: add(x, yv, 0xDE)
      area(x, y, xv, yv); y = yv
    if y < maxy:
      xv = maxx; yv = maxy
      if ne[2]: ex = ne[2].to' + 1; xv = min(xv, ex)
      m = 0x67; e = find(1, x + 1, y, yv, xv + 1)
      if e:
        if e.pos" < maxx: add(e.pos", y, 0x02)
        if e.from" > y: add(e.pos", e.from", 0x21)
        xv = e.pos"
        while e.to" < yv:
          add(e.pos", e.to", 0x22); f = next(e) or break
          if f.pos' - 1 != xv or f.from' - 1 >= yv: break
          e = f; if y <= e.from" <= maxy: add(e.pos", e.from", 0x21)
        m = yv == e.to" ? (e.flags & 0x20 ? 0x66 : 0) : yv < e.to" ? 0x44 : m
      if ne[2]: m &= 0xFB; if ex > xv: m &= 0xBD
      if xv <= x: m |= 0x88 else add(x, yv, 0xDE)
      add(xv, yv, m); area(x, y, xv, yv)

SW: if x > minx:
      xv = minx; yv = maxy; ey = maxy
      if ne[3]: ey = ne[3].to' + 1; yv = min(yv, ey)
      m = 0xCE; e = find(2, y + 1, xv, x, yv + 1)
      if e: yv = e.pos"; m = xv == e.from" ? (e.flags & 0x10 ? 0xCC : 0) : xv > e.from" ? 0x88 : m
      if ne[3]: m &= 0xF7; if ey > yv: m &= 0x7B
      if yv <= y: m |= 0x11 else add(xv, y, 0xBD)
      add(xv, yv, m); if yv == maxy: add(x, yv, 0x77)
      if e:
        if xv < e.from": add(e.from", e.pos", 0x44)
        loop: if e.to" > x: add(x, e.pos", 0x21); minx = x; break
              minx = e.to"; add(e.to", e.pos", 0x42)
              e = next(e) or break; if e.pos" != yv or e.from" > x: break
              add(e.from", e.pos", 0x44)
      area(x, y, xv, yv); y = yv
    if y < maxy:
      xv = minx; yv = maxy
      if ne[2]: ex = ne[2].from' - 1; xv = max(xv, ex)
      m = 0xCE; e = find(3, x - 1, y, yv, xv - 1)
      if e: xv = e.pos"; m = yv == e.to" ? (e.flags & 0x20 ? 0xC6 : 0) : yv < e.to" ? 0x42 : m
      if ne[2]: m &= 0xFD; if ex < xv: m &= 0xBB
      if xv >= x: m |= 0x22 else add(x, yv, 0x77)
      add(xv, yv, m); if xv > minx: add(xv, y, 0x04)
      if e:
        if yv > e.to": add(e.pos", e.to", 0x84)
        while e.from" >= y:
          add(e.pos", e.from", 0x88); e = prev(e) or break
          if e.pos" != xv or e.to" < y: add(xv, y, 0x84); break
          if e.to" <= yv: add(e.pos", e.to", 0x84)
      area(x, y, xv, yv)

NW: if x > minx:
      xv = minx; yv = miny; ey = miny
      if ne[3]: ey = ne[3].from' - 1; yv = max(yv, ey)
      m = 0x9D; e = find(0, y - 1, xv, x, yv - 1)
      if e:
        if x <= e.to": add(x, e.pos", 0x22) else add(e.to", e.pos", 0x11)
        yv = e.pos"; minx = e.to"
        while e.from" > xv:
          add(e.from", e.pos", 0x18); f = prev(e) or break
          if f.pos' + 1 != yv or f.to' + 1 <= xv: break
          e = f; if e.to" >= xv: add(e.to", e.pos", 0x11)
        m = xv == e.from" ? (e.flags & 0x10 ? 0x9C : 0) : xv > e.from" ? 0x84 : m
      if ne[3]: m &= 0xFB; if ey < yv: m &= 0x77
      if yv >= y: m |= 0x44 else add(xv, y, 0xEE)
      add(xv, yv, m); if yv == miny: add(x, yv, 0x7B)
      area(x, y, xv, yv); y = yv
    if y > miny:
      xv = minx; yv = miny
      if ne[0]: ex = ne[0].from' - 1; xv = max(xv, ex)
      m = 0x9D; e = find(3, x - 1, yv, y, xv - 1)
      if e:
        if e.pos" > minx: add(e.pos", y, 0x08)
        if e.to" < y: add(e.pos", e.to", 0x84)
        xv = e.pos"
        while e.from" > yv:
          add(e.pos", e.from", 0x88); f = prev(e) or break
          if f.pos' + 1 != xv or f.to' + 1 <= yv: break
          e = f; if e.to" >= yv: add(e.pos", e.to", 0x84)
        m = yv == e.from" ? (e.flags & 0x10 ? 0x99 : 0) : yv > e.from" ? 0x11 : m
      if ne[0]: m &= 0xFE; if ex < xv: m &= 0xE7
      if xv >= x: m |= 0x21 else add(x, yv, 0x7B)
      add(xv, yv, m); area(x, y, xv, yv)
```

Functions: NE `expand_pathfinder_northeast`, SE `expand_pathfinder_southeast`,
SW `expand_pathfinder_southwest`, NW `expand_pathfinder_northwest`. Every constant, comparison and
step above was compared with OpenBW's
`add_neighbors(0..3)` and matches.

#### 1.6.3 Units as obstacles

`add_blocking_unit_edges_for_expansion` walks the unit finder's arrays (unit-finder.md
2.1) near the expansion and turns each qualifying unit's finder box into one edge per side, added
with the insert-or-merge rule of 1.6.2. With `o` the mover's offsets (top, -right, -bottom, left)
and the expansion's point and area:

| Side | Array, from | Walk while | Entry kept | Edge (pos; range; flags) | Range test |
|---|---|---|---|---|---|
| 0 | y, lower bound of `area.top - top - 1` | `coord < y - top` | a unit's `B` | `B`; `L..R`; 0x3D | `L - right <= area.right`, `R + left >= area.left` |
| 1 | x, lower bound of `x + right` | `coord <= area.right + right + 1` | a unit's `L` | `L`; `T..B`; 0x32 | `T - bottom <= area.bottom`, `B + top >= area.top` |
| 2 | y, lower bound of `y + bottom` | `coord <= area.bottom + bottom + 1` | a unit's `T` | `T`; `L..R`; 0x3D | as side 0 |
| 3 | x, lower bound of `area.left - left - 1` | `coord < x - left` | a unit's `R` | `R`; `T..B`; 0x32 | as side 1 |

A unit qualifies if it is the search's target unit, or `unit_blocks_pathing_for_unit(candidate,
mover)`: (the candidate is at its move target, or it is the exempt unit
`pathing_move_target_check_exempt_unit`, or `pathing_include_unreached_units` is set) and it is not
a map door and `unit_blocks_movement_of_unit(candidate, mover)`.

**Which entry is a unit's `B`, `L`, `T` or `R`** is decided by array index, not by coordinate.
The walk's index is compared with the unit's stored position-search index (Unit +0x1d4 in 64-bit,
+0x13c in 32-bit): side 0 with `[3]` (`B`), side 1 with `[0]`, side 2 with `[2]` and
side 3 with `[1]`. Entries are 8 bytes: the 1-based unit index (i32) and the coordinate (i32), of
which the edge takes the low word. The edge's range is read from the other array through the
unit's other two indices. Per entry, in order:
1. the walk bound;
2. the index test;
3. building the edge;
4. the range test (signed 16-bit);
5. "is the target unit";
6. only if it is not the target unit, `unit_blocks_pathing_for_unit`;
7. insert-or-merge.

Units are visited in finder order. The unit pass resets its cursor before every edge (1.6.2), so
every unit edge is compared with every edge of its `pos`, and equal-coordinate finder order does
not change which edges merge. This is also OpenBW's rule (`pf_add_local_edge`). An earlier reading
said the merge scans from the cursor left by the last insertion, so overlapping unit edges could
stay unmerged. A capture refuted it, and the binary agrees. In the capture, three mineral fields
share a right edge (`R` = 127, y ranges 256..287, 288..319, 352..383). The recorded path is
reproduced only if the first two merge (`real_paths`, record 8).

#### 1.6.4 Fallback and output

Fallback (also sets a statistics flag):

1. For each node after the root: bump its region's mark if marked; for each open node, mask its
   directions by coverage; if none remain, close it (and decrement the target-region count if it is
   in that region), else count it, and count it again as "in the endpoint region" if its region is
   the endpoint's.
2. If target point == endpoint: the count becomes the endpoint-region count; then for each marked
   neighbor region in list order: a mark below 2 adds 1 and ends the loop; otherwise subtract
   `mark / 2` (truncating) and clamp at 0.
3. Root `h` = distance from the root to the target point.
4. **Count 0 and nothing pending in the target region**: result = the node with the smallest `h`
   below the root's `h` (strict, creation order, root on ties) among nodes that qualify: any node
   when target point == endpoint; else nodes in the start region. "Reached" and "stuck" are set.
5. **Otherwise**: result = the smallest score below `0x400000` (strict, creation order, root if
   none), with score `h + g / 2` in the endpoint or target region, `h * 3 / 2` in a marked region,
   `h * 2` in the start region, `h * 4` elsewhere (divisions truncating), times 32 if closed.

Output: walk from the result through parents capturing up to 128 points, result first. With `k`
captured: `k >= 3` writes points `k-2` down to 1 (at most 49, the ones nearest the root end) and
then the result; `k == 2` writes the result; `k == 1` writes nothing and the search **fails**. Then
the marks are cleared. Success = at least one waypoint.

#### 1.6.5 The coverage map

The swept areas of every expansion are recorded per search in a map of columns, reset at the start
of each search (`reset_pathfinder_search_bounds`) to one column `[0, W)` with no
intervals.

**Adding an area** (`add_pathfinder_area_to_coverage_map`), `left..=right` by
`top..=bottom`, all signed 32-bit:

1. Find the column containing `left`. If it starts before `left`, split it at `left`: both halves
   keep copies of its intervals. A split when 128 columns exist abandons the area (returns at once).
2. If `left > right`, stop (after the split).
3. For each column from there while the column starts at or before `right`: if it ends after
   `right` (`next start - 1 > right`), split it at `right + 1` (same limit). Then, in its interval
   list (sorted, at most 10): find the first interval with `top <= its bottom + 1`. None: append
   `[top, bottom]`. If the area misses it (`bottom < its top - 1` or `top > its bottom + 1`), insert
   before it. Otherwise widen it to cover the area and merge any following intervals that now touch
   (`next top - 1 <= bottom`). Appending or inserting into a full list abandons the rest of the area.

**Masking a node's directions** (`mask_pathfinder_node_directions_by_coverage`) at
`(x, y)`: take the column containing `x` and its first interval with `y <= bottom`. If there is
none, the directions are unchanged. Otherwise build `keep`: 0x19 if `y <= top`, plus 0x46 if `y >=
bottom`. If `x` is the column's first coordinate, add 0x8C, and if a column lies to the left and its
first interval with `y <= bottom` contains `y` (`top <= y`), drop W (0x80) from `keep`, and NW
(0x08) if `y > top`, and SW (0x04) if `y < bottom`. If `x` is the column's last coordinate, add 0x23
and do the same with the column to the right, dropping E (0x20), NE (0x01) if `y > top`, SE (0x02)
if `y < bottom`. The directions become `directions & keep`.

This matches OpenBW's `pf_mark_visited` and `pf_remove_visited_flags`, including both limits (128
columns, 10 intervals) and the split-before-empty-check order.

### 1.7 Endpoint adjustments

**1.7.1 Into a region** (`initialize_pathing_position_search`):
1. Clamp the endpoint to the region's area, using the stored bounds as they are: `left..=right`,
   `top..=bottom`, with no -1 on the exclusive right and bottom.
2. Take its tile `(x / 32, y / 32)` (signed, truncating).
3. Walk a square spiral of rings of side `w` = 1, 3, ..., 15 tiles. Each ring walks right, down,
   left and up, with steps (1,0), (0,1), (-1,0), (0,-1) (a pair of i16 tables). Each side tests `w`
   points, stepping after each, then steps back once, so ring
   corners are tested twice. After a ring, step (-1,-1).
4. The first tile inside the map (`tx <u width`, `ty <u height`, in tiles) whose primary region is
   the region wins: endpoint = tile center `(tx * 32 + 16, ty * 32 + 16)`. The primary region
   (`get_tile_primary_pathing_region`) of a split tile is the split's first region,
   the one for minitiles whose mask bit is clear.
5. None found: the region's center.

Either way set "stuck".

**1.7.2 Nudge** (`nudge_position_out_of_unwalkable_regions`): the same spiral with 8-pixel
steps and sides 1, 3, 5, 7, 9, ending each ring with a step of (-8,-8). At each point it tests the
mover's box `L, T, R, B`:
- inside the map, tested in the order `L <u W`, `T <u H`, `R <u W`, `B <u H`;
- no tile under the box in a region whose walkability is 0x1FFD. The tiles are walked in rows
  `T / 32` to `B / 32`, and within a row in columns from `R / 32` down to `L / 32`, stopping at the
  first bad tile. Split tiles pass (`is_unwalkable` returns 0 for them).

The first passing point wins. When none passes, the function leaves its point at the original
minus (40, 40), but `build_unit_path_waypoints` passes a copy and keeps the original on failure,
so the point is unchanged.

**1.7.3 Applying a substitute** (`unit_apply_path_waypoint_target`): if the unit's
move-target unit is moving (its flingy flag 2), the move target becomes a point ahead of that unit;
otherwise the substitute point.
- **The point ahead:** that unit's position plus
  `((direction_vector[its movement direction] * (3 * h)) >> 8) >> 8` per axis, both shifts
  arithmetic (`flingy_direction_speed_components`). Here `h` is the
  **mover's** halt distance in 24.8 (`flingy_stopping_distance`, called on the
  mover): the `flingy.dat` halt distance when the next speed and acceleration equal the `.dat`
  values, else `next_speed² / (2 * acceleration)`.
- **Bounds:** the point ahead is kept only if inside the map (unsigned `< W`, `< H`); otherwise the
  substitute point is used.
- **The setter** is `set_flingy_move_target`, not the order-level setter, so there is
  no clamp and no "target changed" flag. It does nothing if the point equals the move target.
  Otherwise it writes the move target and the next waypoint to the point, sets flingy flags to
  `(flags & ~4) | 1`, and clears the move-target unit. The caller then puts the move-target unit
  back.

The code between those two steps is anti-tamper junk, not game logic.

### 1.8 Terrain tests

The contour edges: `pos`, `from`, `to`, `side` (0 top, 1 right, 2 bottom, 3 left of the walkable
area), `flags` (bits 0-1 and 2-3 pick an offset for each end, bits 4-5 convex ends), as the terrain
module names them. For a mover, `o = [top, -right, -bottom, left]` from its collision extents, and
an **expanded** edge is `pos + o[side]`, `from + o[flags & 3]`, `to + o[(flags >> 2) & 3]`.

**1.8.1 Is a point blocked** (`find_blocking_unit_or_terrain_at_position`), the test
behind CheckIllegal, slides and legal positions:

1. The box at the point must satisfy `x - left >= 0`, `x + right < W`, `y - top >= 0`,
   `y + bottom < H`; else **terrain** (-1).
2. Area query (unit-finder.md 4.2) on the box. Among units with `unit_blocks_movement_of_unit`
   whose stored finder box overlaps the box (inclusive, read through the unit's position-search
   indices), the **largest by collision width × height** is the blocker. The size is
   `(left + right + 1) * (top + bottom + 1)` of the candidate type's `units.dat` extents
   (`unit_collision_width`, `unit_collision_height`, each summed in 16
   bits, then multiplied). The best starts at 0 and only a strictly larger one
   replaces it, so ties keep the earlier in query order.
3. Else terrain fit as placement.md 1.1 (bounds, point walkability, contour clearance): failing is
   **terrain** (-1), passing is free (0).

**1.8.2 Box clearance** (`dynamic_pathing_position_is_clear`), ported as
`Contours::box_is_clear`. With `L, R, T, B` the box: blocked by a side-0 edge with `T <= pos < y`,
a side-1 edge with `x < pos <= R`, a side-2 edge with `y < pos <= B`, or a side-3 edge with
`L <= pos < x`, whose range `from..=to` meets the box's other axis (`L..=R` or `T..=B`). The ranges
are **not** corner-expanded here, and an edge with `pos` exactly at `x` or `y` is never tested.
`Contours::box_is_clear` was checked against this paragraph written out literally, over random
points and extents on a synthetic map with walls (512 cases): they agree.

**1.8.3 The step test** (`unit_pathing_blocks_movement_delta(unit, dx, dy)`), used for
ground movers by `unit_movement_is_blocked_by_terrain`; other movers only need their box
inside the map (`x - left >= 0`, `x + right < W`, same in y). With `p` the position and `e = p + d`:

1. If `e` is inside the unit's cached **clearance rect** (Unit +0x194 in 64-bit, +0x108 in 32-bit:
   four i16 left, top, right, bottom; inclusive): free.
2. Otherwise recompute the rect from `p` (below) and store it. If `e` is inside: free.
3. Otherwise free unless the segment test fails.

**Clearance rect** (`calculate_dynamic_pathing_clearance_rect`), starting from
`p ± 128`. The caller writes that start rect with no clamp to the map.

Four cursors on expanded edges:
- side 0 from the upper bound of `y - top`, going down;
- side 1 from the lower bound of `x + right`, going up;
- side 2 from the lower bound of `y + bottom`, going up;
- side 3 from the upper bound of `x - left`, going down.

Rounds visit sides 0, 1, 2, 3, one edge each.
A cursor dies at its array's end, or when the edge is past the current rect on its axis. The death
tests are strict and run before the edge is used:
- side 0: `pos < top`;
- side 1: `pos > right`;
- side 2: `pos > bottom`;
- side 3: `pos < left`.

An edge whose expanded range meets the rect's other axis shrinks the rect:

| Side | First choice | Second | Otherwise |
|---|---|---|---|
| 0 | `x < from` and `y - pos < from - x`: right = from - 1 | `x > to` and `y - pos < x - to`: left = to + 1 | top = pos + 1 |
| 1 | `y < from` and `pos - x < from - y`: bottom = from - 1 | `y > to` and `pos - x < y - to`: top = to + 1 | right = pos - 1 |
| 2 | `x < from` and `pos - y < from - x`: right = from - 1 | `x > to` and `pos - y < x - to`: left = to + 1 | bottom = pos - 1 |
| 3 | `y < from` and `x - pos < from - y`: bottom = from - 1 | `y > to` and `x - pos < y - to`: top = to + 1 | left = pos + 1 |

It ends after a round with no live cursor. Signed comparisons throughout. Witnessed: every unit's
stored rect in the dumps equals this computation at some point (288 of 288).

**Segment test** (`dynamic_pathing_segment_is_clear`), on the box spanned by `p` and
`e`: if moving up, side-0 expanded edges from the upper bound of `p.y - top` downward while `pos >=
e.y`; if down, side 2 from the lower bound of `p.y + bottom` while `pos <= e.y`; then if left, side 3
while `pos >= e.x`; if right, side 1 while `pos <= e.x`. On sides 0 and 2 an edge whose range meets the
span blocks unless it has both convex flags (0x10 and 0x20) and its range lies strictly inside the
span on both ends (`from > min` and `to < max`). On sides 1 and 3 the first test after the overlap
is `from < max && to > min` (where the y sides test `from < min && to > max`), so any
strict overlap blocks and the convex exemption is reached only by an edge that just touches the
span (witnessed: an SCV's construction wander, TvZ frame 11523, `tvz-f11495`). The result is a
yes/no; no edge is reported.

### 1.9 Slide directions

**Terrain** (`terrain_slide_free_direction`), for FixTerrain, with `q` = the movement
direction's quadrant (`dir >> 6`) and `d` = the proposed step: the blocked axis is x if `d.x != 0`
and (`d.y == 0` or the x-only step is blocked by 1.8.3); else y. The result:

| Blocked | q = 0 | q = 1 | q = 2 | q = 3 |
|---|---|---|---|---|
| x, moving right (`d.x >= 0`) | 0 | 0x80 | -1 | -1 |
| x, moving left | -1 | -1 | 0x80 | 0 |
| y, moving up (`d.y < 0`) | 0x40 | -1 | -1 | 0xC0 |
| y, moving down | -1 | 0x40 | 0xC0 | -1 |

The x-only probe can refresh the clearance rect (1.8.3), so it is not side-effect free.

**Blocking unit** (`slide_free_direction_for_blocking_unit`), for FixCollision; -1 means
none:

1. -1 if the blocker is hidden, or if `circular_direction_distance(movement direction,
   xy_direction(p -> next waypoint)) >= 0x50`. Let `q` be that direction's quadrant.
2. From the blocker's stored finder box: `xl = L - right - 1`, `xh = R + left + 1`, `yl = T - bottom
   - 1`, `yh = B + top + 1`.
3. **Side** of the blocker relative to the mover, from both collision boxes: 3 if `blocker.R <
   mover.L`, 1 if `blocker.L > mover.R`, 0 if `blocker.B < mover.T`, 2 if `blocker.T > mover.B`.
   Otherwise the smallest of right `|blocker.L - mover.R|`, left `|blocker.R - mover.L|`, down
   `|blocker.T - mover.B|`, up `|blocker.B - mover.T|`, in that order, a later one winning only when
   strictly smaller; they give 1, 3, 2, 0.
4. The probe point starts at the mover's box corner `(mover.L, mover.T)`. Side 0: `y = yh`, slide
   0x40 if `q = 0`, 0xC0 if `q = 3`. Side 1: `x = xl`, 0 if `q = 0`, 0x80 if `q = 1`. Side 2: `y = yl`,
   0x40 if `q = 1`, 0xC0 if `q = 2`. Side 3: `x = xh`, 0 if `q = 3`, 0x80 if `q = 2`. Otherwise -1.
5. Probe with 1.8.1: slide 0 tries `y = yl` (0), then `y = yh` (0x80); 0x80 tries `yh` (0x80) then
   `yl` (0); 0x40 tries `x = xh` (0x40) then `xl` (0xC0); 0xC0 tries `xl` (0xC0) then `xh` (0x40). The
   first free probe gives the result; both blocked give -1.

### 1.10 Legal-position search (CheckIllegal)

`unit_move_to_legal_position_if_needed`, returning 1 when it built a path out:

1. Not a ground unit, or the position is free by 1.8.1: return 0.
2. Status flag 0x1000 or 0x2000 (`unit_order_is_uninterruptible` tests both: the
   order cannot be interrupted, or the iscript is in a no-break section), or flingy flag 8: set
   collision (0x40000), return 0.
3. If the type fits the terrain at the position (placement.md 1.1): with a unit blocker, refresh the
   clearance rect (`unit_pathing_blocks_movement_delta(unit, 0, 0)`, which recomputes only if the
   position is outside the cached rect) and search around it (below); with none, the candidate is
   the position. If it does not fit: the region search below.
4. Clamp the candidate: x to `left ..= W - right - 1`, y to `top ..= H - bottom - 33`.
5. Equal to the position: set collision, return 0. Otherwise free the path; if at the move target or
   coasting, set the move target (movement.md 7.1) to it, else set the next waypoint to it; build a
   one-waypoint path to it (`set_unit_direct_path`: as the non-ground path of 1.2, no
   start frame; on an empty pool the unit has no path); zero the clearance rect; return 1.

**Around a blocking unit** (`find_legal_position_around_blocking_unit`). "Moving
blocker" = it can move and (is not at its move target, or its movement state is 0x0C or 0x0D).

1. Moving blocker: **draw A** `0..=31`; if `A < 24`, the candidate is the position (no move). Else
   go to step 4.
2. Otherwise: take the blocker's collision box grown by the mover (`L - right - 1`, `T - bottom -
   1`, `R + left + 1`, `B + top + 1`) and its four sides as segments in the order top, right,
   bottom, left. Clip each to the clearance rect, keeping the part inside it and dropping misses.
   Then for each unit from `find_units_overlapping_rect_for_pathing` on that box grown
   again by the mover's extents (border query; it keeps units that are not doors and block the
   mover, moving or not, and clears `pathing_include_unreached_units` when done), clip the
   remaining segments to that unit's grown box, in query order. The clip keeps the part **inside**
   each box, so any other blocking unit nearby removes every candidate that is not on its border
   too; the first blocker's own box keeps everything.

   **Clip** (`clip_line_to_rect`), Cohen–Sutherland on an inclusive rectangle in
   16-bit: outcodes 1 (`x < left`), 2 (`x > right`), 4 (`y > bottom`), 8 (`y < top`). While either
   end is outside: if both share a bit, reject. Move the first end that is outside (the start if
   its code is nonzero), testing its bits in the order 8, 4, 2, 1: to the top or bottom edge with `x
   = x0 + (edge - y0) * (x1 - x0) / (y1 - y0)`, or to the right or left edge with `y = y0 + (y1 - y0)
   * (edge - x0) / (x1 - x0)`, signed 32-bit division truncating toward zero, stored as 16-bit; then
   recompute that end's code. The segments here are axis-aligned, so no division by zero occurs.
3. For each surviving segment, clamp the position into its range; the nearest by
   `approximate_distance` wins, strict `<` from 9999, earliest on ties. If one exists and the type
   fits there, it is free (1.8.1) and in the mover's group, it is the candidate. Else step 4.
4. **Random step**: **draw B** `-3..=3`, then **draw C** `2..=4`. Direction = `movement direction +
   16 * B` (byte), length = `4 * C` pixels, tripled if the blocker was not moving and is a landed
   building. Point = position + `(vector[dir] * length * 256) >> 16` in x and `>> 8 >> 8` in y. If it
   is free and in the mover's group, it is the candidate.
5. Else with `d = approximate_distance(position, move target)`: if `d > 32`, **draw D** `0..=31`.
   - `d <= 32` or `D >= 24`: **draw E** `-2..=2` then **draw F** `-2..=2`; point = position +
     `(16 * E, 16 * F)`.
   - Else: **draw G** `-1..=1`, then **draw H** `2..=4`; direction = `xy_direction(position -> move
     target) + 16 * G`, length = `4 * H` (tripled as in step 4); point as in step 4.
6. Test the point with 1.8.1: terrain gives the position; a blocking unit that cannot move, when the
   original blocker was moving, gives the position; a point outside the mover's group gives the
   position; otherwise the point.

**Terrain does not fit** (`find_nearby_legal_position_in_pathing_regions`), with `r` the
region at the position:

- `r` walkable: target = `r`'s center; **draw I** `-2..=2`, then **draw J** `2..=4`; direction =
  `xy_direction(position -> center) + 16 * I`; length (24.8) = `J << 11`, or `(distance to center <<
  8) - 1` if that is not larger; point = position + `(vector * length) >> 16` in x, `>> 8 >> 8` in
  y. Outside the mover's group: the position.
- `r` unwalkable with no walkable neighbors: **draw K** `0 ..= n - 1`, with
  `n = all_neighbor_count - ignored_neighbor_count`. Region 0, listed last, is the ignored entry,
  so it is never chosen. The
  counts are read through a helper that returns `+0x07 - (signed) +0x29` (64-bit; +0x21 in
  32-bit), and this happens only after another helper found the ground count 0. Then go toward that
  neighbor's center by `min(distance, 64)`. A region with no other neighbors still draws, with
  range 0, from an empty list; the engine marks it.
- `r` unwalkable with walkable neighbors: the nearest neighbor center by `approximate_distance`,
  strict `<` from 0x8000, earliest on ties. If the position is more than 32 pixels outside that
  region's area on any side (`x + 32 < left`, `x - 32 >= right`, `y + 32 < top`, `y - 32 >= bottom`),
  step 64 pixels toward the **last** neighbor's center in list order (not the chosen one). Else
  move into the region (1.7.1 from the position); if that returns the position itself, step 64
  pixels in direction 0 (straight up).

A draw is `((rand(50) * (max - min + 1)) >> 15) + min`, unsigned (`rand_between_synced`), with
source 50 (0x32).

### 1.11 FixCollision's ranking

`step_unit_movement_fix_collision`. After movement's U and the counter increment, `b`
is the path's dodge unit. If `b` is missing, hidden, not a ground pather, no-collide, the unit
itself, or not in a blocking relationship, go to FollowPath. Otherwise the first rule that applies:

1. The unit has a move-target unit and is within distance 0 of it: **stop**, clear immovable,
   AtMoveTarget. Rank -2.
2. `b`'s box overlaps the mover's type box at the mover's move target:
   - `b`'s collision counter `< 30` and `b`'s type box at `b`'s move target does not overlap the
     mover's at its move target: rule 5.
   - Otherwise: no move-target unit, **stop as immovable**, AtMoveTarget (rank -1); else **Repath**
     (rank 0).
3. `b`'s box does not overlap the mover's type box at its next waypoint:
   - `b` moving (flingy flag 2) with direction `bd` and side `s` (1.9 step 3): **WaitFree** (rank 3)
     if `s = 0` and (`bd <= 64` or `bd >= 192`), `s = 1` and `bd <= 128`, `s = 2` and `64 <= bd <= 192`,
     or `s = 3` and (`bd == 0` or `bd >= 128`).
   - Otherwise, with `m` = 0x1D if `b`'s counter `> 2`, else `b`'s movement state: if `b` is at its
     move target or not moving, or `m == 0x1D`: **SlidePrep** with the slide direction of 1.9 if it
     is not -1 (rank 4; stores the dodge unit and direction in the path), else **TurnAndStart** with
     speed 0 (rank 2). Else `m < 0x19` or `m > 0x1A`: **RepathMovers** (rank 1); `m` is 0x19 or 0x1A:
     **WaitFree**.
4. Otherwise `b`'s counter `>= 30`, or `b`'s type box at its move target overlaps the mover's at its
   next waypoint: **Repath** (rank 0). Else rule 5.
5. If the circular distance from `xy_direction(mover -> b)` to `b`'s movement direction rounded to a
   cardinal (`< 32` → 0, `< 96` → 64, `< 160` → 128, `< 224` → 192, else 0) exceeds 64:
   **RepathMovers** (rank 1); else **WaitFree** (rank 3).

**Hold-back**: if the path is under 7 frames old (unsigned `frame - start_frame < 7`) and the rank is
0, 1 or 2, apply nothing this frame except WalkingToIdle when stuck. Rank is compared unsigned, so
the stops are never held.

**The tests**, all on collision boxes with inclusive edges:

- "Within distance 0" (`unit_is_within_distance_of_unit`, distance 0): with the mover
  replaced by its parent if it is a subunit, `gx = A.L - (B.R + 1)`, and if that is negative `gx =
  max(0, B.L - (A.R + 1))`; `gy` likewise; true if `approximate_distance(gx, gy) <= 0`. So boxes
  that overlap **or touch** (a gap of zero pixels) count.
- "`b`'s box overlaps the mover's type box at `p`" (`unit_bounds_overlap_unit_type_at_position`):
  `b.L - right <= p.x <= b.R + left` and `b.T - bottom <= p.y <= b.B + top`, with the
  mover type's extents and `b`'s current collision box: the boxes share at least one pixel.
- "`b`'s type box at `q` overlaps the mover's type box at `p`"
  (`unit_type_bounds_overlap_unit_at_position`): the same with `b`'s box taken from its
  type's extents at `q`.

## 2. State

- **Path pool**: 1024 records of 128 bytes with their full byte contents, including fields left by
  earlier owners, and the LIFO free list (1.2).
- **Per unit**: the path index (pointer at Unit +0x188 in 64-bit, +0x100 in 32-bit); the clearance
  rect (four i16 at Unit +0x194 in 64-bit, +0x108 in 32-bit, both witnessed), zeroed by movement's
  Init *(inferred from the field's writers: Init, CheckIllegal, the blocker search)* and
  by CheckIllegal when it builds a path.
- **Globals** set by movement around a search: the exempt unit and the "include units not at their
  move target" flag (1.6.3). `find_units_overlapping_rect_for_pathing` sets the flag and **clears
  it** on return.
- Static: regions, groups, contours (1.1). Search scratch (region `search_scratch`, node arrays,
  heaps, workspace, coverage map) does not outlive a search.

## 3. Ordering and RNG

- Only the legal-position search draws: source 50, in the orders of 1.10. Per call: blocker moving
  and `A < 24`: 1 draw. Otherwise 2 (B, C) if the random step is accepted; else 2 more after them
  (E, F or G, H), plus D when the move target is more than 32 away: up to 5, or 6 counting A.
  Terrain-misfit branch: 2 (I, J), 1 (K) or 0. The edge search and all tests between draws make no
  draws.
- Region search, short search, terrain tests, slides and FixCollision make no draws.
- Order-sensitive inputs: unit finder order (1.6.3, 1.8.1's area query, the border query of 1.10),
  region neighbor list order (1.4, 1.10), creation order of search nodes (all tie-breaks).

## 4. Observability

- **Next waypoint and move target** are written by `make_path` and read by movement every frame.
  The move target can be replaced by a substitute (1.7.3), which orders see.
- **Immovable** (0x80000) is set from the "stuck" flag when a substitute is applied.
- **Path fields movement reads**: flags bit 0 (U), next waypoint and the cursors and counts (keep
  test, advance), start frame (FixCollision hold-back, SlideFree's 150), dodge unit, saved speed,
  slide direction, delay.
- **Flingy flags 0x10 and 0x40** (path-end hints) are rewritten by every advance or recompute.
- **The clearance rect** is observable: the legal-position search clips its candidates to it, and
  the step test answers from a stale rect while the end point stays inside it.

## 5. Limits and failure

| Limit | Value | Effect |
|---|---|---|
| Region search nodes / heap | 350 / 125 | Result = heap top, not the goal |
| Region route stored | 50 | Forward keeps the 50 nearest the start |
| `total_region_count` | u8 | Wraps for chains over 255; changes the extend test of 1.3 |
| Short search nodes / heap | 250 / 150 | Fallback scoring (1.6.4) |
| Short search "tired" | 150, 200 nodes | Stops expanding (1.6.1 step 3) |
| Captured chain | 128 | The far end of a longer chain is cut, see 6 |
| Waypoints in a search / record | 50 / 23 or `24 - r/2` | 1.3 trim |
| Edge buffers | 128 per side | More has no defined result. The engine stops the search and marks the run inexact (`Unsupported`), since the game's result there is not "no path". Not expected within a 128-pixel window |
| Candidates | 32 | `add` ignores the 33rd. The target-in-area goal is appended without a check, and for a 33rd entry the engine stops the search and marks the run, as for the edge buffers. Not expected |
| Swept areas | 40 | At most 8 per expansion; cannot overflow |
| Coverage map | 128 columns, 10 intervals per column | The area being added is abandoned part-way (1.6.5) |
| Path pool | 1024 | Ground: `make_path` fails. Non-ground and CheckIllegal: succeed with no path |

## 6. Differences from OpenBW

- **Region retry** (1.4): after an unsuccessful backward search SC:R always searches **forward**
  from the start to the substitute region; OpenBW searches backward when the substitute's group
  differs from the start's. SC:R also places the substitute region's node at the **original end
  point** and aims the heuristic there; OpenBW uses the substitute's center for both. Either can
  change the route to an unreachable destination.
- **Captured chain over 128 nodes** (1.6.4): SC:R treats the 128th captured node as the root and
  drops it; OpenBW keeps 128 non-root nodes. The written waypoints are shifted by one node.
- **Probe point of the blocker slide** (1.9): SC:R's untouched coordinate is the mover's box corner;
  OpenBW leaves it default-constructed *(inferred from the source)*.
- **Region search node array** (1.4): SC:R starts every pass with an empty node array, so on the
  retry the 350-node limit and the unreachable fallback's scan see that pass's nodes only.
  OpenBW's `all_nodes` list is not cleared between the backward pass and the retry: the limit
  counts both passes' nodes, and its fallback scans from the first pass's root.
- **Draw K** (1.10): SC:R draws among the unwalkable neighbors minus the ignored entry (region 0);
  OpenBW draws over all of `non_walkable_neighbors`, region 0 included. The draw consumes the same
  number of values but can pick a different neighbor.
- **The 33rd candidate** (5): OpenBW's fixed-capacity vector would fail; SC:R has no room for it
  either, and the engine marks the run there.
- **The AI choke query** (1.1) temporarily edits region neighbor lists; OpenBW has no counterpart.
- **The region build's seed** (1.1): `build_initial_pathing_regions` scans from its
  seed in row order once round the map, taking each unassigned tile as a candidate rectangle and
  going on from that rectangle's right edge; it stops at the 26th candidate or once the best (the
  first largest) reaches the last region's area, and only then moves the seed to the best
  rectangle's top right. A scan that comes back round to its start creates the best region but
  leaves the seed where it was. OpenBW moves the seed after every region: a wrong lead, which the
  engine followed until this was read; do not port it back. It numbers regions
  differently on some maps (`aud-2603-f500`: the two halves of a ring of middle ground swap ids,
  so routes, path records and the computer's region records hold the other id).
- Everything else compared matches: the keep test, advance and extend conditions, trim arithmetic,
  single-step paths and their stale fields, the region heap and tie rules, neighbor sets and cost
  doubling, the unreachable fallback, reversed output, waypoint targets and endpoint adjustments,
  target-unit goal test, the short search's main loop, limits, pending counts, fallback scoring and
  path truncation to 49 + 1, the whole expansion (area, terrain copy bounds, nearest-edge finders,
  pruning, cardinal candidates, all four quadrants constant for constant, candidate de-duplication,
  areas), the coverage map and its limits, unit obstacle edges, their filter and their merging
  (each unit edge scans from the lower bound of its coordinate, as `pf_add_local_edge` does;
  1.6.3 records how a capture corrected an earlier reading), the clearance rect, the segment test,
  both slide functions, the legal-position search including its interrupt test (status 0x1000 or
  0x2000, as OpenBW's two tests), its draw ranges other than K and the "last neighbor" quirk, and
  FixCollision's ranking and hold-back. Terrain edges are merged from a per-side cursor where
  OpenBW pushes them back; they arrive sorted, so the two agree *(inferred: equal for disjoint
  sorted ranges)*.

## 7. Design notes

- Regions, groups and contours are immutable after map load (1.1). Build them once; nothing needs
  invalidating. `unit_can_path_to_position` is a group comparison.
- A route depends on the start and end points exactly (they are node positions), the mover's
  extents, its move-target unit, the exempt unit and flag, and every nearby unit's box and
  at-target state. Memoizing whole paths or region routes is not worthwhile; `RegionSearch` and
  `ShortSearch` are pure scratch holding their node tables in fixed-size boxed arrays (`MAX_NODES`)
  to avoid `Vec` growth checks while stepping, and `update_waypoint` reuses one `RouteSearch` in
  place (`calculate_into`) without copying the old route unless the extension test passes.
- Carry the path pool as raw records with a LIFO free list, so stale dodge units and region words
  behave as in the game.
- Carry the clearance rect per unit; it is a cache that is observable at the margins (section 4).
- The clearance rect's walk (1.8.3) touches every edge within 128 pixels in turn, but only the
  few that overlap the box change it, and the box only shrinks: an edge that does not overlap the
  box when the walk reaches it never will, and a side's first edge beyond the box is followed only
  by edges further out. `path::step::clearance_rect` therefore scans each side ahead to its next
  overlapping edge and handles those edges in the walk's order (round, then side), testing each
  again against the box at its turn. The scan ahead visits only the contours of the two contour
  chunk lists (below) whose 128-wide windows make up the box's span on the other axis, in array
  order: the others never meet the box, and passing one beyond the box means every later edge of
  that side is beyond it too, so skipping them changes nothing. When only one of the two chunk
  lists is non-empty, `clearance_rect` walks it directly without merge overhead. A box partly off
  the map, or a mover with extents beyond every type's, walks every edge. A unit test checks it
  against the edge-by-edge walk on random maps. `Contours` also records per-side 32-pixel `pos`
  band tables (`pos_bands`) so full-side lower/upper-bound lookups start in a narrow slice instead
  of binary-searching the whole side (cross-checked in debug builds).
- The terrain copy of an expansion (1.6.2 step 2) walks a per-side list of contours by 128-pixel
  chunk of the other axis instead of the whole band. A chunk's list holds every contour whose
  range, moved by the smallest start offset and largest end offset any unit type's extents give,
  reaches a window starting in the chunk and at most 128 wide; lists keep array order as 4-byte
  `(pos, index)` entries. Contours are immutable, so the lists never
  change. A window outside that (negative, wider, or offsets beyond every type's) walks the whole
  side. Each list also records where each 32-pixel band of `pos` begins in it (band 0 at the list's
  start, since a contour on the map's edge can lie before 0), so the walk starts at its band and
  steps over the few entries before its first `pos` instead of searching the list. Because every
  contour lies on the 8-pixel minitile lattice (`8*m - 1` on sides 0 and 3, `8*q` on sides 1 and
  2), narrow spans between lattice lines skip the chunk and band lookup altogether (cross-checked
  in debug builds).
- The expansion workspace (`path::short::expand`, `path::short::edges`) stores edges pre-shifted by
  the mover's inner offsets (`o`) so `find` and quadrant queries read shifted coordinates directly,
  deriving outer coordinates with a `±1` delta (`OUTER_DELTA`). Terrain and unit edges with a `pos`
  past the tail's (or, for terrain, the tail's `pos` past its range with the cursor on the tail)
  append directly without calling `insert_shifted`, and on a full side such an edge sets the
  overflow and leaves the cursor as `insert_shifted` would: where it was for terrain, at the start
  for a unit edge, which is inserted from there. Each fast append is cross-checked in debug builds
  against `insert_shifted` (count, cursor, overflow and edges); sorted inserts from cursor 0
  binary-search past 8 edges (asserting sorted order in debug builds). On an empty expansion,
  `expand` precomputes once whether `target`
  or `target_box` meets `area` so `add` skips both goal checks on distant open expansions
  (debug-checked; non-empty expansions always test exact goals because obstacle edge endpoints can
  reach outside `area`), and the cardinals left after pruning and open-quadrant corners use a direct
  distinct-add path without deduplication. The one exception is an opposite pair on one point: a
  unit band starts on the node's own row or column, so `maxy` or `maxx` can be one short of it and
  equal `miny` or `minx`, and then the south or west cardinal goes through `add`, which merges it
  into the north or east one. Other non-goal candidates are deduplicated via a parallel packed `u32`
  `(x, y)` array scanned in uniform 8-wide SIMD tiers (`0..8`, `8..16`, `16..32` cold-outlined) and
  branchlessly updated in place or appended via speculative slot writes; non-goal cardinal
  candidates that `add` did not merge record their indices so quadrant re-adds mask `dirs` in place,
  and zero-edge expansions bypass nearest-edge and quadrant searches for open quadrants. `Workspace`
  records a 32-bit `goal_mask` over its candidates so `unique_goal_winner` picks the point of
  single-goal and no-target-box expansions without comparing costs and otherwise iterates only set
  bits without a scratch array (cross-checked in debug builds against the full candidate loop);
  `ShortSearch` writes waypoints directly into the caller's slice (`search_into`) without zeroing
  unused slots, declines `unique_goal_winner` when any candidate is off the map (quadrant edge
  endpoints can lie far outside `area`, so the full pass must report it), reuses
  `Workspace::cand_xy` as the packed `NodeIndex` key, and caches `units.blocks_pathing(slot)` per
  search in a 256-slot stamped direct-mapped table (`BlockCache`, cross-checked in debug builds)
  because unit state is immutable across expansions.
- The coverage map (1.6.5) keeps its column starts in one array (`starts`) and each column's first
  interval, count, and optional tail pool slot in a parallel 8-byte `ColHead` array shifted by 1
  with a leading `ColHead::EMPTY` sentinel (`top > bot`) so `mask`, `add`, and `split` never touch
  the tail pool when a column holds at most one interval (or `y <= bot`). When a queried column
  and both neighbors hold at most one interval, `Coverage::mask` computes the keep mask
  branchlessly against `heads[i..=i + 2]` (cross-checked against `mask_multi` in debug builds).
  `Coverage::add_areas` coalesces adjacent swept areas before insertion (cross-checked in debug
  builds against sequential `add` calls). Columns reaching two intervals lazily allocate one pool
  slot (`pool_len <= n <= 128`). Every area has the expanded node's point, which is on the map, as
  a corner, so no column starts at or past `W` and the starts increase through the sentinel;
  `column_of_i16` finds the first start `> x` via 16- or 32-wide SIMD compare + `trailing_zeros`
  (after 2 branchless binary steps into a 32-column block when `n > 32`), avoiding software
  popcount. Conservative `(min_x, max_x, max_y)` bounds reject out-of-range `mask` queries in O(1)
  (debug-checked), and multi-interval fallback skips left/right neighbor column checks when `dirs`
  has no bits in `0x8c` or `0x23`. A unit test checks the map against a literal model of 1.6.5,
  limits included.
- The short search finds an existing node by point (1.6.1) through a stamped 512-slot hash table
  of 8-byte `(key, stamp, node)` entries, returning the empty slot on a miss so insertion writes
  directly without re-probing. A node is made only when no node after the root has its point, so
  those points are distinct and the scan's first match is the only one; the root is never entered.
  Debug builds compare every lookup with the scan and check binary-heap keys against node totals.
- `Contours` precomputes a 32x32 tile (4x4 minitile) minimum Chebyshev clearance grid
  (`tile_clearance`, 16 KiB on a 128x128 map) at map load: the minimum over the tile's minitiles
  of the Chebyshev distance in minitiles to the nearest unwalkable or off-map minitile (0 if any
  minitile in the tile is unwalkable). Because a convex outer corner of an unwalkable minitile
  can reach the boundary of that minitile on the perpendicular axis, any pixel in a tile with
  `tile_clearance = d >= 1` is at least `(d - 1) * 8` pixels from every contour edge.
  `Contours::box_is_clear`, `clearance_rect`, `segment_is_clear` and the short search's terrain
  copy skip their contour scans whenever `is_clear_beyond` proves clearance exceeds their maximum
  reach; debug builds run every skipped scan and check that it agrees. A unit test checks each
  tile against brute-force minitile distances and the bound against every contour edge.

## 8. Open questions and not yet read

- Whether OpenBW's `unit_sprite_bounding_box` intersection in FixCollision's rule 1 also counts
  touching boxes, as SC:R's "within distance 0" does (1.11).
- Where the dodge unit is written outside SlidePrep (movement's FollowPath and Repath states).
- `dynamic_pathing_target_needs_repath` is a mis-split fragment of the step test.
- 1.5 step 3's "end region" is taken to be the region at the endpoint; not read.
