# Gathering

Workers mining minerals and harvesting gas: the order bodies of the gathering family, the
per-resource "being gathered" state and waiting queue, the search for another mineral patch, the
search for a depot, extraction and deposit, the gas building's hide-and-exit, and the harvester's
collision-free state. It extends `orders.md`: the queue, activation, the gate (every 9 frames for
a unit left alone) and the every-frame versus gated split are that spec's, and are not repeated.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*. Function names are
the Binary Ninja database's, corrected where they mislead (section 7). Order ids, unit ids, image
ids and flags are hex as the game uses them; order names follow
`crates/broodling-rules/src/generated/orders.rs`, with OpenBW's name in parentheses.

**Witnessed** by `crates/broodling-oracle/tests/opening.rs` (Pole Star, runA and runB, the full
state after the object step and after the trigger step of frames 96 to 104, with equal draw
counts). The replay's first 104 frames send four SCVs (from frame 21) and four Probes (from frame
64) to mineral fields by right click, and exercise:

- the entry step (1.2): the gathering flag 0x800000 and the 0x97 behind the gathering orders;
- 0x55 state 0 (move to the patch, record it), state 1 at the gates until within 10 pixels, and
  state 3 on arrival (facing target, prepend 0x56) for three SCVs; the Probes are still in states
  1 and 3 at frame 104;
- 0x56 state 0: three SCVs claim a free patch (2.1, queue `[0x57, 0x58, 0x97]`, order wait 0);
  one SCV finds its patch taken and joins its waiting list (state 2, 0x59 prepended) from frame 77
  to 93;
- a command reaching a waiting worker: the activation takes the head 0x59 (unlink, begin next
  clearing), then 0x97, which re-queues itself behind the commanded 0x55 and activates it;
- 0x57 state 0 waiting a gate to face the patch, the order target point 20 pixels ahead, state 4
  (AlmostBuilt, order timer 75) and state 5 counting down (75, 57, 53 at frame 96), with the
  mining sparks (`weapons.md`);
- the gathering workers walking through each other under the collision rule of 1.2.

**Witnessed further** by `tests/replay_run.rs` on the whole Pole Star replay (`polestar-long`,
exact through frame 14500, with dense captures `polestar-f250` and `polestar-f1000`): the end of
every mining cycle (GndAttkToIdle, extraction, release and the wake of a waiter, 0x58), the cargo
images (1.5, from frame 155), the return trip, the depot search, deposit and the credited
minerals, the next trip, the state-1 search for a free patch (2.3, with the border samples
corrected at frame 259), 0x55 with no usable target, the Return Cargo command (frames 1139 on),
0x96 after construction, and the death of a mined-out field with its waiters (2.1, frame 3157).

Gas is witnessed by the dense capture `polestar-f4395` (every frame 4395 to 4562): SCVs entering
the Refinery (0x53 state 0, hidden), the stay inside, the exit position of 1.6 with the facing
toward the depot, the gas cargo and 0x54, through several trips.

Not reached: a waiting worker's patch dying under it, a blocked gas exit.

## 1. Contract

### 1.1 The orders

| Id | Name (OpenBW) | Class (`orders.md` 1.9) | Body | Interruptible | Highlight |
|---|---|---|---|---|---|
| 0x4F | Harvest (Harvest1) | gated | `order_harvest_or_harvest_gas_move` | 1 | 231 |
| 0x51 | Harvest Gas (MoveToGas) | gated | same body | 1 | 231 |
| 0x52 | Harvest Gas (WaitForGas) | gated | `order_harvest_gas_start` | 1 | 231 |
| 0x53 | Harvest Gas (HarvestGas) | gated; **hidden units: every frame** | `order_harvest_gas` | **0** | 231 |
| 0x54 | Return Gas | gated | `order_return_resources` | 1 | 233 |
| 0x55 | Harvest Minerals (MoveToMinerals) | gated | `order_harvest_minerals_move` | 1 | 231 |
| 0x56 | Harvest Minerals (WaitForMinerals) | gated | `order_harvest_minerals_start` | 1 | 231 |
| 0x57 | Harvest Minerals (MiningMinerals) | gated | `order_harvest_minerals` | 1 | 231 |
| 0x58 | Harvest (GatheringInterrupted) | every frame | `order_harvest_minerals_interrupted` | 0 | 231 |
| 0x59 | Harvest (GatherWaitInterrupted) | every frame | `order_harvest_minerals_unknown` | 0 | 231 |
| 0x5A | Return Minerals | gated | `order_return_resources` | 1 | 233 |
| 0x97 | Reset Collision (harvester) | every frame | `order_reset_collision_harvester` | 0 | none (0xFFFF) |

Interruptible and highlight are the orders.dat columns. Every gathering order except 0x97
counts toward the highlight count (`orders.md` 1.1) while queued. 0x50 is never issued by this
family. 0x5B, also named "Harvest", is the shield-battery recharge's overlay remover
(`order_recharge_shields_unit` prepends it after adding the recharge overlay 0x170 + size; its
body frees the first image 0x170..0x172 and moves on). Being non-interruptible, it runs before
any order given during the recharge. It is not gathering and no worker path uses it
(`spells-protoss.md` 1.11).

"Begin next" below is `unit_begin_next_queued_or_idle_order` (`orders.md` 1.4), "begin next
clearing" the `_clearing_flag_1000` variant. "Prepend X → u" puts X targeting unit `u` at the
queue head (`prepend_order_targeting_unit`; with a target unit, activation takes that
unit's position at activation time); "prepend X" without a target uses
`prepend_order_without_target`. "Issue immediate X" is
`issue_immediate_order_without_target` (`orders.md` 1.3: tail trim with `clear` true, append,
then `do_next_queued_order`, which activates the **queue head**, not necessarily X). "Stop" is
`stop_moving_and_reset_target_waypoint` (`orders.md` 1.6.2). "Move to `u`" is
`set_unit_move_target_unit` (`movement.md` 7.1 to a unit, facing target = `u`'s
position); it fails only through the computer-player hook, and every caller below then leaves
the order state unchanged. "Reached" is `unit_move_target_reached_state`: 0 if the
position differs from the move target, else 1, or 2 when unit flag 0x80000 (immovable) is set.

### 1.2 The harvester collision flags

Two unit flags (unit +0x140):

- **0x00800000, gathering** (`unit_has_gathering_flag`, `unit_set_gathering_flag`).
- **0x00200000, no unit collision** (the database's "is normal"; `unit_set_is_normal_flag`).
  Gathering never sets it; 0x97 clears it.

**Every gathering body except 0x52, 0x53's failure path, 0x56, 0x58 and 0x59 starts with the
entry step:** if the gathering flag is clear, set it, and put 0x97 at the queue head
(`insert_order_before_without_target` before the head, or `append_order_without_target` into an
empty queue). These two primitives have no pool-low test and, for a human owner, no highlight
limit (`orders.md` 1.2), so the gathering flag and its pending reset are added together except
when the order pool is completely empty (section 5). The bodies with the entry step are 0x4F/0x51
(after the powerup test), 0x53 (on its continue path), 0x55 (after the powerup test), 0x57
(only with a mineral target) and 0x54/0x5A (after the cargo test).

**What the flag does** (`unit_blocks_movement_of_unit`, movement's blocking test,
`candidate` blocking `mover`): after the general tests (candidate is a ground pather without flag
0x200000, not the mover, not an enemy with flag 0x400000, the larva rules), a mover **without**
the gathering flag is blocked as usual. A mover **with** it is blocked only by a landed building,
or by a candidate that also has the gathering flag, is in order 0x52, and the mover's order is
not 0x54. So gathering workers pass through every unit except buildings and workers waiting for
gas.

**0x97**, every frame (`orders.md` 1.6.7, restated with the flag values): if the queue head is
one of 0x4F, 0x51, 0x52, 0x53, 0x55..0x59 (`unit_first_queued_order_in_mask_0x7dd`:
`head - 0x4F <= 10` and bit set in 0x7DD), `issue_order_without_target(0x97, clear
false)` (it goes through `prepare_issue_order`; the current order 0x97 bypasses the queue limits
under current rules) and begin next clearing. Otherwise clear 0x200000 and 0x800000,
`for_each_unit_in_area` over its collision box with
`mark_overlapping_unit_for_collision_recheck`, issue the return-to-idle order queued (`clear`
false) if the queue is empty, `reset_unit_movement`, begin next clearing.

**When the reset runs.** The gathering orders keep 0x97 behind them. It is activated when the
gathering chain hands over to anything not in the mask: a return order (0x54, 0x5A), a command,
or an empty queue. In particular **every mineral trip runs 0x97 once between mining and
returning** (section 2.2, M5-M6), and every gas trip once after leaving the building. The reset
runs in the frame after the activation, inside the order step, and the return order it activates
sets the gathering flag again in the same order step, so movement (which runs before order
bodies) never sees the flag clear during a normal trip. What the reset leaves behind each time is
the collision-recheck marks on overlapping units and the movement reset. Collision comes back
for real only when the worker leaves the family.

### 1.3 Bodies, state by state

Notation: W is the worker, T its order target unit at the start of the body.

#### 0x4F and 0x51: move to harvest (`order_harvest_or_harvest_gas_move`)

1. W carries a powerup (cargo flags nonzero with neither bit 0x1 nor 0x2): stop, begin next.
2. Entry step (1.2).
3. **State 0.** T none: stop, begin next. T a mineral field (0xB0..0xB2): prepend 0x55 with W's
   order target (point and unit), begin next. Otherwise move to T; on success state 3,
   `harvest target position` = order target point, `current harvest target` = T.
4. **State 3**, when reached is not 0:
   - T none, or not a completed Refinery 0x6E, Assimilator 0x9D or Extractor 0x95 of W's owner
     (`unit_is_completed_gas_building_for_worker`): stop, begin next.
   - Reached 2: state 0 (retry next gate).
   - W carries gas: issue immediate 0x54.
   - Otherwise prepend 0x52 → T, begin next.

A Vespene Geyser target (the right-click resolver gives 0x51 for one, `commands.md` 4.2) is moved
to and then stopped at, since it is not a completed gas building.

#### 0x52: wait for gas (`order_harvest_gas_start`)

T none, or not a completed gas building of W's owner, or W carries a powerup: stop, begin next.
Otherwise, in state 0 only: `begin_resource_gathering_or_wait(W, T)` (2.1). Other states do
nothing.

#### 0x53: in the gas building (`order_harvest_gas`)

Runs gated while W is active and **every frame, before the gate, while W is hidden**
(`orders.md` 1.7).

1. Continue if W is hidden, or (T exists, is a completed gas building of W's owner, and W carries
   no powerup). Otherwise: stop, begin next clearing, and if W's `is harvesting` is set,
   `release_resource_gathering_and_wake_waiter(W, harvest target)` (2.1). Return.
2. Entry step (1.2).
3. **State 0:** `detach_unit_references_and_reset_movement(W, 1)`: W is hidden. That
   is `remove_references(W, 0)` (other units' references to W cleared, `orders.md` 1.6.1), bullet
   targets cleared, `end_collision_tracking` (W leaves the unit finder), unlink from the active
   list, insert into the hidden list at the second position (`kernel.md` 3.4), hide the sprite
   (and the subunit's), `reset_unit_movement`. Then state 5, **order timer = 37**.
4. **State 5, order timer 0:**
   1. `find_gas_harvest_exit_position(W, T, &pos, &dir)` with `dir` preset to W's facing
      (section 1.6). Failure: **order timer = 18**, return.
   2. `flingy_set_direction(W, dir)`, `move_unit(W, pos)`, `show_unit(W)` (`placement.md` 1.10;
      W is a ground unit, so no repulse draw).
   3. T exists: `extract_resource_into_worker_cargo(T, W)` (1.5).
   4. `is harvesting` set: release (2.1) with `harvest target`.
   5. Remove the first queued 0x97 (`remove_first_queued_order_by_id`: first match
      from the head, highlight count adjusted).
   6. Queue empty: `issue_order_without_target(0x54 if W carries gas, else the rules'
      return-to-idle order, clear false)`. This goes through `prepare_issue_order` with current
      order 0x53, so it is refused at a low pool or 8 highlighted orders (section 5).
   7. Put 0x97 at the queue head; begin next clearing (activates that 0x97).

**Time inside.** State 0 runs in W's gated body in pass 9 of `kernel.md` 3.2, frame F. The hidden
walk of the same frame (pass 10) reaches W, since it was inserted before the walk started, so W's
timers run twice in frame F (36 left after it) and once per frame after. The timer reads 0 in the
hidden step of **frame F + 36**, and W exits there. It is back in the active list from then, and
its next body step (0x97, then 0x54) is at F + 37 (witnessed frame by frame in `polestar-f4395`).
A failed exit retries after 18 more frames.

#### 0x55: move to minerals (`order_harvest_minerals_move`)

The body continues in `order_harvest_state_machine`, a mis-split tail of this function.

1. W carries a powerup: stop, begin next.
2. Entry step (1.2).
3. **No usable target.** If T is none or not a mineral field: the search origin is `harvest
   target position` if it is not (0, 0), which is then zeroed (both coordinates), else W's
   position. `find_mineral_field_near_point(W, origin)` (2.3, radius 384). None: stop, begin next,
   return. Otherwise order target = that field and its position, state 0, and continue with
   state 0 in the same call.
4. **State 0.** Move to the order target unit. On success: state 1, `harvest target position` =
   order target point, `current harvest target` = order target unit.
5. **State 1.** Continue only if W is within 10 of T (`unit_is_within_distance_of_unit`:
   the gap between the two collision boxes, each taken with right and bottom + 1,
   per axis `max(0, ...)`, signed; then `approximate_distance(gap_x, gap_y) <= 10`, unsigned) or
   reached is not 0. Then:
   - If T's `has active gatherer` is nonzero:
     `find_mineral_field_without_active_gatherer_near_point(W, W's position, 0)` (2.3, radius
     256). If it found a field other than T: move to it; on success `current harvest target`,
     order target unit, order target point and `harvest target position` all become that field
     and its position; **the state stays 1**; return. (On a failed move, return unchanged.)
   - Otherwise (free, or nothing better found): state 3, and fall into state 3 in the same call.
6. **State 3**, when reached is not 0:
   - Reached 2 (gave up as immovable): `find_mineral_field_near_point(W, W's position)`. None:
     begin next (no stop). Found: move to it; on success retarget exactly as in step 5, state
     stays 3.
   - W carries minerals: issue immediate 0x5A.
   - Otherwise **facing target = order target point** (`flingy_set_facing_target`), prepend 0x56
     → T, begin next.

The checks of states 1 and 3 run only at gates: a worker that arrives between gates stands until
the next one.

#### 0x56: wait for minerals (`order_harvest_minerals_start`)

T none or not a mineral field: issue immediate 0x55. Otherwise, in state 0:
`begin_resource_gathering_or_wait(W, T)` (2.1). State 2 (waiting) does nothing.

#### 0x57: mining (`order_harvest_minerals`)

If T is a mineral field:

1. Entry step (1.2).
2. **State 0.** If the facing target differs from W's flingy position and W's facing direction
   is not exactly `xy_direction(position → facing target)` (`movement.md` 5.8), return (retry
   next gate; movement turns W meanwhile). Otherwise **order target point = W's position +
   `(direction_vector[facing] * 20) >> 8`** per axis (`flingy_direction_speed_components`,
   signed 32-bit, arithmetic shift, added as 16-bit), state 4, and fall through to state 4.
3. **State 4.** Start animation **0x0F (AlmostBuilt)** on W, **order timer = 75**, state 5.
4. **State 5, order timer 0:** start animation **0x08 (GndAttkToIdle)**;
   `extract_resource_into_worker_cargo(T, W)` (1.5); `release_resource_gathering_and_wake_waiter(W,
   T)` (2.1, with T, not `harvest target`); remove the first queued 0x58; issue immediate 0x5A if
   W now carries minerals, else 0x55.

If T is none or not a mineral field: release with `harvest target` if `is harvesting` is set;
remove the first queued 0x58; issue immediate 0x55.

Animations are started with `unit_set_iscript_animation(W, anim, 1)`, which steps the script
inline (`iscript.md`).

**Mining duration.** State 4 runs at a gate, frame G. The timer is decremented by
`step_unit_timers` before the order step of every later frame, so it reads 0 from G + 75. The
body runs at gates G + 9k, so completion is at **G + 81** for a worker left alone. Any write to
the order wait in between moves it: the kernel's restagger (`kernel.md` 3.7) rewrites the wait
at frame 10 and every 150 frames, and an activation zeroes it. State 4 itself is normally
reached at the gate after 0x57's activation (the next frame) if W already faces the patch.

#### 0x58: mining interrupted (`order_harvest_minerals_interrupted`), every frame

If `is harvesting`: release (2.1) with `harvest target`. Begin next clearing.

It sits in the queue behind 0x57 (2.1) and, because 0x57 is interruptible but 0x58 and 0x97 are
not, a command's tail trim stops at the 0x97 and the activation takes the head 0x58 first: the
patch is released before the commanded order starts.

#### 0x59: waiting interrupted (`order_harvest_minerals_unknown`), every frame

If `harvest target` is set: unlink W from that resource's waiting list (prev/next as in 2.1; with
no previous waiter the resource's `first awaiting worker` becomes W's next) and zero W's three
waiting fields. No membership test is made. Begin next clearing.

#### 0x54 and 0x5A: return cargo (`order_return_resources`)

1. W carries nothing, or a powerup: stop, begin next, return.
2. Entry step (1.2).
3. `D` = order target unit. If `D` is none or not an active town hall (2.4), `D` = none and
   state 0.
4. **State 0.** If `D` is none, `D` = `find_nearest_reachable_resource_depot_for_worker(W)` (2.4).
   None: a unit with computer AI gets issue immediate 0x9C; any other gets **order wait = 75**
   (so the next try is 76 frames later) and stays in state 0. Found: order target unit = `D`
   (the point is not updated), move to `D`, on success state 1.
5. **State 1**, when reached is not 0:
   - Reached 2: order target unit = none, state 0.
   - Otherwise: the next order is 0x9C for a unit with computer AI, else 0x51 if W carries gas,
     else 0x55. Prepend it → `current harvest target` (or with no target if that is none), begin
     next (it is activated now, with `current harvest target`'s current position). Then
     `deposit_worker_resource_cargo(W)` (1.5). Then, if `D` is a Hatchery 0x83, Lair or Hive
     (`unit_is_morphing_hatchery`, misnamed), update its larva side weights from W's
     position (`placement.md` 1.7).

There is no distance test: arrival is the movement contract of "move to a unit" (the point on
the depot's border that movement chose).

### 1.4 Starting and stopping

- **Commands** (`commands.md` 4.2, 4.3). Right-click by a worker on a mineral field issues 0x55,
  on a completed own gas building or a Vespene Geyser 0x51, on an own active town hall 0x5A or
  0x54 by cargo. The Gather button is the targeted order 0x4F (0x50..0x53 and 0x55..0x59 are
  refused as targeted orders). The Return Cargo command issues 0x5A or 0x54. All of them arrive
  through `prepare_issue_order` and activate the queue head, which for a worker already gathering
  is the pending 0x58/0x59/0x97 (above), not the new order.
- **Idle orders** do not start gathering for a human owner: a worker's idle order is Guard, then
  Player Guard (`orders.md` 1.6.3).
- **Rally.** A trained unit is sent to its producer's rally by `apply_rally_point_order_to_unit`:
  Follow if the rally unit belongs to the same player, else Move to the rally point. A mineral rally
  (player 11) is therefore a plain Move; there is no worker rally to minerals.
- **Interruption** goes through 0x58 (mining), 0x59 (waiting) and 0x97 (everything), as above.
  A worker inside a gas building cannot be interrupted: 0x53 is not interruptible, so a command is
  appended behind the 0x97 and taken after the exit (step 4.7 activates the 0x97, which then
  activates the command).
- **Disable** (lockdown, stasis, maelstrom) stops all bodies (`orders.md` 1.8). A disabled waiter
  is skipped when its patch is released (2.1). When the effect ends, `end_unit_disable_effect`
  calls `resume_waiting_worker_gathering_if_resource_idle` and **then sets the order
  wait to 15** (`unit-timers.md` 3.4). The resume acts only if W is not disabled, `harvest target`
  is a resource container, `is harvesting` is clear, the resource's `has active gatherer` is 0,
  W's order is 0x52 or 0x56, and W's order state is 2. It then unlinks W from the waiting list,
  removes the first queued 0x59 and calls `try_begin_resource_gathering` (2.1). The new 0x57 or
  0x53 body therefore first runs 16 frames later, not the next frame. Normal play reaches it
  when the holder leaves the patch while the waiter is disabled; witnessed by the scenario
  `waiting-worker-disabled`.

### 1.5 Extraction and deposit

**`extract_resource_into_worker_cargo(R, W)`**:

| R | Cargo image base `b` | Mineral |
|---|---|---|
| 0xB0..0xB2 mineral field | 0x18D (OreChunk) | yes |
| 0x9D Assimilator | 0x18F (GasOrb) | no |
| 0x95 Extractor | 0x191 (GasSac) | no |
| 0x6E Refinery | 0x193 (GasTank) | no |
| anything else | nothing happens | |

With `a` the resource amount (`u16`, R +0x128), unsigned:

- `a >= 8`: amount = `a - 8`, `n = 8`. Then:
  - gas, new amount below 8: a "gas depleted" message and sound to R's owner (UI only);
  - mineral, `a == 8`: **`kill_unit(R)`**;
  - mineral otherwise: the field's animation from the new amount `m`: 0x14 if `m >= 750`, 0x0F if
    `m >= 500`, 0x0E if `m >= 250`, else 0x0D (the `map-init.md` 3.8 thresholds). If it differs
    from the stored animation byte (R +0x12A), store it and start it with
    `unit_set_iscript_animation(R, anim, 1)`.
- `a < 8`, gas: amount = 0, `n = 2`. A depleted geyser keeps giving 2 per trip.
- `a < 8`, mineral: **`kill_unit(R)`**, `n = a` (0 for a field placed with no amount,
  `map-init.md` 3.8).

Image `i = b` if `n >= 8`, else `b + 1` (the small chunk or depleted variant). Then, if `n` is
not 0:

1. If W carries gas or minerals: `remove_worker_cargo_overlays(W)` and cargo flags = 0.
2. A worker of a computer player whose AI qualifies (`worker_has_ai_resource_harvest_bonus`:
   the unit has AI, the player's AI byte is 2 and it has at least 12 workers) gets
   `n + 1`. Never for a human.
3. `set_worker_resource_cargo_if_empty(W, i, n, mineral)`: only if the cargo
   flags (unit +0x144) are 0 (otherwise nothing at all is written, the count included): flags |=
   2 for minerals, 1 for gas, before the image; add image `i`
   (`sprite_add_overlay_above_main_image` → `sprite_add_image_relative`):
   allocated, linked **directly before the main image** (at the head only if the main image was
   first), at offset (0, 0), Init run inline, then `image_set_direction_index(i, 0)`. It does not
   copy the main image's direction and runs **none** of the iscript overlay fix-ups (no
   hallucination draw function, no cloak handling, no frame refresh); it uses no context unit. If
   created and its flag 0x80 is clear, the flag is set and `image_update_special_overlay_offset`
   writes entry 0 of the main image's special LO table at the main image's frame,
   x negated when the main image is flipped. **Cargo count (worker +0x123, `u8`) = n** whether or
   not the image was created. A UI refresh follows. Witnessed: the carried ore chunk (0x18D) on
   every returning SCV and Probe of `polestar-long` from frame 155, list `[0x18D, body, shadow]`,
   offset from the body's frame.

An anti-tamper block in the middle (a time-stamp test against the network turn counter) writes
only non-simulation state.

**`remove_worker_cargo_overlays(W)`**: free the first image on W's sprite in
0x195..0x1A2 (the cargo shadows), then the first in 0x188..0x194, or if none the first in
0x3BE..0x3BF. One image of each kind at most. The search walks from the first image
(`unit_has_image_type_in_range`, ranges inclusive), and each found image is freed by
`free_image`, the same as `End`: unlinked, inserted at the second position of the
image free list, no script run and the main image not reassigned.

**`deposit_worker_resource_cargo(W)`**: remove the cargo overlays; with `n` the cargo
count, for W's owner `p`: minerals carried → `minerals[p] += n`, `cumulative_minerals[p] += n`;
gas carried → `gas[p] += n`, `cumulative_gas[p] += n` (the `u32[12]` arrays at game +0x00, +0x90,
+0x30, +0x60; `map-init.md` 2.8). Either way `add_ai_available_resources(p, ...)` adds `n` to
the player's AI "available" mineral or gas counter (per-player AI data, written for human players
too), and an action-rate statistics event is recorded (not simulation). Then cargo flags = 0,
cargo count = 0.

### 1.6 Gas building exit position

`find_gas_harvest_exit_position(W, G, &out, &dir)`:

1. `D` = `find_nearest_reachable_resource_depot_for_worker(W)` (2.4; W is hidden, so the
   nearest-unit search runs from its position, `unit-finder.md` 4.4).
2. **No `D` or no `G`:** `find_unit_placement_near_point(W, W's position, &out, no bounds,
   fallback 1, 0)` (`placement.md` 1.4). `dir` is left as W's facing.
3. Otherwise:
   - `dir = xy_direction(G → D)`.
   - Offset: `k = (dir - 0x40) & 0xFF`; `ox = (dv[k].x << 5) >> 8`, `oy = (dv[k].y << 5) >> 8`
     (32-bit, arithmetic shift), with `dv` the direction vector table (`movement.md` 5.2). This
     is 32 pixels to the left of the heading.
   - `from = G's position + (ox, oy)`, `to = D's position + (ox, oy)`, 16-bit adds.
   - `B` = G's collision box expanded by W's extents: `left - 1 - W.right`, `top - 1 - W.bottom`,
     `right + 1 + W.left`, `bottom + 1 + W.top` (16-bit).
   - `clip_line_to_rect(&from, &to, &B)`: Cohen-Sutherland clipping of the segment
     to `B` (outcodes left 1, right 2, bottom 4, top 8, signed 16-bit compares, edges inclusive),
     clipping the `from` end while it is outside, then `to`, each intersection computed in 32-bit
     with a truncating signed division. A segment wholly outside leaves both points unchanged.
   - Near-point search from `to` with bounds `B` and fallback 1; if that fails, from `to` with no
     bounds and fallback 1. (The sixth argument is 0x8000 in both calls; the near-point search
     ignores it, `placement.md` 1.4.) The bounds rectangle is clamped in place by the first call.

## 2. State

### 2.1 Resource side and the waiting list

Per resource (mineral field, geyser, gas building), unit +0x128 (`UnitResource`):

| Field | Offset | Width | Meaning |
|---|---|---|---|
| amount | +0x128 | `u16` | resources left |
| animation | +0x12A | `u8` | last mineral amount animation set |
| has active gatherer | +0x12B | `u8` | 1 while a worker is mining or inside |
| first awaiting worker | +0x130 | unit reference | head of the waiting list |
| resource area | +0x138 | `u8` | section 2.5 |
| AI used | +0x139 | `u8` | computer AI only |

Per worker:

| Field | Offset | Width | Name in captures |
|---|---|---|---|
| powerup | +0x108 | unit reference | |
| harvest target position | +0x110 | `i16` x, `i16` y | `harvest target position` |
| current harvest target | +0x118 | unit reference | `current harvest target` |
| repair resource timer | +0x120 | `u16` | construction spec |
| is harvesting | +0x122 | `u8` | |
| cargo count | +0x123 | `u8` | |
| harvest target | +0x128 | unit reference | `harvest target` |
| previous awaiting | +0x130 | unit reference | |
| next awaiting | +0x138 | unit reference | |
| cargo flags | +0x144 | `u8` | 1 gas, 2 minerals, others powerups |

**Claiming** (`try_begin_resource_gathering(W, R)`; the head of the function is an
obfuscation stub whose parity jumps always land at the same place): if R's `has active gatherer` is
not 0, return 0. Otherwise set it to 1, W's `is harvesting` = 1, `harvest target` = R. If W's
order is 0x52: prepend 0x53 → R. Otherwise prepend 0x58, then prepend 0x57 → R (queue
`[0x57, 0x58, ...]`). Begin next (activates the 0x53 or 0x57). Return 1.

**Claim or wait** (`begin_resource_gathering_or_wait(W, R)`): **order wait = 0**,
order state = 2, then try to claim. On failure: if W's `harvest target` is none, set it to R and
link W at the **head** of R's list (W.next = old head, W.prev = none, old head.prev = W, head =
W). Then prepend 0x59. W stays in its 0x52 or 0x56, state 2, its queue `[0x59, 0x97, ...]`.

**Releasing** (`release_resource_gathering_and_wake_waiter(W, R)`): W's `is
harvesting` = 0, `harvest target` = none. If R is none, stop. R's `has active gatherer` **is
decremented** (a `u8`; it is only ever set from 0 to 1, so it acts as a flag). Then walk R's
list from the head along `next awaiting`, remembering the **last** worker that is not disabled
(`unit_is_disabled`) and whose order is 0x52 or 0x56 (`((order - 0x52) & 0xFB) == 0`). The list
is newest first, so this is **the longest-waiting eligible worker**. If there is one: unlink it,
zero its three waiting fields, remove its first queued 0x59, and claim R for it as above. Its
0x57 (or 0x53) is activated inside the releasing worker's body, so it first runs at its next
gate after this point (order wait 0: the next frame, or this frame if it comes later in the
active list).

**Leaving** while waiting or mining, by any other path:

- **Death** of the worker: `remove_references(W, 1)` (from `unit_death_cleanup`) ends with
  `remove_worker_from_resource_gathering(R = harvest target, W)`: if `is
  harvesting`, release as above (the next waiter is woken); otherwise find W in R's list and
  unlink it, zeroing its waiting fields.
- **Hiding** (transport loading) calls `remove_references(W, 0)`, which does not touch W's own
  links; the activation that loads W runs the queued 0x58 or 0x59 first.
- **Death of the resource** (`unit_death_cleanup` of a mineral field or completed gas building,
  its helper): `has active gatherer` = 0; every waiter is unlinked and its three waiting
  fields zeroed; their orders are untouched. Then `remove_references(R, 1)` clears, in every
  active and hidden unit: an order target, move target or `current harvest target` equal to R,
  and `is harvesting` with `harvest target` when `harvest target` is R; and removes queued orders
  targeting R. `harvest target position` is never cleared. Witnessed: a mined-out field on Pole
  Star at frame 3157 (`polestar-long`), the state equal at frames 3200 and 3300.

  A waiter's next gate then sees 0x56 with no target and issues immediate 0x55; the activation
  takes the head 0x59 (no target left, nothing to unlink), then 0x97, which re-queues itself and
  activates 0x55, which searches from `harvest target position` (1.3). A miner's 0x57 with no
  target goes to 0x55 the same way. A worker inside a gas building that becomes a geyser exits as
  usual with no extraction.

### 2.2 The mineral trip

For a human worker left alone, frame by frame of its gates (each line is one gated body unless
noted):

| Step | Order, state | What happens | Timers and queue |
|---|---|---|---|
| M1 | 0x55, 0 | entry step; move to patch P; record P | queue `[0x97]` |
| M2 | 0x55, 1 | at a gate within 10 px or arrived: P busy → nearest free patch within 256 (2.3), retarget, stay in 1; else state 3 | |
| M3 | 0x55, 3 | arrived: facing target = P; prepend 0x56, activate | |
| M4 | 0x56, 0 | order wait 0, state 2; claim P (→ 0x57) or join P's list (0x59 prepended) | `[0x57, 0x58, 0x97]` or `[0x59, 0x97]` |
| M5 | 0x57, 0..5 | wait to face P; anim 0x0F; order timer 75; 81 frames later: anim 0x08, extract (8), release P (wakes the oldest waiter), drop 0x58, issue immediate 0x5A | `[0x97, 0x5A]`, 0x97 activated |
| M6 | 0x97 (next frame, every-frame) | head 0x5A not in mask: clear flags, recheck marks, `reset_unit_movement`, activate 0x5A, whose gated body runs in the same step | |
| M7 | 0x5A, 0 | entry step (flag set, 0x97 put back); depot search (2.4); move | `[0x97]` |
| M8 | 0x5A, 1 | arrived: prepend 0x55 → `current harvest target` (P), activate; deposit; larva weights | |

Then M2 again with P. No RNG draw is made by any of these bodies; animations and movement may
draw (section 3).

### 2.3 Picking another patch

**`find_mineral_field_near_point(W, p)`** and
**`find_mineral_field_without_active_gatherer_near_point(W, p, avoid_ai_used)`**.
Both return none at once if player 11 has no unit of type 0xB0, 0xB1 or 0xB2
(`get_player_unit_count_5cf4`). Otherwise they set three globals (search origin `p`, radius `r`,
and the AI flag) and run **`find_nearest_unit_around_point(p.x, p.y, r, filter, W)`**
(`unit-finder.md` 4.4, the point form: area `[p.x - r, p.y - r, p.x + r, p.y + r]`, nothing
excluded, cursors at `lower_bound(p)`, ties to the candidate found first in the interleaved
cursor order, strictly smaller `approximate_distance` from `p` to the candidate's position wins).
`r` is 384 for the first; for the second 256 (`avoid_ai_used` 0, every human caller) or 512.

**`mineral_field_point_filter(C, W)`**, in order:

1. C is a mineral field 0xB0..0xB2.
2. Not every tile around C is occupied
   (`unit_collision_border_samples_all_have_flag_27`, flag 0x08000000). With C's
   collision box `L, T, R, B` (`unit_collision_rect`: position minus or plus the
   units.dat extents, all edges inclusive; tiles by `/ 32` truncating toward zero), the counts are
   the inclusive sizes: `nw = (left + 1 + right) / 32` (`unit_collision_width`) and
   `nh = (top + 1 + bottom) / 32` (`unit_collision_height`), not `(R - L) / 32`. The
   row above, `max(T/32 - 1, 0)`, and the row below, `min(B/32 + 1, H_tiles - 1)`, are each
   sampled at columns `L/32 .. L/32 + nw - 1`; the column to the left, `max(L/32 - 1, 0)`, and to
   the right, `min(R/32 + 1, W_tiles - 1)`, each at rows `T/32 .. T/32 + nh - 1`; corners never.
   Samples index the flat tile array (`row * W_tiles + column`) and the sampled columns of the
   rows above and below are not bounded, so they can run into the next row; the engine samples
   them the same way.
   C is rejected only if every sample is occupied (so a box with no samples is rejected). A
   mineral field's box is 64 by 32 (extents 32, 16, 31, 15): two tiles above, two below, and one
   on each side. Witnessed: `polestar-f250` frame 258 to 259, Probe 3148 keeps field 3255 at
   (96, 304) although the tiles above (field 3248) and below (field 3254) are occupied, because a
   side tile is free.
3. `unit_can_path_to_position(W, C's position)`: W is a ground pather, so W and C's position must
   be in the same region group (`is_unit_in_same_pathing_group_as_position`).
4. Terrain elevation at the search origin equals elevation at C's position
   (`get_terrain_elevation_at_position`: the minitile of the tile's original
   pre-creep megatile, else the map tile; minitile flag 0x4 gives 2, else flag 0x2 gives 1, else
   0).
5. C's tile is **explored** by W's owner: tile flag bit `8 + owner` clear (`vision.md` 1.1).
6. `estimate_unit_path_distance(C, W's position) <= 2 * r` (signed). C is a ground pather (its
   elevation is below 12), so: different region group, 0x7FFF; same region, approximate
   distance; otherwise a region path is computed (`calculate_path`): failure 0x7FFE; two regions
   or fewer, approximate distance; more, the sum of approximate distances between consecutive
   region centers along the path. 768 or 512 pixels for the two searches. Read from the
   executable: the centers are `get_pathing_region_center_point` (the stored center `>> 8` as
   `i16`), summed from the path's first region to its last; the two-region and same-region
   cases measure from the unit's position. Witnessed for a three-region search on `anthem-long`
   at frame 6395 (exact through 9000).

The "without active gatherer" filter adds: C's `has active gatherer` is 0 (and, for a computer
owner with `avoid_ai_used`, C's AI-used byte is 0).

The filter is pure, so the nearest-unit rule of calling it before the distance test
(`unit-finder.md` 7) does not matter here.

**When it runs:** 0x55 with no usable target (radius 384, from `harvest target position` once,
else the worker); 0x55 state 1 when the chosen patch is busy (radius 256, free patches only, from
the worker; it only switches if it finds a different patch); 0x55 state 3 after giving up as
immovable (radius 384 from the worker). **A worker arriving at a busy patch with no free patch
within reach queues on its patch**, and is served in arrival order among the eligible waiters.

### 2.4 Picking the depot

**`find_nearest_reachable_resource_depot_for_worker(W)`**: none if W's owner has
no unit of type 0x83, 0x9A, 0x6A, 0x84 or 0x85 (`get_player_unit_count_5cf4`). Otherwise
**`find_nearest_unit_in_area(W, map bounds, filter, W)`** (`unit-finder.md` 4.4, the unit form:
W excluded, cursors at W's edges, or at its position when hidden), with
`reachable_same_owner_resource_depot_filter`: the candidate is an **active town
hall** (`unit_is_active_town_hall`: landed building flag 0x2 and units.dat flag
0x1000 (resource depot), and completed (flag 0x1), or a Lair 0x84 or Hive 0x85, or a Hatchery
0x83 that is morphing), it has W's owner, and `unit_can_path_to_position(W, its position)`.
"Morphing" is `unit_is_morphing_zerg_building` (`vision.md` 1.4): a Hatchery on its
way to a Lair, not one under construction. Witnessed at Anthem frame 10956: a returning Drone
passes a Hatchery placed at 10783 for a completed one; Fighting Spirit 2v2 frame 5391 likewise, a
Drone returning past its owner's unfinished Hatchery (`fs2v2-f5295`).
Nearest by `approximate_distance` between positions, first found on ties.

### 2.5 Resource areas

`resource_areas` (0x2EE8 bytes, `resource_area_count`) is computer-AI data. It is built at map
initialization (`rebuild_resource_areas`, from `rebuild_ai_pathing_state`, which
`init_game_map` calls; `map-init.md` 3.2 step 7): one area per start location, flagged by the slot's
player type, then every resource container clustered into areas, writing each resource's
`resource area` byte. `step_ai_frame` (pass 2 of `kernel.md` 3.2) calls
`step_resource_area_statistics` every frame. With no areas it does nothing; while
the countdown is nonzero it only decrements it. Otherwise (the countdown is 0 at init, so the
first call already recounts) it reloads the countdown with 450, so the recount runs every 451
calls, and:

1. For every area: clear the occupied bit, both counts (word +4) and both amounts (qword +8);
   the start-location byte and the center are kept.
2. Over the active list in order, skipping units with no sprite or order 0:
   - a resource container with a nonzero byte adds its amount and 1 to that area's mineral or
     gas totals (by `unit_is_mineral_field`);
   - otherwise a building marks the **first** area, in index order, that is not yet occupied,
     is in the building's region group, and has its center within `approximate_distance` 384
     and `get_path_distance_tiles` 12 of the building. One building marks at most one area.

It reads the byte and never writes it. Seen in polestar-long's dumps, not compared: area amounts
fall in steps as minerals are mined, the field that dies at 3157 (area 18) leaves its area's
count at a later recount, gas totals hold through a geyser becoming a Refinery, and areas gain
the occupied bit once a building stands near them. In a game with AI state (a computer, or a
neutral slot among players 0 to 7: `computer-ai.md` 4.1) the engine keeps the table and runs the
recount in `step_ai_frame`, and it is compared at every dump with the rest of the AI state
(`computer-ai.md` 2.6; the six melee computer captures match it to their end). In any other
game the engine neither keeps the table nor runs the recount, and a state import drops it: only
the computer AI, EUD access and saved games read it. Every game keeps each resource's `resource
area` byte. No gathering function reads it; its readers are the AI, EUD access and saved games.
How the areas and the byte are built is in `map-init.md` 3.11.

## 3. Ordering and RNG

- **No gathering body, helper, search or filter makes a draw** (all read). Draws in a trip come
  only from: the animations started on the worker (0x0F, 0x08) and on a mineral field (amount
  animation, and Death after `kill_unit`), each stepped inline (`iscript.md`); movement
  (`movement.md` 4.4); and `show_unit` (no repulse draw for ground workers). Whether any worker or
  mineral script reaches a random opcode in these animations belongs to the iscript data and is
  not checked here *(inferred: none do in stock data)*.
- **Order within a frame.** Releases and claims happen inside the releasing worker's body, so a
  waiter later in the active list runs its new 0x57 the same frame if its gate fires, an earlier
  one the next frame. A mineral killed by extraction runs its Die body (and the cleanup of 2.1)
  in its own body step: the same frame if it is after the worker in the active list, else the
  next; in between, the oldest waiter may already have claimed the dying field.
- **Every-frame bodies fall through to the gate** (`orders.md` 1.5): 0x58, 0x59 and 0x97 activate
  an order with wait 0, so the next gated body runs in the same call.
- The gas exit runs in the hidden walk, after every active unit's body for that frame.

## 4. Observability

- All per-worker and per-resource fields of 2.1 are in the real game's records and in captures.
  `harvest target position` persists after use and is only zeroed by the 0x55 search that
  consumes it.
- The order target point changes in 0x57 state 0 (20 pixels ahead of the facing), visible in
  captures.
- `has active gatherer`, the waiting list and its order decide who mines when; the waiting order
  is newest-first in the links, served oldest-first.
- The gathering flag is read by movement's blocking test (1.2); flag 0x200000 is read by the
  same test. The collision-recheck marks of 0x97 are read by movement.
- Cargo flags and count are read by bodies and deposit; the cargo images count against the image
  pool, and the chunk's Init may create its shadow too *(inferred from the removal range)*.
- The AI available-resource counters and resource areas are written in human games and read only
  by the AI.
- Order wait writes: 0 in `begin_resource_gathering_or_wait`, 75 in the return
  body, 15 after a disable ends (`unit-timers.md`).

## 5. Limits and failure

- **Order pool empty**: the entry step sets the gathering flag but the 0x97 append fails, leaving
  a worker that never regains collision on its own. Unreachable in ordinary melee.
- **Pool at 90% or 8 highlighted orders**: commands and `prepare_issue_order` issues are refused
  for a worker whose current order is not 0x00 or 0x97 (`orders.md` 1.3). The gathering re-issue
  of 0x97 is exempt under current rules (`BFIX` bit 2, build > 8153, or live); under the old rules
  (build 8153 exactly, or before) a refused 0x97 re-queue leaves the worker gathering-flagged with
  no pending reset: the floating-worker bug. Also refused at those limits: the gas exit's
  0x54/idle issue (1.3, 0x53 step 4.6), leaving the worker idle with its gas after the 0x97.
- A gas building at 0 keeps giving 2 per trip; a mineral field at 0 never exists after a trip
  (it is killed when it reaches 0, or when a trip starts below 8).
- `has active gatherer` is decremented without a test; a release on a resource whose flag is
  already 0 would wrap it to 0xFF and lock the patch. No path to that was found: 0x57 releases
  with its target only while it holds the claim, and every other release is guarded by `is
  harvesting`.
- 0x59 unlinks without checking membership; with `harvest target` set but W not in the list it
  would leave R's head wrong. Every path that sets `harvest target` without linking also sets `is
  harvesting`, and 0x59 is only queued by a failed claim.
- Image creation failure for the cargo overlay is ignored; the cargo still counts.
- The exit search can fail repeatedly; the worker stays hidden, retrying every 18 frames.

## 6. Differences from OpenBW

- **Patch and depot searches** add a global pre-check (no player-11 mineral fields of types
  0xB0..0xB2, or no depot type owned) that OpenBW lacks; equivalent in melee.
- **Depot reachability**: SC:R accepts any depot for a worker that is not a ground pather
  (`unit_can_path_to_position` returns 1); OpenBW rejects. Workers are ground pathers, so no
  difference in practice.
- **No depot found**: SC:R gives a computer-owned worker 0x9C; OpenBW waits 75 for everyone.
  After depositing, a computer-owned worker gets 0x9C; OpenBW always resumes gathering.
- **`has active gatherer`** is a counter decremented on release; OpenBW has a boolean.
- **0x97's re-queue** goes through `prepare_issue_order` with the queue limits and their version
  gate; OpenBW strips trailing resets and appends without limits.
- **Extraction**: the computer harvest bonus (+1) and the AI available-resource counters on
  deposit are absent from OpenBW; the gas-depleted message is UI.
- **Gas hide** goes through `detach_unit_references_and_reset_movement`; OpenBW's
  `hide_unit(u, false)`. Same observable effect *(inferred)*.
- **0x53's release on exit** tests `is harvesting`; OpenBW tests `gather_target`. Equivalent: both
  are set together for a worker inside.
- **0x55 state 1** also requires the free patch found to differ from the current one; OpenBW's
  filter already excludes it. Equivalent.
- Everything else compared matches: the order chains and the queued 0x58/0x59/0x97, the entry
  step, the 0x7DD mask, the 10-pixel and arrival tests, the 256/384 radii and 2r path limit, the
  filter list and order, the waiting list push-front and oldest-eligible wake, the 75 and 37/18
  timers, the 20-pixel order target, the 8/remaining/2 amounts and the animation thresholds, the
  cargo images, the deposit, the larva weight update, the exit position, and the gathering
  collision rule.

## 7. Design notes

- The waiting list behaves as a per-resource FIFO whose wake skips ineligible entries without
  removing them. The engine keeps the game's links (2.1) as they are, since captures record them
  per worker and resource (4).
- Database names that mislead: `order_harvest_minerals_unknown` (0x59, waiting interrupted),
  `order_harvest_state_machine` (a mis-split of 0x55), `unit_set_is_normal_flag` (flag 0x200000,
  no unit collision), `unit_is_morphing_hatchery` (any of the hatchery family), the database's
  field view `unit_specific2.worker.__offset(0x10)` on resources (it is `resource area`).
- Mining is a pure function of the gate phase: a worker's trip duration depends on its order
  wait, so the wake-frame lever (`kernel.md` 7) applies directly; order timer and wait together
  give the frame of completion.
- The engine builds the resource areas in every game (`resource_areas.rs`) because each
  resource's `resource area` byte is compared state, and keeps the table only with AI state (2.5).
- The depot and patch searches (2.3, 2.4) are answered from candidate lists by the finder's
  replay of the nearest search (`unit-finder.md` 8), which gives the walk's unit or runs the walk.
  The patch searches take the units the finder holds in the square of half-side `r`
  (`Finder::area_query`) and keep, as candidates, the mineral fields that pass the cheap tests:
  free (the second search), not marked by a computer worker (when avoided), position inside the
  square and `approximate_distance` from the origin below the distance to the square's farthest
  corner, where the nearest search starts. Up to 32 candidates are sorted by that distance; each
  is then tested in order for exploration, elevation, group and border
  (`mineral_map_checks`), and for the path distance. The search returns a candidate directly
  when it is the only one kept so far and the next candidate is strictly farther, or when it is
  the only one kept, and the finder proves that a cursor reaches it before any rival can shrink
  or end the search (`guaranteed_nearest_reached`); otherwise the kept candidates go to
  `Game::nearest_among_slice`, the finder's replay. With no candidate, or with no terrain, the
  search answers none.
  More than 32 candidates take `find_mineral_field_overflow`, which runs the plain filter
  (`mineral_filter`) over every unit of the square and replays the nearest search among those it
  accepts. The depot search walks the slots whose unit type is a resource depot type
  (`Units::kind_slots` over `Units::kind_bits`, one bit per slot), keeps the nearest and the
  second-nearest distance without sorting, and returns the nearest directly when it is strictly
  nearer than the second and `guaranteed_nearest_reached` holds; otherwise `find_depot_slow`
  replays the search among every depot slot. Debug builds compare each return of the mineral
  search with the finder's full nearest search (`Finder::nearest`) under the plain search's full
  filter (`assert_mineral_nearest`), each replay with the full nearest search under the same
  predicate, and the depot search's direct return with `find_depot_slow`. The `kind_bits` set
  is a function of the slots' unit types alone: every type write goes through
  `Units::set_unit_id` (creation and transformation through `initialize_unit_type`, and
  infestation), and an import rebuilds it. A stale bit on a free slot is harmless, since the
  replay skips units not in the finder.

## 8. Open questions

- Whether the worker and mineral animations started here contain random opcodes or `nobreak`
  sections in the stock data (a `nobreak` in GndAttkToIdle would defer the 0x97 activation at the
  end of mining).
- `get_player_unit_count_5cf4`: which of the per-player counters it reads (all units or
  completed); it only gates the searches.
- The image the cargo chunk's Init creates (a shadow) and its effect on the image pool count.
