# Movement

This is the map of movement: the per-unit pass, the state machine, the integration arithmetic,
and the boundaries with orders, collision and pathfinding. It is complete in breadth. Collision
recovery internals, terrain tests and the pathfinder are specified in `pathfinding.md`; section
11 says where.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*. State names are
OpenBW's, because SC:R uses the same numbering; other names are ours where the database's
mislead (section 9).

**Witnessed** by `crates/broodling-oracle/tests/early_steps.rs`, which compares the engine
(`crates/broodling-core/src/movement`) with the real game after both early object steps of
every capture enrolled for it. On runA and runB (Pole Star) and anthem:

- **Flyers.** Init → Flyer on the Overlord and five Kakarus. Each Kakaru's first leg in step 2:
  target direction, the half-rate movement turn (72 → 79 at turn rate 14), acceleration to 16,
  velocity, the fractional position, the full-rate facing turn (72 → 86), the moving and
  turn-pending flags, the Walking animation start, the finder reordering of equal coordinates
  (3.4 of `unit-finder.md`), and one repulse chunk change with no draw. The Overlord, at rest,
  writes its target direction (= its facing) and clears turn pending.
- **Ground units.** Init → AtRest → CheckIllegal (collision set at creation) in step 1, then
  CheckIllegal → AtRest → Dormant in step 2, with no legal move and no draws, for every worker.
  Buildings, mineral fields, geysers, eggs and doors: Init → Lump.
- **Paths.** Two larvae: CheckIllegal → AnotherPath → FollowPath (done) in step 2, through the
  real `make_path`; one route ends short and its endpoint replaces the move target (7.3).

`crates/broodling-oracle/tests/opening.rs` extends this through frame 104 of Pole Star (runA and
runB; the whole state equal at both boundaries of frames 96 to 104, draw counts equal), with four
SCVs and four Probes walking to mineral fields and the Kakarus wandering. The workers' states at
the end of each frame (sampled once per frame by the engine's trace, so states entered and left
inside one pass are inferred from their neighbors):

- Dormant → (StartPath, FollowPath) → ScoutPath on the frame a move order wakes the unit, then
  FollowPath and ScoutPath alternating while walking: FollowPath's step with its collision tests,
  the 30-frame scouting cadence, paths built through `make_path`, and StartPath with the user
  action flag of a commanded unit (`commands.md` 4.2 step 11), which for these movement-type-0
  units goes on without the delay roll;
- FollowPath → AtMoveTarget on arrival, → AtRest, → Dormant, and Dormant → AtRest → Dormant
  again when an order body moves the target slightly (mining's facing);
- FollowPath → Init → CheckIllegal → FollowPath for an SCV whose movement was reset by a new
  order (frames 45 to 47);
- **one collision**: a Probe in FollowPath ends frame 65 in **WaitFree** (so FixCollision ran in
  that pass), frame 66 in **FaceTarget**, and frame 67 back in ScoutPath; the real state matched
  through frame 104;
- gathering workers passing through each other with the gathering flag (`gathering.md` 1.2): no
  collision state appears between them.

No slide state (SlidePrep, SlideFree, TerrainSlide), FixTerrain, MoveToLegal, Repath or
RepathMovers was seen at a frame end.

`polestar-f4395` frame 4415: a returning SCV ran SlidePrep → SlideFree with one chunk. The
re-face straight after SlideFree's turn (missing from OpenBW's handler) shows in the carried ore
chunk's offset, which a re-face refreshes from the main image's frame before that frame changes;
the second re-face in the chunk's commit makes it read the new frame. 4.3 has it.

Other single witnesses are cited where they are used: MoveToLegal's step (4.3), the target-unit
keep rule (7.1), WaitFree with the colliding search (6). Beyond those, whole replays compared at
every dump (`tests/replay_run.rs`, and the corpus audit of `docs/audit.md`) exercise the rest of
the machine, though no check isolates each state. The states FailedPath, RetryPath, TurnAndStart,
FaceTarget, NewMoveTarget, Repath, RepathMovers, WaitFree, SlidePrep, SlideFree, ForceMoveFree,
FixTerrain, TerrainSlide and the unreachable GetFree follow the binary's handlers
(`step_unit_movement`, `step_unit_movement_slide_free`).

**The headline.** State by state, SC:R's movement matches OpenBW's 1.16.1 code, with the short
list of exceptions in section 8. OpenBW's `bwgame.h` is therefore a trustworthy guide to the
structure here, which it is not for most other subsystems.

## 1. Contract

- Each active unit takes one movement step per frame, before any order body runs.
- A move target set by an order body or command is acted on by the next movement step.
- Movement reports back to orders through a small set of flags (section 7.2), and through the
  Walking and WalkingToIdle animations.

## 2. State

Per unit:

- Position in pixels, and an exact position with 8 fractional bits.
- Three directions: the facing, the movement direction, and the direction being turned towards.
- Current speed, next speed, velocity, and the top speed, acceleration and turn rate in force.
- The move target (point and optional unit), the next waypoint, and the facing target.
- Movement state, a collision counter, the move-target update timer. The timer is decremented
  once per frame in `step_unit_timers`, for completed units only, on the active,
  hidden and revealer passes (`unit-timers.md` 3.2).
- Flingy flags: turn pending (1), moving (2), coasting to a stop point (4), no walk animation
  (8), two path-end hints (0x10, 0x40), a queued order follows (0x20).
- Status flags used here: collision (0x40000), immovable (0x80000), ground unit (0x100000),
  no-collide (0x200000).
- Pathing flags: ground pather (1), moving to a legal position (2), stop requested during that
  (4).
- An optional path (section 7.3).

Per game: the reveal flag used during a unit's step, the pathing exemption unit, and the repulse
field for flyers.

## 3. The pass for one unit

`step_active_unit_frame`:

1. Remember the movement direction.
2. Run the state machine (`step_unit_movement`). On entry the reveal flag is set if
   this is a vision refresh frame.
3. If the reveal flag is set afterwards, reveal the unit's area. Applying a position change sets
   it whenever the unit crosses a 32-pixel tile boundary. States Turret, Bunker and Hidden clear
   it.
4. If the unit is completed and has a subunit, and is not itself a subunit type, step the
   subunit (`unit_step_attached_subunit`):
   - turn it by the change in the parent's movement direction, or snap it to the parent's facing
     when a status flag asks for that;
   - clamp a Goliath turret;
   - copy the parent's exact position and set the turret image's offset;
   - mirror Walking and WalkingToIdle onto it. WalkingToIdle requires the parent to be able to
     move; **Walking does not**, where OpenBW requires it for both;
   - run this same pass on the subunit.

Hidden units are not in this pass. After the order bodies, each hidden unit gets its subunit
step, the state machine, its timers and a reduced set of orders, with no area reveal.

**Speed is not recomputed per frame.** Top speed, acceleration and turn rate are recomputed only
on the events `unit-timers.md` 3.7 lists: creation and transformation, stim applied or expiring,
ensnare applied, expiring or re-applied, archon merging and egg hatching, an upgrade completing,
and a change of owner. For iscript movers that is the 32-step measurement in the iscript spec,
and their `Move` opcode also applies the stim, ensnare and upgrade modifier live.

## 4. The state machine

### 4.1 Dispatch

The machine is a loop over a switch on the movement state. A state either **continues**, which
re-dispatches the new state in the same frame, or is **done** for this frame. There is no cap on
the number of states run in one frame.

Many states begin with the same check, written **U** below
(`unit_update_path_movement_state`). If it picks a transition, the state continues
with it:

1. At the move target, or coasting: AtMoveTarget.
2. Else collision and **ground unit** both set (status `& 0x140000 == 0x140000`): free the path,
   CheckIllegal.
3. Else a path exists and its "move target changed" flag is set: NewMoveTarget.
4. Else, for callers that ask (U(1)), no path exists: AnotherPath.
5. Else nothing.

If the current state is FixCollision to TerrainSlide (`state - 0x1C <= 7`, unsigned), a
NewMoveTarget or AnotherPath that U picks is replaced by TurnAndStart; AtMoveTarget and
CheckIllegal pass through (this corrects an earlier reading of "collision and
immovable" and "any transition").

### 4.2 States

| # | State | What it does |
|---|---|---|
| 0x00 | Init | Classifies the unit and picks its resting state (4.3). |
| 0x01 | InitSeq | Waits while the unit's iscript is in a no-break section (status 0x2000), then Init. |
| 0x02 | Lump | Nothing. Buildings, burrowed and dead units. |
| 0x03 | Turret | Keeps the move target on the unit's own position and turns. |
| 0x04 | Bunker | Turns only. |
| 0x05 | BldgTurret | As Bunker, without clearing the reveal flag. |
| 0x06 | Hidden | Clears the reveal flag. |
| 0x07 | Flyer | Clamps the target to the map, steps, applies the repulse field, clamps and applies. |
| 0x08 | FakeFlyer | Nothing. Never assigned *(inferred)*. |
| 0x09 | AtRest | Settles: takes a step if coasting, still moving at the target, or not facing its facing target. |
| 0x0A | Dormant | Nothing, until woken. |
| 0x0B | AtMoveTarget | Frees the path and sets the waypoint to the move target. |
| 0x0C | CheckIllegal | Clears the collision flag. If the unit overlaps something it must not, builds a one-step path out. |
| 0x0D | MoveToLegal | Walks that one-step path. |
| 0x0E | LumpWannabe | An immobile ground unit with a pending move: step or stop. |
| 0x0F | FailedPath | Sets the counter to 10; forces WalkingToIdle if moving. |
| 0x10 | RetryPath | Waits until the counter reaches 20, tries once more, else gives up as immovable. |
| 0x11 | StartPath | Builds a path; may roll a reaction delay. |
| 0x12 | UIOrderDelay | Counts that delay down. |
| 0x13 | TurnAndStart | Frees the path, exempting the unit it was dodging, and builds a new one. |
| 0x14 | FaceTarget | Turns in place until the movement direction points at the waypoint. |
| 0x15 | NewMoveTarget | Clears the path's "target changed" flag and repaths. |
| 0x16 | AnotherPath | Builds a path. |
| 0x17 | Repath | Frees the path, exempting the dodged unit, and builds a new one. |
| 0x18 | RepathMovers | Builds a path that also counts units still moving as obstacles. |
| 0x19 | FollowPath | The main walking step (`step_unit_movement_follow_path`). |
| 0x1A | ScoutPath | Predicts 30 frames ahead for itself and nearby movers. No net effect (section 8). |
| 0x1B | ScoutFree | Goes to FollowPath. |
| 0x1C | FixCollision | Classifies the blocking unit and picks a response. |
| 0x1D | WaitFree | Waits for the blocker to clear. |
| 0x1E | GetFree | Unreachable. |
| 0x1F | SlidePrep | Sets the speed for a slide. |
| 0x20 | SlideFree | Slides past the blocker one pixel at a time. |
| 0x21 | ForceMoveFree | Drops the path and restarts through TurnAndStart. |
| 0x22 | FixTerrain | Terrain is in the way: retest, else pick a slide direction. |
| 0x23 | TerrainSlide | Slides along terrain. |

### 4.3 Transitions

"c" continues in the same frame; "d" is done for this frame. **P+** builds a path, **P-** frees
it. Draws are in bold.

| From | To |
|---|---|
| Init | All c. First the clearance rect is zeroed and the pathing flags become `((elevation < 12) \| (flags & 0xFE)) & 0xFD`. InitSeq if status 0x2000 (iscript no-break) and not a subunit type. Else Lump if dead (no sprite, or order 0x00 in state 1). Bunker if in a bunker. Hidden if hidden; a hidden unit still moving or off its target is first stopped as immovable (`unit_stop_movement_for_pathing`) and stepped once. Lump if burrowed. AtRest or Flyer if it can move (ground pather or not). Turret or BldgTurret if it can only turn (subunit or not). LumpWannabe if a ground pather that is moving or not at its target. Else Lump. |
| InitSeq | d while status 0x2000 is set; else Init c. |
| AtRest | The collision counter decays (to 2 if above, else down by 1) while off the target and is zeroed at it. It takes a step if coasting, or at the target and either moving or not facing its facing target (by facing or movement direction). CheckIllegal d if collision is set on a ground unit. StartPath c if not at the target and not coasting. If it took no step, it **sets** speed 0 and its facing target to its position, then Dormant d (this corrects an earlier reading of "has speed 0"). Else d. |
| Dormant | AtRest c if collision on a ground unit, or not at the target, or the facing target is not the position. Else d. |
| AtMoveTarget | P-. AtRest c if not a ground unit, or coasting. Else CheckIllegal c. |
| CheckIllegal | MoveToLegal d if a legal move is found: P+, with **draws from source 50**. Else AtRest c if at the target or coasting, else AnotherPath c. |
| MoveToLegal | CheckIllegal c with no path. AtRest c if a stop was requested (set collision, P-). The next waypoint is refreshed from the path. When the step finishes: P-, mark overlapping units, set collision, CheckIllegal d. The step is `unit_try_apply_path_movement_step`: finished when the keep test `unit_can_keep_current_path_waypoint` (`pathfinding.md` 1.2 step 1) refuses, which it does at the waypoint and also in some cases close to it; else the step is applied if it stays inside the map; else finished when facing the waypoint, otherwise a turn: the step is calculated a second time and `flingy_commit_turn` sets the movement direction to the new direction, steps the turning and refaces the sprite's images (`sprite_set_images_facing_direction`); the step's flags are not committed (witnessed: an SCV against the top edge, Pole Star frame 12063). Witnessed: a Probe pushed off a Photon Cannon's footprint (`anthem-f2900`, frame 2964), where stopping only at the waypoint leaves it walking one frame too long. |
| LumpWannabe | Lump c if at the target and not moving. Else d. |
| FailedPath | RetryPath d. |
| RetryPath | U. While the counter is under 20: increment, d. Then P+: FollowPath c on success, else stop as immovable, AtMoveTarget d. |
| StartPath | P+ fails: FailedPath d. On success: if the unit has the "player just ordered this" flag, clear it, and if it is also an iscript mover, **delay = draw over 0..=2 (source 51)** and UIOrderDelay c. Otherwise FollowPath c. |
| UIOrderDelay | U(1). Delay above 0: decrement, d. Else FollowPath c. |
| TurnAndStart | P-. AtMoveTarget c if at the target or coasting. Else P+: FaceTarget d, or FailedPath c on failure. |
| FaceTarget | U(1). AtMoveTarget c if at the target or coasting. Not yet facing: turn, d. Else NewMoveTarget c if the path's target changed, else FollowPath c. |
| NewMoveTarget | Clear the path's "target changed" flag. U(1). Else P-, Repath c. |
| AnotherPath | P+: FollowPath d, or FailedPath d. |
| Repath | P-, P+: FollowPath c, or FailedPath c. |
| RepathMovers | P-, P+ counting movers. On failure, or if immovable: restore the move target, TurnAndStart d. Else FaceTarget c. |
| FollowPath | U(1). P+ as a refresh, every visit; on failure AnotherPath c. A blocking unit not cleared by a half or quarter step: FixCollision c. Terrain: FixTerrain c. Else apply the step. At the target: AtMoveTarget d. Path delay 0: set it to 30, ScoutPath d. Else decrement the delay, d. |
| ScoutPath | U(1). ScoutFree c or FollowPath c. |
| ScoutFree | FollowPath c. |
| FixCollision | U(1). Counter + 1. Blocker gone, hidden or not colliding: FollowPath d. Otherwise one of: stop as immovable (AtMoveTarget), Repath, RepathMovers, TurnAndStart with speed 0, WaitFree, SlidePrep. The three repath responses are held back, with WalkingToIdle if stuck, while the path is under 7 frames old. All d. |
| WaitFree | Counter + 1. U(1). Still blocked by a unit: speed 0, turn if not facing; once the counter reaches 25, **draw (source 51)**: below 0x3FFF ForceMoveFree, else RepathMovers with speed 0; d. Not blocked: Repath if terrain blocks, else apply and FollowPath; d. |
| SlidePrep | U(1). Halve a slide speed of 0x200 or more, cap one above 0x100 at 0x100 (movement type 0 only). Current and next speed = that speed, new direction = movement direction, velocity recomputed unconditionally (`flingy_update_speed_components`). SlideFree c (inline in the switch; no turning, no re-face). |
| SlideFree | Counter + 1. U(1). Turn pending, target direction = the slide direction, movement direction update, **turn, and re-face the sprite at once** (before the speed step). Speed step. Then chunks of at most 0x100 toward the slide direction, each applied (a second re-face per chunk) unless blocked; after each, a probe at the original direction and speed for the next blocker, stopping when it is not the dodge unit. A chunk blocked: ForceMoveFree. Then current and next speed = the original speed, new and movement direction = the original direction, velocity recomputed unconditionally (an iscript mover's speed was written without it). Finished with no blocker: FollowPath if the path is under 150 frames old, else TurnAndStart. Else stay. d. Unit tests use the colliding finder (6). |
| GetFree | Unreachable. Counter + 1. U(1). Not blocked by a unit: as WaitFree. Blocked: stall, turn if not facing, d. Facing: P-, then the slide direction around the blocker (pathfinding 1.9): none, RepathMovers d; one, the engine cannot know the outcome (it marks the run inexact) and goes to SlidePrep. |
| ForceMoveFree | Counter + 1. AtMoveTarget d if at the target or coasting. Else speed 0, P-, TurnAndStart c. |
| FixTerrain | Counter + 1. U(1). Free: apply, set turn pending, FollowPath d. Blocked and facing: pick a slide direction, TerrainSlide d. Else turn, d. |
| TerrainSlide | Counter + 1. U(1). Slide step blocked by a unit, then terrain: ForceMoveFree d. Else apply and retest toward the waypoint; if terrain no longer blocks, set turn pending and FollowPath. d. |

### 4.4 Draws in movement

- StartPath: one draw over 0..=2, source 51, for iscript movers a player just ordered.
- WaitFree: one draw, source 51, when the wait reaches 25.
- CheckIllegal's search for a legal position: source 50, with ranges seen of -2..=2, 0..=31,
  -3..=3 and 2..=4.
- Flyers: source 37, when the unit changes repulse chunk and has no repulse marker yet.

## 5. Integration

One step computes a proposed result without touching the unit
(`flingy_calculate_movement_step`) and a separate commit applies it
(`flingy_commit_movement_step`). States that test a step for collisions compute
first and commit only if the way is clear. Two variants force the direction, or the direction
and speed.

The parts run in this order: direction, speed, start/end, position.

### 5.1 Direction

- The target direction is the direction from the position to the next waypoint. At the
  waypoint, it is the direction to the facing target. At both, it is the current facing. It is
  written on every step (`flingy_update_target_dir`), so a resting flyer's target
  direction becomes its facing (witnessed on the Overlord and the Kakarus after step 1).
- If it differs from the movement direction: the difference is taken as a signed byte and
  clamped to plus or minus the turn rate. The rate is the unit's turn rate for iscript movers
  and **half of it, shifted right, for the other two control kinds**.
- Velocity is recomputed only if the movement direction changed.

### 5.2 Velocity

`velocity = (direction_vector[d] * speed) >> 8` per axis, a signed 32-bit multiply and an
arithmetic shift. The table has 256 entries of two signed 32-bit values where 256 is 1.0.
Direction 0 is (0, -256) and direction 64 is (256, 0).

### 5.3 Speed

`step_flingy_speed`. "Control" is the flingy's movement control from the rules.

- **Control 0 (flingy-controlled), at the target:** if the next speed is under 0xC0 (signed) and
  neither flag 0x10 nor flag 0x20 is set (flag 0x40 is not tested here), stop
  coasting and set speed 0. Otherwise fall through to the general case below.
- **Control 1, at the target:** stop coasting, zero speed and velocity.
- **Control 2 (iscript mover):** at the target, as control 1. Otherwise, if no turn is pending
  or the heading error is under 32, the speed is the next speed. Otherwise, if moving, clear
  moving and coasting and set speed 0. This is the turn-in-place before walking.
- **Controls 0 and 1, not at the target:**
  1. Current speed becomes the next speed.
  2. `d` is the approximate distance in pixels to the waypoint.
  3. If still turning and `d < 32`: with `e = ((turn_rate - 1 + 2 * |turn left|) / turn_rate)
     * next_speed`, shifted right 8 unsigned, decelerate if `(e * 3) >> 1 > d`. The division is
     signed and uses the full turn rate.
  4. Else, for control 0, brake if the halt distance is at least the exact distance to the
     waypoint, unless the path-end hints or the "queued order follows" flag say not to.
  5. Otherwise accelerate.

Accelerating and decelerating add or subtract the acceleration, clamped to 0 and the top speed.

**Halt distance** (`flingy_stopping_distance`): 0 if the next speed is 0 or the
control is not 0. The rules' halt distance if the next speed and acceleration both equal the
rules' values. Otherwise `next_speed^2 / (2 * acceleration)`, signed 32-bit.

### 5.4 Start and end

- Moving and at the target: clear moving, and request the end-of-walk animation unless the "no
  walk animation" flag is set.
- Not moving and not at the target: set moving (not for an iscript mover with that flag), and
  request the start-of-walk animation unless the flag is set.

### 5.5 Position

- Not moving, or speed 0: no change.
- Else with `D` the approximate distance from the exact position to the waypoint: if
  `speed < D`, add the velocity to the exact position and take the pixel position by arithmetic
  shift. Otherwise snap to the waypoint, and the speed used is `D`.
- An iscript mover then has its speed and velocity zeroed, so it advances only on frames where
  its script's `Move` set a speed.

### 5.6 Commit

The movement direction, flags, position and exact position are applied, the next speed becomes
the current speed, and the sprite is moved. Then the facing turns:

- Skipped if moving with no turn pending.
- The difference to the target is a signed byte (-128 stays -128) compared against the turn rate
  as a signed byte. The facing steps by the rate or by the remaining difference.
- Flingy ids 0x8D to 0xAB and 0xC9 to 0xCE add 1 to their stored turn rate (a `u8`, wrapping) on
  every turn that runs, so the increase is cumulative and permanent (`step_flingy_turning`).
  OpenBW's never wraps.
- Turn pending is cleared once both the movement direction and the facing reach the target.

Then the images are re-faced and the walk animation requested in 5.4 is started.

### 5.7 Arrival

At a waypoint: the snap in 5.5. At the move target: the pixel position equals it exactly. The
test orders use returns "reached", or "reached but immovable" for a unit that gave up.

### 5.8 Shared arithmetic

**Direction of a vector** (`xy_direction`):

- `dx == 0`: 0 if `dy <= 0`, else 128.
- Else `t = (dy << 8) / dx`, 32-bit truncating. `a` is the smallest index 0 to 63 whose table
  entry is at least `|t|`, negated if `t < 0`. The result is `a + 64` if `dx > 0`, else
  `(a + 192) & 255`.
- The table: 7, 13, 19, 26, 32, 38, 45, 51, 58, 65, 71, 78, 85, 92, 99, 107, 114, 122, 129, 137,
  146, 154, 163, 172, 181, 190, 200, 211, 221, 233, 244, 256, 269, 283, 297, 312, 329, 346, 364,
  384, 405, 428, 452, 479, 509, 542, 578, 619, 664, 716, 775, 844, 926, 1023, 1141, 1287, 1476,
  1726, 2076, 2600, 3471, 5211, 10429, and a final entry that is always large enough.

**Approximate distance** (`approximate_distance`): with `M` the larger and `m` the
smaller of `|dx|` and `|dy|`: if `M >> 2 >= m` the result is `M`. Otherwise, with
`w = m + (m >> 1)`, it is `M + (w >> 2) + (w >> 7) - (M >> 6) - (M >> 4)`.

Both are pure functions and are candidates for exhaustive testing against the game.

## 6. Collision, at the level of entry points

**Blocking unit.** A unit that is not a ground unit is never blocked by another unit. For a
ground unit, candidates come from the unit finder's sorted edge arrays by a sweep
(`query_units_for_movement_delta`): first along x in the direction of travel, from
the leading edge out to the edge plus the step, keeping units whose vertical extent overlaps the
mover's shifted by the step; then the same along y. **The first candidate in sweep order** that
is a ground pather, collides, is not the mover and has a blocking relationship with it is the
blocker. `unit-finder.md` 4.3 has the sweep exactly: where it starts within a run of equal
coordinates, that the y sweep tests x overlap against the box shifted by the step, and that the
list keeps duplicates.

There are two copies of this search. `find_blocking_unit_for_movement` (FollowPath's
full, half and quarter steps, `unit_try_apply_movement_step`) returns none at once for a mover
without the ground flag (0x100000). `find_colliding_unit_for_movement` (WaitFree,
GetFree, FixTerrain, TerrainSlide, SlideFree's chunk and probe) has no such early-out; the rest is
byte for byte the same. The difference is observable: a merging Templar or Dark Templar drops the
ground flag once it is within reach of its partner (`spells-protoss.md` 1.10) and can still be in
one of those states. In WaitFree it then stays blocked by a unit FollowPath would have walked
through (soak #5063, frame 27749). A hidden mover finds nothing in either, because the sweep
zeroes its delta.

**Blocking relationship** (`unit_blocks_movement_of_unit`, candidate against
mover): never if the candidate is not a ground pather, has flag 0x200000 (no unit collision), is
the mover, or has flag 0x400000 and is the mover's enemy; a Larva mover is blocked only by landed
buildings, and a Larva candidate blocks no other unit. Then, a mover **without** the gathering
flag 0x800000 is blocked. A mover **with** it is blocked only by a landed building, or by a
candidate that also has the gathering flag, is in order 0x52 and the mover's order is not 0x54
(`gathering.md` 1.2).

**Terrain.** Ground units test the step against the terrain contours. Other units are tested
only against the map bounds.

**Where it is detected.**

- AtRest and LumpWannabe: a blocked step commits only direction and animation, zeroes the speed
  and makes the current position the move target.
- FollowPath: a unit blocker leads to FixCollision, terrain to FixTerrain.
- WaitFree, FixTerrain, SlideFree and TerrainSlide retest on every visit.

**Flyers** never collide. They are pushed by a repulse field of 48-pixel chunks. A flyer pushed
within 24 pixels of its target has its target moved to where it ended up.

**The Flyer state** (`step_unit_movement_flyer`), in order:

1. If not at its move target: clamp the target, x to `left..=W - right - 1` and y to
   `top..=H - bottom - 1` (not the −33 of ground move targets). If that changes it, set it through
   `set_flingy_move_target` (7.3: no path mark, no timer, no immovable clear) and set immovable.
2. Compute the step (5).
3. **Repulse** (`apply_unit_repulsion`): nothing for a unit that cannot move, a
   building, an Interceptor (0x49) or a unit with status 0x3000. With `s` the count of its
   chunk: if `s <= 1`, clear the low three bits of `repulse_misc` and stop. Else, if those bits
   are 0, set them to 7 and adjust the repulse direction (below); otherwise decrement them. The
   push is `direction_vector[dir] / 2` per axis (truncating), times `(s >> 2) + 1` and halved when
   the unit is at its move target. Then per axis, with `a` from `repulse_bias_vectors`
   at index `repulse_misc >> 4`: (−5,−5) (−5,5) (5,−5) (5,5) (5,−5) (5,5) (−5,−5)
   (−5,5) (−5,5) (5,−5) (−5,−5) (5,5) (−5,5) (5,−5) (5,5) (−5,−5): `r > 4a` → `r - a`; else
   `r > 0` → `r + a`; else `r < -4a` → `r + a`; else `r < 0` → `r - a`. The push is added to the
   exact position and the pixel position is `>> 8`.
4. **Direction adjust** (`adjust_unit_repulse_direction_for_edges`): off the target,
   with `t` the direction to it, `dir = fold((dir - t) & 255) + t`, where `fold(k)` is
   `k % 32 + 32` for `k < 128` and `k % 32 - 64` otherwise (a table filled at run time). Then `x <
   left + 32`: negate `dir` if it is negative as a signed byte; else `x > W - right - 33`: negate it
   if not negative. `y < top + 32`: `dir = -dir - 128` if `dir + 64` is not negative; else `y > H -
   bottom - 33`: the same if `dir + 64` is negative. Each edge rule that applies clears the high
   nibble of `repulse_misc`.
5. Clamp the pixel position only (not the exact one): x below `left` to `left`, then
   `x + right >= W` to `W - right - 1`; the same in y.
6. Apply the step (`unit_apply_movement_step`).
7. For a unit that can move, is not a building and is not an Interceptor: if its chunk changed,
   leave the old chunk and join the new one (`register_unit_in_repulse_state`, which
   draws (source 37) only when the high nibble of `repulse_misc` is 0, so only after an edge rule
   cleared it). If the repulse was applied and both axes are within 24 of the move target, the
   move target and the next waypoint become the new position; nothing else is written.

Read from the binary and equal to OpenBW's `movement_UM_Flyer`, `apply_repulse_field` and
`update_repulse_direction`. Witnessed only without a push: no chunk in the captures held two
flyers.

## 7. Interfaces

### 7.1 Orders and commands to movement

**Set a move target to a point** (`unit_update_move_target_position`), in order:

1. Nothing if the target is unchanged.
2. A hook for computer players' ground units (`ai_prepare_moving_to`, `computer-ai-towns.md`
   3.8): if the destination is unreachable it queues a transport request and returns **without
   setting the target**.
3. Mark the path "target changed".
4. Clamp the point so the unit's extents stay on the map: x to `left..=W - right - 1`, y to
   `top..=H - bottom - 33`.
5. Set the target and waypoint, clear the target unit, set turn pending, clear coasting.
6. Set the move-target update timer to 15 and clear immovable.
7. Set the "queued order follows" flag (flingy 0x20) if the queue's head order has orders.dat
   column 7 equal to 0, else clear it (confirmed in the binary).

**Set a move target to a unit** (`unit_update_move_target_unit`): no clamping.

1. **Keep.** If the target unit is unchanged and the stored point is the target's position or
   passes `unit_point_is_on_adjusted_target_border`, only the ignore-tile-collision
   flag is cleared (witnessed: a Zergling's RepathMovers leaving it set and its Attack Unit order
   clearing it, Fighting Spirit 2v2 frame 9830, `fs2v2-f9795`); the timer is not touched. That border test is lopsided as the binary computes
   it. With the target's collision box (`L, T, R, B`, inclusive) and the mover's extents `m`:
   - `XL = L - m.right - 1`, `YT = T - m.bottom - 1`;
   - `XR = R + m.left + 1 + m.top + 1`: the mover's **top** extent is added to the right bound;
   - `YB = B`: the bottom is **not expanded**.

   Kept if `x` is `XL` or `XR` and `YT <= y <= YB`, or `y` is `YT` or `YB` and `XL <= x <= XR`
   (signed 16-bit, inclusive). So a point on the true lower or right border of the target is not
   kept and is replaced by the target's center. Witnessed: `polestar-f1000` frame 1009 to 1010,
   SCV 3136, heading for (3956, 203), is clicked again on field 3259 at (4000, 176): the game
   re-targets (4000, 176), with the timer at 15 and flingy flag 1.
2. Otherwise the computer-player hook (`ai_prepare_moving_to`, which can refuse), the path's
   "target changed" mark, `flingy_set_move_target_unit` (its only caller: point and
   waypoint to the target's position, the unit, flags `(f & ~4) | 1`; nothing if point and unit
   are both unchanged), the timer to 15, the ignore-tile-collision flag cleared, and the
   queued-order flag as above. No clamping and no facing change. So a new target unit standing
   exactly at the stored point still sets flag 0x1. Witnessed: `mix-long` frame 14200, a Reaver
   standing on its own move target when the Shuttle that picks it up reaches it keeps flags 0x1
   with the point unchanged.

**The timer-gated form** (`unit_update_move_target_unit_if_ready`): with the update
timer not 0, nothing (returns 1). Otherwise, if the target's sprite is visible to the unit's player
or the unit is within 0x1C0 of it (`unit_is_within_distance_of_unit`), the update above. Otherwise,
if the unit stands at its move target (reached state 1), the next queued or idle order (returns 0).
Its callers are Follow and the attack, spell, repair, medic, transport and scarab orders; no
gathering order and no movement code calls it.

The Move order uses `set_unit_move_target_position` and `set_unit_move_target_unit`, which set the
facing target to the point or to the target's position; the latter sets it even when the destination
is kept.

**Stop** (`stop_moving`): nothing if already coasting. Otherwise the target becomes
the position and the path-end hints are cleared; a moving control-0 unit instead targets the
point its halt distance ahead along its movement direction and starts coasting. Then clamp, and
set the timer to 15. The Stop and Hold Position orders use
`stop_moving_and_reset_target_waypoint`: mark pathing stopped, stop as above,
clamp, store the result as move target and waypoint if it changed, and set the facing target to
the move target.

**Reset** (`reset_unit_movement`): frees the path and returns to Init. Called on
hide and show, burrow, lift-off and landing, archon merge and similar.

What the next step does: a moving unit sees the path's "target changed" flag through U and goes
to NewMoveTarget, then Repath. A resting unit sees that it is not at its target and goes to
StartPath.

### 7.2 Movement to orders

- About 40 order bodies read arrival through the test in 5.7.
- Orders can also read: moving, immovable, collision, and "moving to a legal position".
- The collision counter and the movement state are read only inside movement *(inferred from a
  field scan)*.
- Movement requests Walking when a walk starts and WalkingToIdle when it ends or stalls (forced
  past the sprite's no-break flag on a stall), and mirrors both onto turrets.

### 7.3 Pathfinding

`make_path`:

- If the current waypoint can be kept, it succeeds with no work. FollowPath calls it on every
  visit, so this is the common case.
- Ground units advance the waypoint or recompute the route, which can free and reallocate the
  path.
- Other units set the move target and take a single-step path.

A path is 128 bytes: source, next waypoint and destination; the frame it started; the unit being
dodged, a saved speed, flags, a delay and a slide direction; counts and cursors; then waypoints
and region ids. `docs/spec/pathfinding.md` 1.2 has the layout.

The pool holds 1024 paths, with a last-in first-out free list. When it is empty a ground unit
fails to path. **A non-ground unit succeeds with no path.** Freeing a path overwrites only its
first eight bytes, and allocation does not reset the dodged unit or the saved speed, so values
left by a slot's previous owner are observable (pathfinding.md 1.2). The pool starts with record 1
at its head, and record 0 is never handed out. The unit's path pointer is at Unit +0x188 in the
64-bit build and +0x100 in the 32-bit one, and the clearance rect at +0x194 and +0x108
(witnessed).

**A route that ends short of its target replaces the move target** (pathfinding.md 1.3 step 5,
1.7.3). This goes through `set_flingy_move_target`, not 7.1's setter, so there is no
clamp, no "target changed" flag, no update timer and no immovable reset. It does nothing if the
point equals the move target. Otherwise it writes the move target **and the next waypoint** to the
point, sets flingy flags to `(flags & ~4) | 1` (turn pending, coasting cleared), and clears the
move-target unit, which its caller restores. Immovable is then set from the search's "stuck"
flag. A worker sent to a mineral therefore ends with its move target on the mineral's border, the
goal point the search reached: the dumps show this for every mining probe.

## 8. Differences from OpenBW

- **ScoutPath** runs a 30-frame prediction for the unit and nearby movers using the iscript
  test mode, where OpenBW does nothing. Its result only chooses between two states that both go
  to FollowPath, so there is no net effect, with one exception: test mode still draws on a
  random conditional jump. No Walking animation in the current data reaches one.
- The **computer-player hook** in setting a move target.
- The **keep-destination rule** when the target unit is unchanged.
- **Non-ground pathing succeeds** when the path pool is exhausted; OpenBW fails.
- ScoutFree is handled; OpenBW treats it as an error. GetFree is unreachable.
- **SlideFree re-faces the sprite after its turn**; OpenBW does not. Only drawing
  state shows it, through overlay offsets such as a worker's cargo (witnessed, 4.3).

Everything else that was compared matches, including the turn-in-place for iscript movers, the
half-rate movement turn for the other kinds, and the slide loops.

## 9. Database names that mislead

- `path_frame` on a unit is the collision counter, not a frame.
- `unit_set_ignore_tile_collision_flag` sets immovable.
- `Path.collision_recheck_timer` is the path delay.
- `set_flingy_next_move_waypoint` sets the facing target and the next waypoint, and
  sets turn pending if the next waypoint changed.
- `set_flingy_move_target` also sets the next waypoint and flingy flags
  `(flags & ~4) | 1`, and clears the move-target unit (7.3).

One neobrood note is contradicted: the collision counter is not decremented at a single site.
AtRest also decays it, and FixCollision and SlideFree increment it on every visit.

## 10. Design

The engine runs every unit's state machine every frame (`crates/broodling-core/src/movement`),
apart from the shortcut for inert states below.

- **Most units are in a state that does nothing.** Lump, Dormant and Hidden have no effect, and
  Dormant's three wake conditions are all written by other code. A unit in one of them can be
  skipped until something sets its move target, its collision flag or its facing target, or
  resets its movement. The exception is a vision refresh frame, when every stepped unit reveals
  its area. Built for Lump, FakeFlyer and Hidden: `step_active_unit_frame` settles a unit in one
  of them with no turret by writing the reveal flag (the refresh flag; false for Hidden) and
  revealing on a refresh frame, without entering the state machine. Dormant is settled the same
  way once its three wake conditions are tested and none holds. Nothing is cached, so there is
  nothing to invalidate.
- **Settled turrets and parked flyers skip the arithmetic.** A unit at its move target, next
  waypoint and facing target, not moving, coasting or turning, with its movement, velocity and
  target directions at its facing (`Flingy::is_settled`), computes the facing as its target
  direction, so the Turret, Bunker and BldgTurret handlers' target update, start and end flags
  and turn write back what they read; only the re-face is left. A Flyer settled with no speed in
  a control kind whose speed step keeps it at zero (`Flingy::is_parked`), its sprite at its
  position and inside the clamp, takes a step that stays put and a commit that changes nothing;
  unless its repulse chunk holds another unit, only the repulse marker's reset, the re-face and
  the chunk test are left. The flingy ids whose turn rate grows on every turn are excluded, and
  so is a turn rate of 128 or more: the turn reads it as a signed byte, and a negative rate turns
  the facing by the rate even at a zero difference.
  Debug builds replay the skipped arithmetic on a copy and assert it changed nothing.
- **The keep test comes first.** `Game::make_path` answers `can_keep_waypoint`, which writes
  nothing, before it gathers the halt distance, the target's motion and the search view.
  `FollowPath` inlines the common keep test, hoists the unit's clearance rect alongside its path
  slot, defers saved-speed capture to the cold blocked-step handler, and `step_active_unit_frame`
  dispatches `FollowPath` directly while `step_unit_movement` uses frequency-ordered comparisons
  instead of a sparse jump table.
- **Stationary `FollowPath` commit, sweep and terrain skips, and `View` mover fields.** A
  `FollowPath` step skips the unit-finder sweep (`Game::blocking_unit`) when the mover is not a
  ground unit, or when the step ends where the unit stands: the sweep covers only the span each
  axis's delta crosses, so it finds nothing then. A ground unit's step on a map with terrain
  skips the terrain step test only when the step's end lies inside the unit's cached clearance
  rectangle (`Unit::clearance`), which is the first thing `path::step::step_blocked` tests;
  otherwise the test runs, and refreshes the rectangle when the end leaves it. Movement init and
  a legal-position move zero the rectangle, so the next test rebuilds it. A step that ends where
  both the unit's sprite and its flingy stand is committed without `apply_step`: it writes
  `movement_direction`, `flags`, `next_speed`, `exact_position` and the turn, re-faces the sprite
  and starts the walk animation the step asks for, and leaves the finder and the sprite position
  alone, since neither moves. `movement::pathing::View` holds the mover's slot, its alliance row
  and whether it is a Larva, is gathering and is not returning gas, read once when the view is
  built, for the blocking test each candidate takes. Debug builds assert that every skipped
  sweep or terrain test would have found nothing, restate the flingy part of `apply_step` on a
  copy and assert the stationary commit wrote the same flingy, and assert the sprite already
  stands at the step's end, so `apply_step`'s sprite move would not change it.
- **Position stepping skips `approximate_distance` and stopping-distance division.** Since
  `approximate_distance(dx, dy) >= max(|dx|, |dy|)` below `2^29`, `step_position_with_exact`
  skips the distance calculation when no precomputed distance was passed and either axis delta
  already exceeds the current speed. `stopping_reaches` tests whether the control-0 stopping
  distance (`stopping_distance`: the rules' halt distance at the rules' speed and acceleration,
  else `v^2 / (2a)`) reaches the exact distance to the waypoint by comparing `v^2` with
  `distance * 2a` in `u64` instead of dividing, whenever both operands are small enough that the
  products cannot overflow. Debug builds assert the inequality, verify
  precomputed `exact_dist` values, and cross-check `step_speed_with_exact` against a direct
  reference implementation.
- **ScoutPath can be skipped entirely**, provided the rules generator checks that no Walking
  animation can reach a random conditional jump. That turns the one exception in section 8 into
  a build-time assertion. The engine skips it; the generator check is not built.
- **Step, test, commit** is the shape to keep: the collision states depend on computing a step
  without applying it.
- **The unit finder's sweep order is part of the contract** (section 6), so the spatial index
  has to return candidates in that order.
- **OpenBW is a usable structural reference here.** Implementation can follow its state
  handlers, applying section 8.

## 11. Specified in `pathfinding.md`

The search for a legal position and its draws (1.10), the two slide-direction functions (1.9),
the terrain step test (1.8), path trimming and the rule for keeping the current waypoint (1.2,
1.3), and FixCollision's ranking (1.11).
