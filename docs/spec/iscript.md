# Iscript, images and sprites

Animation scripts are simulation, not graphics. They fire weapons, set walking speed, draw from
the RNG, signal the order code and decide how long an image lives. This spec says what the
interpreter does and, for each instruction, whether it can affect the simulation at all.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*. Nothing here is witnessed yet. Addresses are for that executable; function names
are the Binary Ninja database's. Instruction names are ours, from `broodling-rules`.

## 1. Contract

- Every image runs its script one step per frame, in a fixed order, with fixed rules for waits.
- An instruction's effect on units, flingies, bullets, the RNG and the pools is as listed in
  section 5.
- Requests to start an animation are accepted, refused or redirected by the rules in section 6.
- An image that ends frees its slot at once, and a sprite with no images is freed at once.

## 2. State

Per image, eight bytes: script, position, return position, current animation and wait.

Per game: three context references, "the unit, the flingy and the bullet currently being
stepped" (section 4). They are set by whoever is stepping and are not cleared afterwards, so
their staleness is observable.

Per game, mutated by scripts: **the forward offset of each weapon**. One instruction overwrites
it in what is otherwise rules data (section 5.6), so it is state, not a constant.

## 3. The interpreter

`step_iscript`, called once per image per frame.

1. If the wait is not 0, decrement it and return.
2. Otherwise run instructions from the current position until one stops the call. There is no
   limit on how many run.

**Waits.** `Wait(n)` stores `n - 1` in an 8-bit wait and stops. The instruction after it runs
exactly `n` frames later. `Wait(0)` wraps to 256 frames. `WaitRandom` draws (source 3) and
stores `r % (max - min + 1) + min - 1`.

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

### 3.1 Test mode

The interpreter has a second mode used to measure movement without side effects. Two callers,
both in simulation code:

- **Walking speed** (`unit_update_speed_iscript`): restarts a scratch copy of the
  main image's state at the Walking animation, runs the interpreter 32 times, sums the speed
  each `Move` reports, and sets the unit's top speed to the sum divided by 32 (signed
  division). It does nothing if the script has fewer than 12 animations or no Walking entry.
- **Movement prediction** (`predict_unit_movement_positions`): the same, but
  continuing from the copied position unless the current animation is not Walking.

In test mode:

- These still act: `Wait`, `Goto`, `Call`, `Return`, `PowerupConditionalJump`, `Move` (which
  reports a speed instead of setting it) and **`RandomConditionalJump`, which still draws**.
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

Consequences:

- A turret's `SignalOrder` and `OrderDone` act on its **parent's** order signal.
- A bullet's or lone sprite's script that reads the unit sees whichever unit was stepped last.
  Two readers exist: `SetVerticalPosition` and the cloak test in sprite underlay creation.
- Most instructions that use the unit or bullet do not check that there is one.

## 5. Instructions

**Simulation** means the instruction can change something a later simulation step reads.
**Drawing** means it changes only what is shown. In test mode every instruction except the ones
listed in 3.1 does nothing.

### 5.1 Frames and appearance: drawing

`PlayFrame`, `PlayFrameTile`, `SetFlipState`, `FollowMainGraphic`, `EngineFrame`, `EngineSet`,
`TempRemoveGraphicStart`, `TempRemoveGraphicEnd`, `WarpOverlay`, and the cursor-marker clear
(our `Unknown45`).

`SetHorizontalPosition`, `SetVerticalPosition` and `SetPosition` set the image's offset. The
offset is read when a later instruction positions something it creates, and by nothing else
*(inferred)*, so it is drawing unless the image creates a sprite. `SetVerticalPosition` is
skipped when the context unit, possibly stale, is cloaked.

No-ops: our `Unknown67`, opcode 0x0C and opcode 0x3E.

### 5.2 Waits and flow: simulation, through timing

`Wait`, `WaitRandom` (draws), `Goto`, `Call`, `Return`, `End`.

`RandomConditionalJump(chance, target)`: draws (source 7) and jumps if the low byte of the draw
is at most `chance`.

### 5.3 Creating images and sprites: simulation, through pool slots

An image is created only if the image pool has room; its Init animation runs inline first. A
sprite created here takes a lone sprite slot, a sprite slot and image slots.

| Instruction | Detail |
|---|---|
| `ImageOverlay`, `ImageUnderlay` | Offset is the creator's plus `(x, y)`, each a signed byte, wrapping at 8 bits. Inserted above or below the creator. |
| `ImageOverlayOriginal`, `SwitchUnderlay` | Offset 0, using the image's special offset. |
| `ImageOverlayUseLo`, `ImageUnderlayUseLo` | The two operands are **an overlay-offset table and an entry in it**, not an x and y. Offset is the creator's plus the table entry for the current frame, x negated if flipped. |
| `ImageUnderlayNextId` | The creator's image id plus one, as an underlay. |
| `SpriteOverlay` | One elevation above. Swapped for another sprite when the bullet's source is a Goliath with the range upgrade, or a hero under a game setting. |
| `HighSpriteOverlay`, `SpriteUnderlay` | One elevation below, wrapping at 8 bits. |
| `LowSpriteUnderlay` | Elevation 1. |
| `SpriteUnderlayUseLo` | Uses no offset table despite the name. Elevation is the parent's, less one if the image direction is 8 or more. |
| `SpriteOverlayUseLo` | The second operand selects the offset table; entry 0 is used. One elevation above. |
| `GroundSpriteOverlay` | Created only if a unit of type 0 fits at the position. |
| `CreateGasOverlays(n)` | A smoke image chosen by `n` and whether the unit's resources are exhausted. |

Both sprite underlays are skipped when the context unit is cloaked and the sprite's image is not
drawn while cloaked.

### 5.4 Sounds: drawing, except the draws

`PlaySound` makes no draw. `PlaySoundRandom` draws (source 4). `PlaySoundBetween` draws
(source 5). Which sound plays is not simulation state.

### 5.5 Movement and turning: simulation

| Instruction | Effect |
|---|---|
| `Move(d)` | Sets the flingy's speed to the modified top speed for `d`, immediately, with no acceleration. |
| `SetFlingySpeed(v)` | Sets the top speed to `v`. |
| `SetFlingyDirection(d)` | Sets facing, movement direction and velocity from `d * 8`, and re-faces every image. |
| `TurnClockwise(n)`, `TurnCounterClockwise(n)` | Facing plus or minus `n * 8`. |
| `TurnOnceClockwise` | Plus 8, only if the unit has no order target. |
| `TurnRandom(n)` | Draws (source 6): counter-clockwise if the low two bits are 1, else clockwise. |
| `SetSpawnFrame(d)` | Sets the facing target to the point 16 pixels away in direction `d`. |

### 5.6 Attacks: simulation

"Fires" means the weapon is fired once, or twice if its damage factor is 2.

| Instruction | Effect |
|---|---|
| `AttackWith(n)` | Nothing without a target. 1 fires the ground weapon; anything else the air weapon. |
| `Attack` | `AttackWith` with the air weapon if the target is in the air, else the ground weapon. |
| `CastSpell` | Fires the current order's weapon if the spell order is still valid. |
| `UseWeapon(w)` | Creates the weapon's bullet at the order target's position. No target unit needed. |
| `AttackShiftProjectiles(o)` | **Sets the ground weapon's forward offset to `o` for the rest of the game**, then `AttackWith(1)`. |
| `AttackMelee` | Applies the ground weapon's damage to the order target directly, then acts as `PlaySoundRandom`. |
| `DoMissileDamage`, `DoGroundDamage` | Applies the current bullet's damage. |
| `GotoRepeatAttack` | Clears the flag that makes the attack code refuse a new attack. Cooldowns are set by the attack code, not here. |

### 5.7 Signals and conditions: simulation

| Instruction | Effect |
|---|---|
| `SignalOrder(m)`, `OrderDone(m)` | Sets or clears bits `m` in the context flingy's order signal. |
| `NoBreakCodeStart` | Marks the unit and its sprite as not interruptible. |
| `NoBreakCodeEnd` | Clears both marks. Then, if the queue is not empty and the unit's "immediate order pending" flag is set: run-to-idle (6.3) and activate the queued order (`orders.md` 1.4). |
| `IgnoreRest` | With an order target: waits 10 and repeats itself, so every 11 frames. Without: clears the not-interruptible marks, runs run-to-idle, and continues. |
| `PowerupConditionalJump` | Jumps if this image is not its sprite's main image. |
| `TriggerTargetRangeConditionalJump(d)` | Jumps if the target is within `d` pixels, measured to its collision box inset by a quarter. No jump without a target. |
| `TriggerTargetArcConditionalJump(a, b)` | Jumps if the direction to the target is within `b` of angle `a`. Only the low byte of `a` is used. |
| `CurrentDirectionConditionalJump(a, b)` | Jumps if the facing is within `b` of angle `a`. Only the low byte of `a` is used. |
| `LiftOffConditionalJump` | Jumps if the unit is in the air. |

## 6. Animations

### 6.1 Starting one on an image

`image_set_iscript_animation`:

- **Refused** if Death is requested while already in Death; or the image's rules entry lacks a
  full script and the animation is above 1; or the request is for the current animation and it
  is Walking or IsWorking.
- **Redirected**: a repeat-attack request becomes the matching attack-init unless the image is
  already in that attack's init or repeat animation. Ground and air are separate.
- Otherwise the state is reset as in section 3 and the script is stepped once, inline.

### 6.2 Starting one on a sprite

`sprite_set_iscript_animation` applies the request to each image from first to
last. Unless forced, the whole request is skipped while the sprite is marked not interruptible.
Death is always forced.

The next image is chosen **after** the inline step. See 7.3 for what that implies.

### 6.3 Run-to-idle

`sprite_apply_animation_reset_policy` picks an animation from the main image's
current one, applies it to every image without the not-interruptible check, and clears the
attack-refusal flag.

| Main image is in | Result |
|---|---|
| Ground attack init or repeat | ground attack to idle |
| Air attack init or repeat | air attack to idle |
| Cast spell | walking to idle |
| Special state 1, for one sprite | walking to idle |
| Almost built, for three sprites | ground attack to idle |

## 7. Lifecycle

### 7.1 Stepping a sprite

`sprite_step_images_and_recycle_if_empty` steps each image in list order, choosing
the next image **before** each step. An image created by the image being stepped is not stepped
in that walk; it already ran Init inline. An image added to a sprite by other code earlier in the
frame, such as a shield hit or an overlay made by another unit's step, is stepped again when that
sprite's walk comes.

Each image's **draw-function update runs before its script step** (`sprites.md` 6.3). It is
simulation: the cloak and decloak transitions write the context unit's invisibility flags when
they finish, and the warp flash starts Death and sets bit 1 of the order signal.

### 7.2 Ending

`End` unlinks the image and frees its slot at once. When a sprite's last image goes, the sprite
is freed at once, in the middle of the walk. The owning unit or bullet then has no sprite, and a
dying unit with no sprite is freed by the unit step.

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
requests. The implementation asserts on this instead of reproducing the walk.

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

## 10. Design

- **Precompile scripts by what they can affect.** With section 5's classification the generator
  can strip drawing instructions and merge the waits around them. Many images reduce to "ends
  after N frames" or "never does anything", which is what lets a frame's cost follow what
  changes.
- **Keep an exact interpreter as the reference.** The reduced form is an optimisation checked
  against it, and the bot layer needs the unreduced one.
- **Weapon forward offsets live in game state**, initialised from the rules.

## 11. Open questions

- Whether any script that reads a stale context unit can produce a different simulation result,
  or only a different picture.
- Whether anything in the simulation reads an image's offset, frame or flip beyond what 8 lists.
- What starting an animation the script has no entry for does. It appears to run from offset 0.
