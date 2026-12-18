# Iscript, images and sprites

Animation scripts are simulation, not graphics. They fire weapons, set walking speed, draw from
the RNG, signal the order code and decide how long an image lives. This spec says what the
interpreter does and, for each instruction, whether it can affect the simulation at all.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*. Function names are the Binary Ninja
database's. Instruction names are ours, from `broodling-rules`.

**Witnessed.** The Init animations of every lone sprite in two real games run as described here:
`broodling-oracle`'s lone-sprite comparison (`sprites.md`, status) matches each image's script
position, return position, animation, wait, frame and offset at the `init` dump. Past Init, the
scenarios and captures cited below witness single behaviors, and whole replays compared at every
dump with every image's script state (`tests/replay_run.rs`) exercise the rest.

## 1. Contract

- Every image runs its script one step per frame, in a fixed order, with fixed rules for waits.
- An instruction's effect on units, flingies, bullets, the RNG and the pools is as listed in
  section 5.
- Requests to start an animation are accepted, refused or redirected by the rules in section 6.
- An image that ends frees its slot at once, and a sprite with no images is freed at once.

## 2. State

Per image, eight bytes: script, position, return position, current animation and wait.

Per game: three context references, "the unit, the flingy and the bullet currently being
stepped" (section 4): `active_iscript_unit`, `active_iscript_flingy`, `active_iscript_bullet`. They
are set by whoever is stepping; only the bullet walk clears its two at its end (section 4), so the
unit and a flingy set elsewhere can go stale observably.

Per game, mutated by scripts: **the forward offset of each weapon**. One instruction overwrites
it in what is otherwise rules data (section 5.6), so it is state, not a constant.

## 3. The interpreter

`step_iscript`, called once per image per frame.

1. If the wait is not 0, decrement it and return.
2. Otherwise run instructions from the current position until one stops the call. There is no
   limit on how many run.

Opcodes above 0x44 are 1-byte no-ops: the dispatch jumps back to the fetch.

**Waits.** `Wait(n)` stores `n - 1` in an 8-bit wait and stops. The instruction after it runs
exactly `n` frames later. `Wait(0)` wraps to 256 frames. `WaitRandom(min, max)` draws (source 3)
and stores `(r & 0xFF) % (max - min + 1) + min - 1` in 8 bits: only the draw's
low byte is used, and the remainder is a signed 32-bit division. `max == min - 1` has no defined
result, and the engine marks the run inexact; with `max < min - 1` the divisor is negative and
the remainder is taken by its magnitude.

**What stops a call:** `Wait`, `WaitRandom`, `End`, and `IgnoreRest` when the unit has an order
target.

**Position is saved only when a call stops.** If an instruction, part-way through a call,
causes this same image's animation to be restarted, the new animation id sticks but the
position and wait are overwritten when the outer call reaches its own stopping point. The two
paths that do this are `IgnoreRest` with no target and `NoBreakCodeEnd` (section 6.3).

**Flow.**

- `Goto` changes the position only. The current animation id is not changed.
- `Call` saves one return position; `Return` jumps to it. Calls do not nest.
- Starting an animation sets the animation id, the position from the script's entry for it, and
  zeroes the wait and return position.
- `End` unlinks the image from its sprite, nulls its GRP and puts it on the image
  free list, then writes the position after the opcode into the freed record. It does not look
  at the sprite's main image and does not free the sprite (`sprites.md` 3.4, 3.5).

### 3.1 Test mode

The interpreter has a second mode used to measure movement without side effects. It runs on a
scratch copy of the main image's eight-byte state (a global, filled by
`flingy_copy_main_image_iscript_to_movement_scratch`), stepping the main image
(`flingy_get_main_image`). `Move` reports its speed through an out parameter. Both
callers set the context unit to the unit around each step and restore it afterwards; the
context flingy and bullet are left as they were.

- **Walking speed** (`unit_update_speed_iscript`), only for a unit whose movement
  type is 2:
  1. Copy the main image's state and set its animation to Walking.
  2. Return if the script header's type field (the `u16` at `header + 4`) is below 11, or if the
     Walking entry is 0. Otherwise set the position to the Walking entry and zero the wait and
     return position.
  3. 32 times: zero the report, step once, and add `unit_modified_iscript_speed(unit, report)`
     to a signed 32-bit sum. A step with no `Move` adds the modified 0; a step
     with several keeps the last.
  4. Top speed = the sum divided by 32, rounding toward zero (`flingy_set_top_speed`). Nothing
     else on the unit changes.

  The speed is therefore modified twice: `Move` reports the modified top speed (5.5), and
  `unit_modified_iscript_speed` applies its own rule with the same count `k` (stim, speed
  upgrade, minus ensnare): `k > 0` doubles it, `k < 0` subtracts a quarter (unsigned), `k = 0`
  leaves it.
- **Movement prediction** (`predict_unit_movement_positions(unit, points, frames_per_point,
  out)`) writes positions only; no field of the unit, image or flingy changes.
  - Setup: the target direction is the direction from the sprite's position to the next
    waypoint, computed once; the direction starts at the movement direction, the position at the
    exact position, the speed at the next speed; the turn is the unit's buffed turn speed.
  - For an iscript mover (movement type 2): if the copied animation is Walking, continue from the
    copy. Otherwise set the animation to Walking; if the type field is at least 11 and the
    Walking entry is not 0, also set the position to it and zero the wait and return position;
    then take one step reporting into the speed, which is not reset first.
  - Each frame: if the direction is not the target, turn by `clamped_direction_turn`
    and mark a turn. If it is still not the target nothing moves this frame.
    Otherwise, if moving at a non-zero speed, recompute the velocity from the direction and speed
    only if a turn was marked (the mark starts set), and add it to the position. Then zero the
    speed and take one step reporting into it, so each step gives the next frame's speed.
  - The velocity is not recomputed when only the speed changes.
  - After each point's frames, the point is the position shifted right 8 bits.
  - Other movers turn by half the turn speed, re-target from the unit's real position each frame
    and accelerate up to the top speed; that branch is not specified further here.

In test mode:

- These still act: `Wait`, `Goto`, `Call`, `Return`, `PowerupConditionalJump`, `Move` (which
  reports a speed instead of setting it) and **`RandomConditionalJump`, which still draws**: it
  has no mode check.
- Every other instruction is skipped, with no draw.
- `WaitRandom`, `End` and `IgnoreRest` do not stop the call, so execution runs on past them.
- The range, arc, direction and lift-off jumps never jump.

In the current data no Walking animation reaches `RandomConditionalJump`, so test mode makes no
draws today.

## 4. Context

| Stepping | Unit | Flingy | Bullet |
|---|---|---|---|
| A unit (dying, active, revealer or hidden pass) | the unit | the unit | unchanged |
| A subunit's own step | the subunit | **the parent, unchanged** | unchanged |
| A bullet | **unchanged (stale)** | the bullet | the bullet |
| A lone sprite | unchanged (stale) | unchanged (stale) | unchanged (stale) |
| Test mode (3.1), per step | the unit, then restored | unchanged | unchanged |
| Run-to-idle (6.3), while it runs | the unit, then restored | **the unit**, then restored | unchanged |
| After the whole bullet walk (`step_bullets`) | unchanged | **none** | **none** |

The bullet walk ends by writing null to `active_iscript_bullet` and `active_iscript_flingy`
(past an anti-tamper span; OpenBW clears both the same way), and those
two stores and the per-bullet ones are the only writes of the bullet
reference. So no bullet is ever stale outside the walk: the next frame's unit scripts see no
context bullet. Witnessed: `cv-f27400` 27447, a unit's `SpriteOverlay` of sprite 0x17C made the
frame after a Goliath's missile was the last bullet stepped (with Charon Boosters), which the game
did not swap to 0x1F9 (5.3, the `SpriteOverlay` swap).

Consequences:

- **Every instruction that acts on "the unit" uses the context unit**: `Move`, `SetFlingySpeed`,
  `SetFlingyDirection`, all turns, `SetSpawnFrame`, `GotoRepeatAttack`, the attacks and the
  conditions. Only `SignalOrder`, `OrderDone` and the warp flash's signal (`sprites.md` 6.3) use
  the context flingy.
- A turret's `SignalOrder` and `OrderDone` act on its **parent's** order signal, except during
  run-to-idle, which makes the turret itself the flingy.
- A bullet's or lone sprite's script that reads the unit sees whichever unit was stepped last.
  Two readers exist: `SetVerticalPosition` and the cloak test in sprite underlay creation.
- Most instructions that use the unit or bullet do not check that there is one. With no unit
  the engine cannot know the outcome and marks the run inexact. The exceptions are named in
  section 5.

## 5. Instructions

**Simulation** means the instruction can change something a later simulation step reads.
**Drawing** means it changes only what is shown. In test mode every instruction except the ones
listed in 3.1 does nothing.

### 5.1 Frames and appearance: drawing

`PlayFrame`, `PlayFrameTile`, `SetFlipState`, `FollowMainGraphic`, `EngineFrame`, `EngineSet`,
`TempRemoveGraphicStart`, `TempRemoveGraphicEnd`, `WarpOverlay`, and the cursor-marker clear
(our `ClearCursorMarker`).

| Instruction | Effect |
|---|---|
| `PlayFrame(f)` | Nothing if the frameset is `f`. Else frameset = `f`, and frame = `f + direction` if different. |
| `PlayFrameTile(f)` | `f' = (u16)(tileset + f)`; skipped unless `f' <` the GRP frame count `& 0x7FFF` (unsigned); then as `PlayFrame(f')`. |
| `SetFlipState(b)` | Nothing if the flip bit equals the raw operand byte, so an operand of 2 or more always writes. Else re-applies the draw function (`sprites.md` 4.2: a warp flash's parameter restarts at 0x0230), sets the flip bit to `b & 1`, and refreshes the special offset if flag 0x80 is set. **The frame is not recomputed.** |
| `FollowMainGraphic` | Nothing if the sprite has no main image, or if the image's frame and flip equal the main image's. Else copies frameset, direction and flip from the main image, re-applies the draw function, and sets frame = frameset + direction if different. It compares frames, not framesets. |
| `EngineFrame(f)` | Unconditionally: frameset = `f`, direction and flip from the main image, draw function re-applied, frame recomputed if different. |
| `EngineSet(n)` | As `EngineFrame`, with frameset = `(main GRP frame count & 0x7FFF) * n + main frameset`, wrapping at 16 bits. |
| `WarpOverlay(v)` | The draw-function parameter becomes `v` (low byte level, high byte timer). |

None of these null-checks the main image except `FollowMainGraphic`.

`SetHorizontalPosition`, `SetVerticalPosition` and `SetPosition` set the image's offset, writing
only if the value changes. The offset is read when a later instruction positions something it
creates, and by nothing else *(inferred)*, so it is drawing unless the image creates a sprite.
`SetVerticalPosition` checks that a context unit exists, and is skipped when that unit, possibly
stale, has either invisibility flag (`(flags >> 8) & 3` not 0).

No-ops: our `Nop`, opcodes 0x0C, 0x3E and 0x43, and every opcode above 0x44.

### 5.2 Waits and flow: simulation, through timing

`Wait`, `WaitRandom` (draws), `Goto`, `Call`, `Return`, `End`.

`RandomConditionalJump(chance, target)`: draws (source 7) and jumps if the low byte of the draw
is at most `chance` (an unsigned byte compare). It draws in test mode too.

### 5.3 Creating images and sprites: simulation, through pool slots

An image is created only if the image pool has room; its Init animation runs inline first. A
sprite created here takes a lone sprite slot, a sprite slot and image slots.

**Image overlays** (`add_overlay_iscript`; `sprites.md` 3.3 steps 4 and 5): an
overlay goes directly before its creator, an underlay directly after. Image offsets are stored
as signed bytes, so every sum below wraps at 8 bits.

| Instruction | Detail |
|---|---|
| `ImageOverlay`, `ImageUnderlay` | Offset is the creator's plus `(x, y)`. |
| `ImageOverlayOriginal`, `SwitchUnderlay` | Offset `(0, 0)`. If the new image does not already have flag 0x80, it gets it and its offset becomes the special offset (`sprites.md` 5.1). |
| `ImageOverlayUseLo`, `ImageUnderlayUseLo` | The two operands are **an overlay-offset kind and an entry in it** (`u8`, `i8`), not an x and y. Offset is the creator's plus the **creator's** LO entry at its current frame, x negated if the creator is flipped. |
| `ImageUnderlayNextId(x, y)` | The creator's image id plus one, as an underlay, at the creator's offset plus `(x, y)`. |
| `CreateGasOverlays(n)` | Image `0x1ae + n`, or `0x1b3 + n` if the context unit's resource amount is 0 (a 16-bit add of the signed operand), directly before the creator, at the creator's offset plus the creator's special LO entry `n`. Only image creation steps 1 to 3: no direction copy and no fix-ups. The unit is not null-checked. |

**Sprites** all go through `create_unit_attached_lone_sprite`. The position is the
creator sprite's position plus the creator image's offset plus the instruction's `(dx, dy)`,
summed in 32 bits with no 8-bit wrap and truncated to 16 bits by sprite creation, so a sprite
that lands off the map fails (`sprites.md` 3.1). **The player is always 0.** On success the
elevation is stored and the visibility point updated (nothing for a hidden sprite). "Direction
copied" means every image of the new sprite gets `image_set_direction_index` with the creator's
direction, or `32 - direction` if the creator is flipped.

| Instruction | `(dx, dy)` | Elevation | Direction copied | Cloak skip |
|---|---|---|---|---|
| `SpriteOverlay` (0x0f) | operands | parent + 1 | no | no |
| `HighSpriteOverlay` (0x10) | operands | parent - 1, wrapping at 8 bits | no | no |
| `LowSpriteUnderlay` (0x11) | operands | 1 | no | no |
| `SpriteUnderlayUseLo` (0x13) | operands; no offset table despite the name | parent, less 1 (not below 0) if the creator's direction is 8 or more | yes | yes |
| `SpriteUnderlay` (0x14) | operands | parent - 1, wrapping | yes | yes |
| `SpriteOverlayUseLo` (0x15) | the creator's LO entry 0 of the kind in the second operand, at its frame, x negated if flipped | parent + 1 | yes | no |
| `GroundSpriteOverlay` (0x42) | operands | parent + 1 | no | no |

- **Cloak skip:** skipped when a context unit exists, has either invisibility flag (0x300), and
  the new sprite's image is not drawn while cloaked (images `draw if cloaked` 0).
- **`SpriteOverlay`'s swap:** the sprite becomes 0x1f9 when the context bullet exists, its
  parent unit exists and is unit 3 or 0x11 (Goliath, Alan Schezar), and either the parent's
  player has Charon Boosters (upgrade 0x36) or the parent is a hero (units.dat flag 0x40) and the
  game's Brood War flag (`G+0x10350`, `map-init.md`) is set.
- **`GroundSpriteOverlay`** creates its sprite only if `unit_type_can_fit_at_position(0, ...)`
  passes at the sprite's position plus the image offset plus the operands, summed as `i16`.
- `UnusedFlingyUnstable` (0x12) creates a flingy; no stock script uses it. The engine does not
  model it and reports a run that reaches it as inexact.

### 5.4 Sounds: drawing, except the draws

`PlaySound` makes no draw. `PlaySoundRandom(count)` (0x19) always makes one draw (source 4),
including when the count is 1, using the full 15-bit draw for the index; a count of 0 has no
defined result. `PlaySoundBetween(min, max)` (0x1a) makes one draw (source 5); `max == min - 1`
has no defined result. The engine marks either inexact after its draw. Both draw only outside
test mode. Which sound plays is not simulation state.

### 5.5 Movement and turning: simulation

All of these act on the **context unit** (section 4), and none null-checks it.

| Instruction | Effect |
|---|---|
| `Move(d)` | `s = unit_modified_top_speed(unit, d << 8)`. Then `flingy_set_speed`: next speed = `s`; if the current speed differs, current speed = `s` and velocity recomputed from the velocity direction. In test mode `s` is reported instead (3.1). |
| `SetFlingySpeed(v)` | Top speed = `v`. Nothing else. |
| `SetFlingyDirection(d)` | `flingy_set_direction(unit, (u8)(d << 3))`, below. |
| `TurnClockwise(n)`, `TurnCounterClockwise(n)` | `flingy_set_direction(unit, facing ± (u8)(n << 3))`. |
| `TurnOnceClockwise` | `TurnClockwise(1)`, only if the unit has no order target unit. |
| `TurnRandom(n)` | One draw (source 6): counter-clockwise if `(r & 3) == 1`, else clockwise. |
| `SetSpawnFrame(d)` | Facing target = `((dirvec[d << 3] << 12 >> 8) + exact position) >> 8` per axis, signed: the point 16 pixels away. An operand of 32 or more has no entry in the 256-entry table; the engine marks the run inexact. |

**Modified top speed**: `k` = (stim timer not 0) + (unit flag 0x10000000, the
speed upgrade) − (ensnare timer not 0). If `k > 0`: 0x6ab for units 0x46, 0x50 and 0x58 (the
Scout and its heroes), else `s + s / 2`, at least 0x355. If `k < 0`: `s / 2`. Otherwise `s`.

**`flingy_set_direction(unit, d)`**: facing, movement direction and velocity direction all
become `d`; the velocity is recomputed from the **current** speed; the facing target becomes the
sprite's position if it differs; then every image is re-faced (`sprites.md` 4.2).

### 5.6 Attacks: simulation

"Fires" means the weapon is fired once, or twice if its damage factor is 2.

| Instruction | Effect |
|---|---|
| `AttackWith(n)` | Nothing without a target. 1 fires the ground weapon; anything else the air weapon. |
| `Attack` | `AttackWith` with the air weapon if the target is in the air, else the ground weapon. |
| `CastSpell` | Fires the current order's weapon (orders.dat) unless it is 0x82 or above or the spell order is no longer valid (`spell_order_is_invalid`). |
| `UseWeapon(w)` | Fires `w` at the order target's position, nothing if its flingy is 0. No target unit needed. |
| `AttackShiftProjectiles(o)` | **Sets the ground weapon's forward offset to `o` for the rest of the game**, even with no target, then `AttackWith(1)`. An unburrowed Lurker's ground weapon is 0x82, so it writes table padding. Stock data uses it only in iscript 69 (offsets 24, 52, 80). |
| `AttackMelee` (0x1c) | Calls `apply_melee_weapon_damage(unit)`, which does nothing without an order target, then runs `PlaySoundRandom`'s code. So it **always draws once** (source 4), target or not. The unit is not null-checked. |
| `DoMissileDamage`, `DoGroundDamage` | Applies the context bullet's damage (`weapons.md` 5.2). |
| `GotoRepeatAttack` | Null-checks the unit, then clears flingy flag 0x8, the flag that makes the attack code refuse a new attack. Cooldowns are set by the attack code, not here. The flag is set when a weapon fires (`do_attack_main`, `unit_try_stationary_attack`) and read by both and by `unit_can_fire_weapon`; run to idle also clears it (6.3). `combat-orders.md` 1.5. |

### 5.7 Signals and conditions: simulation

| Instruction | Effect |
|---|---|
| `SignalOrder(m)`, `OrderDone(m)` | Sets or clears bits `m` in the **context flingy's** order signal. No null check. |
| `NoBreakCodeStart` | Unit flag 0x2000 and sprite flag 0x80. No null check. |
| `NoBreakCodeEnd` | `unit_end_unbreakable_iscript` (`orders.md` 1.4): null-checks the unit, clears both marks, then runs to idle and activates the queued order under the condition `orders.md` gives. |
| `IgnoreRest` | With an order target unit: wait 10 and the position stays on this opcode, so it repeats every 11 frames. Without: `unit_reset_unbreakable_iscript` (`orders.md` 1.4 step 9), which clears the not-interruptible marks and runs to idle (6.3), and the call continues. The unit is not null-checked. |
| `PowerupConditionalJump` | Jumps if this image is not its sprite's main image. |
| `TriggerTargetRangeConditionalJump(d)` | No jump without an order target unit. Otherwise: the target's collision box (units.dat extents around its sprite position) is inset on each side by a quarter of its width and height (signed shifts); the segment from the inset box's center to the unit's sprite position is clipped to it (Cohen–Sutherland, the center if the clip rejects). Jumps if `approximate_distance` from the unit's exact position to the clipped point, shifted right 8, is at most `d` (unsigned). |
| `TriggerTargetArcConditionalJump(a, b)` | No jump without an order target unit. With `dir` the direction from the unit's sprite to the target's, jumps if the circular distance between `a` and `dir` is **strictly** less than `b`. Only the low byte of `a` is used. |
| `CurrentDirectionConditionalJump(a, b)` | The same test with the unit's facing. No null check. |
| `LiftOffConditionalJump` | Jumps if unit flag 0x4 (in the air) is set. No null check. |

Circular distance: `d = (u8)(dir - a)`, then `d` if `d <= 0x80`, else `0x100 - d`; compared with
the zero-extended 16-bit `b`.

## 6. Animations

### 6.1 Starting one on an image

`image_set_iscript_animation`, in this order:

1. **Refused** if Death is requested while already in Death.
2. **Refused** if the image lacks a full script (flag 0x10) and the animation is above 1.
3. **Refused** if the request is for the current animation and it is Walking or IsWorking.
4. **Redirected**: a repeat-attack request becomes the matching attack-init unless the image is
   already in that attack's init or repeat animation. Ground and air are separate.
5. Otherwise the state is reset as in section 3 and the script is stepped once, inline.

The position is the `u16` at `header + 8 + 2 * anim`, with no check against the header's type or
animation count. An entry of 0 runs `iscript.bin` from offset 0; an animation beyond the header's
count reads whatever follows it as its offset and runs the bytes there. Either way opcodes above
0x44, and 0x0C, 0x3E and 0x43, are one-byte no-ops (`step_iscript`). A missing script
is caught only when the image is created, as a fatal error.

**A leak of the file's layout.** Stock data reaches this through a map trigger: Set Doodad State
asks any unit for Disable (0x18) or Enable (0x1B), and most scripts have neither. A Missile
Turret's base (iscript 119, type 0x14 with 22 slots) reads Disable's offset from its Init code,
0x012A, and runs from there: 350 `PlayFrame 0` through the zeros that pad the file, `PlayFrame
0xFF00`, a skipped byte, `PlayFrame 0x5300`, the no-ops of the next header's magic, a
`SpriteOverlay` of sprite 0 at y -124, and `Wait 32`. 31 frames later six `TurnClockwise 0x79`
turn the turret's unit by 0xC8 each and `PlayFrame 0x8400` and a `Wait 32` follow; 32 frames after
that it falls into another script's code at 0x584, an `EngineSet 0`, `EngineSet 1` loop with
`Wait 1`, which adds the GRP's frame count (3) to the frameset every second frame, wrapping in 16
bits, for ever. Witnessed by the scenario `doodad-turret` (`docs/scenarios.md`) to frame 23090,
past the first wrap.

The engine keeps this as data, not as a second interpreter (`xtask/src/iscript/mod.rs`): the
generator reads the Disable and Enable slots past each header's count, then SpecialState1 past it,
then every entry of 0 inside it (which runs the file from offset 0), each phase after the one
before so a later one cannot change what an earlier one keeps, and decodes the path each names
with the no-op rule, keeping it where it fits the program without overlapping it. Where it would
overlap (the same zeros at another alignment), a path that only plays frames and skips bytes until
it reaches an instruction the program holds is kept as a synthetic `PlayFrame` of the last frame
it set and a `Goto` there; none of those bytes waits, so only that end state is seen. Of the 3625
such slots 3523 are kept; the rest, and any other slot past a count, are reported (`an animation
past its script's count that is not decoded`).

Normal play reaches the entry of 0: an Infested Terran given a plain Attack (0x0A) starts its
GndAttkInit, which its script (6) leaves at 0, and plays the bytes from offset 0, the same frames
and `SpriteOverlay` of sprite 0 as the turret's; and the detonation's SpecialState1 is asked of
every image of its sprite. Witnessed by the scenario `infested-terran`. An entry of 0 is kept apart
from the script's own entries: the iscript test mode (`update_unit_speed_iscript`) takes a
Walking entry of 0 as no Walking, which the early-steps captures confirm.

### 6.2 Starting one on a sprite

`sprite_set_iscript_animation(sprite, anim, force)` applies the request to each
image from first to last. An image gets it if `force` is set or sprite flag 0x80 (not
interruptible) is clear, **re-read for every image**: an earlier image's inline
`NoBreakCodeStart` or `NoBreakCodeEnd` changes the outcome for the later ones. There is no Death
special case here or in its wrapper `unit_set_iscript_animation`: a Death request
is forced by its callers passing `force`.

The next image is chosen **after** the inline step. See 7.3 for what that implies.

### 6.3 Run-to-idle

`sprite_apply_animation_reset_policy` picks an animation from the main image's
current one and applies it to every image without the not-interruptible check, choosing the next
image after each inline step.

| Main image is in | Result |
|---|---|
| GndAttkInit or GndAttkRpt | GndAttkToIdle |
| AirAttkInit or AirAttkRpt | AirAttkToIdle |
| CastSpell | WalkingToIdle |
| SpecialState1, sprite 0x1E9 only (Medic) | WalkingToIdle |
| AlmostBuilt, sprites 0xEF, 0x8C, 0xC2 only (SCV, Drone, Probe) | GndAttkToIdle |
| anything else | nothing |

Its caller, `unit_reset_unbreakable_iscript` (`orders.md` 1.4 step 9), clears the
not-interruptible marks, sets **both the context unit and the context flingy to the unit**, runs
the policy, clears flingy flag 0x8 whether or not an animation was applied, and restores both
contexts.

## 7. Lifecycle

### 7.1 Stepping a sprite

`sprite_step_images_and_recycle_if_empty` steps each image in list order, choosing
the next image **before** each step. An image created by the image being stepped is not stepped
in that walk; it already ran Init inline. An image added to a sprite by other code earlier in the
frame, such as a shield hit or an overlay made by another unit's step, is stepped again when that
sprite's walk comes.

Each image's **draw-function update runs before its script step** (`sprites.md` 6.3). It is
simulation: the cloak and decloak transitions write the context unit's invisibility flags when
they finish, and the warp flash starts Death and sets bit 0 (value 1) of the context flingy's
order signal.

### 7.2 Ending

`End` unlinks the image and frees its slot at once. When a sprite's last image goes during the
walk, the sprite is freed at once, in the middle of the walk. The owning unit or bullet then has
no sprite, and a dying unit with no sprite is freed by the unit step.

**A sprite's main image reference is never updated.** If the main image ends before the others,
the reference dangles.

### 7.3 Hazards

Two walks can step into freed images:

- 6.2 chooses the next image after the inline step. If that step ended the image, the walk
  follows the freed image's link.
- 7.1 chooses the next image before the step. If the step ends that chosen image, by run-to-idle
  ending it, the walk moves to a freed image.

A freed image's link points into the image free list, so either walk would go on to run every
free image's stale script (`sprites.md` 3.6). Reproducing that would make image slot order and
the contents of freed records observable.

Neither can happen in a melee game. A check over every script and animation shows that only
scripts 0x160 (the Map Revealer's image) and 0x17e (a bullet's death overlay) end inside an
animation request, both in Death, and that no script ends inline in the animations run-to-idle
requests. The engine does not reproduce the walk: where the game stops at the ended image (a
request with fewer than two images free, `sprites.md` 3.6) it stops too, and otherwise it
reports the run inexact.

## 8. Observability

- **Frame, direction and flip of an image are drawing state, with narrow exceptions**
  (`sprites.md` 5.3): two units hatching from one egg take their positions from an offset table
  at the egg image's frame, and offset-table lookups position lone sprites, whose creation fails
  outside the map. The bot layer also needs them (attack-frame detection).
- **The image offset** matters only for images that go on to create sprites, and for lift-off
  and landing, which read the last image's y offset.
- **The draw function and its parameter are simulation state** while a cloak, decloak or warp
  flash transition runs (7.1).
- **An image's lifetime always matters**, because it holds pool slots until it ends.
- So a script that contains only drawing instructions, waits and flow is fully described by
  when it ends and when it draws. One that loops forever without drawing has no effect at all
  until its animation is changed.

## 9. Differences from OpenBW

- `SetSpawnFrame` is implemented; OpenBW ignores it.
- `AttackShiftProjectiles` changes the weapon's forward offset permanently; OpenBW treats it as a
  one-shot parameter.
- The main image reference is never repaired; OpenBW resets it.
- Sprite animation requests choose the next image after stepping.
- The offset-table overlays add the creator's own offset.
- The hero case of `SpriteOverlay` and the elevation rule of `SpriteUnderlayUseLo` are new.
- Image creation tests cloaking where OpenBW tests burrowed or loaded.
- `IgnoreRest` without a target clears the not-interruptible marks; OpenBW only runs to idle.
- The warp flash sets order signal bit 0 every time it fires once the level reaches 0x3F, not
  only when it starts Death.
- Run-to-idle makes the unit the context flingy while it runs.
- Walking speed modifies each reported speed a second time (3.1).

## 10. Design

The engine keeps every instruction's effect, drawing instructions included, so frames, offsets
and draw state can be compared with dumps; the reduced form of the first two notes is not built.
What is built is cheaper. A step that only counts a wait down is taken without the interpreter.
A drawing run (frames, follows and engine frames up to a wait), and a common non-drawing run (a
`Move`, `SetVerticalPosition` or `WaitRandom` in the combinations `FastRun` lists, with at most
one `PlayFrame` and only no-ops and `Goto`s besides), is compiled once per program and taken in
the walk without the interpreter (`sprite/draw_runs.rs`); every other run goes through the
interpreter (`crates/broodling-core/src/iscript/`). A sprite whose every image would only count
down or make drawing runs sleeps, its walks replayed when something reads or writes what they
touch (`sprites.md` 11).

- **Precompile scripts by what they can affect.** With section 5's classification the generator
  can strip drawing instructions and merge the waits around them. Many images reduce to "ends
  after N frames" or "never does anything", which is what lets a frame's cost follow what
  changes.
- **Keep an exact interpreter as the reference.** The bot layer needs the unreduced one. Debug
  builds rerun each compiled run a walk takes, drawing or not, through the interpreter
  (`Game::run_script`) from the image's record before it and compare the image record, the RNG
  state, the image pool count and the inexact count (for a `Move`, the context unit's flingy
  too). The drawing runs a sleeping sprite's catch-up replays are checked against a plain
  interpreter of the drawing instructions alone (`Replay::run_slow` in `sprite/defer.rs`;
  `sprites.md` 11).
- **Weapon forward offsets live in game state**, initialized from the rules.
- **Instruction indices skip unreachable bytes.** `broodling-rules` decodes only the
  instructions reachable from animation entry points, so "the next instruction" is the next
  reachable one in file order, not the next byte. That is the game's fall-through everywhere a
  script can continue, but not where test mode runs past an `End` (3.1): the game then runs on
  through the bytes after the `End` in the file. An implementation that runs on past `End` in
  test mode is exact only where those bytes are themselves a decoded instruction.

## 11. Open questions

- Whether any script that reads a stale context unit can produce a different simulation result,
  or only a different picture.
- Whether anything in the simulation reads an image's offset, frame or flip beyond what 8 lists.
- Whether `add_overlay_iscript`'s copy of the creator's direction and flip re-applies the draw
  function, which would restart a warp flash's parameter at 0x0230 as the other direction
  writers do.
- In movement prediction (3.1), whether a frame that is still turning (the direction not yet the
  target after the turn) also takes its test-mode step, or skips it with the movement. The
  engine takes it.
- `clamped_direction_turn` and the buffed turn speed used by prediction were not
  read; the engine follows OpenBW there.
