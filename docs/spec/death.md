# Death and removal, critters and hallucinations, melee victory

What happens from the moment a unit is given the Die order until its slot is free again; the
critter and neutral idle orders; how hallucinations live and die; and the two melee triggers,
elimination and the leave-game path, which change the owner of live units mid-game.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*. Names are the
Binary Ninja database's, corrected in place where they mislead. Ids and flags are hex as the game
uses them.

**Witnessed** by `crates/broodling-oracle/tests/early_steps.rs` on Pole Star (runA and runB): the
critter body's state 0 for the five hallucinated Kakarus (two source-0x30 draws each in early
step 1, the target, the clamp, the move target, state 1), and the hallucination secondary order
0x95 with the death timer counting 1350 → 1349 → 1348. `tests/opening.rs` extends this through
frame 104 on the same captures: the Kakarus' critter bodies and death timers (which parts of
the body the 104 frames reach was not tallied), and the trigger step's cadence with both players keeping their
buildings: runs on frames 2, 33, 64 and 95, no state change from a run, and the two per-frame
countdowns with the elapsed game seconds (`map-init.md` 3.10; 1.10 below).

`tests/replay_run.rs` on the whole Pole Star replay (`polestar-long`, exact through frame 14500,
dense capture `polestar-f1290`) witnesses **death** in two forms:

- the five Kakarus' timed life (1.3, 3.3): the death timer reaching 0 at frame 1348, `kill_unit`,
  `order_die` taking the hallucination path (lone sprite 0x176 with the unit's elevation + 1 and
  visibility, `hide_unit`, `destroy_unit`), `unit_death_cleanup` with `remove_references`, the
  dying list at the second position, and the slots freed by the next dying-list pass into the unit
  free list at the second position (free list `[3132, 3206, 3207, 3208, 3209, 3205, …]`);
- a mined-out mineral field at frame 3157 (1.4 step 6 with the Death animation, 1.5 step 2's
  gatherer release, a landed building with nothing to cancel), freed when its Death script ends.

Later witnesses (victory, defeat and elimination, the type links of 1.5, hangars) are noted in the
sections they cover. Not witnessed: the critters other than the Kakaru.

**Boundaries.** The killing hit, death statistics, score and the attacker's kill count belong to
`weapons.md` 1.9. This spec starts at `kill_unit`. Movement, the unit finder, iscript, creep
recession, gathering and production own the bodies of the helpers named here; this spec gives
the order in which death calls them and what each writes that another subsystem reads.

## 1. Contract

### 1.1 Critters: Critter (0xA6)

Critters are 0x59 Rhynadon, 0x5A Bengalaas, 0x5D Scantid, 0x5E Kakaru, 0x5F Ragnasaur and 0x60
Ursadon. 0xA6 is their human idle and return-to-idle order (`units.rs`); in melee they are
player 11's and have no computer AI, so they hold 0xA6 from creation (`unit-creation.md` 4.3).

`order_critter` runs **every frame** from `step_order` (`orders.md` 1.5 step 4)
and then falls through to the gate, which decrements the order wait and dispatches nothing for
0xA6. A disabled critter runs nothing (`orders.md` 1.5 step 2). By order state:

- **State 0, pick a target.**
  1. `d = rand_between(0, 255, source 0x30)`.
  2. Distance `L`: Kakaru `rand_between(160, 640, source 0x30)`, drawn after `d`; every other
     critter 32, no draw.
  3. Order target position = unit position + `(dirvec[d] * L) >> 8` per axis: `dirvec` is the
     `i32` direction table (the movement spec's), the product is 32-bit signed, the
     shift arithmetic, the sum truncated to `i16`. This is written into the unit's own order
     target (32-bit +0x58), which keeps the point afterwards: after a Kakaru's leg is chosen its
     order target equals its move target (witnessed on Pole Star's five Kakarus).
  4. Clamp it in place (`clamp_unit_type_position_to_map_bounds`) with the
     critter's collision extents: `x < left` becomes `left`, `x >= W - right` becomes
     `W - right - 1`; `y < top` becomes `top`, `y >= H - bottom - 32` becomes
     `H - bottom - 33` (`W`, `H` the map size in pixels, signed comparisons).
  5. `unit_update_move_target_position(order target)` (`movement.md` 7.1: no facing
     target is set, and its own clamp then changes nothing).
  6. State 1.
- **State 1, travel.** `r = unit_move_target_reached_state`: 0 if the position
  differs from the move target, else 1, or 2 if unit flag 0x80000 (immovable) is set.
  - `r = 0`: nothing.
  - Kakaru: state 0 (it wanders again next frame, without pausing).
  - `r = 2`: order timer = 75, state 2.
  - `r = 1`: `t = rand_between(0, 75, source 0x2F)`; order timer = `t` if `t > 15`, else 0;
    state 2.
- **State 2, pause.** If the order timer is 0, state 0. The order timer is decremented in
  `step_unit_timers` before the order runs, so a timer set to `t` at frame `f` reads 0 at frame
  `f + t`, and the next target is drawn at frame `f + t + 1` (`f + 2` for `t = 0`).
- Any other state: nothing.

So a walking critter draws once per leg (twice for a Kakaru) and once per pause; a Kakaru never
pauses. Nothing in the body tests attackers.

**An attacked critter.** The hit reaction (`weapons.md` 1.10 step 7) applies: a critter has no
weapon, so when the attacker would be its new target it **flees**: the orders.dat column read there
is orders.dat `unknown_11`, which is 1 for 0xA6, so Move (0x06) is issued immediately
to the flee point. When Move arrives, `unit_begin_next_queued_or_idle_order` issues the
return-to-idle order 0xA6 (the unit has no AI), which starts again at state 0.

### 1.2 Neutral (0xA2) and Junk Yard Dog (0xBB)

Neither is reachable in a melee game with only human players: 0xA2 is issued only to units of a player
whose slot type is 7 (`unit-creation.md` 4.3, `set_unit_player` in 1.8 here), and player 11 is
type 0 in melee: `normalize_standard_map_lobby_slots` turns types 3, 4, 5 and 7 into
6, and `finalize_new_game_players` turns 6 and 8 into 0 (`map-init.md` 2.8). The
frame-0 critter orders (0xA6, not 0xA2) agree. 0xBB is no unit's idle order. Both are recorded for completeness.

A Use Map Settings game keeps a neutral slot (`map-init.md` 2.8), and its units take 0xA2 at
creation. A neutral player is allied (1) with every player both ways at the start (`start/ums`),
and `unit_was_hit` takes a previous attacker only from an enemy (`should_switch_attack_target`
tests `units_are_enemies(victim, attacker)` first), so 0xA2 acts only once the
neutral player's own row makes the attacker's player an enemy, by its own trigger (a neutral
player runs triggers) or the like. Hidden units do nothing for 0xA2 (`orders.md` 1.7).

**0xA2** (`order_neutral_idle`), gated. With no previous attacker it does nothing.
With previous attacker `A`:

1. If `A` is hidden (`unit_is_hidden`, sprite flag 0x20) or invisible to the unit
   (`unit_is_invisible_to(A, unit)`: flags 0x300 and the owner's detection bit clear), or has the
   unit's owner, clear the previous attacker and return.
2. The owner's slot type becomes 1 (computer), and the alliance bytes `[A.player][owner]` and
   `[owner][A.player]` (game +0xE544 + row × 12 + column) become 0.
3. If `can_attack_unit(unit, A, 1)`: clear its order target and its turret's
   (`unit_clear_order_target`), issue its attack-unit order at `A` immediately, and
   its turret's own attack-unit order at the previous attacker read again (below); otherwise
   issue its return-to-idle order.
4. `give_ai` (returns at once for players 8 and above).
5. For each unit of the owner's player list, from its head, that is not this unit, removed,
   dying or a subunit type: with unit flag 0x40 clear (not loaded), its return-to-idle order
   immediately; loaded in a bunker (0x20), 0x05 (Bunker Guard); loaded in any other transport,
   no order. Then, whatever it is, its turret (`unit_is_subunit`) is issued its attack-unit order
   at the unit's previous attacker as it now reads (below), and `give_ai`.
6. Clear the previous attacker.

`A` is read from the unit's field at each use, not kept. The unit has no AI when it issues its
attack in step 3, and `do_next_queued_order` makes a unit without AI forget its previous
attacker, so every later read is null: its turret, and every turret of step 5, is issued its
attack-unit order at no unit (target point (0, 0)), and on its next step Turret Attack finds
nothing to attack and issues Turret Guard. When the unit cannot attack, step 3 issues its
return-to-idle order, which clears `A` the same way before step 5. Witnessed: in
`scn-neutral-idle` a neutral Siege Tank's turret is in Turret Guard at the end of the step in
which a Marine beside it turned its player computer.

Each order is issued with the owner already a computer, so a return-to-idle order is the
computer's form of it (`orders.md`), and `give_ai` gives guard AI to every type without
units.dat AI flag 0x2 (`computer-ai-towns.md` 3.10); a worker or building with that flag joins
the newest town, and a player turned computer this way has none. From then the player is a
computer to the frame step too: the AI's region step steps its regions (`computer-ai.md` 4.2).
The game keeps the AI's state in every game; the engine keeps it from the start for a game
with a neutral slot among players 0 to 7 as for one with a computer, and the dump reader decodes
it for such a game, so the counters the region step advanced while no one was a computer are
there when one appears. Witnessed: `scn-neutral-idle`.

**0xBB** (`order_junk_yard_dog`), gated; the computer AI's `junkyard_dog` gives it
(`computer-ai-scripts.md` 5.4). State 0 wanders as a critter does (1.1), a direction of
`rand_range(0, 255)` and a length of `rand_range(0x400, 0x800)` (two draws), the point clamped to
the map for the type and made the order target and move target; then state 1, spell cooldown 255,
and **on into the rest in the same step**. The rest, with a previous attacker that is enemy-allied
(`[owner][A.player]` alliance 0; an attacker owned by player 11 is looked up by its sprite's
player), visible (sprite flag 0x20 clear) and attackable (not unit flag 0x04000000, and not cloaked
unless detected by the owner): attack it immediately, append 0xBB, set unit flag 0x08000000 on the
unit and its subunit, clear the previous attacker. Otherwise, every time the order timer is 0: set
it to 15; if the unit is at its move target, or its spell cooldown is 0 and unit flag 0x4 is clear,
state 0; else `pick_auto_target` and, on a target, the same attack, append and flags.

### 1.3 Hallucinations

**Marking** (`mark_unit_and_children_hallucinated`). The only caller in melee is
`apply_unit_properties` (`map-init.md` 3.8 step 6, valid bit and state bit 0x8). In order:

1. Remove the unit from the counters: all units −1 (`apply_b`), completed −1 (`apply_a`).
2. Buttons 0xF4 (if allowed). Unit flag 0x40000000 set.
3. Re-apply both counters, which skip hallucinations: the net effect is that a hallucination is
   in no player counter (`unit-timers.md` 3.10).
4. Local draw mode (presentation).
5. A subunit type stops here: it keeps the flag but gets no timer or secondary order.
6. Death timer shortened to the default: `unit_get_default_death_timer` is 1350
   (0x546) for a hallucination (1800 for a Broodling, else 0); `unit_shorten_death_timer`
   stores it if the timer is 0 or larger.
7. Strength recomputed (`unit_update_strength`, synced unit state, `unit-timers.md` 3.6).
8. Secondary order 0x95 if it is not already (target and state cleared).
9. The subunit is marked; then, for a hangar user that is not a reaver, the hangar children are
   cleared (`unit_clear_hangar_children`, 1.6); for a reaver, each stored scarab is marked.

**Per frame.** The secondary order 0x95 (`order_hallucinated`) runs on active units
after the main order, even when disabled (`orders.md` 1.5). It calls `kill_unit` if any of these
is non-zero: defensive matrix damage, stim, ensnare, lockdown, irradiate, stasis, the
parasite-player mask, the storm flag, plague, blind, maelstrom. Acid spores are not tested. It
does not run on hidden units.

**Killed at once by a spell.** EMP Shockwave, Restoration and Optical Flare call `kill_unit` on a
hallucination instead of applying their effect; Spawn Broodlings and Consume kill any target and
skip the broodlings or the energy for a hallucination (`spells.md` 1.8); Maelstrom and Mind
Control likewise (`spells-protoss.md`).

**Timed life.** The death timer (unit +0x19C, `u16`) is decremented in `step_unit_timers`
(`orders.md` 1.5 step 2.10) of completed units, and `kill_unit` runs when it goes from 1 to 0.
No flag is set on expiry. A unit read with timer `v` dies in its `v`-th later timer step, and
its Die body runs in that same body step (`orders.md` 3.2).

**How it dies differently** (`order_die`, 1.4 step 5): a hallucination whose unit flag
0x80000000 is clear (that flag marks a self-destruct, set by the scarab, spider mine and
self-destruct weapon paths, not a timed-out unit; the archon merge does not set it: its partner
leaves through `kill_unit_without_death_animation`, order flag 4, hidden and destroyed by steps 1
and 4 before this test, `spells-protoss.md` 1.10) does
not play Death. It gets a sound (local), a lone sprite 0x176 at its position
(`create_lone_sprite(0x176, x, y, player 0)`, its Init inline) whose elevation is
the unit's sprite elevation + 1 and whose visibility mask is copied from the unit's sprite; then
`hide_unit` and `destroy_unit`. So it leaves no corpse, its slot is freed in the next dying-list
pass, and the lone sprite takes a lone sprite slot and a sprite slot. Everything else in
`unit_death_cleanup` runs as for any unit.

**Ownership change keeps 0x95**: `cancel_addon_construction_and_make_unit_neutral` (1.8) sets
every non-hallucination's secondary order to 0x17 but leaves a hallucination's.

Damage to hallucinations (`hallucination_hit`) is `weapons.md` 1.8.

### 1.4 Killing

**`kill_unit`**, in order:

1. `drop_powerup`.
2. Remove every queued order from the head, adjusting the highlight count (`orders.md` 1.1).
3. Order flag 1 set; `prepare_issue_order(Die, target = current order target position, no unit,
   fow 0xE4, clear = true)`; `do_next_queued_order` (`orders.md` 1.6.1). Die is not
   interruptible, so it becomes the order now with order wait 0 and unit flag 0x1000 set. A unit
   already in Die is unchanged; at a low order pool a unit whose order is not 0x00 or 0x97 is
   refused (`orders.md` 5).
4. `ai_remove_unit(unit, true)` (computer AI only *(inferred)*).

**`kill_unit_without_death_animation`** sets order flag 4, then `kill_unit`.

Nothing else happens until the unit's next order step reaches `order_die`: the same frame if the
unit has not yet been stepped in the body pass (or is killed from its own timers), else the next.

**`order_die`**, every frame from `step_order` (active, before the disabled test)
or `step_hidden_unit_frame` (hidden), with no state test:

1. Order flag 4: `hide_unit` (`remove_references(unit, 0)`, bullet references,
   selections, end collision tracking, reset movement, active → hidden list at the second
   position, sprites hidden).
2. A subunit `S`: `S`'s sprite's main image moves to the front of the unit's sprite's image list
   (`transfer_unit_order_to_unit`: the image's sprite becomes the parent's and its
   flag 0x8 is cleared; `S`'s sprite loses its main image), then `destroy_unit(S)`, subunit link
   cleared. Witnessed: a Siege Tank dying, TvZ frame 15991 (`tvz-long`).
3. Order state = 1.
4. Hidden: `hide_unit` (no effect) and `destroy_unit`.
5. Otherwise a hallucination with flag 0x80000000 clear: 1.3.
6. Otherwise `unit_set_iscript_animation(unit, Death, 1)` (it steps once inline, `iscript.md`
   6.1) and `unit_death_cleanup`.

**`destroy_unit`**: destroy the subunit and clear the link, `unit_death_cleanup`,
`destroy_sprite`, sprite link = null.

So units with order flag 4, hidden units (passengers, units in production) and hallucinations
lose their sprite at once and leave no corpse; every other unit keeps its sprite, now running
Death, on the dying list. A corpse or remains are what the Death script itself creates
(`iscript.md`); the unit is only the sprite that plays the animation.

### 1.5 `unit_death_cleanup`

In order. `U` is the dying unit.

1. `request_ai_target_ignore_reset_for_building`: if `U` is a building
   (`unit_is_building`, special ability flag 1), set the request flag of the
   computer AI's target-ignore reset (`computer-ai.md` 4.4). It runs for every unit in every
   game, but only `step_ai_frame` reads the flag and only the AI sets the status bit the reset
   clears, so it is observable only in a game with AI state (a computer or neutral slot at the
   start, `computer-ai.md` 4.4).
2. **Type links**, exclusive:
   - A hangar user (Carrier and Reaver families): `unit_clear_hangar_children` (1.6).
   - Else a ghost family unit: a nuke dot (+0x128) gets `unit_set_iscript_animation(dot, Death,
     1)` and the link is cleared. Only Nuke Track state 0 sets the dot. The
     type cases below are a jump table indexed by
     `unit_id - 0x0E`.
   - Else: a mineral field or a **completed** gas building first releases its gatherers
     (`gathering.md` 2.1 "Death of the resource"). Then by type:
     - 0x0E Nuclear Missile: if its related unit is a Nuclear Silo (0x6C), the silo's +0x128
       (missile) and +0x130 are zeroed.
     - 0x49 Interceptor, 0x55 Scarab: if completed, `unit_unlink_hangar_child` (1.6).
     - 0x6C Nuclear Silo: a missile at +0x128 is killed (`kill_unit`) and the link cleared.
     - 0x86 Nydus Canal: with a partner, both partner links are cleared and the partner is
       killed.
     - 0x9C Pylon: the aura sprite (+0x128) is destroyed and cleared; the pylon is unlinked from
       the pylon list (`unlink_pylon_from_power_list`); the pylon refresh flag is
       set (`kernel.md` 3.2 pass 12). Witnessed: a Pylon canceled under construction,
       `polestar-long` frame 3971.
3. **Transport.** If `U` is inside a transport: `remove_unit_from_transport(U, true)`
  : `U` is moved to the transport's position (`move_unit`, still hidden, no sound),
   its passenger slot and high bits are cleared, related unit = null, in-transport cleared,
   flag 0x20 cleared and movement reset on it and its subunit. Else if `U` can carry units: for
   each passenger slot 0..7 whose unit is not removed or dying: a Bunker (0x7D) tries to unload
   it (`try_unload_unit`); if that fails, or for any other transport, `kill_unit(passenger)`.
   Then the passenger fields (+0xF4 16 bytes, +0x1C2) are zeroed (`clear_unit_removal_fields`). A
   transport that dies from damage has already killed its passengers
   (`weapons.md` 1.9), so this loop finds them dying. "Removed or dying" is
   `unit_is_removed_or_dying` (no sprite, or order 0); the slot lookup is
   `transport_get_loaded_unit`. Witnessed: a Bunker with passengers destroyed in a
   build-9411 TvZ, frame 30363, frame by frame.
4. **References**: `remove_references(U, 1)` (1.7).
5. **Bullets**: `clear_unit_references_from_bullets` (`weapons.md` 2.3).
6. `ai_remove_unit(U, true)` (computer AI only *(inferred)*); an observer UI record (UI).
7. **A subunit type**: insert `U` into the dying list at the second position, unlink it from its
   player list, all-units counter −1 (a no-op, the counter skips subunit types), subunit link
   null. Done: none of steps 8 to 22 runs for a turret (no counters, selections or list moves
   beyond these).
8. **Gas building to geyser.** If `U` is not hidden and is a Refinery (0x6E), Extractor (0x95)
   or Assimilator (0x9D):
   1. An Extractor's footprint loses its creep at once (`place_unit_creep_area(0x95, x, y,
      return_false)`, `creep.md` 3.4).
   2. If completed, completed counters −1; completed flag cleared.
   3. `transform_unit(U, 0xBC)` (`production.md`): new sprite and images (Init inline), counters
      around the change (incomplete, so only all-units), collision tracking ended and begun again,
      unit-specific block at +0x108 reset. The resource amount at +0x128 is not in that block and
      carries over (the canceled Extractor of `anthem-long` stays exact after it, `orders.md`
      1.6.1 step 5).
   4. Order set raw to the geyser's human idle order (`unit_set_order_raw`: order
      id, target unit null, target position (0, 0), state 0, fow 0xE4). The order wait, order
      flags and unit flag 0x1000 left by Die are not touched.
   5. Hit points = units.dat hit points of 0xBC.
   6. `unit_changing_player(U, 11, 0)` (1.8 step 5) and the sprite player byte of `U` and its
      subunit chain set to 11 (`apply_to_unit_and_subunit_chain`).
   7. Completed flag set; completed counters +1 (no score for player 11).
   8. Return. `U` does not die: same slot, same tag, never on the dying list. The Death
      animation started by `order_die` ran one step on the old sprite before it was replaced.
   A hidden gas building, which melee cannot produce, dies normally.
9. `stop_moving(U)`.
10. If not hidden: `end_collision_tracking(U)`: it leaves the unit finder and a landed building
    clears its occupied footprint (`unit-finder.md`).
11. Not a building: invisibility effects cleared; off the invisible list if no longer counted; a
    cloaked unit is decloaked (with a local sound).
12. A landed building (producer death, `production.md` 1.6): cancel an
    add-on under construction (order 0x25 with an incomplete current build unit); detach an add-on
    (`unit_detach_addon`: `cancel_addon_construction_and_make_unit_neutral` on the
    add-on, the link cleared, anim 0x12 with the add-on as the iscript unit; witnessed in
    `addon-f7950`); cancel research (tech not 0x2C) and upgrade (not 0x3D), tested
    separately (75 % refunds, `cancel_research_on_unit_death` and
    `cancel_upgrade_on_unit_death`: each resource `cost * 3 / 4` truncated, the
    upgrade's cost at the player's current level in 16 bits; the player's bit cleared; tech or
    upgrade, research time and target level reset; no animation); if the current queue entry is
    at most 0x69 (`unit_build_queue_entry_is_unit`), `clear_build_queue`; local
    placement refresh. Witnessed: a Forge destroyed while upgrading, Dragon's Lair frame 12120. **Zerg**
    (race 0): a morphing building gets its completed flag set, then
    `update_creep_spread_for_unit` (`creep.md` 3.4); on failure unit flag 0x4000.
13. A flying-building type whose landing byte (+0x117) is set: clear tile flag
    0x08000000 over its placement footprint at the order target (`clear_unit_placement_tile_flag`:
    `tx = x / 32`, `ty = y / 32` truncating toward zero, `w`, `h` the placement size
    / 32, rectangle from `(tx - w / 2, ty - h / 2)` of `w × h`). The database calls this call
    site `start_unit_dying_removal`; it is not a tail call and the function continues.
14. A path is freed.
15. A secondary target unit (+0x158) with secondary order 0x26 (Train) or 0x3F (Train Fighter)
    is killed.
16. Secondary order 0x17 if not already (target and state cleared).
17. `drop_powerup`.
18. Removed from all selections (`commands.md` 3.7), the client selection and the selection
    circle. Hotkey groups are not touched: dead tags stay until a recall drops them.
19. Counters: all-units −1; completed −1 if completed (no score adjustment).
20. Local placement check (UI).
21. Unlinked from its player list.
22. Unlinked from the revealer list (scanner sweep 0x21, map revealer 0x65), else the hidden list
    if hidden, else the active list; inserted into the dying list at the **second position**.

The order queue is not cleared here (Die's activation already emptied it), vision is not
touched, and the unit's own fields (order, position, hit points 0) remain readable.

### 1.6 Hangars

`unit_clear_hangar_children`, for a dying Carrier or Reaver `P` (and when one is
marked hallucinated):

1. **Inside** (head +0x108, count +0x118): while the count is not 0, take the head, advance the
   head to its next link, clear the child's parent link, `kill_unit(child)`, count −1.
2. **Outside** (head +0x110, count +0x119), from the head: clear the child's parent link; if it
   is not a Scarab (0x55), shorten its death timer to **`rand_between(15, 45, source 0x27)`**;
   advance; clear the child's next and previous links; count −1.
3. Outside head = null.

So each interceptor in flight draws once, in list order, and dies 15 to 45 timer steps later
unless already shorter; scarabs in flight keep flying with no parent. The inside loop clears only
the parent link: a killed child's next and previous links stay stale until its own
death cleanup, where, orphaned, `unit_unlink_hangar_child` zeroes them. An inside child, killed
here, is hidden and destroyed without animation in its own `order_die`. An orphaned interceptor
in Strafe Unit (0x40) skips the parent's shield and leash tests and keeps strafing until its death
timer, unless it reaches state 0 or switches to Return (0x45), both of which `kill_unit` it at once
(`special-units.md` 1.10).

A completed Interceptor or Scarab that dies on its own is unlinked from its parent
(`unit_unlink_hangar_child`): with no parent, both its links are zeroed; else it is
removed from the inside or outside list (by its outside byte, +0x120) and that count is
decremented.

Witnessed, every step exact: Carriers dying with Interceptors in flight (`cv-f27400` 27516,
`cv-f30440` 30505 and 30512: the 0x27 draws and the orphans' deaths 15 to 45 frames on), a Carrier
dying with an Interceptor in production (`cv-f30440` 30702), an Interceptor shot down beside its
living Carrier (30461), and Reavers dying with Scarabs inside and in production (`tvp-f20160`
20175, 20382). A Reaver dying with a Scarab in flight: `scarab-f10100` (a legacy PvT, frame
10118, every frame to 10250, exact from frame 0).

### 1.7 `remove_references(U, include_hidden)`

**For each active-list unit `i`**, in list order:

1. Secondary target unit (+0x158), order target unit (+0x80), move target unit (+0x28),
   previous attacker (+0xB8), related unit (+0xC0), irradiated-by (+0x1A8): each set to null if
   it is `U`. Stored positions are kept.
2. A worker: current harvest target (+0x118) null if `U`; if `is harvesting` (+0x122) is set and
   harvest target (+0x128) is `U`, both cleared.
3. Else a landed building: add-on link (+0x108) null if `U`.
4. A rally-capable type (0x6A, 0x6F, 0x71, 0x72, 0x82..0x85, 0x9A, 0x9B, 0xA0, 0xA7): if the
   rally unit (+0x178) is `U`, it becomes null and the **rally point (+0x170) becomes `U`'s
   current position**.
5. Its subunit (when it is a subunit type): steps 1 to 4 and 6 on the subunit
   (`clear_unit_references_to_unit`, which recurses into its own subunit).
6. Each queued order whose target unit is `U` is removed (`remove_queued_order`, highlight count
   adjusted), walking from the head with the next order taken first.

**Then, with `include_hidden`** (every death): a local portrait reset;
`clear_unit_references_to_unit` on each hidden-list unit (the same six steps); and if `U` is a
worker with a harvest target,
`remove_worker_from_resource_gathering(target, U)` (`gathering.md` 2.1). Without it (`hide_unit`),
only the portrait reset when `U` is hidden.

Not cleared by this walk: units on the dying and revealer lists; nydus, silo, hangar and transport
links (step 2 and 3 of 1.5 handle those); AI records; and hotkey tags.

### 1.8 Ownership change and elimination

**`eliminate_defeated_player(p)`**:

1. Not a shared control game: a computer slot becomes type 0x0B, a human slot 0x0A. *(A shared
   control game turns the slot type of every player 7 down to 0 sharing `p`'s team byte: computers
   0x0B, humans 0x0A.)*
2. Capture the flag or sudden death (the template's victory condition 4 or 5): `p`'s
   player list from the head, each next unit read before acting. Subunits and removed or dying
   units are skipped; hidden ones (passengers, a carried powerup) are not. A powerup with a
   carrier goes through its carrier (`unit_remove_cargo_and_carrier_state`, as for trigger Kill:
   `special-units.md` 1.13); any other unit gets `kill_unit`, with its death animation.
3. Otherwise each unit of `p`'s player list, from the head, the next taken first:
   `cancel_addon_construction_and_make_unit_neutral`:
   1. An add-on under construction is canceled (`cancel_addon_construction`).
   2. `set_unit_player(unit, 11)`, below.
   3. Unless a hallucination, secondary order 0x17 if not already.
4. Local vision masks (replay and observer only).

Subunits are on the player list and on no main list (`kernel.md`; witnessed: `polestar-windows`
frame 14200, Goliath 2992's turret 2991 is on player 0's list and on neither the active nor the
hidden list, likewise every tank and Goliath turret in `polestar-long` frame 14500). A turret
always comes before its base on the player list (`create_unit`
allocates the base first and both are inserted at the head; `unit_changing_player` moves the base
then recurses into the turret, again at the head), so the turret moves first and the base's
recursion returns early. The other order cannot happen; it would be harmful (the prefetched next
would be the moved turret, at the head of player 11's list). A unit that has been killed but not yet stepped into `order_die` is still on the
list: it changes owner, and its new idle order is refused because it holds Die.

**`set_unit_player(unit, q)`**, in order:

1. For each tech the unit's type uses (a table in the executable) that its current owner has
   researched: mark it researched for `q`.
2. For each upgrade the type uses (a table in the executable): raise `q`'s level to the old owner's
   if higher. So player 11 accumulates the techs and upgrade levels of every type it is given.
3. Removed from all selections and the client selection.
4. A landed building (flag 0x2): if the current queue entry (`unit_build_queue_entry_is_unit(unit,
   0)`, relative to the current slot) is at most 0x69, `clear_build_queue` and animation 0x14
   (WorkingToIdle); then, separately, `cancel_research` and `cancel_upgrade` (the 100 % command
   refunds) credited to the **old owner**. A unit in production that
   was already given to 11 (it comes earlier in the list) is refunded to 11 by `clear_build_queue`
   (witnessed: a Gateway's Dragoon, Pole Star frame 14528).
5. Carrier (0x48) and the reaver family (0x51..0x53): `clear_build_queue`.
6. `unit_changing_player(unit, q, 1)`, unless already `q`: AI removal; a morphing
   Zerg building gets its completed flag for the duration; counters −1 on the old owner (all
   units; completed if completed); **unlinked from the old list and inserted at the head of
   `q`'s list**; owner = `q`; counters +1 (score only for players below 11); the morphing flag
   restored; `clear_stale_weapon_target_references` (its own order target, and every
   active and hidden unit's or subunit's order target equal to it, become null when the order
   uses weapon targeting and the two are no longer enemies; witnessed: scenario
   `stale-target-addon`, a Marine's target cleared as a landing Command Center takes back its
   Comsat Station); a Protoss landed building sets the
   pylon refresh flag; `give_ai` (nothing for 11); its subunit, recursively; speed upgrade flags
   re-applied; a carried flag is dropped.
7. `q` below 8: sprite player bytes. Not for 11, so player 11's units keep the old owner's sprite
   player, which `units_are_enemies` reads for a player-11 target. Player 11's own alliance row
   and column are all 1 in melee (`map-init.md` 2.8).
8. For each of the **type's** upgrades (the table of step 2) at a non-zero level for `q`:`
   player_gained_upgrade`, which walks all of `q`'s units.
9. Stop here if the unit is building an add-on, is incomplete, is a single-entity type
   (powerups), an Interceptor (0x49), Scarab (0x55) or Nuclear Missile (0x0E), or has unit flag
   0x40 (inside a transport).
10. Issue immediately by `q`'s slot type: 1 the units.dat computer idle order, 3 0xA1, 7 0xA2,
    anything else the human idle order (`human_ai_idle`). In melee player 11 (type 0) takes the
    last branch (1.2), so a Probe gets Guard, a Nexus Nothing, a Hatchery 0x65.

The elimination is synchronous: it runs inside the trigger resolution (1.10) or the leave command
(1.11), so the moved units are player 11's for the whole following object step.

### 1.9 Melee victory: the two conditions

`triggers\Melee.trg` gives every active player two triggers (`map-init.md` 3.10), run in this
order for each player in `execute_player_triggers`.

**Defeat: "Current Player commands at most 0 of unit 231".** `trigger_condition_command`
counts `trigger_unit_count(player, 231, completed_only = comparison != at most)`,
so "at most" counts all units, incomplete ones included. The group ids are:

| Id | Name | All units | Completed only |
|---|---|---|---|
| 229 (0xE5) | Any unit | men + buildings | men + buildings completed |
| 230 (0xE6) | Men | game +0x2CF4[p] | +0x2D24[p] |
| **231 (0xE7)** | **Buildings** | **game +0x2E44[p]** | +0x2E74[p] |
| 232 (0xE8) | Factories | game +0x2F94[p] | +0x2FC4[p] |
| other below 0xE9 | that type | +0x3234[type × 12 + p] | +0x5CF4[type × 12 + p] |

Unit 231 is **Buildings**, not Factories. The counters are snapshots of the arrays
`player_unit_counters_apply_b` (all units) and `apply_a` (completed) keep (`unit-timers.md`
3.10): the cache (`prepare_trigger_unit_count_cache_all_map`) is invalidated at
each trigger run (and by the unit-changing trigger actions) and re-copied by the first Command
condition that runs (`trigger_condition_command`). It copies the all-units and completed-units
count tables and a third copy of game +0x2CF4..+0x3234 (the scores and supply). Witnessed:
`polestar-f1290` frame 1304 to 1305. By the units.dat group flags column
(`star_edit_group_flags`):

- **Buildings**: group flag 0x10 and not 0x08. In melee: every Terran, Zerg and Protoss building
  type, add-ons, gas buildings, the Nydus Canal, the Creep, Spore and Sunken Colony, Pylon,
  Shield Battery, Photon Cannon, Missile Turret, Bunker. A lifted Terran building counts (its type
  is unchanged). A Drone counts once it has turned into its building type.
- **Men**: group flag 0x08, plus, in the all-units counts only, the eggs 0x24, 0x3B, 0x61, which
  have neither flag.
- **Factories**: group flag 0x20: 0x6A, 0x6F, 0x71, 0x72, 0x82..0x85, 0x9A, 0x9B, 0xA0, 0xA7.
- Excluded from every count: hallucinations and subunit types. Units are counted under their
  owner; a gas building that reverts to a geyser leaves its owner's count.

A player is defeated when its buildings count, all units, is 0 at a trigger run.

**Victory: "Current Player has at most 0 Opponents".** `trigger_opponent_count(P)`:

1. 0 if `P` is 8 or above, or `P`'s slot type is 7 (neutral) or 3 (rescuable).
2. Otherwise, over active players `p` (`next_active_player_id`: slot type 1 to 4 or
   7, and not eliminated: type 0x0A or 0x0B, or a human or computer whose game result byte
   +0xE610 is 1 or 2; `player_is_eliminated_or_departed`) with type neither 7 nor 3,
   **taking `p = P` or `p` mutually allied-victory with `P`** (alliance byte 2 in both
   `[P][p]` and `[p][P]`):
   - mark every other active player `q` (type neither 7 nor 3, `q != p`) for which `[q][p]` or
     `[p][q]` is not 2.
3. The result is the number of marked players.

So opponents are the active players not in mutual allied victory with `P` or with any of `P`'s
mutual allies; an ally of an ally who is not mutually allied with that ally counts. Defeated
players (result byte 1 or 2) and left players (type 0x0A, 0x0B) are not active. Player 11 is not
active in melee.

**Actions** (`map-init.md` 3.10): Victory sets the current player's per-run state to 3; Defeat
sets 2 unless it is 3 or 4.

### 1.10 Resolution (`update_trigger_victory_states`)

After every player's triggers have run:

1. Outside multiplayer, the result cheats on the local player (`local_player_id`, the first open
   slot of the playing client's lobby in stock playback, `sprites.md` 8.3):
   There Is No Cow Level gives it 3, else Game Over Man 2, then Staying Alive takes 2 or more
   back to 0 (`cheats.md` 2).
2. If any active player's per-run state is 3 or more, every active player still at 0 gets 2; then,
   if every player of `player_trigger_active_flags` (set at game start for each active
   player, never cleared) is at 3 or more, they all get 5. A player who has left still has its flag
   and stays at 0, so the last player standing after a leave gets 3, not 5 (witnessed: Pole Star
   frame 14542, `polestar-f14495`).
3. For players 0 to 7 in order: a non-zero per-run state is stored in the game result byte
   (+0xE610) **only if that byte is 0**; if the byte is now 2, `eliminate_defeated_player`.
4. In multiplayer (`is_multiplayer`), a player whose per-run state is not 0 or 4 has its trigger
   list cleared (witnessed in ShieldBattery playback: `polestar-sb-f14495`, `anthem-sb-f14195`).
   Stock playback is not multiplayer, so a winner and a defeated player keep their lists
   (witnessed: anthem-f14195 frame 14232, fs2v2-f10745 10791, polestar-f14495 14542), and a
   winner's Defeat condition copies the unit count caches at every later run (anthem-f14195
   frame 14263, polestar-f14495 14573).

**What a run writes** (`execute_player_triggers`, walking each list from its tail,
so Defeat runs before Victory). A trigger whose flags have 8 (done) is skipped. One without 1
(running) tests its conditions; if they hold its current action is set to 0. It then gets flag 1
(and, with flag 2, Ignore Defeat, its player's per-run state 4) and runs actions from the current
one; an action that does not complete (Defeat while the state is 3 or 4) leaves it running at that
action for the next run. When the actions end the current action reads 64, and the trigger gets
flag 8, or with flag 4 (Preserve) is rearmed: action 0, flags 0x51 cleared. Victory and Defeat
also set the result-check timer to 45 (`schedule_trigger_result_check_delayed`),
which `step_triggers` counts down only outside a replay. The per-run states are cleared when a
run starts and kept until the next; `trigger_current_player` is 0 until the first run and 8
after every run.

**Cadence and the step's other state.** Runs fall on frames 2, 33, 64, 95, ... (witnessed on Pole
Star, runA and runB). Every frame, before or after any run, the trigger step also counts the
elapsed-time tick (reload 15; each reload adds one to the elapsed game seconds at game +0xE608)
and the leaderboard refresh timer (the same cycle); `map-init.md` 3.10 has the evidence. The
result bytes at +0xE610 read 0 for every player through frame 104 in those captures.

**What a melee game does.** At the run where player B's last building is gone, B's Defeat fires
(state 2) and B is eliminated in step 3: its slot type becomes 0x0A and all its units player 11's.
Its opponents still counted B during that run (B became inactive only at step 3), so the winner's
Victory fires at the next run, 31 frames later; then every other active player at 0 gets 2 and is
eliminated in index order. Neither path draws.

### 1.11 Leave game (0x57)

`handle_game_player_departure(net, player, reason, preserve)`. In a replay the
command handler passes `net = -1` (`commands.md` 4.13):

1. Message text (local).
2. Not a shared control game: by reason, **0x40000006 ("was dropped") →
   `mark_trigger_player_departed`, result 1; any other → `mark_trigger_player_dropped`
  , result 2**. The two database names are swapped against the message. Both: if
   `player` is below 8 and not an observer, clear its trigger list; if its result byte is 0, set it
   and `eliminate_defeated_player`. *(Shared control: only when no connected human remains on the
   team. Stock playback is not multiplayer and never takes this branch; in ShieldBattery playback
   the player passed is the command user's force byte, `live-vs-replay.md` 3.5.)*
3. `clear_player_selection(player)`.
4. Game byte +0xF1 = the player count from `storm_get_player_slot_bounds` *(not read further)*.

The leaver's units become player 11's inside the command step, before the frame's object step.
Alliances and shared vision are untouched.

**Live versus replay.** The branch is chosen by `is_replay`. A live departure (`net` not −1)
also marks the network player left and **sets the trigger execution timer to 1**
(`schedule_trigger_execution_immediate`), which moves the trigger phase. The replay
path does not (4.1); ShieldBattery's dispatcher sets the timer after a replayed Leave Game
(`live-vs-replay.md` 3.2).

### 1.12 The dying-list pass (`step_units`, `kernel.md` 3.2 pass 5)

For each dying-list unit, the next taken first:

0. The iscript unit and flingy globals are set to the unit; the
   iscript bullet global is not touched. A dying building's script can read the unit (its
   `liftoffcondjmp`, Pole Star frame 12053 on a Bunker killed by a bullet).
1. If it has a sprite and is hidden: `destroy_sprite`, link null.
2. `flingy_step_sprite_and_clear_if_empty`: one iscript step; a sprite left with no images is
   destroyed and dropped.
3. Unit flag 0x4000: `throttled_creep_update` (`creep.md` 4.4); while it fails the unit is kept.
4. A unit with a sprite is kept: on a vision refresh frame, if its owner's slot type is 2, it
   reveals range 1 around its position for its owner's vision mask (`vision.md` 1.3); its
   visibility is updated.
5. A unit with no sprite is freed (`free_unit`): unit count −1; its order queue
   cleared (`clear_order_queue`); sprite link null; unlinked from the dying list; its slot
   inserted into the unit free list at the second position (`return_unit_slot_to_free_list`;
   skin bookkeeping is presentation).

So a unit freed from `destroy_unit` (no sprite) is freed in the next unit step's pass 5; a unit
playing Death is freed in the pass whose iscript step empties its sprite. The slot keeps its use
counter, last move target, repulse marker and type id (`unit-creation.md` 7) and every other field
until the next `initialize_unit`.

## 2. State

Per unit, read or written here:

| Field | Offset | Width |
|---|---|---|
| order flags | +0xD7 | `u8`: 1 immediate issue pending, 4 die without animation |
| death timer | +0x19C | `u16` |
| unit flags | +0x140 | 0x1 completed, 0x2 landed building, 0x40 in transport, 0x4000 creep retry, 0x80000 immovable, 0x40000000 hallucination, 0x80000000 self-destructed (not set by archon merging) |
| hangar inside, outside heads and counts | +0x108, +0x110, +0x118, +0x119 | Carrier and Reaver |
| hangar child links, outside byte | +0x108 parent, +0x110 next, +0x118 previous, +0x120 | Interceptor, Scarab *(link names inferred from use)* |
| linked unit (nuke, nydus partner, dot, aura) | +0x128 | reference |
| landing byte | +0x117 | flying building types |
| passenger slots | +0xF4 (16 bytes), +0x1C2 | transports |
| rally point, rally unit | +0x170, +0x178 | rally-capable types |

Per player: slot type (player record +8), team byte (+0xA), game result byte (game +0xE610), the
alliance matrix (game +0xE544, 12 × 12 bytes, `[row][column]`), the counters of `unit-timers.md`
3.10, and researched techs and upgrade levels (player 11 gains entries at ownership changes).

Per game: the trigger execution timer, the per-run victory states and active flags (cleared at
each run), the trigger unit count cache (scratch).

## 3. Ordering and RNG

### 3.1 Draws

| Source | Where | When |
|---|---|---|
| 0x30 | `order_critter` state 0 | direction 0..=255, every leg |
| 0x30 | `order_critter` state 0 | Kakaru only, distance 160..=640, after the direction |
| 0x2F | `order_critter` state 1 | arrival of a non-Kakaru that is not immovable: pause 0..=75 |
| 0x27 | `unit_clear_hangar_children` | each outside Interceptor, in list order: death timer 15..=45 |
| iscript | `order_die` step 6 (Death), the nuke dot's Death, lone sprite 0x176's Init, the geyser's new sprite (`transform_unit`), WorkingToIdle in `set_unit_player`, run to idle in every immediate issue | as the scripts dictate |
| orders | idle orders issued by `set_unit_player` and the flee Move | in their later bodies (Guard: 0x1D) |

No draw in `kill_unit`, `remove_references`, the reference walks, `free_unit`, the dying pass
(beyond iscript), `order_hallucinated`, marking, the trigger conditions, resolution or the leave
path.

### 3.2 Order within a frame

- A unit killed during another unit's step dies (runs `order_die`) at its own next order step:
  this frame if later in the active list, else next frame. Hidden units run it in pass 10.
- `unit_death_cleanup` moves the unit to the dying list during pass 9 or 10; walks choose the next
  unit before the step (`kernel.md` 3.3), so neither walk is disturbed, and the dying unit is next
  stepped in pass 5 of the following unit step.
- The killed passengers and hangar children of a dying unit die at their own next order steps,
  which for hidden ones is pass 10 of the same frame if pass 9 killed them.
- Elimination (in the trigger step, after the object step, `map-init.md` 3.10) and departure (in
  the command step, before it) move units between player lists outside any walk.

### 3.3 The Kakaru map in the first 1350 frames

Each Kakaru (hallucinated, 0xA6, secondary 0x95, timer 1350 at frame 0) draws two source-0x30
values per leg and never pauses; legs are 160 to 640 pixels. The other critters draw one 0x30
per leg and one 0x2F per pause. When the timer expires the Kakaru dies in that body step through
1.3: no Death animation, a lone sprite 0x176, no player counter changes (it was in none), and its
slot is freed in the next unit step's pass 5.

## 4. Observability

- **The dying list order and the free list order** decide slot reuse and so unit tags
  (`kernel.md` 5.1, 5.3). Insertion at the second position of the dying list, and freeing in
  dying-list order, are observable.
- **Player list order** after elimination: moved units are at the head of player 11's list in
  reverse of their old order. Player 11's list is walked by the disruption web pass and by
  anything iterating player units.
- **References**: every cleared field is synced state; the rally point taking the dead unit's
  position and the bullet target taking it (`weapons.md` 2.3) are values, not just clears.
- **Counters**: the buildings count decides defeat; hallucinations never appear in counters.
- **Player 11's techs and upgrade levels** change with every ownership change.
- **Hotkey groups** keep dead tags (`commands.md` 3.5).
- **Lone sprite and sprite pool use** by hallucination deaths and Death scripts.
- **The game result byte and slot types** decide who is active for triggers and vision code.

### 4.1 Live versus replay: the trigger timer at departure

**This differs between a live game and a replay of it, and the engine models both**: a live
departure in `live/depart.rs`, the replayed Leave Game command in `ownership.rs`.

- **Live** (`handle_game_player_departure` with a network player id, not −1): besides the
  elimination of 1.11, `schedule_trigger_execution_immediate` sets the trigger
  execution timer to 1. With the post-decrement of `map-init.md` 3.10, the next trigger step
  reads 1 and does not run; the one after reads 0 and runs, and from then on every 31 steps. The
  trigger phase is moved to the departure.
- **Replay** (the 0x57 command handler, network id −1): the timer is not touched; triggers keep
  their old 31-step phase.

What depends on the phase: the frame at which defeat and victory are detected, and so the frame
at which the eliminations they cause turn units into player 11's (1.10). In a live game with a
departure those frames can differ from a straight replay playback of the same commands. Whether
replay playback compensates elsewhere is open (8).

## 5. Limits and failure

- `kill_unit` is refused at a low order pool for a unit whose current order is not 0x00 or 0x97
  (`orders.md` 5): the unit lives on with its queue already cleared. Witnessed by `cancel-f590`
  (frame 595: a cheat client's queued orders hold the pool at 90%, and each Cancel Morph's kill of
  a Supply Depot under construction is refused).
- A lone sprite 0x176 that cannot be allocated is skipped; the hallucination still dies.
- A dying Zerg building whose recession cannot register (dcreep pool full) stays on the dying list
  until it can (`creep.md` 4.4), keeping its slot.
- `order_neutral_idle` writes player 11's slot type and alliances; it is unreachable in melee
  (1.2).

## 6. Differences from OpenBW (1.16.1)

- **Critter**: matches (direction source 48, Kakaru distance 160..640 else 32, the 75 wait for an
  immovable unit, source 47 with values up to 15 becoming 0). OpenBW sets the move target with its
  own bound clamp; SC:R clamps the order target first with the same bounds.
- **Neutral (0xA2)**: OpenBW makes player 11 a computer, clears both alliance bytes and stops with
  an error; SC:R goes on to attack, give AI and reissue every neutral unit's idle order (1.2).
- **Death timer expiry**: neither sets flag 0x80000000; both kill at 1 → 0. OpenBW's
  `lifetime_expired` is the same flag and is set by the same merge and self-destruct paths.
- **`remove_target_references`**: OpenBW clears the same six fields, the worker and add-on links,
  the rally of the same twelve types (writing the target's position) and queued orders. It does
  not walk a subunit's subunit, and its bullet clear does not set the bullet's target position.
- **Interceptors in flight**: same draw (source 39, 15..45), scarabs excluded in both.
- **Gas buildings**: OpenBW reverts a hidden one too; SC:R only when not hidden. OpenBW clears
  the order target and restores hit points in a different order; the end state matches.
- **Pylon death**: OpenBW falls through from the Pylon case into the Nydus case (a missing
  `break`); harmless.
- **Ownership change**: OpenBW has no computer branch (type 1 → computer idle order) and sets the
  order directly where SC:R issues it immediately (refused for a dying unit, with run to idle and
  activation). Tech grants and upgrade raising match in intent.
- **Departure**: OpenBW maps "left" to 2 and "dropped" to 1, as SC:R does once the swapped
  database names are ignored.
- **Victory conditions**: OpenBW's trigger conditions were not compared.

## 7. Design notes

- Critters are three states and one timer; their only coupling is the RNG and the movement
  interface, so they can live in the same order table as everything else.
- A hallucination needs one bit, the death timer and the 0x95 check list; no counters.
- The dying list can be a small ring of slot indices kept in insertion order with the
  second-position rule; a unit on it needs only its sprite, position, owner and 0x4000 flag.
- Melee victory is fixed code: per player, buildings (all units) = 0 → defeat; opponent count = 0
  → victory; resolution in index order with elimination as the only state change that matters to
  the simulation. The trigger timer phase is state.
- The reference walk of 1.7 (`remove_references`) runs on every hide, so on every gas trip, and
  nearly every unit it visits names nothing. Each unit is tested first without writing
  (`refers_to`) and cleared only on a hit; a miss writes nothing in the game either, so the walk
  order of the writes is unchanged. Beside the unit records, each slot counts its queued orders
  that target a unit (`Units::queued_unit_targets`, kept by the queue's two inserts and its
  removal, reset when a slot is initialized and counted again on import; outside the records
  because the digest prints every field of one), so a queue with none is not read. Debug builds
  clear every unit the test passes over and assert that nothing changed, and check the count
  against the queue.

## 8. Open questions

- The live departure path sets the trigger timer to 1 and the replay path does not (4.1). Whether
  replay playback reaches that timer write some other way (the network layer's caller was not
  found) decides when victory and the post-victory eliminations happen in a replay of a game
  someone left.
- `remove_unit_from_transport` with `place_at_transport` true and no related unit only clears the
  flags; when that arises was not traced.
- Game byte +0xF1 written at departure, and whether anything synced reads it.
- Whether `ai_remove_unit` does anything for a unit with no AI in a human-only game.
