# Sprites, images, lone sprites and fog sprites

A sprite is a positioned list of images. Units, bullets, non-unit flingies, lone sprites and fog
sprites each own one. Images carry the iscript state, so the life and order of images decide
when scripts run, and pool exhaustion decides what gets created at all. This spec covers the
containers: creation, removal, list order, the per-frame walk, frame and overlay-offset
arithmetic, and which of their fields the simulation reads. The interpreter itself is in
`iscript.md`.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*. Addresses are for that executable; function names
are the Binary Ninja database's, and several are misleading (noted where it matters). Several
functions here are wrapped in anti-tamper obfuscation (sprite position encoding, random integrity
checks); where a passage could only be read around it, it says so. Ids are hex as the game uses
them. The data checks in 3.6 and 7 were run over `broodling-rules`' decoded iscript and dat
tables.

**Witnessed.** `broodling-oracle`'s `tests/lone_sprites.rs` creates the lone sprites of two real
games' `init` dumps (before any object step) with `broodling-core` and compares them field by
field: 91 lone sprites on Pole Star (runA) and 63 on Anthem (anthem-zvp). It compares each
sprite's player, flags, visibility mask and elevation, its image ids in list order and its main
image, and per image the flags (redraw masked), draw function, direction, offset, frameset,
frame, iscript header, position, return position, animation and wait. Each lone sprite matches
when created alone in a fresh game, except the cursor marker's hidden flag and visibility (7.1).
For Anthem, whose replay is available, creating the cursor marker and then the `THG2` doodads in
map order from the replay's seed matches all 63, including the active list's order. This
witnesses 3.1, 3.3 steps 1 to 3, 2.4 for Init-made underlays, 7.1's creation and list insertion,
and the Init behavior of every doodad script on those maps. Past Init, the scenarios and captures
cited in each section witness single behaviors, and whole replays compared at every dump
(`tests/replay_run.rs`) exercise the rest.

## 1. Contract

- A sprite is created with its main image and whatever images that image's Init creates, or
  not at all. Its image list is ordered, and the order is the order scripts run in.
- Every new image runs its Init animation inline before its creator continues. Its place in the
  list is fixed by how it was created (2.4).
- Once per frame each owned sprite steps its images in list order; the next image is chosen
  before each step. An image that ends leaves the list at once; a sprite whose list becomes empty
  during that walk is freed at once and its owner learns it has no sprite.
- Frame and flip of an image are derived from frameset and direction by fixed arithmetic (4).
  The simulation reads them only through overlay-offset (LO) lookups listed in 5.
- Pool counts are part of the contract only up to an unsynced caveat: fog sprites take sprite and
  image slots according to the local player's vision (8).

## 2. State

### 2.1 Image record (0x58 bytes)

| Off | Field | Read by simulation? |
|---|---|---|
| 0x00, 0x08 | prev, next in the sprite's list (free list when free) | yes: walk order |
| 0x10 | `u16` image id | yes: overlay removal by id, construction switch, transforms, LO table key |
| 0x12 | `u8` draw function | yes: cloak and warp-in transitions run from it (6.3) |
| 0x13 | `u8` direction, folded to 0..=16 | only through LO lookups and shield overlays |
| 0x14 | `u16` flags | 0x10 (full iscript) yes; others drawing (below) |
| 0x16, 0x17 | `i8` x, y offset | only as described in 5.3 |
| 0x18 | iscript state (8 bytes, see `iscript.md`) | yes |
| 0x20 | `u16` frameset | through frame |
| 0x22 | `u16` frame | only through LO lookups (5) |
| 0x24, 0x28, 0x2c | map position, screen position, clipped bounds | no (drawing) |
| 0x38 | GRP pointer, null once freed | frame count for `PlayFrameTile` and `EngineSet` |
| 0x40 | draw-function parameter (4 bytes) | yes for the cloak and warp-in transitions |
| 0x48, 0x4c | two `u32`s | not read here |
| 0x50 | parent sprite | yes |

Image flags: 0x1 redraw, 0x2 horizontally flipped, 0x4 y frozen, 0x8 has directional frames,
0x10 accepts animations above Death ("full iscript"), 0x20 clickable, 0x40 hidden, 0x80 follows
the main image's special overlay. Only 0x10 changes simulation outcomes directly; 0x2 and 0x8
feed the LO arithmetic.

### 2.2 Sprite record

| Off | Field | Read by simulation? |
|---|---|---|
| 0x00, 0x08 | prev, next in its tile-row list (free list when free) | no (drawing, sync checksum) |
| 0x10 | `u16` sprite id | fog sprite creation, lone-sprite visibility class |
| 0x12 | `u8` player | yes: `units_are_enemies` reads the other unit's own player and falls back to its sprite's player (`unit_sprite_player`) only when that player is 11; the first unit's player is always its own. `player_is_enemy_of_unit` also reads the sprite's player *(not re-read)* |
| 0x13, 0x17 | selection index, selection flash timer | no (UI) |
| 0x14 | `u8` visibility mask | yes (vision, detection, acquisition) |
| 0x15 | `u8` elevation | yes for units (movement, carrier, recall, nuke orders) |
| 0x16 | `u8` flags | 0x20 hidden and 0x80 no-break yes; see below |
| 0x18 | `u16` index | no |
| 0x1a, 0x1b | width, height: the GRP size of the id the sprite was created with, clamped to 0xFF, never written again (step 5 below) | yes: an SCV's wander point around the building it constructs (`construction.md` 1.3.3); otherwise lone-sprite visibility |
| 0x20, 0x28 | x, y, each stored encoded in 64 bits | yes; the value is a 16-bit coordinate |
| 0x30 | main image | yes |
| 0x38, 0x40 | first and last image | yes: walk order; `last_image` is read (5.2) |

Sprite flags: 0x1 has a selection circle, 0x10 turret (set on subunit sprites), 0x20 hidden (this
is the unit's hidden state: `unit_is_hidden`, reads it), 0x40 burrowed for draw
purposes *(inferred from OpenBW and its use in 6.4)*, 0x80 not interruptible (set with unit flag
0x2000 by `NoBreakCodeStart`).

### 2.3 Lone and fog records

Both are `{prev, next, u16 at 0x10, sprite at 0x18}`. A lone sprite's 0x10 word is set to 1 on
creation and not read here. A fog sprite's holds the unit type it depicts.

### 2.4 Where an image goes in its sprite's list

The list runs from first (drawn on top) to last.

| Created by | Placement |
|---|---|
| A sprite's main image (`initialize_sprite_from_dat`) | sole element; becomes the main image |
| Iscript overlay (`add_overlay_iscript`, above) | directly before its creator |
| Iscript underlay (same, below) | directly after its creator |
| `CreateGasOverlays` (opcode 0x38) | directly before its creator |
| `sprite_add_image_relative`, e.g. shield hit 0x1a8 | directly before the anchor it is given (the first image for shields) |
| `sprite_insert_image_into_list` | directly after the main image |
| Health bar (own pool) | at the front |
| Selection circle (own pool) | at the back, or directly before the last image if that one's draw function is 0xa (a shadow) |

Any of these into an empty list instead makes the image the sole element and the main image.

## 3. Lifecycle

### 3.1 Sprite creation

`create_sprite_from_pool`:

1. Fails if the free list is empty. Otherwise the head is unlinked.
2. `initialize_sprite_from_dat` fails if `x >= map width` or `y >= map height` in
   pixels, comparing unsigned 16-bit values. Callers pass `i32` coordinates that are truncated, so
   a negative coordinate fails here.
3. It writes: player, sprite id, flags 0, position, visibility 0xFF, elevation 4, flash timer 0.
   If the sprites table marks the id not visible: flags |= 0x20 and visibility 0.
4. The main image is created (3.3) with offset (0, 0) and direction 0. If no image slot is free,
   creation fails.
5. Width and height are the main image's GRP width and height, each clamped to 0xFF: the GRP of
   images.dat[sprites.dat[id].image] for the id the sprite is created with (`image->grp`). Nothing in the simulation writes them again
   (`copy_sprite`, save load and the EUD sprite write aside). A sprite whose id changes keeps
   them:
   - Burrowing sets a unit's sprite id with `set_sprite_id`, which writes the id
     alone: 300 (`hide_spider_mine`, and the same inlined in `order_burrow`), 504
     for a Lurker, both image 503 (32 by 32); unburrowing (`order_unburrow`,
     `reveal_spider_mine`) sets the type's sprite back. A burrowed or laid unit
     keeps its unburrowed size: a Spider Mine 36 by 36 (`polestar-long`, from 13600), a Lurker
     128 (`tvz-sb-end`), a Zergling or Hydralisk 128 (`scn-mine-burrowed`, `aud-4225-f0`, placed
     burrowed), an Infested Terran 64 (`ums-4227-zero`).
   - A unit type change (`transform_unit` through `transform_unit_reinitialize`)
     destroys the sprite and creates another from the new type's flingy.dat
     sprite, so larva, egg, cocoon, Lurker egg, siege and every other morph get the new type's
     size; image swaps (`switch_construction_image`, iscript overlays) leave it.

   So a unit's sprite has the size of its type's flingy.dat sprite, and every other sprite (a
   bullet's, a lone sprite's, a pylon aura's), whose id never changes, the size of its id; the
   engine derives both and holds nothing (`broodling_core::sprite::{created_size,
   unit_sprite_size}`). The size's only simulation readers are the SCV's wander point, which
   reads a building's sprite (`sprite_width`, `sprite_height` from
   `order_constructing_building`), and lone-sprite visibility (6.5), whose sprites
   never change id; neither reaches a burrowed unit. Unit visibility uses the placement box, not
   this size. Click hit testing, fog sprite clicks, saves and EUD reads (`read_eud_sprite_u32`) read it too; only EUD maps make it observable there. A fog sprite copies the
   source's *current* id (`duplicate_sprite`); fog sprites are local.
6. On any failure the sprite goes back to the free list at the second position.
7. On success the sprite is inserted at the second position of its tile-row list. The row is
   `y / 32` (signed 16-bit y, rounding toward zero), clamped to `0..=map height in tiles - 1`
   (`get_sprite_hline_index`). A row of 0x100 or more is not linked and the sprite
   is leaked with its images; supported maps cannot produce one.

Fields not written survive from the slot's previous occupant: selection index, index and the
stale `main_image` pointer, which is passed as the anchor but unused because the list is empty.

### 3.2 Sprite removal

There are two paths.

- **Emptied during a step.** See 3.5. Only `sprite_step_images_and_recycle_if_empty`
  frees a sprite whose last image ended, and only if that happened during its
  walk. An End reached during an inline animation request (`iscript.md` 6.2) empties the list
  without freeing the sprite. The next step then returns at once, and the owner drops its pointer
  (`flingy_step_sprite_and_clear_if_empty`), so that sprite slot is never returned.
  Only scripts 0x160 and 0x17e can do this (3.6).
- **Destroyed** (`destroy_sprite`): every image in the list is freed in order
  (next chosen before each free), then the sprite leaves its row and enters the free list at the
  second position. `free_image` does not know about the health-bar and selection-circle pools.
  A destroyed sprite that still carried either would put that record on the main image free
  list, so callers remove them first. This is read for fog sprites and for unit death
  (`unit_death_cleanup`, removes the selection circle). Health bars on death are
  *(inferred)*.

When a dying unit's sprite is hidden, the dying-list pass destroys it outright. Otherwise the
sprite is stepped, and a unit left with no sprite is freed (`step_units`).

### 3.3 Image creation

Every path takes the head of the image free list (`allocate_image`) and fails, with
nothing created, if it is empty. Then:

1. **Link** per 2.4.
2. **`initialize_image`**: image id, GRP, flags = (images `graphic turns` & 1) << 3
   | (images `clickable` & 1) << 5, frameset and frame 0, direction 0, the given x and y offsets,
   parent, bounds 0, draw parameter 0, iscript state all 0. The draw parameter becomes the
   sprite's player if the images table's draw function is 0xe, or the remap table for the image's
   remapping if it is 9. Map and screen position and the two `u32`s at 0x48 are not written.
3. **`initialize_image_draw_state`**: draw function from the images table (0x11
   also sets the parameter to 0x0230); flags |= 0x1; flag 0x10 from images `use full iscript`;
   the iscript header is looked up by the images table's script id (a missing id is a fatal
   error); then **Init runs inline** (`image_set_iscript_animation(image, 0)`), then drawing
   positions are computed.
4. **Direction, after Init**:
   - `sprite_add_image_relative` and `sprite_insert_image_into_list` call
     `image_set_direction_index` with the caller's direction (4.2), which recomputes frame and
     flip. Init therefore ran with direction 0, and frame settles only now.
   - `add_overlay_iscript`: an image with directional frames copies its creator's direction and
     flip, then recomputes frame and, if flag 0x80, its special offset. Any image then has its
     frame set to `frameset + direction` if different. Whether this copy re-applies the draw
     function (which would restart a warp flash's parameter, 4.2) was not read (12).
5. **Overlay fix-ups in `add_overlay_iscript` only**, using the context unit (possibly stale,
   `iscript.md` 4), and only if there is one:
   - If the new image's draw function is 0 and the unit is a hallucination (unit flag
     0x40000000), it becomes 0x10 (hallucination), parameter 0. This happens only when the
     hallucination is viewed by its owner, by an observer or in replay playback (8.3).
   - If the unit has either invisibility flag (unit flags 0x300): an image the images table does
     not draw while cloaked gets flag 0x40. Otherwise, if its draw function is still 0 and the
     sprite's main image's draw function is 2..=7, it copies that draw function and both
     parameter bytes. This reads the main image, which may be dangling (3.4): the zerg air
     deaths of cloaked units reach it with stock data.
6. `CreateGasOverlays` does only steps 1 to 3: no direction, no fix-ups.

If Init ends the new image, creation still returns it, and the steps above write into the freed
record. No stock script ends in Init (3.6), so this never happens.

### 3.4 Image removal

`End` (opcode 0x16, in `step_iscript`) and `free_image` do the same three things:
unlink the image from its parent's list, null its GRP, and insert it at the second position of
the image free list. Nothing else.

- **Unlinking clears the image's own links** (`unlink_order_from_list`). Insertion
  then sets them to free-list neighbors: prev is the free list's head and next is its former
  second element. If the free list held no image or one image, next stays null.
- **The main image is never reassigned.** A sprite whose main image ended keeps a dangling
  pointer. Everything that reads the main image then sees a freed record, or a recycled one once
  the slot is reallocated. This affects the iscript movement tests (`iscript.md` 3.1), the
  special overlay offset, `PowerupConditionalJump`, the main image of `FollowMainGraphic`,
  `EngineFrame` and `EngineSet`, cloak inheritance (3.3) and the LO readers in 5. For units this
  happens only while dying.
- The sprite is not freed here (3.5).

**Where the record goes.** Allocation takes the free list's head and a free goes in second
(`kernel.md` 5.1), so the ended main image's record moves by a rule that needs only its position,
not the free list's order: it starts second (first if the list was empty); an allocation takes it
if it is first and otherwise moves it up one; a free moves it back one unless it is first. Once
taken, the pointer names that image, until that image is freed and the record starts second
again. Free, it holds what the last image to end there left: the draw function and its parameter
bytes are not cleared, the GRP pointer is. So every read is a function of synced pool activity
since the `End`, and the engine follows each dangling record from its `End` without keeping the
game's free-list order. Two exceptions remain reported: a reader that follows the GRP of a record
still free, and a record that fog sprites may have moved (8.2). A fog sprite's allocation can take
any free record and its free moves those behind the head; neither touches a taken record. The
engine counts a fog sprite as possible from the first time a landed building or a map trap or door
loses a vision bit (the creation test of 7.2, without its dying test), and from then gives up a
free record at each such loss and, if it is behind the head, at each fog sprite step. A zerg air
death's read comes a frame after its `End`, so once fog sprites are possible it is built only when
the record is taken by then or has reached the head. Who holds fog sprites follows 8.2: every
live client (a player by its own vision bit, an observer by the vision it picks) and replay
playback by the viewer's vision (four in `polestar-long` at frame 1200); a consumer that never
sets a local vision holds none. The engine has no viewer, so it gives up for all of them.

**Who reaches it with stock data.** An earlier static audit called these reads unreachable. They
are not: cloak inheritance (3.3 step 5) reads a dangling main image whenever a cloaked unit's
death leaves an overlay that adds an always-drawn image after the main image ended. The zerg air
deaths do this: Death adds a death overlay and ends the main image, and a frame later that
overlay adds another image (the Scourge's image 3 adds 0x3B, the Guardian's 0x1C adds 0x3A). A
survey of every unit type killed cloaked, in the engine, finds Overlord, Mutalisk, Guardian,
Scourge, Mutalisk Cocoon and the Kukulza and Yggdrasill heroes, and no read by an uncloaked
death. An Arbiter cloaks only units of its own player id, never an ally's
(`order_cloaking_nearby_units`), so a zerg air unit needs an Arbiter of the same
player: a Protoss + Zerg team in a shared control game, whose start workers cycle over the team's
races, or a Protoss player who mind-controlled the unit or a Drone. Witnessed
(`scn-cloaked-scourge-death`): a Scourge whose record the next image took reads that image (here
its own 0x3B, draw function 0, so nothing is copied); two Scourge killed together, with no image
made before their 0x3B, read their free records and 0x3B takes draw function 7, level 8, timer 2,
the main image's decloak, which then runs on 0x3B (6.3). The dump at frame 63 of the generated
seed 400 shows the other case: a record taken by an image of another sprite (an image 0x201),
read as that image.

### 3.5 The per-frame walk

`sprite_step_images_and_recycle_if_empty`, used by units (all passes), bullets,
non-unit flingies, lone sprites, and the creation-time "step every image once more"
(`unit-creation.md` 3.2):

1. Return if the list is empty.
2. For each image: read `next`; run the image's draw-function update (6.3), then `step_iscript`
   (`image_apply_drawfunc_and_step_iscript`; a draw function of 0x12 or more is a
   fatal error); if the sprite's first image is now null, unlink the sprite from its row and put
   it at the second position of the sprite free list; continue with the saved `next`, even if
   the sprite was just freed.

Consequences:

- An image created by the image being stepped is never stepped in the same walk. Overlays and
  gas overlays land before it; underlays land between it and the saved next. It already ran Init.
- An image added to a sprite by other code before that sprite's walk this frame is stepped once
  more this frame, after its inline Init. Examples are a shield hit, a status overlay or an
  attack overlay created by another unit's step.
- The owner learns the sprite is gone only through the first-image test after the walk
  (`flingy_step_sprite_and_clear_if_empty` clears `flingy.sprite`).
- Context (`iscript.md` 4) is set by the caller, and the draw-function update uses it too.

The rest of `image_apply_drawfunc_and_step_iscript` after the step is an anti-tamper check
gated on `rdtsc`; it does not touch game state *(inferred: obfuscated)*.

### 3.6 The freed-image hazard (`iscript.md` 7.3)

What a walk does when it reaches a freed image follows from 3.4: the freed record's `next` is
its free-list successor.

- **Animation requests** (`sprite_set_iscript_animation`, next read after the
  inline step). If the requested animation ends the image inline and two or more images were
  free, the walk leaves the sprite and runs `image_set_iscript_animation(F, anim)` on every
  free image F down the free list:
  - F is skipped if the request is Death and F's stale animation is Death, as it is for most
    images that ended normally, or if it is refused by the other rules of `iscript.md` 6.1.
  - Otherwise F restarts its stale script, or with header 0 for never-used images. Animation
    entry 0 executes `iscript.bin` from offset 0, where opcodes above 0x44 are 1-byte no-ops.
  Reproducing this means modeling free-list order and the stale contents of every free record.
  With zero or one free image the walk simply stops at the ended image.
- **The per-frame walk** (next saved before the step). If a step ends the saved next image, the
  walk then steps that freed image: its draw-function update, then its script from the byte
  after its `End`. Then it continues along the free list, stepping every free record.

**When it can happen with stock data** (checked over every script and animation entry, following
all branches until a wait or end):

- No script reaches `End` without a wait in any animation other than Death. Not in Init either,
  so no image ever dies during its own creation.
- Exactly two reach `End` immediately in Death: script 0x160 (image 0x246, the Map Revealer's
  sprite, unit 0x65) and script 0x17e (image 0x3c3). Image 0x3c3 appears only as an overlay made
  in the Death animation of script 0x17d, a bullet's, and as the image of flingy 0xcd, which no
  weapon uses.
- The per-frame hazard needs a step to restart a later image's animation inline. The only
  sprite-wide requests made from inside a step are run-to-idle (animations 8, 9, 0xc). No script
  ends inline in those, so it cannot fire. The one unverified route is an order activated by
  `NoBreakCodeEnd` (12).
- The request hazard fires only if a Death request reaches a sprite holding image 0x246 or
  0x3c3. That means killing a Map Revealer with a death animation (only possible on a use-map
  map), or a second Death request to a bullet in its death frames *(inferred never to happen)*.

So in melee neither hazard fires, and image and sprite slot identity stays unobservable
(`kernel.md` 4). The engine does not reproduce the free-list walk: a request whose inline step
ends the image with fewer than two images free stops there as the game does, and any other walk
into a freed image reports the run inexact.

## 4. Frame and direction arithmetic

### 4.1 Frame

`frame = frameset + direction` as an unsigned 16-bit sum, not checked against the GRP. Flip never
changes the frame index; it mirrors drawing and negates LO x (5.1). Writers:

| Writer | Effect |
|---|---|
| `PlayFrame(f)` (0x00) | If `frameset != f`: frameset = f; frame = f + direction if different. |
| `PlayFrameTile(f)` (0x01) | `f' = (u16)(tileset index + f)`; ignored unless `f' < GRP frame count & 0x7FFF` (unsigned 16-bit); then as `PlayFrame(f')`. |
| `FollowMainGraphic` (0x1d) | Nothing without a main image, or if the image's **frame** and flip equal the main image's. Else: copy frameset, direction and flip; re-apply the draw function; frame = frameset + direction if different. |
| `EngineFrame(f)` (0x2b) | Unconditionally: frameset = f; direction and flip from the main image; draw function re-applied; frame = frameset + direction if different. |
| `EngineSet(n)` (0x2c) | As `EngineFrame`, with frameset = `(main GRP frame count & 0x7FFF) × n + main frameset`, wrapping at 16 bits. |
| `SetFlipState(b)` (0x17) | Nothing if the flip bit equals the raw operand byte (so 2 or more always writes). Else: draw function re-applied, flip = `b & 1`, special offset updated if flag 0x80. **The frame is not recomputed.** |
| Direction setters (4.2) | Recompute frame from the new direction. |

`EngineFrame`, `EngineSet` and `FollowMainGraphic` read the main image without a null check
except `FollowMainGraphic`'s.

### 4.2 Direction

A 32-step index `d` folds to `direction = d if d <= 16, else 32 - d`, with flip = `d > 16`.

- **`image_set_direction_index(image, d)`**: no effect without flag 0x8. Otherwise,
  if direction or flip would change, it writes them and the frame, sets redraw, and then
  refreshes the special offset if flag 0x80. Called per image by
  `sprite_set_images_direction_index`, and so by iscript-created lone sprites
  (direction from the creator, `32 - direction` if the creator is flipped).
- **`image_set_facing_direction(image, f)`**, from an 8-bit facing: refreshes the
  special offset first if flag 0x80, then `d = (f + 4) >> 3` as `u8`. **Facings 252..=255 give
  `d = 32`, which folds to direction 0 with flip set.** Called per image by
  `sprite_set_images_facing_direction` when a flingy's facing changes *(that
  caller chain inferred)*.

When either setter changes direction or flip it re-applies the image's own draw function, so a
warp flash (0x11) restarts at parameter 0x0230. `SetFlipState`, `FollowMainGraphic`,
`EngineFrame` and `EngineSet` do the same (4.1); `PlayFrame` does not.

## 5. Overlay offsets (LO)

### 5.1 Lookup

Five tables of `0x3E7` pointers, one per image id: attack (kind 0), damage (1), special (2), landing
dust (3), lift-off dust (4). The shield table is separate.

`get_image_overlay_offset(image, kind, index)`:

```
lo    = table[kind * 0x3E7 + image.id]
entry = lo + u32 at (lo + 8 + 4 * image.frame) + 2 * index
x = i8 entry[0], negated if image.flags & 2;  y = i8 entry[1]
```

Neither frame nor index is checked; for a missing table or a frame or index past the table's
entries the engine reports the run inexact. The image passed is usually the sprite's main image,
so its current frame and its flip apply. Callers truncate the result to `i8` when storing it as an
image offset.

- **Special offset** (`image_update_special_overlay_offset`): entry 0 of the special
  table at the main image's frame, x negated by the **main image's** flip. It becomes this
  image's offset, with redraw set if it changed.
- **Shield** (`get_shield_overlay_offset`): the table is indexed by the main image's
  **direction field** (0..=16), not its frame. Index = `((facing - 0x7C) >> 3) & 0x1F` from
  the hit direction. No flip negation. The shield image is 0x1a8, at the front of the list
  (`show_shield_overlay`).

### 5.2 Consumers

Every caller of `get_image_overlay_offset` and every reference to the tables found
(image-base-relative accesses are not indexed by the database, so 12 lists the gap):

| Consumer | Kind | Effect | Class |
|---|---|---|---|
| Two units from one egg (misnamed `clamp_unit_position_to_collision_extents`) | landing dust, entries 0 and 1, egg main image's frame | the two new units' positions, then clamped to the type's extents | **simulation** |
| Lift-off and landing (`order_lifting_off`, `order_building_land`) | none: `last_image.y_offset` | move target `y = position.y + last_image.y - (7 for workers, else 0x2A)` | **simulation** |
| Landing and lift-off dust (`unit_create_landing_dust_overlay`, `resolve_unit_liftoff_dust_overlay`) | landing / lift-off, a range of entries | one lone sprite per entry unless the entry is exactly (0x7F, 0x7F), at position + offset | pool use (5.3) |
| Bunker firing (`unit_try_stationary_attack`) | attack, entry `((facing + 0x10) >> 5) & 7` of the bunker's main image | lone sprite 0x179, or 0x17a for the firebat family, at the unit's position + offset | pool use (5.3) |
| `ImageOverlayUseLo`, `ImageUnderlayUseLo` (0x0d, 0x0e), `SpriteOverlayUseLo` (0x15), `CreateGasOverlays` (0x38, special, images 0x1ae+n or 0x1b3+n when depleted) | any | offset of a new image or lone sprite | drawing, and pool use (5.3) |
| Subunit image (`unit_step_attached_subunit`, `create_unit`, `transform_unit`) | special entry 0, parent main image | the turret's **image** offset only; the turret's position is the parent's exact position | drawing |
| Damage flames (`building_overlay_state_increment`, and its decrement) | damage | offset of flame images 0x1c2..=0x1d7 (small) and 0x1d8..=0x1ed (large); usable slots are frame 0's entries that are not (0x7F, 0x7F), and the per-image flame-state count is twice that | drawing (the image's lifetime counts). The names are inverted: decrement runs as hp falls and **adds** flames, with a draw (source 8) to pick a new slot; increment removes them (`unit-timers.md` 3.8) |
| Shield hit | shield | offset of image 0x1a8 | drawing |
| `select_special_image_overlay` | special | adjusts a position for image ids 0xfa, 0xfd, 0xfe | drawing *(callers obfuscated)* |

`last_image` is a shadow only by convention. A building with a shadow keeps it last because
underlays go after their creator and selection circles go before a trailing shadow (2.4). That
convention is what makes the lift-off target independent of the local selection.

### 5.3 Where offsets leak into the simulation

Image offsets and LO entries are otherwise drawing. They matter in three narrow ways:

1. **Egg hatch positions**: the landing-dust table of the egg images.
2. **Lone sprite creation at map edges.** A lone sprite's position is sprite position + image
   offset + operand, or + LO entry, summed in 32 bits with no 8-bit wrap and truncated to 16
   bits. (Image overlay offsets, by contrast, are stored as signed bytes and wrap at 8 bits.) Creation fails if it lands outside the
   map (3.1), and that changes lone sprite, sprite and image counts.
3. **`GroundSpriteOverlay`** (0x42) creates its lone sprite only if a unit of type 0 fits at
   sprite position + image offset + operand.

So the engine needs the landing-dust LO for the egg images, and the LO tables and offset
arithmetic of every image that creates lone sprites, if it is to count pool slots exactly near
map edges.

## 6. Ordering, RNG and side effects

### 6.1 RNG

The containers make no draws of their own. All draws come from scripts run inline (Init on
creation, animation requests) or in the walk, as `iscript.md` lists. A fog sprite's creation runs
the depicted sprite's Init inline (8.2); for every building, resource and trap sprite in stock
data that Init makes no draw (checked).

### 6.2 Order within a frame

- Lone sprites are stepped after bullets and non-unit flingies (`kernel.md` 3.1). Fog sprites
  come after lone sprites *(the fog loop is obfuscated; inferred)*.
- Each lone sprite: next chosen before; visibility computed, then the sprite stepped (6.5).

### 6.3 Draw-function updates (simulation)

Before each script step, the image's draw function picks an update from a table of
16-byte entries. Each counts on the parameter's high byte as a timer.

| Draw function | Update | Effect |
|---|---|---|
| 2, 5 (cloaking) | `image_step_cloak_transition` | If the timer is nonzero, decrement it. Otherwise level += 1 and timer = 3; at level >= 8 the draw function becomes 3 or 6 (re-applied as by `image_set_draw_function`) and **the context unit's invisibility flags become 3** (unit flags 0x300, `set_unit_invisibility_flags`). |
| 4, 7 (decloaking) | `image_step_decloak_transition` | If the timer is nonzero, decrement it. Otherwise timer = 3 and level -= 1, wrapping; if the level was 0, the draw function becomes 0 and **the context unit's invisibility flags become 0**. A finished decloak therefore leaves level 0xFF. |
| 0x11 (warp flash) | `image_step_draw_mode17_and_signal` | If the timer is nonzero, decrement it. Otherwise timer = 2; level < 0x3F: level += 1. Else: unless already in Death, start Death directly (animation 1, its entry, wait and return 0, then `step_iscript`; no refusal rules); then, **whether or not Death was just started, set bit 0 (value 1) of the context flingy's order signal**. |
| all others | no-op | |

None of the three null-checks the context unit or flingy.

A cloak or decloak advances one level every 4 updates; its length depends on the starting level
and timer the caller writes (6.4). The warp flash starts at level 0x30, timer 2: it reaches 0x3F
on its 45th update and signals on its 48th, then on every third update while the image lives. Every image
in a transition draw function runs its own update. Images copy the main image's level and timer
when they inherit a cloak (3.3), so they finish together.

### 6.4 Draw-function writers

- `set_unit_images_draw_function(sprite, mode, level, timer)`: first gives flag
  0x40 to images not drawn while cloaked. Then mode 1 sets draw function 0 images to 2, mode 2
  sets them to 4, both with the given parameter bytes; mode 3 sets draw functions 0, 2 and 4 to
  3. Callers: cloak, burrow, construction switch, transforms.
- `reset_image_draw_functions`: draw functions 2..=7 become 0 (decloak of a
  burrowed unit, which also clears the unit's invisibility flags directly).
- `set_draw_if_cloaked_flag_on_image_chain` (from `cloak_unit`): images not drawn
  while cloaked get 0x40; draw functions 0, 4 and 7 become 2 at level 0, timer 3, written
  directly (a running decloak restarts its cloak from level 0).
- `refresh_cloaked_sprite_draw_flags` (from `decloak_unit`): draw functions 2 and 3
  become 4, 5 and 6 become 7, at level 8, timer 3; then images not drawn while cloaked lose 0x40.
  `restore_image_draw_flags_after_cloak` is that second half alone.
- `update_image_draw_functions` and `refresh_image_draw_functions_for_cloak_state`
  move images between the 2..4 and 5..7 families according to whether the
  **local** player detects the unit (`update_cloak_state`). The first, on a sprite
  without the burrowed flag (sprite 0x40), adds 3 to 2..=4 and turns 0 into 6; on a burrowed one
  it turns 2..=7 into 0. The second subtracts 3 from 5..=7, or on a burrowed sprite does mode 3
  of `set_unit_images_draw_function`. See 8.3.
- `sprite_set_hallucination_draw_mode`: draw functions 0 and 0x10 become 0x10.

`image_set_draw_function` sets redraw, and 0x11 resets its parameter to 0x0230.

### 6.5 Lone sprite step

`update_lone_sprite_visibility` (despite its name it steps them). For each active
lone sprite, next chosen before:

1. Update the sprite's visibility mask from the tile flags, over a box of the sprite's width and
   height (sprite +0x12/+0x13 in 32-bit, +0x1a/+0x1b in 64-bit: the GRP header's width and
   height of its sprites.dat image, each capped at 255, set by `initialize_sprite_from_dat`). Neither function writes anything for a hidden sprite (flag 0x20), and each
   writes only when the mask changes (`set_sprite_visibility_mask`).
   - Sprite id in 0x82..=0x181 or 0x1e1 or more: `compute_unit_sprite_visibility`
     (`vision.md` 1.7) with that size: the OR over the box's tiles of the **visible** bits,
     `~(flags & 0xFF)`. A box that samples no tile leaves the mask unchanged.
   - Otherwise, the doodad ids: `compute_sprite_cell_bounds_32px`. With
     `x0 = (x - w/2) / 32`, `y0 = (y - h/2) / 32` (signed, truncating), `nx = (w + 31) >> 5`,
     `ny = (h + 31) >> 5`: if `x0 < 0`, `nx += x0` and `x0 = 0`, else if `x0 + nx > map width`,
     `nx = map width - x0`; likewise in y. The mask is the OR over the tiles of the **explored**
     bits, `~(flags >> 8)` as a byte, and 0 when either count is not positive. A replay viewer
     with "show entire map" on gets 0xFF instead; that option is local, so the engine ignores it.

   Witnessed by the early-steps comparison after both early steps: every doodad goes from 0xFF
   (its value since creation) to 0, since at the first refresh nobody has explored the tiles
   under any of them.
2. If it has a sprite, step it (3.5). If it had none, or the sprite is now empty, the record
   leaves the active list and goes to the second position of the free list.

### 6.6 Sprite-level operations used by the simulation

| Operation | Touches |
|---|---|
| `move_sprite` | No effect if x and y are unchanged. Otherwise writes the position; if the row changed (both rows below 0x100), unlinks it and inserts it at the second position of the new row; sets redraw on every image. Image offsets are untouched. *(The middle is obfuscated; the tail was read.)* |
| `hide_unit_sprite` | flags \|= 0x20, visibility 0 |
| `unit_clear_sprite_hidden_flag` | flags &= ~0x20 |
| `set_sprite_visibility_mask` | writes the mask; marks images for redraw if the local-visible part changed |
| `set_unit_sprite_elevation`, `unit_set_sprite_elevation_relative` | elevation = value, or base + signed offset (8-bit wrap) |
| `unit_begin_unbreakable_iscript` | sprite flags \|= 0x80, unit flags \|= 0x2000 |
| `mark_subunit_sprite_turret_flag` | sprite flags \|= 0x10 |
| `sprite_set_iscript_animation` | `iscript.md` 6.2 |
| draw-function writers | 6.4 |
| `sprite_set_shadow_image_y_offset` | `last_image.y_offset`, only if the last image's draw function is 0xa (lift-off, landing, drone build, map unit properties) |
| `set_burrow_image_flag` | flag 0x40 on the first image with id in 0x188..=0x194, else 0x3be..=0x3bf |
| status overlays (`remove_unit_or_subunit_overlay_image` and others) | remove images by id from the unit's or subunit's sprite |

## 7. Lone sprites, fog sprites and pylon auras

### 7.1 Lone sprites (OpenBW "thingy")

`create_lone_sprite(sprite id, x, y, player)` takes the head of the lone free list.
It fails, returning the record to the free list's second position, if the sprite cannot be
created (3.1). On success the record goes to the second position of the active list.
The record's 0x10 word is set to 1. `create_unit_attached_lone_sprite`, used by
iscript, places it at the creator's sprite position + image offset + operands (5.3), always for
**player 0**, then stores the elevation the instruction asks for and updates its visibility
(`update_visibility_point`, which does nothing for a hidden sprite). On failure it does nothing
more. Lone sprites have their own pool (500 legacy, 1000 extended); each also takes a sprite and
images. They are freed only by their step (6.5).

**The cursor marker** (sprite 0x13E) is the first lone sprite of a game: it is created before
the `THG2` doodads, so it takes lone sprite slot 0 and stays at the head of the active list,
with every doodad inserted after it (witnessed: it heads the list in both `init` dumps). sprites.dat
marks 0x13E visible, yet in both dumps its sprite has flag 0x20 and visibility 0 while its one
image, 0x1BD, is otherwise as created. So it is hidden after creation, by the lone sprite set-up
that creates it (`init_lone_and_fow_sprite_free_lists`, `map-init.md` 3.2). Its Init
(`wait 125` forever) makes no draw.

### 7.2 Fog sprites

A fog sprite is a frozen copy of a building left in the fog for the local player.

- **Created** in `update_unit_visibility`, which runs for every active unit in the
  visibility pass and for dying units. The sprite's new visibility mask is computed for all
  players (synced). If the sprite **was visible to `local_visions` and no longer is**, the unit
  leaves the local selection and loses its selection circle. Then, if it is a landed building or
  a map trap or door and is not dying or removed, `create_fow_sprite` runs.
- `create_fow_sprite` takes the head of the fog free list and calls `duplicate_sprite`, which takes a sprite slot and creates it from the same sprite id. **This runs
  the default main image's Init inline**, frees the images that made, and then clones the source
  sprite's images from last to first: id, offsets, draw function, direction, frameset, frame and
  flip. Health bars and selection circles are skipped (draw functions 0xb and 0xd). The clones
  get an iscript header but no animation and are never stepped. Failure at any point frees what
  was taken.
- **The inline Init draws from the synced generator for one sprite**: 195, the Scout placeholder
  that 17 unused or marker unit types use (119, 121, 145, 153, 158, 161, 179 to 183, 185 to 187,
  191 to 193). Its Init reaches `waitrand`. So in stock SC:R, each fog sprite of one advances the
  synced random stream on the client that lost sight of it. Every one of the 17 is a building,
  so it can leave a fog sprite. No other unit type that can leave one has a drawing Init (unit
  test `fog_eligible_types_whose_sprite_init_draws`).
- **Stepped** by `step_fow_sprite`: selection flash (UI). Then, if the building's
  placement box, rounded out to 32-pixel cells, is **not fully fogged for the local player**,
  its selection circle is removed, the sprite destroyed and the record freed.
- Pool: 500 legacy, 1000 extended fog records, plus the sprite and image slots of each.

### 7.3 Pylon auras

Every pylon, when its power is initialized, creates sprite 0x141 at its position, player 0,
elevation 1 (`add_pylon_aura`, from `order_init_pylon_power`). This is
synced and costs a sprite and its images: an ordinary sprite in the tile-row list, not a lone
sprite, with four images (0x248's Init adds 0x24A, 0x249 and 0x24B, each before its creator;
`orders.md` 1.6.9), no draws. Only the aura's hidden flag and visibility are local: in a replay,
and in a live game for a pylon the local player does not own, the aura is created hidden (sprite
flag 0x20) with visibility mask 0; only the local player's pylons in a live game show it, when
`pylon_auras_visible` is set or the pylon is selected (UI). So in a replay it is always hidden.
Witnessed: `polestar-f3800` frame 3879 onward, the aura of Pylon 3126 reads flags 0x20, mask 0.
Local code (`refresh_pylon_aura_visibility`, `show_pylon_auras`) re-creates an aura
only for a pylon whose aura pointer is null, which needs an earlier creation to have failed for
lack of a sprite slot. The aura sprite has no owner that steps it *(inferred)*.

## 8. Unsynced users of the pools

### 8.1 Separate pools

Health bars (12 records, image 0x230, draw function 0xb), selection circles (80, image 0x231 +
the sprites table's circle index, draw function 0xd) and placement images and rectangles (64
each) have their own pools (`init_images`). They never touch the main image pool.

Health bars and circles are **linked into the sprite's image list** (2.4) and are stepped with
the other images. Both use script 0x121: Init and Death are each `wait 125; goto` forever, so
they never end, never draw, never act. Animations above 1 are refused for them, and Death leaves
them looping. Their presence is invisible to the simulation, given three things: the
shadow-last convention (5.2), callers removing them before `destroy_sprite` (3.2), and the
emptiness test in 3.5. That test sees a sprite whose real images all ended as non-empty while a
health bar or circle remains, so it relies on unit death removing them first.

### 8.2 Fog sprites take shared slots by local vision

Fog sprite creation and removal depend on `local_visions`, the local player's
vision. During replay playback that is the viewer's chosen vision (`set_replay_player_vision`,
`apply_replay_vision_overrides`). They take slots from the **shared**
sprite and image pools, with no reserve and no guard. So the free counts of those two pools are
not a function of synced state alone. In a live game a client near the sprite or image limit can
fail a creation another client makes, which is a desync. In replay playback the outcome depends
on the viewer's vision setting.

Their Init (7.2) creates only images, and makes no RNG draw except for the Scout placeholder's
(sprite 195; 7.2). Below the pool limits, the only lasting difference is then the fog sprite's own
slots, plus whatever free-list reordering that causes. For a Scout placeholder there is also the
viewer's draw. Wherever one may get a fog sprite below logic version 7, the engine marks the run
(`Unsupported`, "a viewer's fog sprite drawing from the synced generator"). That is when such a
landed unit loses any player's vision, or at the start for a neutral one in a game without the
map's settings, which ShieldBattery's starting fog covers. The engine cannot reproduce them, since they follow
whoever watched the capture. Witnessed: Pole Star (`polestar-long`) has four fog sprites at
frame 1200, and only the free sprite and image counts differ (by their sprites and images). The
oracle adds them back before comparing (`kernel.md` 5.1).

**A second source: ShieldBattery's `startingFog` setting** (`game_thread.rs`). It is a local
setting of each user. At Transparent or ShowResources, in a game without the map's settings,
ShieldBattery makes a fog sprite for every player-11 landed building (mineral fields, geysers,
neutral structures) at the start. In a replay it also re-adds one after each `step_game` for any
such building the shown players do not see. So clients of one game can differ by a fog sprite per
neutral building from frame 0. A ShieldBattery developer confirmed both points independently, with
a run at the sprite limit: the setting alone changed the simulation.

**Witnessed at the limit, on both clients** (`assets\x64-staging\fog\`: `test32`, `test64`, and the
controls `control32`, `control64`; identical numbers on each build).
- **Setup.** The replay sets the sprite pool to 3021 records, with the other pools extended. On
  (2)Space Madness it places a Command Center, a Wraith, and 2016 mineral fields stacked under the
  Wraith, so the simulation holds 2021 sprites.
- **Fog sprites take every free record.** The Wraith leaves at frame 9. At the vision refresh on
  frame 99 the viewer gains 1000 fog sprites: the whole extended fog pool, at 1 sprite and 2 images
  each. Nothing evicts a fog sprite.
- **The creation fails.** An SCV is ordered at frame 105. At 106 its 50 minerals are taken but no
  unit is made, and the Command Center stays in Train state 1. Each frame from 106 to 186 retries,
  fails and makes exactly one random draw, so a failed creation leaves a different random stream
  as well as a missing unit.
- **Recovery.** The Wraith returns, the 1000 fog sprites are freed at 187, and the SCV is made at
  188.
- **Control.** With nothing scouted, the SCV is made at 106.
- **The engine.** Without the reserve it made the SCV at 106 in the test and claimed to be exact.
  With the reserve it reports `PoolExhausted` from frame 0 in all four, since 2021 of 3021 sprite
  records are in use.

**What the engine does.** It does not simulate fog sprites. It keeps a reserve: the slots a
client's fog sprites could be holding.
- **The reserve's sprites.** It counts the landed buildings, traps and doors created or landed
  so far, capped at the fog pool's size (500 legacy, 1000 extended). They are counted at creation
  (map placement and morphs included) and at each landing (`sprite/fog_reserve.rs`).
- **The reserve's images.** Each sprite keeps a mark: the most images it has held since it was
  created.
  - Each such creation or landing is a possible fog sprite holding its sprite's mark. The count
    rises with the mark while the building stays landed and freezes once it lifts or dies, since a
    frozen copy keeps what it had.
  - The possible fog sprites are kept as counts by mark. The reserve is the images of as many of
    the largest as the fog pool has records, read off from the top.
  - The top sum is recomputed only when a count changes, at a landing or at a rise of a mark,
    which each sprite has a handful of times at most.
  - Per image linked or ended there is one counter and one compare.
- **What a building's sprite holds**, sampled every 500 frames over the corpus:
  - mineral fields always 2, a geyser at most 5;
  - most Terran and Zerg buildings 4 to 6;
  - Protoss buildings the most: a Gateway or Photon Cannon 9, a Pylon 12.
  - Of 7.6 million samples, 88% held 2 and 11% held 3. Only 31 held more than 6.
  - So the flat 8 per building first used was unsafe for Pylons, and loose for everything else.
- **The mark.** The creation that would cross the reserve raises it: the first sprite or image
  creation that leaves fewer free slots than the reserve. From there the outcome is the viewer's,
  and the engine says so by reporting `PoolExhausted`, so it never claims a unit the game may not
  have. The cost is one compare per creation.
- **Over the corpus**, this bound marks no replay. The 5 legacy-limit replays the flat 8 marked
  leave the zone: #40, the closest, peaks at 2662 images, and its 500 largest possible fog sprites
  hold 2146.
- **Why the bound is safe.** It is reached at or before the game's first possible failure for any
  viewer, ShieldBattery's starting fog included:
  - A fog sprite needs a landed building, trap or door losing the viewer's vision, or one of
    ShieldBattery's neutral ones, which exist from the map's placement.
  - A building holds at most one fog sprite per landing. While it is visible, its fog sprite is
    removed in the same step.
  - A fog sprite outlives its building, so the count is cumulative, never decremented.
  - No viewer holds more than the fog pool's records.
  - A fog sprite clones its building's images as they are when it is fogged, except health bars
    and selection circles, which the engine does not hold. That is at most the sprite's mark at
    that moment, and a frozen copy keeps it even after the building drops an overlay or dies.
  - The images a clone briefly takes and frees while it is made last no longer than the creation
    itself, so they cannot fail a simulation creation.
  - The count covers every viewer at once rather than the worst single one. One viewer's fog
    sprites are of what it saw and no longer sees, but ShieldBattery's are of neutral buildings
    nobody has seen. A building's own owner keeps it in view only while its sight covers its
    footprint, which a blinded or disabled building may not. No tighter count is safe without
    following each viewer's vision.
  - A pylon field the owner's UI re-creates for its own pylon in a live game takes shared slots
    too: a sprite and four images, which can be more than the pylon's mark. It is made only for a
    pylon whose synced field failed, which needs a full pool, and that failure is already marked
    `PoolExhausted` (`power.rs`; 7.3). So such a field comes after the mark and needs no reserve.
- **The pylon's synced field.** `add_pylon_aura` takes a shared sprite record and its images. On an
  empty pool it fails silently and the pylon has no field; the engine does the same, and marks
  that failure `PoolExhausted`, as it marks every failed sprite or image creation, so it is behind
  the mark rather than built as exact.
- **ShieldBattery's fix.** The reserve is read in one place, `Game::fog_reserve`. From game logic
  version 7, `ClientOnlySpritePool` (no bit turns it off; `bw_scr/client_sprite_pool.rs`) gives
  fog sprites, starting-fog sprites and UI-made pylon fields a private pool, and makes them with
  the synced generator switched off. The simulation's pools then see only simulation allocations,
  so under the fix the reserve is zero and the engine fails exactly at its own limit. In a game
  running a map's EUD triggers ShieldBattery does not apply it, and the engine refuses those games
  anyway. For an engine that does not simulate fog sprites, version 7 means doing nothing for
  them: no record, no draw, no other effect.

In a game without the map's settings whose map holds a neutral landed building, fog sprite frees
are possible from the start, since ShieldBattery's are freed as their buildings are first seen. So
the dangling-image tracker forgets records behind the free list's head at each fog step from frame
0, rather than from the first vision loss.

Under `ClientOnlySpritePool` no fog sprite takes or frees a simulation image record, so the tracker
forgets nothing for fog sprites. A dangling main image's record is then followed exactly, the case
where a fog sprite may have moved it cannot arise, and that case's mark is gone. `DanglingMainImage`
stays only for a record the engine does not follow: a game imported without the free list, or more
dying sprites at once than the tracker's table holds.

### 8.3 Local-only draw-function choices

**`local_visions` is not simulation state, and no synced result depends on it.** It is the local
client's view: the players whose vision a client draws (`vision.md` 1.8). It decides only which
family a cloaked unit's images use: 2..=4 or 5..=7 above ground, 3 or 0 burrowed, with images not
drawn while cloaked hidden (image flag 0x40) in the undetected burrowed case. What was checked,
reader by reader: the transition updates (6.3) run the same steps for 2 and 5 and for 4 and 7 and
write the same unit flags on the same frame, and 0, 3 and 6 have no update; `add_overlay_iscript`
copies whichever of 2..=7 the main image has, so a new overlay follows the same steps; the
hallucination test reads only draw function 0 on a new overlay of a hallucination, which cannot
cloak; the lift-off and landing code reads only the shadow (0xA) and warp flash (0x11) functions;
image flag 0x40 is drawing only (2.1). No other reader of the draw-function byte exists in the
simulation. The engine holds `Game::local_visions` only so its images can match the captures,
whose dumps record the viewer's mask as `sync_local_visions` and the local player as
`sync_local_player`.

**A replay's mask, through the start.** `init_game` writes `local_visions = 1 << local_player_id`
before the map is placed, so a unit cloaked at placement is drawn by the local
player's bit alone. The local player is the slot the playing client reserves when it joins its
own lobby, built from the map and the game type before the replay's players are copied in
(`init_game_network`, `recv_lobby_player_join`,
`reserve_open_player_slot`): with the map's settings the first slot whose `OWNR` is
6, otherwise the first of 3 to 7 once computer and fixed slots are made open
(`normalize_standard_map_lobby_slots`), and in a team game the first open slot of
the team with the most (`choose_team_for_open_player_slot`). Nothing a viewer
chooses enters it. Then the replay UI turns every player's vision on
(`set_replay_player_vision`, from its toggles), before the first step: every capture
that records the mask has 0xff at its init dump, an Arbiter's cloak at the first early step and a
unit made cloaked by a trigger at the first run are drawn by it, and a unit placed cloaked keeps
its placement drawing until its detection changes. Witnessed: `scn-replay-viewer-start` (player
0's placed Dark Templar drawn detected and player 1's undetected; the Arbiter's Zealot and the
trigger's Ghost by 0xff) and `scn-replay-local-player` (a computer in slot 0 and the human in
slot 1: local player 1); a slot 0 left empty and a game whose slot 0 is in force 2 were staged
too (1 and 0). The engine follows this; for Top vs Bottom, whose team layout is not read, or a
map without `OWNR`, a unit drawn cloaked at placement is marked. An observer's record in the
replay plays no part (the header's players are copied in after the choice).

The one the engine also follows after the start is an elimination: in a replay (`is_replay_or_local_observer`)
`eliminate_defeated_player` clears the player's bit from `local_visions` and `replay_visions`
after its units have gone to player 11, so a burrowed unit's draw function then follows the
smaller mask (witnessed: `scn-defeat-vision`, where both players' Defeat takes the viewer's mask
from 0xff to 0xfc; a dump records the mask as `sync_local_visions`, and an import takes it).
Every elimination runs it: its three callers are `update_trigger_victory_states` (a Defeat action, melee's own defeat included, which is a trigger too), `mark_trigger_player_departed`
(a drop: leave reason 0x40000006) and `mark_trigger_player_dropped` (any other leave); the two database names are swapped against what they handle.
`is_replay_or_local_observer` is `is_replay` or a local unique player id of 0x80
to 0x83, so stock and ShieldBattery playback both take the branch, and so would a live observer;
a live player does not. The engine applies it in a replay, the one case with no viewer identity
to know.

**A live game.** Each client's mask is its own player's bit from `init_game` on, so a cloaked
unit's draw function is that client's, not the game's: the engine holds every bit there and
claims nothing about these draw functions; the state hash a relay checks (`state_hash.rs`) reads
none. The oracle compares a cloaked image's draw function exactly where the dump records the
viewer's mask and the engine holds the same (and the mask itself as `viewer.local visions`),
and folds 5, 6, 7 into 2, 3, 4 only for a dump that does not record it.

No synced result reads `local_visions`, so it is not simulation state. The engine still holds it
for one case the family mapping does not cover: a **burrowed** cloaked unit, where the detected
branch sets draw functions 2..=7 to 0 and the undetected one sets 3 and hides the images not drawn
while cloaked (image flag 0x40). Those are different values in the captures, not a family. The
field can leave `Game` once the oracle also treats a burrowed cloaked image's 0 and 3, and its
flag 0x40, as the viewer's; the choice then belongs to a consumer that draws.

- `update_cloak_state` rewrites draw functions only when the local player's detection of the unit
  changed. Moving 2..4 to 5..7 and back preserves the update each image runs (6.3), and 0 and 3
  map to 6 and 3, which have none. The exception is the burrowed branch, which sets 2..=7 to 0.
  It would abandon a running transition, but it is reached only for burrowed units, which are
  made cloaked directly (mode 3) *(inferred safe)*.
- `add_overlay_iscript` gives hallucination draw function 0x10 to a new overlay only for the
  hallucination's owner, or during replay playback or observing. Other clients may instead copy
  a running cloak transition into it. That copy finishes on the same frame as the main image's
  and writes the same flags *(inferred harmless)*.

### 8.4 What this means for the contract

Health bars, selection circles and placement images: not part of the contract. Fog sprites:
their slots are. Fog sprites matter only when a sprite or image allocation fails. The engine
counts synced users exactly and, modeling no fog sprites, reports the run inexact
(`PoolExhausted`) at a failed sprite or image allocation and at the first creation that crosses
the fog reserve (8.2). Pylon auras, lone sprites,
shadows and overlays are synced and must be counted.

## 9. Observability

- **Simulation reads**: image list order and iscript state; image id; flag 0x10; draw function
  and parameter (6.3); main image pointer; `last_image.y_offset`; sprite position, player,
  hidden flag, no-break flag, elevation (units) and visibility mask; pool free counts.
- **Frame, direction, flip and image offsets**: only through 5.3.
- **Drawing only**: map and screen positions, bounds, GRP pointer except frame counts, flags 0x1,
  0x4, 0x20, 0x40 and 0x80, row lists and their order, sprite width and height except for
  lone-sprite visibility, selection fields, fog sprite contents.
- **Lone sprite visibility masks** are synced state (6.5), not drawing only: no simulation code
  branches on them, but they are computed from synced tile state, held in the dumps, and XORed
  into the sync hash by `fog_vision_update_and_sync_hash` for sprite ids flagged in
  `sprite_include_in_vision_sync`. Drawing ignores them for doodads.
- **Bot layer**: needs frames and directions (attack frames) and fog sprites for a per-player
  view, so it must keep the state the core drops.

## 10. Differences from OpenBW

- No main image repair (also in `iscript.md` 9); OpenBW moves it to the front image.
- **Lone sprite masks** (6.5): OpenBW sets doodads to all bits and uses the visible bits for the
  rest; SC:R uses the explored bits for doodads.
- OpenBW treats an image that dies in its creation Init as an error; SC:R continues and writes
  into the freed record. It never happens with stock data.
- A freed image's links point into the free list (3.4). OpenBW's containers do not reproduce
  this, so its walks never visit freed images.
- **Fog sprites do not exist in OpenBW**. In SC:R they consume shared sprite and image slots by
  local vision (8.2).
- Health bars and selection circles are not modeled by OpenBW. In SC:R they sit in image lists
  from their own pools.
- Dust sprites: OpenBW skips an entry if either coordinate is 127; SC:R only if both are, and it
  compares after flip negation.
- `image_set_direction_index` refreshes the special offset after the direction change, OpenBW's
  `set_image_heading` before; `image_set_facing_direction` matches OpenBW. Drawing only.
- The pylon aura gets elevation 1 in SC:R; OpenBW leaves 4. Drawing only.
- Shield overlay offsets are indexed by the main image's folded direction; OpenBW's
  `use_frame_index_offset` reads the same field.
- A failed sprite or lone-sprite creation returns its slot to the free list's second position;
  OpenBW returns it to the top. Unobservable.

## 11. Design notes

The engine runs every image's script in full (`iscript.md` 10) and keeps images in a
fixed-capacity pool (`arena.rs`), so the reductions in the third and fourth notes are not built:
every image keeps its frame, frameset, direction and flip, and all six LO tables are baked into
`broodling-rules`.

- **Image lists stay linked per sprite**, ordered, with the 2.4 placement rules. Slots need no
  identity (3.6), so an image can live inline in its owner's storage, with the pool reduced to a
  counter. The one record that matters after its image ends, a dangling main image's, is
  followed by position from its `End` (3.4), which needs only the order of allocations and
  frees, not slots.
- **The walk is "save next, step, continue"** over that list, plus the empty-sprite test. An
  image freed under the walk other than the one being stepped is the 3.6 case; the engine detects
  it and reports the run inexact. Most steps are quiet and skip those checks: an image with no
  draw-function transition (6.3) that is waiting only counts down, and one stopped in a follow
  loop (`Wait 1`, `FollowMainGraphic`, `Goto` back to the wait: the shadows' script) whose frame
  and flip already equal the live main image's would copy nothing and stop where it started.
  Neither can end, create or touch another image.
- **A sprite whose coming walks only draw sleeps** (`sprite/sleep.rs`, `sprite/defer.rs`). A
  drawing run is a script run of `PlayFrame`, `PlayFrameTile`, `FollowMainGraphic`,
  `EngineFrame`, `EngineSet` and `Goto` up to a `Wait`: it writes only its image's frameset,
  frame, direction, flip, position and wait, and reads only those, the live main image's and
  constant data (5.3 and 6.1: no draw, no unit, no pool). Whether a position's run draws is
  static, so per instruction the program holds how many consecutive walks from it are drawing
  walks. A full walk records, per sprite, the least over its images of wait plus that count
  (none for a draw-function transition; the wait alone once the main image has ended, whose
  record the runs would read). Those walks are then only counted, and replayed when something
  reads or writes what they touch: the main image's runs read only itself, any other image's
  read the main image as it stands at its step, so each replays alone or beside a copy of the
  main image, and cycles of runs are skipped whole: an image's own between two runs of the main
  image, and the two images' together across them. A sleep is cut at 4095 walks, which bounds
  the replay of images that never cycle. `Game::image`, which the export and the
  digest read, replays without writing. Every writer of a wait or a position, a draw function,
  the list or the main image catches the sprite up and ends its sleep (`wake_sprite`,
  `touch_sprite`); a writer of a direction or flip and a reader of a frame (the LO lookups, the
  shield offset, test mode through `main_image_for_read`) only catch up, since the count rests on
  positions and waits alone. A read through an ended main image's record that another sprite's
  image has taken (3.4) catches that sprite up too. The counts are derived: an import starts
  every sprite awake.
- **A held facing** (`sprite/frame.rs`, `Sleep::held_facing`). Re-facing a sprite
  (`sprite_set_facing_direction`) to the direction every image already holds changes nothing, and
  can be judged without catching up: a slept run copies a direction only from the main image.
  `held_facing` keeps the folded direction index (`0..=32`) that the live main image and every
  directional image hold; a re-facing to that index returns at once, without catching up or
  walking the images. A re-facing records its index when afterwards the main image is live and
  holds the new direction and flip, and either no image follows the special offset, or every
  special-offset image holds the offset of entry 0 of the main image's `Special` LO table at that
  direction and that entry is periodic for the main image: it depends only on the frame mod 17
  over its current frameset and every frameset its coming drawing runs play
  (`special_offset_independent_of_frameset`). On a sleeping sprite the re-facing first asks
  `facing_held`, which judges the records as they stand: if they hold the direction, it returns
  without catching up, recording the index and keeping the flag below if the main image is live.
  The held facing is cleared by every other writer of a direction or flip
  (`image_set_direction_index`, `image_set_facing_direction`, `sprite_set_direction_index`,
  `SetFlipState`, a copy of direction from an image other than the live main image), when
  `ImageOverlayOriginal` or `SwitchUnderlay` gives its new image `SPECIAL_OFFSET`, by a wake or
  touch, and once the main image has ended. Neither the held facing nor the flag is set while a
  script run is in progress (`Game::script_runs`): both are judged on the images' positions and
  frames, which are final only once the run, and the walk it is part of, ends.
  `SLEEP_HAS_SPECIAL_OFFSET` in `Sleep::flags` marks a held facing that rests on special-offset
  images, and so on the main image's table being periodic from its current script position,
  which holds only until the next full walk: `begin_full_walk` drops such a held facing and the
  flag. The flag also picks `facing_held`'s test: with it, every special-offset image must hold the
  periodic offset; without it, no image may follow the special offset. A sprite with
  special-offset images and no held facing has no flag. Debug builds check `facing_held` each time
  a held facing is used, and `facing_held` checks a yes against the caught-up records.
- **Periodic special offsets read asleep** (`Game::overlay_offset`). A read of entry 0 of the
  `Special` table of a sleeping sprite's live main image, when the slept walks may have run its
  script, is answered without catching up if `special_offset_independent_of_frameset` holds: the
  main image's own drawing runs change its frameset but not its direction or flip, so the entry
  at its direction is the entry at its frame. Any other read on a sleeping sprite whose image may
  have run catches the sprite up. Debug builds compare the periodic answer with the caught-up
  record.
- **Compiled drawing and fast runs** (`sprite/draw_runs.rs`, `sprite/walk.rs`, `sprite/defer.rs`,
  as built). Each instruction index gets an 8-byte `RunEntry` precompiled once per process for the
  stock program (shared across games via `Arc<[T]>` in a `OnceLock`, built per game only for
  custom programs). Each `RunEntry` records static replay flags (`follow_loop`, `reads_main`,
  `overwrites`, `idempotent`, `pure_nop`) so deferred replay can skip full cycles of runs in O(1)
  for self-repeating images (`Replay::alone`), fast-forward directly to the last overwriting run
  (`Replay::replay_overwrites`) and settle a follow loop with one copy (`try_replay_follow_loop`);
  anything else replays beside the main image with Brent's cycle finder (`Replay::with_main`).
  Debug builds check every `alone` replay against naive per-walk stepping (`alone_naive`), and
  the overwriting and follow-loop shortcuts against `with_main`. Drawing runs (`walks != 0`)
  execute directly in `walk_sprite` via `step_drawing_run_entry` and `Replay::run_entry` without
  re-fetching the entry or re-entering `run_script`, and derive the coming drawing walks after the step directly as `entry.walks - 1`
  (with finite chains capped below `FOREVER`); deferred replay mutates image records in place and
  skips copying `main_after` when `main`'s wait covers the slept walks. Common non-drawing runs
  (`Move`, `SetVerticalPosition`, and `WaitRandom`, each optionally paired with `PlayFrame` plus
  no-ops/`Goto`) pack into the `walks == 0` tag space of the same `RunEntry`, keeping `Move`
  inline in `walk_sprite` and dispatching `SetVerticalPosition` / `WaitRandom` out-of-line to
  bypass `step_image_full`, `run_script`, and `execute`. In `run_script`, `execute` inlines into
  the interpreter loop (with `execute_create` kept out-of-line) and narrows the post-instruction
  image-generation check to opcodes that can invoke inline game callbacks; debug builds check the
  generation after the other opcodes too. Each compiled run a full walk takes, drawing (the
  `follow_loop` copy included) or `Move`, `SetVerticalPosition` or `WaitRandom`, is rerun in debug
  builds through the interpreter (`Game::run_script`) from the image's record before it, which
  must give the same image record, RNG state, image pool count and inexact count, and for a
  `Move` the same flingy of the context unit; for a drawing run the coming walk count is checked
  too. The drawing runs a catch-up replays (`Replay::run_entry`, called from `alone`, `with_main`
  and `replay_overwrites`) are checked only against `Replay::run_slow`, the plain interpreter of
  the drawing instructions alone that also takes every run of several drawing instructions.
- **Keep frame, frameset, direction and flip** only for images whose LO or offsets reach 5.3:
  the egg images, and images that create lone sprites. Images whose scripts only draw can drop
  them, unless the bot layer asks for them.
- **Bake** the landing-dust LO of egg images, and the LO tables used by lone-sprite-creating
  instructions and dust and bunker sprites. Shield, damage and special LO stay out of the core.
- **Draw-function transitions are simulation**: keep the level and timer bytes per transitioning
  image, or per unit, since inherited copies finish together (6.3).
- **Fog sprites and the local UI pools stay out of the core.** The bot layer can model fog
  sprites for its player. The core reports a run as inexact once a sprite or image allocation
  fails or could fail for some viewer (8.2).

## 12. Open questions

- The fog sprite loop inside the lone-sprite step is obfuscated; its order relative to lone
  sprites is inferred.
- Does activating a queued order from `NoBreakCodeEnd` run anything inline that could request
  Death on the same sprite? That is the one unverified route to the per-frame hazard.
- Image-base-relative reads of the LO tables are not indexed, so other readers may exist beyond
  those found through `get_image_overlay_offset`, `step_iscript` and the table symbols.
- Dust sprite creation is mostly obfuscated: the sprite id step per entry and the
  elevation are taken from OpenBW.
- Whether health bars are always removed before a dying unit's last image ends.
- Whether `add_overlay_iscript`'s direction and flip copy (3.3 step 4) re-applies the draw
  function, restarting a warp flash's parameter as the other direction writers do (4.2).
