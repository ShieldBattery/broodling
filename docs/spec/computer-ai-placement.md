# Computer AI: building placement

How the computer player picks where a building goes: the grid search around a center, the
filters that thin it, the scoring that picks a cell, and the town hall position of a resource
area. The towns and the spending turn that ask for a placement are in `computer-ai-towns.md`;
the data, the start, the frame step and the regions are in `computer-ai.md`, whose status,
conventions and what is not built (`computer-ai-status.md` 2) apply here.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable. Unit-tested against this
reading (`ai/placement/tests.rs`, `grid_tests.rs`), and witnessed by every building a computer
places in the corpus, whose games all match the real game to their end
(`computer-ai-status.md` 1); dense windows on particular paths are named where they apply.

## 4. Placement

The AI's own search, separate from `placement.md`'s ring search. Code: `ai/placement.rs` (the
filters) and `ai/placement/grid.rs` (the grid, scoring and masks). No path here draws.

### 4.1 `ai_place_building_near(worker, id, center, remember, radius)`

A remembered search fails at once while the player's `placement failed` byte is set, and sets it
when it fails; the spending turn counts it down, so one failure stops the player's placements
until its next turn. A Missile Turret searches radius 0x28.

### 4.2 `ai_place_building`

A 64 × 64 grid of candidate **top-left tiles** `(ctx − 32 + col, cty − 32 + row)` around the
center's tile (signed division by 32, truncating toward zero). Per type first: town halls skip
the corridor filter; a Bunker, or a Creep Colony without flag 0x80, aims at the choke region
`select_ai_choke_region_needing_defense` picks, without corridors; a Pylon is
re-centered on the player's disabled unit nearest the center (whole-map finder search *(bounds
inferred)*), without corridors. Then the grid (4.4), the corridors, and the scoring.

**An add-on** (units.dat flag 0x2), the worker being its parent: first the spot beside the
parent at the center, `tx = ax/32 + cx/32 − pw/64` (and `ty` likewise; `(ax, ay)` the units.dat
add-on position, `pw` the parent's placement width), tested as `order_place_addon` tests it
(`update_building_placement_state(parent, p, tx, ty, id, 0, 0, 1, 0)`); free, the result is the
parent's tile-aligned center, `(tx − ax/32) · 32 + pw/2`: the add-on is built in place. Taken,
the search runs for the parent's type (Command Center, Starport, Science Facility or Factory)
with the corridors on, so the parent lifts off and lands where an add-on fits; the result is the
parent's footprint center. Witnessed: `aud-391-f4780` (a Machine Shop in place). The scoring:

- For each non-zero cell in row-major order, `d = get_path_distance_tiles(target tile's top-left
  pixel, cell tile's top-left pixel)`; the first cell with the least `d` within `radius` wins,
  else the first with the least beyond it. The beyond-radius best carries over between passes.
- The result is the footprint's center, `tx · 32 + w / 2`.
- Distances never exceed 9999, so **the search fails exactly when the grid is empty**; the second
  pass (towards the original center, with a choke only) never finds more.

`select_ai_choke_region_needing_defense`: of the global choke list, none when empty, the one when
one; else the choke farthest by path tiles from the player's Bunkers, Creep Colonies and Sunken
Colonies (the first of equals; the first of all with none).

`ai_calculate_chokes_for_placement(p, region, max)`: the global list rebuilt as in
activation (`computer-ai.md` 6.2) from the region's center, taking for each enemy the first `k`
whose choke count is non-zero and at most `max`.

### 4.3 `get_resource_area_town_hall_position(area)`

Outside 1 to 249: nothing (the game leaves its outputs as they were). Else the area's farthest
resource from its center (active list, the last of equals); none: the center. Else the point
192 pixels from it toward the center (the direction table scaled to 0xC0), or the center if that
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
2. **Group**: cells whose sample pixel (`center − 1024 + 32 · (col, row)`) lies in another region
   group than the center's are cleared.
3. **Safety**, except for town halls and Pylons: cleared where the sample's region has a
   neighbor (less the skipped trailing ones) in state 3, with a target or flagged unsafe.
4. **Path distance**: cleared beyond `radius` path tiles from the center; empty here ends the
   search (no undo).
5. **Elevation**: cleared where the sample's elevation differs from the center's; undone if empty.
6. **Walkable margin**: every map tile of the 64-tile window without the walkable flag clears the
   cells whose footprint grown by 1 meets it; undone if empty.
7. **Resource margin**, except for town halls: the player's active town halls and own resource
   containers, then (not for a Bunker) every neutral resource, each clear the cells whose
   footprint grown by 2 meets its footprint; undone if empty.
8. **Add-on space**: for each of the player's Command Centers, Factories, Starports and Science
   Facilities, the two columns 2 and 3 tiles right of its tile, over `bh + 1` rows up from the
   row below it; undone if empty.
9. **By type**: Turret and Photon Cannon, static defense spacing; Bunker, the same without a
   choke; Creep Colony, the same with flag 0x80 or without a choke; **Pylon**: cleared where a
   Photon Cannon would already have power (undone if empty), and no building spacing; any other
   type but a town hall, building spacing.
10. **Corridors** (applied by 4.2): the grid columns 27 to 33 and rows 28 to 33 cleared one line
    at a time in the table's order; a line that empties the grid undoes them all.

**Static defense spacing**: around each of the player's colonies, and each of its own Turrets,
Bunkers or Cannons of the type being placed, a disk of 17, 13, 9 or 5 cells (the largest that
leaves a candidate) is cleared, its top-left at `(unit − center) / 32 − size / 2 + 31` (the
offset in pixels).
**Building spacing**: Barracks, Bunkers and Creep Colonies clear a margin of 1, Factories,
Turrets, Robotics Facilities, Gateways and Cannons of 2; then for Barracks, Factory, Robotics
Facility and Gateway only cells away from the grid's edge whose eight neighbors were all set
before those margins stay; undone if empty.

The masks, the corridor table and the arithmetic are in `ai/placement/grid.rs`; which steps
apply to which building follows from the list above.

## 5. Bunkers and Missile Turrets

Code: `ai/bunkers.rs`. Witnessed: the Bunker's and Turret's placement and the upkeep in 18
Terran-computer games of the corpus (`corpus-audit`; dense: `aud-2076-f6540`, `aud-1663-f9670`,
`aud-2865-f8365`, `aud-4408-f9720`). The region flags are set only by the opcodes, which no melee
script uses; they report by name.

**Flags.** `build_bunkers` (0x11) and `build_turrets` (0x34): in region
order from 1, each owned region (flag 0x01) without the player's Bunker (Missile Turret) among
the units `find_units_in_pathing_region` (the finder over the region's box, then the
region test) returns gets flag 0x02 (0x10); a Bunker's region must also hold the player's worker
or building (`ai_player_has_worker_or_building_in_region`). At most three Bunker regions and six
Turret regions are flagged per opcode. `wait_bunkers` (0x12) and `wait_turrets` (0x35) block (1)
while any region from 1 carries the flag. No script of the stock `aiscript.bin` or
`bwscript.bin` holds any of the four opcodes, and nothing else sets flag 0x02 or 0x10, so the
flagged-region requests and placements below never run in a stock game; the opcodes still report
themselves.

**Requests.** The tail of `step_ai_towns` on the oldest town (`computer-ai-towns.md` 2.4), after
`ai_maintain_supply`: `ai_maintain_bunkers`, then
`ai_request_missile_turret_if_needed`. Each asks once through the town
(`ai_enqueue_town_spending_request`, kind 3) at 0x50 for a Bunker (Turret) while any region
carries flag 0x02 (0x10).

**The upkeep**, the rest of `ai_maintain_bunkers`, every turn: over the player's unit list, each
Bunker not removed or dying, completed and with room (`transport_has_free_space`: the space its
slots' units require below its space provided) takes a Firebat when `defenseuse_gg` lists one
(`ai_defensebuild_gg_contains_unit` reads list 4 up to its first 0), none is inside
and the completed Firebats are fewer than the completed Bunkers; else a Marine when the list
holds one; else the walk ends. Priority 0x64, or 0x14 for a campaign AI (flag 0x20) whose Bunker
holds someone (witnessed, `scn-ai-bunker-campaign`). Then `ai_add_military_to_region(the
Bunker's region, type, priority)` (`computer-ai-military.md` 3.5): found, the walk goes on; else
`ai_request_unit(p, that region, type, priority, 1, 1)`, and at 0x64 the walk ends. So a melee AI
asks for at most one unit a turn. The Marines go in by `unit_ai_military`'s Bunker search
(`computer-ai-military.md` 4.3).

**Placement.** `ai_worker_try_start_town_building` (`computer-ai-towns.md` 2.11), for a Bunker:
the center of the first region from 1 with flag 0x02, the flag cleared
(`take_ai_bunker_region_position`), else the town's position; the choke list rebuilt
from that point's region with one choke per enemy (`ai_calculate_chokes_for_placement(p, r, 1)`,
4.2); then `ai_place_building_near(worker, 0x7D, center, remember, 0x40)`, aiming at the choke
region 4.2 picks. Placed, the result's region is activated as important
(`activate_ai_region_for_player(p, r, 1)`, `computer-ai.md` 6.2) before the request completes. A
Missile Turret the same with flag 0x10 (`take_ai_turret_region_position`), without
the choke refresh or the activation, at radius 0x28 (4.1). The flag is taken whether or not the
search succeeds; failing, the request is discarded as for any building.

**More than 24 chokes.** `select_ai_choke_region_needing_defense` keeps distances and centers
for 24 chokes; the engine reports a 25th as "an AI choke search past 24 chokes". A Bunker's
refresh makes one choke per enemy; a Creep Colony's (four each) or a town's activation could
make more.
