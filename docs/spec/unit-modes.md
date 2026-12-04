# Unit modes: transports, bunkers, nydus, burrow, siege, cloak

The orders and state that move a unit into and out of a mode: loaded into a transport or bunker,
traveling through a Nydus Canal, burrowed, sieged, cloaked, cloaked by an Arbiter. It extends
`orders.md`: the queue, activation, the gate (a gated body runs once every 9 frames for a unit
left alone), the hidden pass and the dispatch tables are that spec's and are not repeated. The
command side (unload, burrow, siege, cloak, stim) is `commands.md` 4.6, 4.7 and 4.10; detection,
the invisible list and the pass-11 cloak transitions are `vision.md` 1.8 and 1.9; the draw-function
transitions are `sprites.md` 6.3 and 6.4; a dying transport or passenger is `death.md` 1.5.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*. **Witnessed** by `tests/replay_run.rs` on Pole Star (`polestar-f4595`, every frame
4595 to 4800): three Marines right-clicking a Bunker under construction get Follow (the Bunker
cannot be entered until completed, 1.2), then entering it once complete: Enter Transport walking to
the Bunker, the load of 1.3 with the move onto the Bunker, the hidden pass's switch to Bunker Guard
(1.6), and Bunker Guard's idle timer. Other witnesses are named where they apply. Addresses are
for that executable; function names are the Binary Ninja database's. Order ids, unit ids, image
and sprite ids and flags are hex as the game uses them; names follow
`crates/broodling-rules/src/generated/orders.rs`, with OpenBW's name in parentheses where it
helps. Scope: melee games with human players; computer-AI branches are named here and specified
in `computer-ai-abilities.md` 4.

"Begin next" is `unit_begin_next_queued_or_idle_order` (`orders.md` 1.4), "begin next clearing" the
`_clearing_flag_1000` variant. "Issue immediate X" is `orders.md` 1.3 (order flag 1; tail trim with
`clear` true; append; `do_next_queued_order`, which activates the **queue head** and does nothing
while unit flag 0x1000 or 0x2000 is set). "Queue X" is `issue_order_without_target(.., clear
false)`. "Prepend X → u" is `prepend_order_targeting_unit` (the target's position is taken at
activation). "Within d of u" is `unit_is_within_distance_of_unit` (the box-gap test of `vision.md`
1.8). "Inline animation A" is `unit_set_iscript_animation(unit, A, 1)`, which steps the script once
at once (`iscript.md` 6.1) and so may draw. "Facing toward direction d" is
`flingy_set_facing_target_toward_direction32`: facing target =
`((v.x * 16) + exact.x) >> 8`, `((v.y * 16) + exact.y) >> 8` with `v` entry `8d` of the 256-entry
direction table, stored only if it changed. "Aligned" is `unit_is_aligned_with_move_waypoint`:
facing target equals the position, or the facing direction equals the direction from
the position to the facing target.

## 1. Contract

### 1.1 The orders

| Id | Name (OpenBW) | Class | Body | Interruptible |
|---|---|---|---|---|
| 0x2F | Enter Nydus Canal | gated | `order_enter_nydus_canal` | 1 |
| 0x5C | Enter Transport | gated; hidden: before the gate | `order_enter_transport` | 1 |
| 0x5D | Pick Up (PickupIdle) | gated | `order_transport_idle` (`orders.md` 1.6.8) | 1 |
| 0x5E | Pick Up (PickupTransport) | gated | `order_load_unit_transport` | 1 |
| 0x5F | Pick Up (PickupBunker) | gated | `order_load_unit_bunker` | 1 |
| 0x60 | Pick Up (Pickup4) | gated, active and hidden | `order_load_unit_ai` (computer only) | 1 |
| 0x6F | Unload | gated | `order_unload` | 1 |
| 0x70 | Move Unload | gated | `order_move_unload` | 1 |
| 0x05 | Bunker Guard | gated, hidden only | `order_bunker_guard` (`combat-orders.md` 1.7) | 1 |
| 0x74 | Burrow | gated | `order_burrow` → body | **0** |
| 0x75 | Burrowed | gated | `order_burrowed` | **0** |
| 0x76 | Unburrow | gated | `order_unburrow` | **0** |
| 0x62 | Siege Mode | every frame | `order_siege_mode` | **0** |
| 0x63 | Tank Mode | every frame | `order_tank_mode` | **0** |
| 0x18 | Nothing (NothingWait) | none | no body: the turret's order while its tank changes mode | **0** |
| 0x6D | Cloak | secondary, every frame, active and hidden | `order_cloak` | 1 |
| 0x6E | Decloak | secondary, every frame, active and hidden | `order_decloak` | 1 |
| 0x83 | Cloaking nearby units | secondary, every frame, active and not disabled | `order_cloaking_nearby_units` | 0 |

Interruptible is the orders.dat column; 0 sets unit flag 0x1000 at activation, which makes every
"issue immediate" queue its order without activating it until a body runs "begin next clearing".

### 1.2 Passenger storage

- **Slots.** A transport holds up to 8 passenger slots: `u16` at unit +0xF4 + 2·slot, plus, only
  when the configured unit pool is above 1700 (`get_configured_unit_pool_capacity() > 0x6A4`, the
  extended limit), two high bits per slot in the `u16` at +0x1C2 (bits `2·slot`, `2·slot + 1`).
- **A passenger is referenced by its unique id**, `(slot index + 1) | generation << 11` (`<< 13`
  with the extended limit), the generation being unit byte +0xE9 (`unit_unique_id`).
  A slot **resolves** (`unit_from_unique_id`) to the unit only if the id is not 0, the
  generation matches, and the unit is neither removed nor in Die with order state 1
  (`unit_is_removed_or_death_state1`). An unresolved slot counts as free everywhere.
- **The passenger** points back through its related unit (+0xC0) and carries unit flag 0x40 (in a
  transport) and, in a bunker, 0x20.
- **Space.** `unit_can_enter_transport(p, t)` is true when: `t` is completed and not
  disabled; `p` is not burrowed (flag 0x10); same owner; if `t` is a building, `p` is Terran
  (`unit_race` 1) with space required ≤ 1; and `space_required(p) <= space_provided(t) - S`, unsigned,
  `S` the sum of `space_required` over the resolving slots `0 .. space_provided(t) - 1`. Hallucinated
  passengers are not excluded here.
- **Can carry** (`unit_can_transport_units`): not a hallucination; Overlord (0x2A) only
  with upgrade 0x18 (Ventral Sacs) at level ≥ 1; `space_provided` not 0. So Dropship 0x0B, Shuttle
  0x45, Overlord 0x2A (8 each), Bunker 0x7D (4).

### 1.3 Loading (`load_unit_into_transport(p, t)`)

Called only from Enter Transport (1.5.1) and the computer's 0x60.

1. Slot = the first slot `0 .. space_provided(t) - 1` that does not resolve.
2. A load sound (local). Clear `p`'s AI town-repair link. `p.related = t`. Store `p`'s unique id
   in the slot (and its high bits).
3. Flag 0x40 set (`unit_set_in_transport`).
4. **`hide_unit(p)`**: every active unit's references to `p` are cleared and queued
   orders targeting it removed (`remove_references(p, 0)`, `death.md` 1.7), bullets' targets,
   selections, **`end_collision_tracking`** (it leaves the unit finder), `reset_unit_movement`,
   unlink from the active list and insert at the **second position** of the hidden list, sprite (and
   a subunit's sprite) hidden.
5. Inline animation 0x0C (WalkingToIdle).
6. *(An obfuscated span, (unnamed) to (unnamed), read as anti-tamper code.)*
7. **A landed building (bunker) only:** `p` flags: 0x20 set, 0x20000 (can move) cleared, and
   `reset_unit_movement`. If `p` has a subunit of a subunit type, that subunit is moved to `t`'s
   position and gets the same flags; otherwise `p` itself is moved to `t`'s position (`move_unit`).

**A passenger of a Dropship, Shuttle or Overlord is not moved.** It stays at the position it was
loaded from, and nothing moves it while the transport flies; it is placed only at unload (1.4).

Step 4 clears the transport's own order target when that target is the passenger, which is how
the transport leaves 0x5E/0x5D (1.5.2).

### 1.4 Unloading one passenger (`try_unload_unit(p)`)

`t = p.related`. Fails, changing nothing, if `t` is null, or `t` is not a landed building and its
**order timer** (+0x70) is not 0, or `t` is disabled. Then:

1. **Position** (`find_transport_unload_position`): `move_unit(p, t's position)` (still
   hidden), then the near-point search of `placement.md` 1.4 from `t`'s position with default bounds
   and no fallback. The ring search's region-group test (`placement.md` 1.6 step 3) therefore uses
   the region under the transport. **On failure return false; `p` has already been moved onto the
   transport's position** and stays there, hidden.
2. `t`'s order timer = 15. `move_unit(p, out)`, and its subunit to `out` if any.
3. Run to idle (`unit_reset_unbreakable_iscript`, `orders.md` 1.4 step 9).
4. **`remove_unit_from_transport(p, false)`**: find `p`'s slot by unique id; an unload
   sound (local); **`show_unit(p)`** (`placement.md` 1.10: vision, visibility, finder insert,
   movement reset, hidden → active list); then the slot (and high bits) cleared, `p.related` null,
   flag 0x40 cleared, then `unit_clear_flag_0x20_and_reset_movement`: flag 0x20
   cleared, flag 0x20000 assigned from units.dat special ability flag 0x08000000
   (`unit_sync_flags_from_units_dat`, which changes no other bit), and
   `reset_unit_movement`; the same on a subunit-type subunit, whose 0x40 is left alone. Note
   `show_unit` runs while 0x40 and 0x20 are still set. The slot is the first of
   `0 .. space_provided` holding `p`'s unique id.
5. Issue immediate the return-to-idle order (0x9C for a unit with AI).
6. **Unless `t` is a landed building:** Reaver (0x53): order timer = 30. Anyone else: ground
   cooldown = `unit_weapon_cooldown(p, ground weapon)` if it has one (`unit_ground_weapon_id`: 0x82,
   none, for an unburrowed Lurker), air cooldown likewise for the units.dat air weapon, spell
   cooldown = 30. `unit_weapon_cooldown` (`unit-timers.md` 3.7) makes no draw.

Callers: the Unload command (`commands.md` 4.10), a dying bunker (`death.md` 1.5 step 3), and
`order_unload` (1.5.5), which repeats steps 1 to 6 inline.

So passengers leave **one per 18 frames** from a Dropship, Shuttle or Overlord left alone: the
timer is 15 after each unload, timers step before orders, and the gated body next sees it at 0 on
its second gate.

### 1.5 Transport order bodies

#### 1.5.1 Enter Transport (0x5C), the passenger

`T` = order target unit.

1. `T` null, or not `unit_can_transport_units(T)`, or not `unit_can_enter_transport(self, T)`:
   begin next.
2. State 0 and `T`'s order is not 0x5E: if `T` can move (flag 0x20000), prepend 0x5E → self on `T`
   and activate `T` (`do_next_queued_order`); then state 1. (While `T` runs 0x5E for some other unit,
   state stays 0 and this retries each gate.)
3. Facing target = `T`'s position. `unit_update_move_target_unit_if_ready(self, T)` (movement).
4. Within 1 of `T`: **load** (1.3), tail call.

A Bunker cannot move, so a unit entering one walks to it by itself. Loading happens from the
passenger's own gated body, so up to 8 frames after contact.

#### 1.5.2 Pick Up (0x5E), the transport

`P` = order target unit.

1. `P` null, or `P` has AI and its order is not 0x60: begin next.
2. State not 0: nothing (only transports with AI reach state 1).
3. Not `unit_can_enter_transport(P, self)`: begin next.
4. Order timer not 0: return. Order timer = 7.
5. Not within 1 of `P`: `set_unit_move_target_unit(self, P)`, return.
6. Within 1: `stop_moving_and_reset_target_waypoint`; if `P`'s order is neither 0x5C nor 0x60,
   issue immediate 0x5C → self on `P`. Then a transport without AI prepends 0x5D → `P` and
   activates it; one with AI sets state 1 and waits for `P` to board (`aud-4692-f22200`).

0x5D (`orders.md` 1.6.8) prepends 0x5E → `P` again on its next gate while `P` can still enter, so a
human transport alternates 0x5E and 0x5D every gate until `P` is loaded, when `hide_unit` clears its
target (1.3 step 4): a 0x5E with no target begins next (idle 0x5D, no target), a 0x5D with no target
does nothing. The order timer of 7 expires before each 9-frame gate.

#### 1.5.3 Pick Up (0x5F), a bunker

If the order target exists and can enter this bunker: issue immediate 0x5C → bunker on it. Then
begin next, always.

#### 1.5.4 Pick Up (0x60), a unit with AI

The passenger side of the AI's loading (`order_load_unit_ai`): it finds a transport,
sends it 0x5E, boards it within 1 and issues it 0x70; `computer-ai-abilities.md` 4.

#### 1.5.5 Unload (0x6F)

1. Not a landed building and order timer not 0: return.
2. For slots 0..7 in order: if the slot resolves to `p`, note that a passenger was seen and run the
   unload of 1.4 on `p` inline, recording success. **A non-building transport stops after the
   first passenger seen**; a bunker tries every slot.
3. No passenger seen: begin next.
4. The last attempt failed: begin next (the order ends; the passenger stays loaded, moved onto the
   transport), except a transport with AI that is not a landed building, which calls
   `redirect_ai_transport_after_failed_unload` (`computer-ai-abilities.md` 4) and
   returns.
5. The last attempt succeeded: a bunker begins next; a transport returns while any slot still
   resolves, else begins next.

"Last attempt" is the last slot that resolved; an empty slot leaves the result as it was. A bunker
therefore empties in one call, in slot order, each passenger getting its own search with the
previous ones already placed, and always begins next after it. Witnessed: Marines leaving a
Bunker on Unload All, Pole Star frame 11985 (`polestar-long`).

#### 1.5.6 Move Unload (0x70)

1. State 0 with a target unit: order target position = that unit's position, target unit cleared,
   state 1.
2. `unit_position_in_range(self, 16, target)` (`approximate_distance` between the exact
   position and the target `<< 8`, then `>> 8`, `<= 16`): prepend 0x6F and activate. Return.
3. Otherwise `set_unit_move_target_position(target)`. A transport without AI stops here; one with
   AI may prepend 0x6F early (`computer-ai-abilities.md` 4).

Prepending uses `prepend_order_without_target` (target (0, 0) and none, fog type
0xE4). Witnessed: `tvp-long` 24251 and `mix-long` 27085 (Shuttles), exact to 28900 and 33400.

### 1.6 While loaded

A passenger is on the hidden list (`orders.md` 1.7): each frame its movement state machine, its
timers (cooldowns, energy, cloak upkeep, status effects all advance), its main order with no
disabled test, its secondary orders 0x3F, 0x6D, 0x6E, and its iscript.

- **Its order.** It is loaded while running 0x5C (or 0x60). The hidden pass maps 0x03, 0x04, 0x16
  and 0x5C before the gate to issue immediate **0x05** (Bunker Guard) if flag 0x20 is set, else
  **0x17**. The load happens during the active pass and the unit was inserted into the hidden list,
  so the mapping runs in the same frame's hidden pass. 0x17 then does nothing; 0x05 is
  `combat-orders.md` 1.7.
- **Its position** does not change (1.3).
- **Cloaked passengers.** The hidden pass zeroes the effect count of units with invisibility flags
  and the secondary 0x6D adds one back, so a cloaked Ghost stays cloaked, on the invisible list, and
  pays upkeep while carried.
- **Irradiate** in a transport damages every passenger (`unit-timers.md` 3.5). **Disruption Web**
  clears each passenger's cannot-attack flag with the transport's (`step_units`).
- **Death and ownership:** `death.md` 1.5 step 3 (a passenger is forced out onto the transport's
  position; a dying Bunker tries `try_unload_unit` on each passenger, any other transport kills
  them), `weapons.md` 1.9 (a transport killed by damage kills its passengers first), `death.md` 1.8
  (`set_unit_player`).

### 1.7 Bunkers

- **Who may enter:** a Terran unit with space required ≤ 1 (1.2): Marine, Firebat, Ghost, SCV, Medic
  and their heroes; up to 4 by space.
- **Inside:** moved onto the bunker's position, flag 0x20, cannot move (1.3 step 7); order 0x05 (1.6).
  Bunker Guard fires only for the Marine, Ghost and Firebat families. Range: weapon range +0x40 in a
  bunker (`get_attack_range`), acquisition +2 tiles, the bunker used as the attacker for
  retaliation, and the muzzle-flash lone sprite (lone sprite 0x17A, 16 directions, for the Firebat
  family 0x20/0x0A, else 0x179, 8 directions; at the passenger's position plus the bunker main
  image's overlay offset; elevation +1; created) are all
  `combat-orders.md` 1.2 and 1.5.
- **Exits:** Unload all empties it in one call (1.5.5); a single Unload is 1.4 (the order-timer test
  does not apply to a landed building); death is `death.md`. A bunker passenger leaves with no weapon
  or spell cooldown set.

### 1.8 Nydus Canal (0x2F, `order_enter_nydus_canal`)

`N` = order target. Begin next unless: `N` exists and is completed; its partner
(`unit_specific2_unit_pointer`, +0x128) exists and is completed; same owner; this unit is not air
(flag 0x4) and is Zerg (`unit_race` 0). The target's type is not tested here.

- State 0: `set_unit_move_target_unit(self, N)`; on success state 1.
- State 1: reached state 0: wait. 2 (immovable): begin next. 1: state 2 and teleport now.
- State 2: teleport (retried on every gate until it succeeds).

**Teleport** (`teleport_unit_through_nydus_canal`), `X` = the partner:

1. Remember the position. `detach_unit_references_and_reset_movement(self, 1)`:
   references to the unit cleared (`remove_references(self, 0)`), bullets' targets,
   `end_collision_tracking`, active list → **second position of the hidden list**, sprite hidden,
   movement reset.
2. `move_unit` to `X`'s position; near-point search there (`placement.md` 1.4, default bounds, no
   fallback).
3. Failure: `move_unit` back to the remembered position, `unhide_unit_and_activate`.
   The order stays in state 2.
4. Success: sound at `N` (local), `move_unit(out)`, `unhide_unit_and_activate`, sound at `X`, begin
   next.

`unhide_unit_and_activate`: subunit exact position copied; if hidden, sprite flags cleared, hidden
list → **second position of the active list**; `reveal_unit_area`, `update_unit_visibility`,
`begin_collision_tracking` (no repulse draw: air units never get here), movement reset on the unit
and its subunit. **Even a failed attempt moves the unit to the second position of the active list
and re-inserts it into the finder.** There is no cooldown on either canal.

Step 1 is `detach_unit_references_and_reset_movement` with its second argument 1, which is
`hide_unit` without the selections: a unit going through a canal stays selected. Witnessed by
`nydus3-f18445`: Follow onto a completed canal handing over to 0x2F and eighteen units carried
through, every frame 22350 to 22480. A failed placement at the exit, which no corpus replay
reaches, is witnessed by the scenario `nydus-no-room` (`docs/scenarios.md`): an exit walled in by
mineral fields, the unit put back and retried at each gate.

### 1.9 Burrow (0x74), gated

Every burrowable unit (units.dat flag 0x100000) runs the same body. Issued by the Burrow command
(`commands.md` 4.7).

| State | Effect |
|---|---|
| 0 | `stop_moving`; state 1; continue. |
| 1 | While moving (flingy flag 0x2): if next speed is 0, `unit_stop_movement_for_pathing`; return. Otherwise inline animation 0x0C (WalkingToIdle); facing toward direction 0x0B for the Defiler family, 0x0D for a Drone (0x29), else 0x0C; state 2; continue. |
| 2 | Not aligned: return. Aligned: inline animation 0x19 (Burrow); state 3; sound (local); continue. |
| 3 | Wait for order signal bit 4 (value 4, the script's). Then clear it and do the list below. |

On the signal, in order:

1. Each image whose images.dat draw-if-cloaked column is 0 gets image flag 0x40;
`set_burrow_image_flag` (`sprites.md` 6.6).
2. No-collision flag 0x200000 set (`unit_set_is_normal_flag(1)`); `reset_unit_movement`.
3. **Unit flags |= 0x810** (0x10 burrowed, 0x800 no cloak upkeep); sprite flags |= 0x40; sprite id
   = 0x1F8 for a Lurker, else 0x12C; sprite elevation = 1.
4. Secondary order = 0x6D if changed (target and state cleared); detection status = 0x80000000.
5. `unit_hide_status_overlays_for_burrow`: a defensive matrix is passed through
   `damage_defensive_matrix` with its own remaining value and then its value and timer restored
   (the absorb ends it, freeing its images, and the unit is burrowed so no hit flash is added; the
   matrix stays); one irradiate overlay 0x17C..0x17E, ensnare 0x180..0x182, plague 0x184..0x186
   each removed from the unit or subunit. Witnessed for irradiate: `burrow-f20630` (an irradiated
   unit burrowing at 20648); the matrix, ensnare and plague branches by the scenario
   `burrow-effects` (`docs/scenarios.md`).
6. Issue immediate 0x75. Since 0x74 set flag 0x1000, this trims the interruptible tail, appends 0x75
   and does not activate; then begin next clearing activates the queue head (0x75 unless a
   non-interruptible order was already queued).

**The unit stays in the finder** throughout; only the no-collision flag changes. Witnessed: Lurkers
burrowing from TvZ frame 14032 (`tvz-f13995`).

**Invisibility.** The body does not touch flags 0x300 or the effect count. In the same frame the
secondary 0x6D adds an effect (count 1, linked into the invisible list since 0x100 is clear); pass 11
then finds a nonzero count on a burrowed unit with 0x100 clear and runs `cloak_unit`'s burrowed path:
no sound, a second effect, draw functions to 3 at once (no transition), flags |=
0x300, secondary 0x6D, detection 0x80000000, `update_cloak_state`, secondary order wait 30. From the
next frame pass 8 zeroes the count and 0x6D restores it to 1 each frame.

### 1.10 Burrowed (0x75), gated

- Lurker (0x67): begin next clearing. The idle order then acquires and attacks with Attack Fixed
  Range (0x0B, `combat-orders.md` 1.7); unburrowed, `unit_ground_weapon_id` gives no weapon.
- Hydralisk (0x26) whose queue head is 0x2A (Morph): issue immediate 0x76 (tail trim removes the
  interruptible 0x2A, appends 0x76, refused by flag 0x1000), append 0x2A after the head
  (`append_order_without_target(unit, 0x2A, queue head)`, fog unit 0xE4), begin next clearing:
  0x76 runs, then 0x2A. Witnessed: `lurkmorph-f48690` (a burrowed Hydralisk told to morph at
  frame 48700, unburrowing and becoming a Lurker Egg, which is then canceled back).
- Anyone else, human-owned: nothing. (Computer: order timer 7 cadence, `ai_spell_cast`, retarget.)

A burrowed human unit thus sits in 0x75 with flag 0x1000. `check_order_requirements` refuses
orders to a burrowed unit except a Lurker's or 0x76 (`commands.md` 4, common pieces); anything else
that reaches it is queued without activation.

**Unburrow command** (`begin_unburrow`): acts only on a unit in 0x74 or 0x75, or any
Lurker. A Lurker gets flag 0x1000 first. Then issue immediate 0x76 and begin next clearing, so the
activation always comes from the clearing call, with the interruptible tail already trimmed.

### 1.11 Unburrow (0x76), gated

| State | Effect |
|---|---|
| 0 | Sprite elevation = units.dat elevation; no-collision flag cleared; `mark_overlapping_units_for_collision_recheck`; sprite flag 0x40 cleared; secondary order 0x17 if changed; inline animation 0x1A (Unburrow); sound (local); state 1. Return. |
| 1 | Detection status 0x80000000; secondary order wait 0; state 2; continue. |
| 2 | On order signal bit 4: clear it; `reset_unit_movement`; flags &= ~0x810; sprite id = the units.dat flingy's sprite; `unit_reapply_status_effects` (`unit-timers.md` 3.4, every unit, not only one under an effect); `clear_burrow_image_flag`; every image's direction = the unit's facing; state 3. Return. Witnessed under irradiate: `unburrow-f17240` (17254). |
| 3 | Empty queue: queue the return-to-idle order. Begin next clearing. |

**Visibility.** State 0 sets the secondary order to 0x17, so that frame's secondary step adds no
effect; pass 11 finds count 0, unlinks the unit (clearing 0x800) and `decloak_unit` takes the
burrowed path (flag 0x10 is still set): draw functions reset, no transition, flags 0x300 cleared at
once (`vision.md` 1.9). The unit is visible from the frame its Unburrow starts, though still flagged
burrowed until state 2.

**Spider Mine** (0x14, `order_spider_mine`) burrows with its own body: state 0 ground
cooldown = 60, state 1; state 1 at ground cooldown 0: inline animation 0x19, no-collision set, state
2; state 2 on signal bit 4: a non-hallucination runs `hide_spider_mine` and **`unit_burrow`**
(effect +1, secondary wait 0, draw functions 3, flags |= 0x300, secondary 0x6D,
detection 0x80000000), state 3. `unit_burrow`'s only caller is this body. States 3 to 6 (target
search, unburrow 0x1A, chase, detonation) and `hide_spider_mine` are `special-units.md` 1.2.

### 1.12 Siege Mode (0x62), every frame

Tank family: 0x05 and 0x17 (Duke) in tank mode, 0x1E and 0x19 in siege mode. `S` = the turret.

| State | Effect |
|---|---|
| 0 | Not of the tank-mode family: begin next. Moving (flingy flag 0x2): `stop_moving_and_reset_target_waypoint`. State 1; continue. |
| 1 | Return while the tank is moving, or `S` is moving or has flag 0x2000 (no-break script). Otherwise: tank facing toward direction units.dat `unit_direction` (12); issue immediate **0x18** → tank on `S`; `S` facing toward its own `unit_direction` (12 for 0x06); inline animation 0x0D (SpecialState1) on `S` (`unit_set_subunit_iscript_animation`, unit context switched); state 2. Then the **building check**: `for_each_unit_in_area` over the tank's collision box; the first unit that is not the tank, is a landed building and lacks the no-collision flag stops the walk with **`kill_unit(tank)`**, and the body returns. |
| 2 | Return unless the tank and `S` are both aligned. Then `transform_unit` 0x05 → 0x1E, 0x17 → 0x19; state 3; continue. |
| 3 | Return unless order signal bit 1 (value 1). Clear it. Queue empty: queue the return-to-idle order (Guard). Else queue head not 0x64: issue immediate the return-to-idle order (tail trim of every trailing interruptible order, Guard appended, activation refused by flag 0x1000). Then begin next clearing on the tank; on `S`, queue its idle order if its queue is empty, then begin next clearing. |

Nothing else is damaged: a sieging tank kills itself if a landed building overlaps it, and moves
no other unit. With no building, state 1 continues into state 2's test in the same frame.

`transform_unit` is `construction.md` 2.3: finder removal and reinsertion, a new sprite whose Init
runs inline, `unit_specific` zeroed, hp rescaled (whole points kept, the fraction lost), flag 0x1000
from the saved order (0x62: set), **order, state, order target and queue kept**. The turret goes
through the bare `transform_unit_reinitialize` to `units.dat` subunit 1 of the new
type (0x06 ↔ 0x1F, 0x18 ↔ 0x1A), with the unit context switched to it: no counters, no collision
tracking, no position clamp, no visibility restore; its order (0x18 on the tank) is kept; its hp
becomes 0x100, since its old maximum is under one point; its sprite is marked a turret, its main
image offset is the parent's special overlay entry 0, and it takes the parent sprite's visibility
mask. Then `unit_reapply_status_effects` on the parent. `initialize_unit_type` zeroes the order
signal before the new script's first step, so no stale bit 1 can carry over; a bit raised by the
new type's first inline step ends the order that same frame.

The commands (`recv_siege`, `recv_unsiege`) test the family and that the
unit is not already in the order, then `check_tech_use_requirements(5)` (no order requirement
check), and issue or queue with no target. Witnessed: two tanks sieging at Pole Star frames 9348
and 9390 (`polestar-long`, exact through 9900), with the sieged turrets' Turret Guard and Turret
Attack and the tech-use program's 0xFF1C (hero) and 0xFF0F (checked tech researched).

### 1.13 Tank Mode (0x63), every frame

| State | Effect |
|---|---|
| 0 | Not of the siege-mode family: begin next. `S` has flag 0x2000: return. Issue immediate 0x18 → tank on `S`; `S` facing toward its `unit_direction` (28 for 0x1F); inline animation 0x0D on `S`; state 2; continue. |
| 2 | Return unless `S` is aligned. Inline animation 0x0E (SpecialState2) on the tank and on `S`; clear order signal bit 1; state 3; continue. |
| 3 | Return unless signal bit 1. Clear it; `transform_unit` 0x19 → 0x17, 0x1E → 0x05; queue the return-to-idle order if the queue is empty; begin next clearing; the same for `S`. |

The tank body is not turned and no building check is made.

### 1.14 Cloak (secondary 0x6D, 0x6E)

- **Start** (`start_cloaking`, the Cloak command and two computer callers): nothing if
  flag 0x100 is set. Cost = techdata energy of tech 0x0A (ghost family and 0x33) or 0x09 (wraith
  family) `<< 8`; with energy below it, nothing (a cheat flag 0x800 skips the test). Spend it now;
  secondary order 0x6D if changed.
- **0x6D body**, every frame on active and hidden units: `unit_add_invisibility_effect` (`vision.md`
  1.9).
- **0x6E body**: secondary order 0x17 if changed. The effect count then stays 0 and pass 11
  decloaks.
- **Pass 11** (`refresh_invisible_unit_cloak_states`, `vision.md` 1.9) turns the count
  into the flags: count 0 → unlink, clear 0x800, `decloak_unit`; nonzero and 0x100 clear →
  `cloak_unit`. For a unit that is not burrowed `cloak_unit` sets 0x100, clears 0x200 on it and its
  subunit and starts the cloak transition, whose end sets 0x300 (`sprites.md` 6.3); `decloak_unit`
  clears 0x100, sets 0x200 and starts the decloak transition, whose end clears both.
- **Upkeep** (`step_unit_timers`, `unit-timers.md` 3.5), completed non-hallucinated
  spellcasters: when flags 0x300 are nonzero **and 0x800 is clear**, energy is not regenerated;
  instead the upkeep (10 or 13 raw) is spent if energy suffices, else, if the secondary order is
  0x6D, it becomes 0x17. A decloaking unit (0x200 only) keeps paying until its transition ends; a
  burrowed or Arbiter-cloaked unit (0x800) pays nothing and regenerates.
- **Timeline.** Cloak command at frame F: energy spent at once; F's timers have already run (regen);
  F's secondary step adds the effect; F's pass 11 sets 0x100; upkeep from F + 1. Out of energy at
  frame G: secondary 0x17 in G's timers, the 0x6D body no longer runs, G's pass 11 decloaks.
- **The main-order issue path** (`orders.md` 1.3 step 5) makes 0x6D the **main** order with the
  previous order queued behind it. A targeted order command with 0x6D reaches this path through
  `issue_immediate_order_*`, whose `do_next_queued_order` then takes the old order back at once:
  nothing cloaks and no energy is spent (`orders.md` 1.3 step 5, scenario `cloak-targeted`).
  Main 0x6D has no body in either dispatch table, so it sticks only when no second activation
  follows, as for a unit in an iscript no-break section; such a unit runs nothing until it is
  given another order (`orders.md` 1.3 step 5).

### 1.15 Arbiter field (secondary 0x83)

Initializing Arbiter (0x82, `order_init_arbiter`, every frame): with an empty queue
issue immediate the Arbiter's return-to-idle order (Guard); a non-hallucination gets secondary 0x83
if changed; begin next clearing.

**0x83**, every frame while the Arbiter is active and not disabled (not in the hidden pass): `R` =
`get_attack_range(arbiter, air weapon)`; the square `R` around the Arbiter, left/top clamped to 0
and only when not clamped right/bottom clamped to the map size; border query; each unit that is not
of the Arbiter family, not a building, not a hallucination, not a single-entity type, not 0x0E, not
in order 0xAE, of the **same owner** and within `R` (box gap): effect +1 and flag 0x800. Units in
transports and nydus transit are not in the finder and are skipped. Area and filter are
`vision.md` 1.9; nothing here is gated, so the field is re-applied every frame and expires on the
first frame a unit is out of it (pass 11 count 0: decloak, 0x800 cleared). A self-cloaked Ghost in
the field has count 2; when it leaves, pass 11 sees count 1 with secondary 0x6D and 0x800 set and
clears 0x800, so upkeep resumes the next frame.

Witnessed: `mix-long` 19467 (two Arbiters warp in, run 0x82 and carry the field over their own
units) matches exactly through 23300. Built in `crates/broodling-core/src/orders/arbiter.rs`.

## 2. State

| Field | Offset | Owner here |
|---|---|---|
| passenger slots, high bits | +0xF4 (`u16` × 8), +0x1C2 | transports |
| related unit (a passenger's transport) | +0xC0 | shared |
| generation | +0xE9 | kernel |
| nydus partner | +0x128 (`unit_specific2`) | construction |
| unit flags | +0x140 | 0x10 burrowed, 0x20 in bunker, 0x40 in transport, 0x100, 0x200, 0x800, 0x1000, 0x20000 can move, 0x200000 no collision |
| order timer | +0x70 | transport unload and pickup cadence, Reaver after unload |
| order signal | +0x6B | bits 1 (siege) and 4 (burrow) |
| effect count, invisible links, detection, secondary wait | +0xDA, +0x160/+0x168 | `vision.md` |
| sprite id, elevation, sprite flag 0x40, image flag 0x40 | sprite | burrow |

The unit type itself (0x05/0x1E and 0x17/0x19) is the siege state. No mode keeps state of its own
beyond these fields; every counter is derived each frame.

## 3. Ordering and RNG

### 3.1 Draws

No function in this spec calls `rand_synced` or `rand_between_synced` (their caller lists were
checked: none of the bodies or helpers above appear). Sounds are local (`play_sound_at_unit` is
obfuscated and not an RNG caller, as in `vision.md` 3). Draws happen only through:

| Source | Where | When |
|---|---|---|
| iscript | inline animations: load (0x0C), unload and activation run to idle, burrow 0x0C/0x19, unburrow 0x1A, siege and tank mode 0x0D/0x0E, spider mine 0x19 | as the scripts dictate |
| iscript | `transform_unit`'s new sprite Init (siege and tank mode) | once per transform |
| 0x1D | `order_guard` | the first gate of the Guard each unloaded or teleported unit, unburrowed unit or tank gets as its idle order |
| 0x0D, 0x13, 0x0C | Bunker Guard's stationary attack and `pick_random_target` | `combat-orders.md` 3.1 |
| movement | the passenger's or teleported unit's later movement | `movement.md` |

`show_unit` and `unhide_unit_and_activate` call `begin_collision_tracking`, whose repulse draw
(0x25) is only for air units; no passenger (space required 255 for air units) and no nydus user is
one.

### 3.2 Order within a frame

- A passenger is loaded inside its own gated body in the active pass and handled by the same
  frame's hidden pass (1.6). An unloaded passenger is shown during the transport's body; `show_unit`
   links it at the second position of the active list, which the walk (its next unit
  chosen before each step) has already passed, so it is first stepped next frame. A passenger
  unloaded by the Unload command or a dying bunker, before the body pass, is stepped this frame.
- A teleport (success or not) re-links the unit at the second position of the active list; the
  active walk has chosen its next unit before the step, so the order of later units this frame is
  unchanged.
- Burrow completes on the first gate after the script's signal: up to 8 frames after it. Cloaking and
  decloaking flags change in pass 11 of the frame the effect count changes; the transitions take
  their own frames (`sprites.md` 6.3).
- Bunker unloads in slot order; each passenger's search sees the ones already placed.

## 4. Observability

- **Passenger positions**: a Dropship's passenger keeps its load position until unloaded or until an
  unload attempt moves it onto the transport (1.4 step 1, even on failure). Hidden positions are
  read by later searches (the region test of placement uses the sprite position) and are synced
  state.
- **Slots**: which slot a passenger occupies decides unload order (0..7) and is synced; free slots
  are found by liveness, so a dead passenger's slot is reusable before it is cleared.
- **List positions**: load, unload and nydus teleports move units between the active and hidden
  lists at the second position; this changes iteration order for every later pass.
- **The order timer** of a transport gates unloads and pickups and is observable; after unloading
  every non-bunker passenger has cooldowns and spell cooldown 30 (Reaver: order timer 30).
- **Flags** 0x10, 0x20, 0x40, 0x800, 0x200000, the burrowed sprite id and elevation, and the siege
  type are observed by combat, movement, detection and placement.
- The bunker muzzle flash and every sound are presentation, but the flash takes a lone sprite slot
  (`sprites.md` 8).

## 5. Limits and failure

- An unload position that cannot be found ends a human transport's Unload order with the passenger
  still inside (1.5.5 step 4); a single Unload command simply fails. A dying bunker that cannot place
  a passenger kills it (`death.md`).
- A Nydus teleport that cannot be placed retries every gate forever while the canals live; the unit
  flickers through the hidden list each attempt (1.8).
- A sieging tank on top of a landed building dies (1.12).
- The slot search in `load_unit_into_transport` and `remove_unit_from_transport` would have no
  defined result if no free or matching slot existed; `unit_can_enter_transport` and the
  in-transport flag keep both unreachable *(inferred)*.
- A unit left with main order 0x6D (1.14: the issue path's second activation did not follow, as
  in an iscript no-break section) runs nothing until reordered; through issue immediate on an
  interruptible unit the old order resumes at once instead.
- With the extended unit limit the high slot bits matter; with 1700 units they are never read.

## 6. Differences from OpenBW (1.16.1)

- **Pick Up (0x5E)**: SC:R issues 0x5C to the passenger through issue immediate (tail trim, run to
  idle, activation of the queue head); OpenBW sets the order directly. SC:R goes to state 1 instead
  of 0x5D for computer transports and requires the passenger to have no AI or be in 0x60.
- **Pick Up idle (0x5D)** re-tests `unit_can_enter_transport`; OpenBW only tests for a target.
- **Unload**: the passenger's idle order is issued immediately (tail trim, head activation; 0x9C
  for a unit with AI), not set directly. A failed search leaves the passenger moved onto the transport
  in both.
- **Load**: matches (slot choice, bunker flags and move, turret case). SC:R computes free space only
  over the first `space_provided` slots; equal in practice.
- **Move Unload** uses `approximate_distance` on the exact position; OpenBW uses `xy_length`
  *(not compared numerically)*.
- **Nydus**: SC:R moves the unit through the hidden list and back to the **second position of the
  active list** on every attempt, failed ones included; OpenBW keeps it in place
  (`refresh_unit_position`). SC:R does not test the target's type in the body.
- **Burrow**: SC:R sets flags 0x810, elevation 1 and the sprite id in the body itself; OpenBW's
  `set_unit_burrowed` matches. SC:R marks images by the draw-if-cloaked column and the carried-item
  flag instead of hiding them. Burrowed units enter the cloaked state through secondary 0x6D and
  pass 11's direct path, the same in both.
- **Burrowed (0x75)**: the Hydralisk morph case uses issue immediate plus an append after the head;
  OpenBW sets the order and queues behind the front. Same result for a single queued 0x2A.
- **Siege**: the building check uses the tank's collision box and `for_each_unit_in_area`; OpenBW
  uses the sprite's inner bounding box. In state 3 SC:R strips trailing interruptible queued orders
  when the head is not 0x64 (they are dropped); OpenBW keeps the queue. The turret's 0x18 is issued
  through issue immediate, not set.
- **Cloak**: the main-order issue path exists (OpenBW: "cloak fixme"); upkeep continues through the
  decloak transition; `unit_add_invisibility_effect` links only when 0x100 is clear and the `next`
  link is null, as in `vision.md`.
- **Arbiter**: matches (filter, the right/bottom clamp only when left/top were not clamped).
- Everything else compared matches: can-enter rules, can-carry rules, the Reaver's 30 and the
  cooldowns, the per-passenger rate on non-building transports, the bunker's all-at-once unload,
  the Enter Transport flow, the nydus checks and states, the burrow and unburrow state machines and
  signals, the Lurker's 0x75, tank-mode states, the decloak secondary.

## 7. Design notes

- Passengers can be stored as up to 8 unit indices per transport plus a generation check, or as a
  `related` link alone with the slot recomputed: the slot index is observable, so store it.
- Burrowed, cloaked and Arbiter-cloaked state are all the effect-count protocol of `vision.md`; an
  engine can keep a per-frame "cloaking source" bitset (own cloak, burrow, field) and derive the
  count, provided pass 11's 0x800 and transition rules are reproduced exactly.
- Siege and tank mode are type changes; keeping the two types distinct (not a mode bit) matches
  every rules lookup for free.
- The nydus list relinking is cheap to reproduce but easy to forget; it belongs in the same helper
  that shows units after unload.

## 8. Open questions

- Not yet read: the obfuscated span of `load_unit_into_transport` (
  assumed anti-tamper); whether any non-immediate `issue_order_*` caller (the computer
  AI's, the trigger Order action's) passes 0x6D (1.14).
- Whether any tank-mode script leaves order signal bit 1 set before Siege reaches state 3 (1.12).
- A capture to witness: a failed unload leaving the passenger at the transport's position.
- Whether hallucinated passengers can actually be ordered into a transport (the command filters may
  stop them before `unit_can_enter_transport`, which does not).
