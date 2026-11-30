# Unit creation

Creating a unit is one ordered transaction. It draws from the RNG at fixed points, runs iscript
inline, and can fail part-way. At game start it runs once per map unit and starting unit, so its
draw order fixes the state of frame 0.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*. Nothing here is witnessed yet. Addresses are for that executable; function names
are the Binary Ninja database's. Unit ids and order ids are given in hex as the game uses them.

## 1. Contract

Given a unit type, a position and a player, creation either produces an initialised unit (with
its subunit, sprite and images) or changes nothing except the RNG. Finishing a unit is a second
step that completes it, places it and gives it its first order.

## 2. The draw order for one unit

This is the sequence every implementation must reproduce. Each item is detailed below.

1. One draw before allocation (source 0x0E). Its value is discarded.
2. Draws made by the Init animation of the unit's image, and of every image and sprite that
   animation creates.
3. Draws made by stepping every one of the unit's images once more.
4. One draw for the wireframe seed (source 0x0F).
5. For a building: draws made by the construction image's Init animation.
6. For a unit with a subunit: steps 2, 3 and 4 again for the subunit. Step 1 is not repeated.

Finishing then adds:

7. For a building: draws from switching to the finished image and running the "Built"
   animation.
8. For a unit that can turn and whose rules direction is 32: one draw for a random direction
   (source 0x24).
9. For an air unit that can move, other than an Interceptor: one draw for its repulse direction
   (source 0x25), the first time a given slot is used this way (section 7). It is made when the
   unit is shown, inside the start of collision tracking (`unit-finder.md` 2.3).

Iscript draws use sources 3 to 7: random wait (3), random sound (4), sound between two ids (5),
random turn (6), random conditional jump (7).

## 3. Creation

`create_unit`:

1. The player is clamped to at most 11.
2. Draw, source 0x0E. The value is passed down and never read.
3. The parent is allocated and initialised (sections 3.1 and 3.2). A building is inserted into
   the active list, anything else into the hidden list, at the second position.
4. If the unit type is at most 0x69 and has a subunit in the rules, the subunit is allocated and
   initialised with no new source-0x0E draw.
   - On failure the parent is destroyed and creation fails.
   - On success the two are linked, and the subunit's main image is offset by the parent main
     image's "special" overlay for frame 0.
   - The subunit is not put on any unit list.

### 3.1 Allocation

`create_unit_allocate_slot` fails, leaving the free list untouched, if:

- the unit count equals the pool capacity; or
- the unit's extents leave the map: `x - left < 0`, `x + right >= map width`, `y - top < 0` or
  `y + bottom >= map height`, with extents from the rules as signed 16-bit values; or
- initialising the head free slot fails (section 3.2).

On success the unit count is incremented and the slot is unlinked from the free list, in that
order, after initialisation.

### 3.2 Initialisation

`initialize_unit`, in order:

1. Some field ranges are zeroed. Not all: see section 7. One range is the whole status block
   (death timer through acid spore timers, `unit-timers.md` 2.1), so irradiate player starts at
   0, not 8, and the status cycle at 0.
2. **Type initialisation** (`initialize_unit_type`):
   1. **Flingy.** Top speed, acceleration, turn rate and movement control are copied from the
      rules. Flags and next speed are 0. Position is `(x, y)`; exact position is each coordinate
      shifted left 8 bits. Facing and movement direction are 0. If the slot's previous move
      target differs from `(x, y)`, the move target and next waypoint become `(x, y)` and the
      flingy flags become 1.
   2. **Sprite.** One sprite is taken; this fails if `x >= map width` or `y >= map height`. Its
      visibility is all players and its elevation 4, unless the rules mark the sprite not
      visible, in which case it is hidden with visibility 0.
   3. **Image.** Exactly one image is created, the sprite's image from the rules. Its **Init
      animation runs inline**, executing instructions until a wait or the end. Instructions that
      create images, overlays or lone sprites create them immediately, and each new image runs
      its own Init inline before the creator continues.
   4. Basic unit fields: player, order 0xBC with state 0, no order target, timers 0, last
      attacking player 8.
   5. **The unit's type id is written only now**, after Init has run. During Init the slot still
      holds its previous occupant's type (section 7).
   6. **Every image of the unit is stepped once more**: its wait is decremented or its script
      continues. Visible in real `init` dumps: an SCV's body (image 0xF7, Init ending in
      `wait 125`) shows wait 123, not 124; and sprite 0x8E's shadow (image 0x16, script 0x113:
      `wait 1; FollowMainGraphic; goto`) shows frameset 20, which it copies from the body only in
      this step. Directly after creation it is still 0.
   7. Shields are the rules maximum. Energy is a quarter of the maximum, except unit 0xAC (shield
      battery), which starts at 100. Elevation, flags, build time (0 becomes 1) and upgrade
      effects come from the rules. The building overlay state is the main image's flame-state
      count (`unit-timers.md` 3.8); every construction-image switch resets it for the new image.
      The build hp and shield gains are computed last; for a building with shields that step
      lowers the shields to a tenth of the maximum (`construction.md` 1.2).
3. The build queue is emptied and the slot's use counter is advanced.
4. Draw, source 0x0F, for the wireframe seed.
5. Hit points are a tenth of the rules value (unsigned), or 1 for subunit types.
6. The order is the rules' human idle order for a building, 0x17 for anything else. The
   secondary order is 0x17.
7. The unit is pushed at the head of its player's list.
8. A non-building has its sprite hidden. The Vulture family gets 3 mines.
9. A building starts collision tracking on its tiles, then switches to its construction image:
   all its images are freed and the rules' construction image (or the sprite's image if there is
   none) is created, with Init inline.
10. A subunit is flagged as a turret. Any other unit that is not hidden reveals its area.

If the image or sprite pool is empty at any point, the sprite is returned, the unit slot stays
free and creation fails. Draws already made stay made.

## 4. Finishing

`finish_unit` has three parts.

### 4.1 Before placement

`finish_unit_pre`: if the remaining build time is not 0, hit points and shields are
set to the rules maximum and the build time to 0; a unit whose build time already counted down
(a trained unit, `production.md` 1.3) keeps its hit points and shields. Energy is not changed.

- **Building:** parasite and blind are cleared, the construction image is switched to the
  finished one (Init inline), and the "Built" animation is started. Nothing more.
- **Other units that can turn:** the direction is the rules value, or if that is 32, a draw
  (source 0x24) reduced to 0..=31. Facing, movement direction and speed are set from it.

### 4.2 Placement

Only for a unit whose sprite is hidden, which is every non-building.
`find_unit_placement_near_point` makes no draws. `placement.md` 1.4 to 1.6 has the
full search; in outline:

- The search area is the origin minus 128 to plus 127 in each axis, clamped to
  `x in 0..=map width - 1` and `y in 0..=map height - 33`.
- If a unit blocks the origin, or the unit's box there is not inside the playable area: rings
  around the origin are searched, starting at half-size 8 (or one derived from the blocker's
  extents) and growing by 16.
- Otherwise an air unit takes the origin. A ground unit takes it if it fits the terrain there,
  and otherwise **placement fails**; finishing asks for no search for free terrain.
- On failure the unit stays hidden and unfinished. On success it is moved there, and a subunit
  is completed and moved with it.

### 4.3 After placement

`finish_unit_post`:

1. The unit is flagged completed and counted.
2. A scanner sweep or map revealer moves to the revealer list. A hangar child stays hidden. Any
   other hidden unit is shown (`placement.md` 1.10), in this order: it gains vision (not unit
   0x0E, nor an unparasited unit of player 8 or above), starts collision tracking, has its
   movement reset, and moves from the hidden list to the active list.
3. Starting collision tracking is where an air unit that can move, other than an Interceptor,
   draws its repulse direction (source 0x25) if the slot has not had one before (section 7). So
   the draw comes before the movement reset.
4. The first order is chosen by the owner's type: rescuable (type 3) gets 0xA1, neutral (type 7)
   0xA2, a computer the rules' computer idle order, anyone else the human idle order. It is
   issued immediately, so it is activated at once with order wait 0 (`orders.md` 1.3, 1.4). A
   single-entity type is issued its human idle order a second time.

## 5. Units at game start

### 5.1 Map units

`create_chk_unit` creates the unit at the position the map gives. For a unit that
spreads or requires creep, creep is set up **before** finishing, and each spread step draws
(source 0x1A). If finishing fails to place the unit, it is removed without a death animation.
Which map entries reach this function in a melee game, and the properties applied afterwards,
are in `map-init.md` 3.5 to 3.8.

### 5.2 Starting units

`create_starting_units` handles players 7 down to 0 whose type is human or
computer. The start location is the slot's, as read from the map.

**Main building** (`create_starting_main_building`): Hatchery, Command Center or
Nexus by race.

1. The footprint is snapped to the tile grid: with `hw` half the placement width,
   `left = (sx - hw) & 0xFFE0`, `x = left + hw`, `right = x + hw - 1`, and the same vertically.
2. Every unit in the finder whose box meets that rectangle is removed without a death
   animation, in area-query order (`placement.md` 1.9). Hidden units survive.
3. The building is created, then finished.
4. For a type that spreads or requires creep: creep is set up, then a larva is attempted twice.

**Larva**: its position comes from a search with no draws that ignores units,
trying below, left, right and above the building at 10 pixels out and taking the side with the
lowest weight (`placement.md` 1.7). The weights start equal and spawning does not change them,
so **both starting larvae get the same position**: below, if it can walk there. Each is created
and completed without a placement search.

**Overlord**, Zerg only, after the Hatchery: offset from the start location by the
Hatchery's full extents plus 1 in each axis, toward the map centre (subtracted if the start is
in the right or bottom half, added otherwise). Created, then finished, so it is placed and makes
the repulse draw.

**Workers**: four of them, each created at exactly the start location and
finished, so the placement search spreads them around the building. A failed placement is
ignored.

A workers-only game creates just the four workers.

## 6. Limits and failure

- A failed creation still consumes the source-0x0E draw, and any iscript draws made before the
  failure.
- A sprite whose row index would be 256 or more is not linked and is leaked. That needs a map
  taller than any supported one *(inferred)*.
- A ground unit created on terrain it does not fit, with nothing blocking it, stays hidden and
  unfinished for the rest of the game.

## 7. State that survives a slot being freed

A unit slot is not fully cleared between occupants. Three leftovers are observable:

- **The previous move target.** If it equals the new position, the new unit's move target is not
  written and its flingy flags stay 0 where they would otherwise be 1.
- **The repulse marker.** The source-0x25 draw is made only if the slot has no marker yet, so in
  practice once per slot per game.
- **The previous type id**, visible to the Init animation of the new unit's image.

So besides the use counter, each unit slot carries these across frees. This is part of the
kernel's per-slot state.

## 8. Open questions

- Starting units in team games.
- Whether any Init animation actually reads the unit's type, which decides if the stale type id
  in section 7 can ever matter.
