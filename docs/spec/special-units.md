# Special units: scanner sweep, mines and suicide units, hangars, nukes

The order bodies of the units that do not fight through a plain weapon: the Comsat's scanner sweep
and the sweep unit itself, the Vulture's spider mines, the Infested Terran's sap orders, the
Carrier and its Interceptors, the Reaver and its Scarabs, hangar training and repair, and the nuke
chain (silo, ghost, missile). It extends `orders.md` (queue, activation, the 9-frame gate,
every-frame versus gated orders) and reuses `combat-orders.md`'s distances, acquisition and attack
decision; firing, bullets and damage are `weapons.md`'s.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*. Witnessed only where marked. Addresses are for that executable; function names are
the Binary Ninja database's, corrected in place where they mislead. Order, unit, image, weapon and
flag ids are hex as the game uses them; order names follow
`crates/broodling-rules/src/generated/orders.rs`. Scope: melee, human players; branches taken only
by computer-owned units (`unit->ai` set) are named, not specified.

Notation, as in `gathering.md` and `combat-orders.md`: "begin next" is
`unit_begin_next_queued_or_idle_order`; "issue immediate X" is the `issue_immediate_order_*` path
(activation, wait 0); "stop" is `stop_moving`, "stop and reset" is
`stop_moving_and_reset_target_waypoint`; "move to p" is `set_unit_move_target_position`;
"within d of T" is box to box (`unit_is_within_distance_of_unit`, `combat-orders.md`
1.1); "**exact** within d of p" is `unit_position_in_range`:
`approximate_distance(exact position, p << 8) >> 8 <= d`, unsigned, so sub-pixel position counts;
"in range r with lead" is `unit_target_in_range` (moving lead, `combat-orders.md` 1.1);
"reached" is `unit_move_target_reached_state` (0 not there, 1 there, 2 there and immovable).

**Map clamp for a unit type `t`** (`clamp_unit_type_position_to_map_bounds`, also
inlined): with `t`'s units.dat extents `l, u, r, b` (signed) and map size `W, H` in pixels, signed
compares: `x < l → l`, else `x >= W - r → W - r - 1`; `y < u → u`, else
`y >= H - b - 32 → H - b - 33`. The extra 32 at the bottom is the game's, not a typo.

## 1. Contract

### 1.1 Scanner sweep

**Command path.** `commands.md` 4.3: a targeted order 0x8B (Place Scanner, tech 4 in orders.dat, so
the requirement is `check_tech_use_requirements(4)`: the unit must be a Comsat Station 0x6B). It is
issued at the point, immediate unless queued. Nothing checks energy or distance there.

**0x8B Place Scanner** (`order_scanner_sweep`), gated, no state:

1. `unit_has_insufficient_energy(unit, techdata energy[4] << 8)` (energy (+0xE6)
   below the cost, unsigned, so equal energy is enough; 50 energy in stock data; single-player
   cheat 0x800 always passes): a local status message, begin next. No spend.
2. `p` = order target position, clamped for type 0x21 by its collision extents (13, 13, 13, 17:
   `x` in `[13, W - 14]`, `y` in `[13, H - 50]`); the order target itself is not written. **No
   range test**: the Comsat sweeps anywhere.
3. `S = create_unit(0x21, p, comsat's player)` (`unit-creation.md` 3). Failure: a local error
   message, begin next, no spend.
4. `complete_unit_without_placement(S)` (= `finish_unit_pre` then `finish_unit_post`,
   no placement search): full hp, and since 0x21 can turn (units.dat flag 0x10000000) with
   direction 32, **draw 0x24**. `finish_unit_post`: completed and counted; S moves from the hidden
   list to the **revealer list** at the second position and `reveal_unit_area(S)` runs at once
   (`vision.md` 1.3); it is never shown, so it never enters the unit finder, never starts collision
   tracking and makes no repulse draw. Then its human idle order **0x8C** is issued immediately.
5. A local sound. **Energy spent** (`unit_spend_energy`, a plain 16-bit subtraction
   of 50 << 8; cheat 0x800 skips it), then begin next (the Comsat's idle order 0x17).

Witnessed: a sweep from Pole Star frame 12935 (`polestar-long`).

Draws for one sweep, in order: 0x0E, the Init script's (none: iscript 81 and the nine sprite-380
overlays it creates use no random opcodes), 0x0F, 0x24.

**The sweep unit (0x21).** Sprite hidden from creation (`unit-creation.md` 3.2 step 8), sight 10,
units.dat detector (flag 0x8000), air. Iscript 81 Init: nine `SpriteOverlay(380)` with waits
6, 2, 5, 2, 2, 5, 3, 5, 63, 63 (156 in all), then `SignalOrder(4)`.

**0x8C Scanner**, gated: if order signal bit 4 is set, clear it and `kill_unit`.
That is the whole body.

**Lifetime.** With `F` the frame of creation (in the Comsat's order step, pass 9 of
`kernel.md` 3.2): the Init's first wait is stored at creation and stepped once more by
`initialize_unit` and once in pass 14 of `F`, so the signal is set in S's own iscript step of
frame `F + 154` *(arithmetic from `iscript.md` 2; not witnessed)*. The gate first fires in pass 14
of `F` (wait 0 from the activation) and then every 9 frames; revealers are on no timer walk
(`kernel.md` 3.7), so they keep this phase. The first gate after the signal is `F + 162`:
`kill_unit`. In `F + 163` pass 14, `order_die` finds the sprite hidden: `destroy_unit` with no
Death animation; `unit_death_cleanup` unlinks it from the revealer list (`death.md` 1.5 step 22).

**What it does each frame while alive.** Pass 7 on vision refresh frames: `reveal_unit_area`
(air reveal, sight 10; `vision.md` 1.6). Detection: every detection recomputation includes the
revealer list as detector candidates (`vision.md` 1.8): S counts if it is completed, not
disabled, and within `10 × 32 = 320` box to box of the unit (S's box is 13, 13, 13, 17 around `p`).
Pass 14: its full body (timers, 0x8C, iscript). Since passes 7 and 8 of `F + 163` run before pass
14, the sweep still reveals and detects in the frame it is destroyed.

### 1.2 Spider mines

**0x84 Place Mine** (`order_place_mine`), gated. The Vulture's mine count is the
`u8` at unit +0x108 (3 at creation, `unit-creation.md` 3.2 step 8).

- **State 0**: with a target unit, `set_unit_move_target_unit`; on success order target position
  = that unit's position, state 1. Without, move to the order target position; on success state 1.
  Return either way (the success test only fails through the computer hook).
- **State 1**, in order:
  1. `check_tech_use_requirements(3)` fails (researched or hero; **has spider mines**, that is
     count > 0; Vulture or Jim Raynor; `requirements.rs` ops 24..32): begin next.
  2. Reached is 2: begin next.
  3. **Exact** within 20 of the order target position:
     stop and reset; `p` = order target position clamped for type 0x0D (extents 7: `x` in
     `[7, W - 8]`, `y` in `[7, H - 40]`); `M = create_unit(0x0D, p, player)`; failure → a local
     error, begin next (count unchanged). Success: `complete_unit_without_placement(M)` (draw 0x24
     for its direction; no placement search, so **a mine may be laid on top of units**;
     `finish_unit_post` shows it: vision, collision tracking, active list at the second position,
     idle order 0x14 issued immediately); then M's facing and movement direction = the Vulture's
     facing (`flingy_set_direction`, overwriting the drawn direction); **count −1**; begin next.
  4. Otherwise (computer: begin next when reached is not 0); keep moving.

Draws per mine: 0x0E, 0x0F, 0x24; iscript 87's Init (an underlay) draws nothing. The range test is
`unit_position_in_range(vulture, 20, order target position)` (the Vulture's exact
position). After `complete_unit_without_placement`: `flingy_set_direction(M, Vulture facing)`,
the count's byte decrement, begin next. Op 0xFF1B reads the count as
an unsigned byte (`unit_vulture_mine_count`) and fails with error 8, result 0, when it
is 0. Witnessed: mines laid from Pole Star frame 13462 (`polestar-long`).

**0x14 Vulture Mine** (`order_spider_mine`), gated; orders.dat interruptible 0, so
unit flag 0x1000 holds the mine to it. States above 6 return.

| State | Body |
|---|---|
| 0 | Ground cooldown = 60; state 1; fall into 1. |
| 1 | Ground cooldown not 0: return. Else animation 0x19 (Burrow) inline, no-collide flag 0x200000 set (`unit_set_is_normal_flag(1)`), state 2; fall into 2. |
| 2 | Order signal bit 4 (sent by the Burrow script after four `Wait(1)`): clear it; unless a hallucination, `hide_spider_mine` (`reset_unit_movement`, unit flags \|= 0x810, sprite flag \|= 0x40, sprite id 0x12C, sprite elevation 1) and `unit_burrow` (`unit-modes.md` 1.11); state 3; fall into 3. |
| 3 | `T = find_spider_mine_target`. None: return (retry next gate). Found: **order target unit = T** (position not touched); animation 0x1A (UnBurrow) inline; sprite flag 0x40 cleared; secondary order 0x17 if changed (ends the burrow cloak: `vision.md` 1.9); state 4; fall into 4. |
| 4 | Order signal bit 4 (the UnBurrow script, three `Wait(1)`): clear it; sprite elevation = units.dat elevation (4); no-collide cleared. Order target unit none: **state 1** (it will burrow again). Else `set_flingy_move_target_to_intercept(mine, T)` (below), state 5, return. Signal not set: return. |
| 5 | `reveal_spider_mine` (`reset_unit_movement`, unit flags 0x10 and 0x800 cleared, sprite id back to the flingy's sprite), **every gate**. Target none, or not within 0x240 (576) of the mine: stop, state 1, return. Else intercept again; then within 0x1E (30): order target unit = none, order target position = own position, animation 0x0D (SpecialState1) inline, state 6, and the state 6 test runs in the same call. Else reached is 2: stop, state 1. |
| 6 | Order signal bit 1 (tested, **not cleared**): `kill_unit`. The dying mine keeps the bit (witnessed: a mine detonating in a legacy 8-player melee, frame 16600, `ffa8-windows`). |

**Target search** (`find_spider_mine_target`): none if the mine has unit flag 0x8000
(cannot attack). Otherwise `find_nearest_unit_around_unit(mine, acq << 5, is_valid_spider_mine_target)`
(`unit-finder.md` 4.4): the square of half-size `acq × 32` around the mine's position, nearest by
`approximate_distance` between positions, ties to the first found in the interleaved cursor order,
the mine itself excluded. `acq` is the derived acquisition range of 0x0D, 3 (raw 3; weapon 6's
range 10 contributes 0), so the half-size is 96. The predicate, in order:
`units_are_enemies(mine, c)`; not invincible; not in the air (unit flag 0x4); not a landed
building; units.dat movement flags (`unknown_0`) not 0xC1. The 0xC1 types are Vulture,
SCV, Spider Mine, Jim Raynor, Drone, Dark Archon, Probe, Archon and Tassadar/Zeratul: **mines never
trigger on workers, Vultures, archons or other mines**. There is no visibility, detection,
hallucination or burrow test: a burrowed or cloaked enemy ground unit triggers a mine.

**Intercept** (`set_flingy_move_target_to_intercept`, also used by Sap Unit and the
Scarab), mover `U`, target `T`:

1. `s = (U.top_speed × 2) >> 8` (signed; for iscript movers the top speed is the measured one,
   `movement.md` 3).
2. If `T`'s move target equals its position (not moving), or `s <= 0`: if `U`'s move target is not
   `T`'s position, set move target and next waypoint to it, flingy flags `(f & ~4) | 1`, move
   target unit none; facing target = `T`'s position if it differs. Done.
3. `T` coasting (flingy flag 0x4): `set_flingy_move_target_and_waypoints(U, T's move target)`.
4. Else `t = D / s` (signed, toward zero), `D` the intercept's own estimate (not`
   `approximate_distance`): with `M`, `m` the larger and smaller of `|dx|`, `|dy|` between the sprite
   positions and `w = (m >> 1) + m`, `M + (M >> 5) + (w >> 7)` when `M >> 2 >= m`, else`
   `M + (w >> 2) + (w >> 5) + (w >> 7) - (M >> 7)`. `v = T.top_speed` if
   `U`'s movement control is 2, else `min(T.next_speed + (T.acceleration × t) / 2, T.top_speed)`
   (signed, the halving toward zero). `d = v × t`; `p = T.pos + ((dirvec[T.movement_direction] × d)
   >> 8) >> 8` per axis (arithmetic), each axis clamped to `[0, size - 1]`;
   `set_flingy_move_target_and_waypoints(U, p)` (the move target, flags`
   `(f & ~4) | 1`, next waypoint and no target unit only if the point changed; the facing target
   likewise, separately).

Witnessed for the Scarab (`mix-f9495` frames 9582 and 9583, every frame): a Scarab at (262, 580)
intercepting an SCV moving right at (171, 338) then (175, 338) measures `D` = 280 and 278, so
`t` = 280 / 32 = 8 and 278 / 16 = 17, and aims at x = 211 and 260 (`approximate_distance` would
give 259 and 257, aiming at 255 the second time).

**Detonation.** SpecialState1 of iscript 87 is `CastSpell; SignalOrder(1)`: `attack_with_weapon`
with the orders.dat weapon of 0x14, weapon 6 (Spider Mines: behaviour 5 appear on attacker, effect
2 radial splash 50/75/100, 125 explosive, target flags 0x12 ground and not building). The order
target unit was cleared first, so the bullet has no target unit and sits at the mine's position
(`weapons.md` 1.3, 1.4). The signal is set inline, so state 6 kills the mine in the same gated call.
The bullet's parent is the mine: radial splash hits the mine's own player's units too, but not the
mine itself (`splash_full` step 1), and **kill credit goes to the mine**, not the Vulture. Whether
the splash lands in the detonation frame's bullet pass depends on weapon 6's flingy script
*(inferred to be the same frame, `weapons.md` 3.1; not tabulated)*. `CastSpell` is opcode 0x27:
the orders.dat weapon of the current order (nothing at 0x82 or above), then`
`spell_order_is_invalid`: with orders.dat weapon targeting,`
`check_weapon_targeting_flags`; else valid for tech 0x2C or above; else `check_tech_targeting`,
which for tech 3 asks that the tile at the order target position be walkable or have creep`
(`pixel_tile_matches_flag_masks(x, y, 0x410000, 0)`). Then `attack_with_weapon`:`
fire_weapon` once, twice for a damage factor of 2. Witnessed: Pole Star mines burrowing and searching from frame
13549 (`polestar-f13545`); no mine there finds a target. Mines unburrowing at a target (state 4
on) since run in whole games that stay exact (`tvt-long` 24390, `ffa8-long` 12116, `tvb6-long`
9940).

**Target loss.** A target that dies is cleared by `remove_references`; a target that burrows,
cloaks or flies off is kept (no re-test during the chase) until it leaves 576. Either way the mine
returns to state 1, burrows again (ground cooldown is long since 0) and searches again.

**Timing from laying** (left alone, gate phase `g`): state 0 at the first gate sets the cooldown;
the burrow starts at the first gate at least 60 frames later (the 7th, +63), the burrow script
signals 4 frames later, and the mine is armed and searches at the next gate (+72) *(arithmetic)*.

### 1.3 Sap Unit (0x86) and Sap Location (0x87): Infested Terran

Infested Terran (0x32): attack-unit order 0x86, attack-move order 0x87, hold position 0x88
(`commands.md` 4.6). Scourge uses Attack Unit 0x0A and its self-destruct weapon, not these.

**0x86** (`order_sap_unit`), gated. `T` = order target unit.

1. `T` none: begin next. `!can_attack_unit(unit, T, detect)`: issue immediate Move (0x06) to
   `T`'s position.
2. State 0: `unit_update_move_target_unit(T)`; failure (computer hook) returns; state 1; continue.
3. State 1: if not within 4 of `T` and reached is not 2: within 0x100 of `T` and `T` moving
   (flingy flag 0x2) → intercept (1.2); otherwise `unit_update_move_target_unit_if_ready(T)`
   (`combat-orders.md` 1.6). Return.
4. Otherwise stop; if not within `outer splash[0x36]` (60) of `T`, begin next. Else order target
   unit = **itself**, animation 0x0D inline, unit flag 0x1000, state 2, then state 2's test.
5. State 2: signal bit 1 → unit flag 0x80000000, `kill_unit`.

Iscript 6 SpecialState1 is `AttackWith(1); SpriteOverlay(136); SignalOrder(1)`: weapon 0x36
(Suicide: behaviour 5, radial splash 20/40/60, 500 explosive, ground), fired with the unit as its
own target, and the kill follows inline.

**0x87** (`order_sap_location`), gated: state 0 move to the order target position
(failure returns), state 1. State 1: reached 0 → return; reached 2 and not **exact** within 60 of
the point → begin next; else (reached 1, or 2 within 60) as step 4's detonation: target = itself,
0x0D, flag 0x1000, state 2. State 2 as above.

### 1.4 Hangars: storage, counts and capacity

| Field | Offset | Meaning |
|---|---|---|
| inside head | parent +0x108 | first child in the hangar |
| outside head | parent +0x110 | first child in flight |
| inside count, outside count | parent +0x118, +0x119 | `u8` each |
| child parent | child +0x108 | the Carrier or Reaver; none once orphaned |
| child next, previous | child +0x110, +0x118 | links within whichever list it is on |
| outside byte | child +0x120 | 1 in flight, 0 inside (read by `unit_unlink_hangar_child`) |

Both lists push at the head. A child in production is on neither list but has its parent link.

- `unit_hangar_child_count` = inside + outside as a `u8` add;
  `unit_hangar_inside_child_count` = inside. **Attack capability**
  (`unit_has_attack_capability`, `combat-orders.md` 1.2): a carrier-family unit with any child
  inside or out; a reaver-family unit only with a scarab **inside**.
- **Capacity** (`unit_max_hangar_capacity`): carrier family 8 if hero, else 8 with
  upgrade 0x2B (Carrier Capacity) at level ≥ 1, else 4; reaver family 10 if hero, else 10 with
  upgrade 0x24 (Reaver Capacity), else 5; others 0.
- **Queued count**: build queue slots (+0xDC..+0xE4) holding 0x49 or 0x55, all five
  regardless of the current slot. The 0xFF0E "hangar space" requirement
  (`check_unit_requirements`) is `held + queued < capacity` in `u8`,
  where `held` is the child count (inside + in flight) for the carrier family but **only the
  inside count** for the reaver family, and 0xFF for any other unit (always fails). So a Scarab
  in flight leaves room for another; an Interceptor in flight does not. Witnessed: `mix-long`
  frame 12880, a Reaver holding four Scarabs with a fifth in flight accepts Train Fighter
  (`production.md` 1.2 said child count for both, corrected there). The child in production still occupies its
  queue slot until it completes.

### 1.5 Train Fighter (secondary 0x3F)

Witnessed on `pvp-long` (exact to its last dump, 10700): a Reaver trains five Scarabs from frame
7775 into its hangar and stops at capacity. Interceptors are witnessed on a build-9713 TvP
(`cv-long`, exact from frame 0 to 30800, with every-frame windows `cv-f25330`, `cv-f27400`,
`cv-f30440`; 1.6 to 1.10).

**Command** (`commands.md` 4.4): the fighter (0x49 or 0x55) is queued and **paid at once**; the
secondary order becomes 0x3F unless already in state 2. Cost from units.dat (Interceptor 25
minerals, Scarab 15), supply 0.

**`order_train_fighter`**, every frame after the main order, also for hidden units
(`orders.md` 1.5, 1.7: a Reaver inside a Shuttle keeps building). The function begins with an
obfuscated span (anti-tamper, read as without effect); the body is
(unnamed). A unit that does not use a hangar returns.

| Secondary state | Body |
|---|---|
| 0, 1 | `t = queue[current]`. `t == 0xE4`: state 3, secondary target none. Else `try_start_queued_unit_training(unit, t, show_error = state == 0)` (`check_unit_supply`, then `create_unit(t, producer's sprite position, player)`): the secondary target = the child or none. None: state 1 (retry next frame). Child: child parent link = producer, state 2. |
| 2 | Child none (killed): state 0. Else `step_train(child, build hp gain, false)` (`production.md` 1.3: `unit_add_hitpoints(child, gain)`, build time −1; at 0 **`complete_unit_without_placement`**: draw 0x24 for direction, the child stays hidden, `finish_unit_post` issues its human idle order 0x17). Not completed (unit flag 0x1, tested after the step): return. Completed: `add_fighter_to_hangar` (`hide_unit`, push at the inside head, inside count +1, outside byte 0); `queue[current] = 0xE4`, `current = (current + 1) % 5`; secondary target none; state 0. |
| 3 | Reaver family: state 4. Carrier family: the **first** inside child (list order) whose hp is below units.dat hp of 0x49 gets `unit_add_hitpoints(child, 0x80)` (+½ hp, clamped). One per frame. |
| 4 and others | nothing |

So build time 300 (Interceptor) or 105 (Scarab) frames per child (`production.md` 1.3 frame
count: finishes on frame `bt + 1`, next child created the frame after). **Interceptors are repaired
only inside, only while the carrier's secondary order is 0x3F in state 3**: a carrier that never
trained a fighter (secondary 0x17) never repairs. Shields are not handled here: they regenerate
in `step_unit_timers` (hidden units included) and are set full at each launch. Witnessed:
`cv-f25330` 25466..25474, an Interceptor docks at 9564 hp (it returned with its shields under a
quarter), is repaired +0x80 a frame inside and launches again at full hp; `cv-f27400` 27400..27450
and later, several carriers each repairing their first damaged child.

Draws per child: 0x0E, Init iscript, 0x0F at creation; 0x24 at completion.

### 1.6 Launching (`unit_select_and_launch_hangar_child`)

1. Walk the inside list from the head; the first completed child is `C0` with hp `h0`. (Read
   through an anti-tamper span, (unnamed).) None: no launch.
2. `sel = C0`; for each **later** completed child with hp **strictly greater than `h0`**,
   `sel` = it. `h0` is never updated, so this picks the last child in list order that beats the
   first one, not the healthiest.
3. `sel` an Interceptor with hp `< (units.dat hp of 0x49) / 2` (signed, toward zero; 20 hp):
   **no launch at all**, even if other children qualify.
4. Position = the parent's position; a Scarab adds `(dirvec[parent facing] × 25) >> 8` per axis
   (`flingy_direction_speed_components`) and takes the parent's facing as its direction
   (`flingy_set_direction`, before the list moves and `move_unit`).
5. Unlink from the inside list (inside −1), push at the outside head (outside +1), `move_unit`,
   `show_unit` (vision, collision tracking with **no repulse draw for an Interceptor**, active list
   second position; `unit-creation.md` 4.3), outside byte 1.

The caller then gives the child its order; that activation runs its body at its next gate, which
is the following frame unless the child is placed ahead of the walk (`kernel.md` 3.2).

Witnessed: `cv-f25330` from 25338, three Carriers on Carrier Attack (0x35 commands from 25336)
launching one Interceptor per gate each, every step exact; launches continue through
`cv-f27400` and `cv-f30440`.

### 1.7 The shared hangar step (`unit_update_hangar_target_and_check_launch_ready`)

Arguments: range `R` (pixels), path limit `L` (0 for carriers). Returns "launch now". Hold is order
0x39 or 0x3E. `T` is the order target unit.

1. Hold and moving (flingy 0x2): stop.
2. `T` present:
   - invincible or `!can_attack_unit(unit, T, detect)`: if `T` is the previous attacker clear it;
     order target unit none; go to 3.
   - else order target position = `T`'s position. If `unit_can_see_order_target` and in range `R`
     with lead, and (`L == 0` or `L > estimate_unit_path_distance(unit, target position)`): stop,
     go to 3.
   - else (out of reach): hold, or unit flag 0x08000000 (auto attack): for a human owner **drop
     the target** (previous attacker cleared if it was `T`; order target unit none) and return
     false. Otherwise move to the order target position; failure returns false; go to 3.
3. Inside + outside count 0: stop, begin next, false.
4. Order timer not 0: false.
5. Order target unit none and queue not empty: `do_next_queued_order`, false.
6. If the target is none or flag 0x08000000 is set: `update_attack_target` (`combat-orders.md`
   1.3; a no-op without 0x08000000); a carrier-family unit whose target changed retargets its
   deployed children (below).
7. Target present: unless hold, the order id is rewritten raw (no activation) to the attack form,
   0x38 carrier or 0x3D reaver. Return `can_see_order_target && in range R with lead && (L == 0 ||
   L > path estimate)`.
8. Target none: `F = unit_pick_hangar_fallback_target` (the same search as
   `pick_random_target`, `combat-orders.md` 1.2: half-size `acq × 32 + 64` (+0x40 in a bunker),
   min 0, first nonempty bucket, **draw 0x13** for a choice among 2 or more).
   - None: unless hold, order rewritten raw to 0x32/0x3A, except that 0x37 stays 0x37. False.
   - Found: unless hold, order rewritten raw to 0x38/0x3D; order target position = `F`'s
     position; unit flag 0x08000000 on the unit and its subunit field. If `L == 0` or `L > path
     estimate`: order target unit = `F`, true. Otherwise false **without storing `F`**.

**Retarget deployed children** (`unit_retarget_deployed_hangar_children`): for each
outside child from the head, sprite elevation = parent's − 1, issue immediate the child's
attack-unit order (0x40 or 0x41) on the parent's order target unit. Returning interceptors are
turned around too.

**Path limit** (`estimate_unit_path_distance`, read for this step): a unit without
the ground pathing flag (+0x191 bit 0, `unit_has_primary_pathing_flag`) measures the
straight `approximate_distance` from its position; a ground pather uses the region estimate of
`gathering.md` 2.3 (other group 0x7FFF, failed route 0x7FFE, two regions or fewer straight, else
the sum of centre-to-centre steps). Both comparisons are signed, `L > estimate`.

Witnessed: a Reaver with an empty hangar (`pvt-long`, its first gated body at frame 18471 and
every frame to 26400). With no target the step reaches 3 at once: stop, begin next, which
re-activates 0x3A (units.dat return-to-idle) with order wait 0, so the body runs every frame and
the dumps show order 0x3A, state 0, wait 0.

### 1.8 Carrier orders (carrier family)

Acquisition range: the derived `acq` of 0x48, 8 tiles (no weapons to raise it), so `R` = 256. The
carrier never fires; its interceptors do.

- **0x32 Carrier (idle), 0x38 Carrier Fight, 0x39 Hold Position**
  (`order_carrier_idle_attack_unit_or_hold_position`), gated: the step (1.7) with
  `R = acq << 5`, `L = 0`. True → launch (1.6); if a child launched: its shields = units.dat
  maximum << 8, its sprite elevation = carrier's − 1, issue immediate 0x40 on the carrier's order
  target unit, **carrier order timer = 7**. (Computer: 0x9C when the step returned false with the
  order timer 0.) Since the timer is 7 and the body runs every 9 frames, **one interceptor launches
  per gate**.
- **0x35 Carrier Attack** (`order_carrier_attack`), gated: target none → begin next;
  `!can_attack_unit` → issue immediate Move to the order target position. Else save unit flags;
  retarget deployed children; prepend 0x38 (0x39 if the current order were 0x39) on the target;
  `do_next_queued_order`; restore flags 0x8 and 0x08000000 from the saved value (the activation
  cleared them). So a commanded attack keeps 0x08000000 clear: the target is never dropped for
  range and never switched by `update_attack_target`.
- **0x37** ("Carrier Ignore" in the string table; `order_carrier_move`), gated, for
  both families: state 0 moves to the order target position (failure returns), state 1. Then the
  carrier branch is exactly 0x32's. (The reaver branch is 1.9's 0x3A body with `L = 2R`, followed
  by: order target unit present → order rewritten raw to 0x3D.) While no target is found the order
  stays 0x37 and keeps moving: it is the hangar units' attack-move.
- **0x34 Carrier Stop** (`order_carrier_stop`), gated: stop and reset; every outside
  child gets immediate 0x45; issue immediate 0x32 on the current order target unit. Witnessed by
  `cstop-f23390` (a legacy TvP, frame 23403, every frame, exact from frame 0).
- 0x36 (Carrier Attack, obscured) is `order_obscured_target` (`combat-orders.md` 1.7).

### 1.9 Reaver orders (reaver family)

- **0x3A Reaver, 0x3D Reaver Fight, 0x3E Reaver Hold**
  (`order_reaver_idle_attack_unit_or_hold_position`), gated: the step with
  `R = acq << 5` (256), **`L = 2R` (512)**. True: facing target = order target position; `dir` =
  `xy_direction(position → facing target)` (0..255). If `(u32)(facing − dir) > 1`, **order wait =
  0** (retry next frame; `orders.md` 3.3). Else, if the reaver has no cannot-attack flag and **no
  scarab in flight** (outside head none): launch (1.6); if one launched, issue immediate 0x41 on the
  reaver's order target unit, set the scarab's parent link to the reaver, **reaver order timer =
  60**. (Computer: 0x9C as for carriers.) So the facing must be exactly `dir` or `dir + 1`; with
  `dir = 255` a facing of 0 does not pass. Witnessed: `tvp-f20160` (build 9411), Scarabs fired at
  20218, 20288 and 20352, and two Reavers dying (20175 with a Scarab inside and one in
  production, 20382 with one in production), every step exact. No Reaver in the corpus is seen
  dying with a Scarab in flight.
- **0x3B Reaver Attack** (`order_reaver_attack`): as Carrier Attack without the
  retarget, prepending 0x3D.
- **0x07 Reaver Stop** (`order_reaver_stop`): stop and reset; every outside scarab
  gets immediate **0xA5** (Self Destructing: `kill_unit` at its next order step, with its Death
  animation and no damage); issue immediate 0x3A on the current target unit. Witnessed with a
  Scarab in flight by `rstop-f16790` (`tvp-long`'s game, frame 16800, every frame).
- 0x3C is `order_obscured_target`.

### 1.10 Interceptor: Strafe Unit (0x40) and Return (0x45)

**Strafe point** (`scatter_unit_spawn_position`, interceptor, point `p`, scale `k`):
`dx = rand_between(−127, 128, 0x0B) × k`, then `dy = rand_between(−127, 128, 0x0B) × k`
(`((r × 256) >> 15) − 127`). If `p.x + dx < 8` or `>= W − 7` (0x49 extents 8, 8, 7, 7), `dx = −dx`;
the same in y with `H − 7`. Then `(p.x + dx, p.y + dy)` (16-bit) clamped as the type clamp for 0x49
(`x` in `[8, W − 8]`, `y` in `[8, H − 40]`), and move there.

**0x40** (`order_interceptor_attack`), gated. `P` = parent (child +0x108).

1. `P` present and shields `< (units.dat shields of 0x49 << 8) >> 2` (2560, 10 shields): issue
   immediate 0x45, return.
2. Target none or invincible: `retaliate_against_previous_attacker` (`combat-orders.md` 1.3:
   `attack_unit` on the previous attacker, which re-issues 0x40 on it and resets the state to 0);
   if it did not, issue immediate 0x45 and return. If it did, continue with the new target.
3. Order target position = target's position.
4. `P` present and the target not in range `(acq(P) + 2) << 5` (320) **of `P`** with `P`'s lead:
   issue immediate 0x45, return. **This is the leash**: an interceptor gives up a target 320
   pixels from its carrier, measured box to box from the carrier.
5. By state:
   - 0: no `P` → `kill_unit`. Else a sound, strafe point (target position, `k = 3`), order timer
     15, state 1, continue.
   - 1: order timer not 0 → return. Else sprite elevation +2 (relative to its own), state 3,
     continue.
   - 3: if `unit_target_in_current_weapon_range` → `do_attack(unit, 5)` (`combat-orders.md` 1.5:
     draw 0x0C on a fire). Then if in range 50 with lead: strafe point (`k = 1`), state 4; else
     move to the order target position.
   - 4: **exact** within 50 of its move target → strafe point (`k = 2`), state 5.
   - 5: **exact** within 50 of its move target and move to the order target position succeeds →
     state 3.
   - others: nothing.

**0x45** (`order_interceptor_return`), gated: no parent → `kill_unit`. `q` = the
parent's position. State 0 and **exact** within 60 of `q`: state 1, and an Interceptor's sprite
elevation = parent's − 2. Not **exact** within 10 of `q`: move to `q`, return. Otherwise dock:
unlink from the outside list (outside −1), push at the inside head (inside +1), outside byte 0,
`hide_unit`, issue immediate 0x17. (An opaque-predicate span after the decrement, (unnamed), is
anti-tamper.) Docking repairs nothing; hp is repaired by 1.5 state 3, shields at launch.

Witnessed, every step exact (`cv-f25330`, `cv-f27400`, `cv-f30440`): the strafe states 0, 1, 3,
4 and 5 with their 0x0B draws and the fires in state 3 (dozens of attack runs per window), the
shield-quarter return (25466) and Return's docking (from 25405). Which of the other return
causes (leash, lost target) and whether a retarget of deployed children occur in these windows
was not singled out.

**When the carrier's target or the carrier dies.** A dead target is cleared from the carrier and
every interceptor by `remove_references`; each interceptor retaliates or returns (step 2), and the
carrier picks a new target by 1.7 and retargets the deployed children when 0x08000000 is set. A
dead carrier orphans its children (`death.md` 1.6: parent link none, death timer
`rand_between(15, 45, 0x27)` per outside interceptor in list order). An orphan in 0x40 skips steps
1 and 4 and keeps strafing (state 3 to 5) until its death timer, or until it is in state 0
(`kill_unit`) or switches to 0x45 (`kill_unit` at once). Witnessed: `cv-f27400` 27516, a Carrier
dies with eight Interceptors in flight, which die 17 to 44 frames later (27533..27560);
`cv-f30440` 30505 and 30512, two Carriers with sixteen in flight; 30702, a Carrier dies with an
Interceptor in production, killed with it; 30461, an Interceptor shot down while its Carrier
lives (unlinked from the outside list). All exact.

### 1.11 Scarab: Strafe Unit (0x41)

`order_scarab_attack`, **every frame**. `T` = order target unit.

- **State 0**: `unit_shorten_death_timer(90)` (set if 0 or 90 is smaller); no-collide
  set; order timer 7; `T` present → `unit_update_move_target_unit(T)`, state 2; else move to the
  order target position, state 2 on success. Return.
- **State 2**: order timer 0 → no-collide cleared, state 3. Then as state 3.
- **State 3**: `T` present: within 0x100 of `T` and `T` moving → intercept (1.2); else
  `unit_update_move_target_unit_if_ready(T)`; then "there" = within `inner splash[0x52] >> 1`
  (10) of `T`. `T` none: "there" = reached is not 0. There: order target position = own position,
  animation 0x0D inline, state 6.
- **State 6**: signal bit 1 → unit flag 0x80000000, `kill_unit`.

Iscript 160 SpecialState1: `UseWeapon(0x52); SignalOrder(1)`. The bullet appears at the order
target position (the scarab's own), keeps `T` as its target unit, and has the **Reaver** as parent
(`weapons.md` 1.4 step 4; none if the reaver died). Weapon 0x52: behaviour 5, effect 3 enemy splash
20/40/60, 100 + 25 per level of upgrade 0x23, ground only. The signal is set in this frame's call;
the kill happens in the next frame's body (the state 6 test is not reached in the same call).

**Duds.** The scarab dies by its death timer 90 frames after its first body (`kill_unit` from
`step_unit_timers`, Death animation, no damage) if it never gets there. A target that becomes
invisible to the owner beyond 0x1C0, with the scarab standing at its move target, makes
`unit_update_move_target_unit_if_ready` begin next: that is the Scarab's units.dat return-to-idle
order, **0x41 itself** (not 0x17), activated with no target and state 0. The same call then
reads the order target unit again and measures the "there" test
against it with `unit_is_within_distance_of_unit`. With the new 0x41 active the
target is null, and the engine cannot know the game's outcome there, so it marks it. If the new
order did not activate (the order was not interruptible), the kept target is measured. The
engine measures the re-read target and marks only the null case. A target
that dies is cleared, and the scarab detonates when it reaches its last move target.

### 1.12 Nukes

| Order | Unit | Function | Address | Class | Read |
|---|---|---|---|---|---|
| 0x7C Nuke Train | Nuclear Silo | `order_nuke_train` | | every frame | full |
| 0x7E Nuke Paint | Ghost | `order_nuke_paint` | | gated | full |
| 0x7F Nuke Unit | Ghost | `order_nuke_unit` | | gated | full |
| 0x80 Nuke Ground | Ghost | `order_nuke_ground` | | gated | full, launch tail |
| 0x81 Nuke Track | Ghost | `order_nuke_track` | | before the disabled test, every frame | full |
| 0x7D Nuke Launch | Nuclear Missile | `order_nuke_launch` | | gated; every frame while hidden | full except local messages |

- **0x7C**: the missile is trained by secondary 0x26 (`production.md` 1.3; finished 0x0E is
  hidden). State 0: secondary target (the missile in training) present → silo +0x128 = it, its
  related unit = silo, state 1. State 1: +0x128 none → state 0; completed → silo +0x130 = 1
  (ready), state 0.
- **0x7E**: target unit → issue immediate 0x7F on it; else issue immediate 0x80 at the point.
- **0x7F**: target none → stop, begin next. Else order target position = target's position, then
  0x80's body.
- **0x80**: facing target = order target position. A unit with AI within three times
  `sight × 32` of it: `ai_try_cloak_for_nuclear_strike` (not cloaked, a cloaking
  tech other than 0x2C that `check_tech_use_requirements` allows → `start_cloaking`; the cloak
  itself not staged). Not **exact** within `sight × 32` of it (`get_sight_range(unit, 0)`):
  `unit_update_move_target_position_if_ready`, return. Else stop;
  unless facing within ±1 of `dir` (`(u32)(facing − dir + 1) <= 2`) or the facing target is the
  position, return. Silo = the first of the player's units (player list order) that is 0x6C with a
  ready nuke (`find_player_nuclear_silo_with_nuke`). None: begin next. Else: missile
  `N` = silo +0x128; silo +0x128 and +0x130 cleared; a sound; issue immediate 0x7D to `N` at the
  ghost's order target position; `N` related = ghost; sprite direction index 0; `show_unit(N)`
  (an air mover: a 0x25 repulse draw if the slot never had one, `unit-creation.md` 7
  *(inferred)*); ghost related = `N`; issue immediate 0x81 to the ghost at its own position;
  the ghost's button set becomes 0xED (`unit_set_buttons_if_allowed`).
- **0x81**: state 0: animation 0x0D (SpecialState1) inline; a lone sprite 0xE7 at `N`'s order target position with
  the ghost's player, kept at ghost +0x128, elevation ghost + 1, visibility point updated; state 6.
  State 6: when related is none or its order state is 5: queue the return-to-idle order if the
  queue is empty, begin next clearing 0x1000, button set = the unit id, animation 0x0C
  (WalkingToIdle) inline, the dot's Death animation and +0x128 cleared, then
  `ai_try_retreat_to_nearest_town_region` (a ghost with AI outside a town region moves to the
  nearest one; `scn-ai-nuke` 534). The ghost's death does the same to the dot (`death.md` 1.5).
- **0x7D** (missile): with order state below 5 and no related unit (the ghost link was cleared):
  `kill_unit`. State 0: a sound; move to `(x, 14)` (14 = 0x0E's top extent); order timer 90;
  state 1. State 1: timer ≤ 45 or reached → local launch messages, state 2. State 2: timer 0 or
  reached → `hide_unit` (the missile goes to the hidden list, where 0x7D runs every frame before
  the gate, `orders.md` 1.7), ghost related = missile, stop, state 3. State 3: not moving →
  animation 0x15 (WarpIn: two `Wait(125)` then `SignalOrder(2)`), state 4. State 4: signal 2 →
  clear it; `move_unit(max(tx, 7), max(ty − 320, 14))`; direction 0x80; move to the target;
  `show_unit`; state 5. State 5: **exact** within 10 of the move target → order target unit =
  itself, animation 0x0D inline (`CastSpell` with weapon 0x1F, `SignalOrder(1)`), state 6, then
  the state 6 test: signal 1 → clear it, `kill_unit_without_death_animation`.

The animation in state 5 is 0x0D (SpecialState1), whose `CastSpell` fires the order's weapon 0x1F;
its splash is effect 5, whose damage is `weapons.md` 1.5. The missile's whole path, the dot, the
ghost's button sets and the splash are witnessed frame by frame in `tvb6-nuke` (a silo readied at
27028, a launch at 28531, the track's end at 28873 and the detonation at 28944), and at 100-frame
dumps to 31300 in `tvb6-long`. The silo state (+0x128, +0x130) is compared with the units; the
ghost's dot is read from its +0x128 as a lone sprite pointer.

`link_building_to_addon` would hand a silo's missile to the new owner, but tests the wrong unit
(`construction.md` 1.6.3): a missile keeps its owner when its silo is taken over.

### 1.13 Powerups and capture the flag

A powerup is a type with units.dat flag 0x800 (`unit_is_single_entity_type`): the
Uraj and Khalis crystals (0x80, 0x81), the Flag (0xD7), the Young Chrysalis, Psi Emitter, Data
Disc and Khaydarin crystal (0xD8 to 0xDB), and the mineral chunks and gas containers (0xDC to
0xE3, not invincible). Each idles on Powerup (0x61). Its home (+0x128) is its position when it is
completed (`finish_unit_post`, which issues 0x61 again after the player kind's idle order); its
carrier is +0x130. A worker's +0x144 holds 4 while it carries one, its +0x108 the powerup.

| Order | Unit | Function | Address | Class |
|---|---|---|---|---|
| 0x61 Powerup | a powerup | `order_powerup` | | gated; every frame while hidden |
| 0x11 (flag dropped) | Flag | `order_power_up_unknown` | | gated; every frame while hidden |
| 0x99 CTF COP Init | flag beacon | `order_ctf_cop_init` | | gated |
| 0x9A CTF COP Idle | flag beacon | `order_ctf_cop_idle` | | gated |
| 0x9B CTF COP Idle 2 | flag beacon | `order_ctf_cop_idle2` | | every frame |

- **Pickup** (0x61, and the start of 0x11): a hidden powerup is shown. The taker is the first
  unit of the border query within ±0x18 of it (`find_unit_in_adjacent_square`) that
  is a completed worker, not burrowed, not a hallucination, carrying no powerup, and for a Flag
  not of the flag's player. None: return. A taker carrying minerals or gas loses them: the cargo
  images go and +0x144 is 0, its resource count left as it was. Then the powerup is hidden and
  gets 0x17, its carrier is the worker, and the worker's sprite gets the carried image above its
  main image at (0, 0), direction index 0: 0x3BE and 0x3BF for the crystals, else the powerup's
  id + 0xB1 (0x188 for the Flag). A player-colour image (draw function 0xE) takes the powerup's
  player as its parameter; then image flag 0x80 and the special overlay offset. Worker +0x144 |=
  4, +0x108 = the powerup. No draw.
- **0x11** runs the pickup, then, whatever it did: order state 0 → 1 with
  `remaining_build_time` 0x151 and return; else a non-zero time counts down and returns; else the
  flag moves home and gets 0x61. A pickup inside 0x11 still writes state 1 and 0x151 onto the
  flag, now hidden on 0x17.
- **Drop** (`drop_powerup`), for a worker whose +0x144 is non-zero with neither
  resource bit: the cargo images go; the point is the worker's position if its tile has some flag
  and is not occupied (`pixel_tile_matches_flag_masks(x, y, !0, 0x08000000)`) and the powerup's
  type fits there, else the powerup's home; `find_unit_placement_near_point` with the map's
  bounds and no terrain fallback, which leaves the point as it is when it fails; `move_unit`;
  0x11 for a Flag put down where the worker stood, else 0x61; carrier, +0x144 and +0x108 cleared.
  The powerup stays hidden until its order shows it, on the hidden step of the next frame. Callers:
  `kill_unit` first of all, `unit_death_cleanup` after the secondary order's clear,
  `unit_changing_player` last, for a flag carrier given to the flag's player or to a slot of 8 or
  more, and Drone Build (0x1A) after the cost is spent, which puts the powerup home again
  (`move_unit`, its order as the drop left it) once the morph or the Extractor branch is done.
- **`unit_remove_cargo_and_carrier_state`**, for a worker with +0x144 non-zero: the
  cargo images go, a carried powerup is killed without its death animation, +0x144 and +0x108
  cleared; the powerup's +0x130 and the resource count stay. Trigger Kill and Remove reach a
  carried powerup (a location's walk takes it nested, after a transport's passengers) and, for a
  powerup with a carrier, do this to the carrier instead of killing it.
- **0x99**: below 600 elapsed game seconds, nothing. Then card 0xE4, then the Flag is made on the
  beacon (`create_unit`, `show_unit`, `complete_unit_without_placement`; the Flag's direction is
  fixed, so no draw beyond the creation's); if it cannot be made, the next run tries again. Then
  0x9A.
- **0x9A**: every unit of the border query over the beacon's collision box, in order: another
  player's Flag lying there is killed without its death animation; the beacon's own player's
  worker carrying a Flag delivers it (`unit_remove_cargo_and_carrier_state`). Allies count as
  others. The beacon makes no new flag. Then order wait 15. The capture messages and sounds are
  local.
- **0x9B**: the Build command accepts it while elapsed seconds are at most 0x258, from a flag
  beacon, checks the placement at the tile as for a landing, and issues it at the tile's centre.
  The order checks again, invisible units included; if the spot takes the beacon it moves there
  (collision tracking ended and begun around `move_unit`) and takes card 0xE4. Either way 0x99.
- **Vision**: a unit carrying a Flag, a transport with one aboard, and a Flag on 0x11 reveal to
  every player (`vision.md` 1.5), and a Flag carrier is detected by every player.

The scenario `ctf` witnesses the flags' making, two pickups, a delivery, a drop by a trigger's
Kill Unit, the return timer and the return; `powerups` witnesses 0x9B, the Drone's drop, a
pickup by a worker carrying minerals (the Khalis Crystal's image), and the whole-map Kill Unit
reaching a carried crystal; `powerup-triggers` witnesses a change of owner dropping a flag (to
the flag's player and to player 11) and Remove Unit at Location reaching a carried crystal. `ctf-game`
witnesses a Capture the Flag game's beacons, placed at the start (`game-start.md` 2.2), and
its capture ending in the loser's defeat.

## 2. State

Per unit, written here: mine count (+0x108, Vulture family); hangar heads, counts and child links
(1.4); silo missile and ready (+0x128, +0x130); ghost nuke dot (+0x128); missile and ghost related
(+0xC0); order state, timer, wait, target and signal; unit flags 0x10, 0x800, 0x1000, 0x200000,
0x08000000, 0x80000000; sprite flag 0x40, sprite id and elevation; death timer (scarab); secondary
order state and target (Train Fighter); build queue and current slot.

Per game: none beyond the revealer list (`kernel.md`). The acquisition search buckets are scratch.

## 3. Ordering and RNG

### 3.1 Draws

| Source | Where | When |
|---|---|---|
| 0x0E, iscript, 0x0F | `create_unit` | each sweep, mine and fighter creation (`unit-creation.md` 2) |
| 0x24 | `finish_unit_pre` | every sweep, mine and completed fighter (all can turn, direction 32); the mine's is then overwritten |
| 0x0B | `scatter_unit_spawn_position` | two per strafe point, x then y: interceptor states 0 (×3 scale), 3→4 (×1), 4→5 (×2) |
| 0x13 | `unit_pick_hangar_fallback_target` | a hangar step with no target that finds 2 or more candidates in the first bucket |
| 0x0C | `do_attack_main` | each interceptor fire |
| 0x27 | `unit_clear_hangar_children` | per interceptor in flight when its carrier dies (`death.md` 1.6) |
| 0x25 | `show_unit` of the nuke | first time the missile's slot is shown *(inferred)* |
| iscript | burrow, unburrow, SpecialState1, WarpIn, the activation run to idle | inline steps; none of the scripts named here contains a random opcode, except what the bullets' and lone sprites' scripts may hold (not checked) |

No draw in: Place Scanner and Scanner apart from creation, Place Mine apart from creation, the mine
body, its target search and intercept, Sap Unit and Location, Train Fighter apart from creation,
launching, the hangar step apart from 0x13, Return, the scarab body, any nuke body. None of the
weapons fired here (6, 0x36, 0x52, 0x1F) has a miss roll (behaviour 5).

### 3.2 Order within a frame

- The sweep is created in pass 9 and stepped in pass 14 of the same frame; it reveals at once and
  in pass 7 of refresh frames; it detects through every later detection pass.
- A mine, launched child or nuke is shown onto the active list at the second position; its first
  body runs this frame only if the walk has not passed that position.
- Mine, sap and nuke detonations run their weapon's script inline from the order body, before the
  unit's own iscript step; the bullet is then stepped in this frame's bullet pass.
- The scarab's kill comes one frame after its weapon; the mine's, sap's and nuke's in the same
  call.

## 4. Observability

- The mine count, hangar lists (order matters: launch selection, repair and retarget walk them),
  counts, outside byte, secondary state 3 and silo ready flag are synced state.
- The hangar step rewrites order ids raw (0x32 ↔ 0x38, 0x3A ↔ 0x3D) without activation: the order
  id changes with no wait, state or flag reset.
- The sweep's lifetime is set only by its script's waits; it has no death timer.
- Kill counts: mines and Infested Terrans credit themselves; scarabs credit the Reaver.

## 5. Limits and failure

- Creation failure (unit pool, sprite pool, or extents off the map) of a sweep or mine shows a
  local error and ends the order with no spend and no mine used. A failed fighter creation retries
  every frame (state 1), already paid.
- A hangar launch refuses when the chosen interceptor is under half hp even if a healthy one is
  inside (1.6 step 3).
- The scarab is bounded by its 90-frame death timer; the sweep by its script; the mine's chase by
  576.
- `unit_hangar_child_count` adds two `u8` counts in 8 bits; with stock capacities it cannot wrap.

## 6. Differences from OpenBW (1.16.1)

- **0x37**: SC:R runs a move-then-engage body for both families; OpenBW errors ("CarrierIgnore2")
  and has no reaver branch for it.
- **Reaver facing test**: SC:R requires `facing − dir` (raw 0..255, unsigned) to be 0 or 1; OpenBW
  compares direction indices (`>> 3`) signed with `<= 1`, accepting any lower index. Different
  results whenever the reaver faces "behind" the target direction.
- **Hangar step**: SC:R drops an out-of-reach target for hold or auto attack only for human owners
  (computer owners with flag 0x8 move); OpenBW drops when hold or ready-to-attack. SC:R measures
  launch range with `unit_target_in_range` (lead), OpenBW adds `unit_target_movement_range`
  (probably the same lead *(inferred)*). The fallback found beyond the path limit is not stored in
  SC:R; OpenBW the same.
- **Nuke Paint**: OpenBW issues Nuke Unit targeting the ghost itself; SC:R targets the painted unit.
- **Nuke silo search**: SC:R walks the player list via `find_player_nuclear_silo_with_nuke`
  (compatibility check off); OpenBW the same order. Matches.
- **Scarab**: OpenBW calls the 90 frames a remove timer; SC:R shortens the death timer. OpenBW's
  "is at target" for a target unit uses `inner / 2` with the same box test. Matches otherwise.
- Matching: Place Mine and Vulture Mine state by state (the 0xC1 hover filter, 576 and 30, the
  re-burrow on loss), the scanner order and clamp, Scanner's signal 4, Train Fighter including the
  hangar repair of +0x80 per frame, launch selection (including the `best_hp` quirk and the
  half-hp refusal), Carrier Attack and Stop, Reaver Attack and Stop, Interceptor attack (shield
  quarter, leash `acq + 2`, strafe draws with source 11 and scales 3, 1, 2, the 15-frame timer and
  +2 elevation) and Return (60, 10, −2 elevation), Nuke Train, Launch, Track, and Sap Unit and
  Location (OpenBW `order_SuicideUnit`/`order_SuicideLocation`: 4, 0x100, outer splash of 0x36;
  OpenBW names flag 0x80000000 `lifetime_expired`).
- **Place Mine state 0**: SC:R advances to state 1 only when the move target was set (it fails
  only through the computer hook); OpenBW always advances.

## 7. Design notes

- The sweep is a pure timer plus a revealer entry: store `(player, position, created frame)` and
  derive reveal, detection and removal frames from 1.1; it never touches the finder.
- A burrowed mine in state 3 is a periodic nearest-enemy query of radius 96 every 9 frames; it is
  the common cost of mine fields. A spatial early-out must keep the nearest-unit tie-break and the
  predicate order.
- Hangar lists are tiny (≤ 10); keep them as small inline arrays in the parent's unit-specific
  block, preserving head insertion order.

## 8. Open questions

- Which command order the attack-move button gives carriers and reavers (0x37 is the candidate;
  `commands.md` 4.3 rewrites 0x08 to the units.dat attack-move column, 0x32 and 0x3A).
- Resolved: `estimate_unit_path_distance`, the reaver's path limit (1.7).
- `spell_order_is_invalid` can skip the mine's `CastSpell`: owned by `spells.md`.
- What unit flag 0x80000000 (OpenBW `lifetime_expired`) changes beyond `order_die`'s
  hallucination test (set by sap, scarab and self-destruct weapons).
- Whether weapon 6's bullet hits in the detonation frame (its flingy's Init script).
- The local messages in nuke launch state 1 are assumed UI only.
- A mine triggering on a burrowed unit, which no corpus replay shows, is witnessed by the scenario
  `mine-burrowed` (`docs/scenarios.md`).
  Since witnessed: sweeps ending (`polestar-f14095` 14148, `tvz-f15530` 15535, `yamato-f46390`
  46515, and whole games); a reaver's facing retry (`mix-f9495` 9510, `tvp-f20160` 20215); a
  Reaver dying with a Scarab in flight (`scarab-f10100`); Carrier Stop recalling Interceptors
  (`cstop-f23390`). (The interceptor launch cadence and its 0x0B draws: `cv-f25330`.)
