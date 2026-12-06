# Orders: the framework and the idle bodies

Every unit carries a main order, a secondary order and a queue of further orders. This spec is the
framework around them: the queue, how orders are issued and activated, the per-unit body pass that
runs them, and the order bodies every game runs from its first frame (death, stop, move, the idle
orders of workers, combat units, buildings, larvae and overlords). Combat, spell, construction,
training, gathering and transport bodies have specs of their own; section 1.9 is their dispatch
table and names the family of each.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*. Addresses are for that executable; function names are
the Binary Ninja database's, corrected in place where they mislead. Order ids, unit ids and flags
are hex as the game uses them; names follow `crates/broodling-rules/src/generated/orders.rs`
(the game's string table), with OpenBW's name in parentheses where the two differ usefully.

**Witnessed** by `crates/broodling-oracle/tests/early_steps.rs`, which compares the engine with
the real game after both early object steps of every capture it enrolls, among them runA and runB
(Terran against Protoss on Pole Star) and anthem (Zerg against Protoss): the gate (1.5 step 5) on
every unit;
Guard's draw and its switch to 0x03 for human players and for player 11 (8 workers and 8 neutral
eggs on Pole Star, 8 workers on anthem); Nothing on every building and resource; the
`ai_focus_disabled` reload on the disabled door doodads (0xCD) and its absence on idle buildings
(their order timers stay 0); Critter on the Kakarus (`death.md` 1.1); a Hatchery's 0x65, then
0x66 and 0x4E in the same body step, spawning a third larva in step 1; and Larva bodies in both
steps. Player Guard's search does not run within two steps (every Guard gate fires in step 1 and
the next gate is 9 frames later); 1.6.3 steps 2 to 5 are witnessed by the whole replays of
`tests/replay_run.rs` (`combat-orders.md` 1.2).

Two parts of the executable are obfuscated with anti-tamper code that Binary Ninja decodes as
junk: the middle of `do_next_queued_order` (to (unnamed)) and short stubs in some
bodies. Where this spec reads through them it says so.

## 1. Contract

### 1.1 The order record and the queue

A queued order holds:

| Field | Width | Meaning |
|---|---|---|
| order id | `u8` | |
| fow unit type | `u16` | the unit type a build order places; 0xE4 means none |
| target position | `i16` x, `i16` y | |
| target unit | unit reference or none | |

Each unit's queue is a doubly linked sequence with a head and a tail. Orders come from a pool of
the `LMTS` order capacity (2000 legacy, 4000 extended; `subsystems.md`). Only the count of used
slots is observable (`kernel.md` 4).

**Highlight count.** Each unit keeps `highlight_order_count` (`u8`, unit +0xC8): the number of its
queued orders whose rules `highlight` column is not 0xFFFF. Adding such an order increments it;
removing one decrements it, and a result of 0xFF is reset to 0. The gathering orders 0x4F..0x5B
count (highlight 231 or 233), so a harvester's queued 0x58 or 0x59 does; 0x96 and 0x97 do not
(`gathering.md` 1.1).

**Low order pool** (`order_pool_supply_is_low`): true when
`used >= capacity - trunc(capacity * 0.1)`, computed in double precision. For every capacity below
2^20 this equals `used >= capacity - capacity / 10`: 1800 of 2000, 3600 of 4000.

### 1.2 Queue primitives

| Primitive | Address | Effect |
|---|---|---|
| `append_order` | | Allocate; on success insert after a given order, or at the tail. An empty pool changes nothing (a status message only). |
| `insert_order_before` | | Refused for a unit with AI (its AI pointer) whose highlight count is above 8 (read, unwitnessed: built, marked "an AI unit's order insertion past 8 highlighted orders"); else allocate and insert before a given order. No pool-low test. |
| `prepend_order_*` | | `insert_order_before` the head, or `append_order` into an empty queue. Fow unit 0xE4. |
| `remove_queued_order` | | Unlink one order, adjust the highlight count, free the slot. |
| `remove_first_queued_order` | | The same for the head. |
| `clear_order_queue` | | Remove every order from the head. |

Freed order slots go back to the pool at once; a later allocation in the same frame may reuse
them, which is unobservable.

### 1.3 Issuing an order

`prepare_issue_order(unit, order, target, fow, clear)` is the single path behind every
"issue" helper. In order:

1. **Dying units take nothing.** If the unit's current order is 0x00 (Die), return.
2. **Trim the tail.** Repeat while the queue is not empty, looking at the tail order `t`:
   - `clear` false: stop unless `t` has the same order id as the new order; else remove `t`.
   - `clear` true: if `t`'s rules `interruptible` column is 1, remove it. Otherwise stop, unless
     `t` has the same order id as the new order, in which case remove it.
   So a plain queue (clear false) drops trailing duplicates of the new order, and a replacing
   issue (clear true) strips the tail back to the last non-interruptible order.
3. **Construction reset.** If the current order is 0x21 (Build, OpenBW ConstructingBuilding), the
   new order is 0x96 (Reset Collision) and the highlight count is at least 8: append it
   unconditionally. Then continue; step 4 will refuse the second append.
4. **Queue limits.** If the pool is low or the highlight count is at least 8, and the **current**
   order does not bypass the limits (below), return. The queue has already been trimmed.
5. **Cloak.** If the new order is 0x6D (Cloak): put the current order (its id, target and fow
   unit) at the front of the queue, put Cloak (fow 0xE4) in front of that, clear unit flag 0x1000,
   and activate the next order through `unit_begin_next_queued_or_idle_order` (1.4), which makes
   Cloak the current order. Called from `issue_immediate_order_*`, the caller's
   `do_next_queued_order` then takes the copy of the old order, so the unit restarts what it was
   doing: nothing cloaks and no energy is spent. Witnessed: scenario `cloak-targeted`, a moving
   Wraith with Cloaking Field given a targeted 0x6D. Main order 0x6D has no body in either
   dispatch table (1.9), so it sticks whenever no second activation follows: a unit in an iscript
   no-break section (flag 0x2000) activates nothing here, and its `NoBreakCodeEnd` (1.4)
   activates Cloak alone, leaving main order 0x6D with the old order queued behind it and the
   unit running nothing until reordered *(read, not witnessed; built, with a unit test in
   `iscript/tests_flow.rs`)*; the same would follow from an `issue_order_*` caller passing
   0x6D. A command never queues 0x6D (its `queueable` column is 0, so 1.3's command path issues
   it immediately). The human Cloak command uses the secondary order instead (`unit-modes.md`
   1.14).
6. Otherwise `append_order` the new order.

**Limit bypass** (`active_order_can_bypass_queue_limits`), tested on the unit's
current order. In a live game, or a replay whose `BFIX` flags have bit 2 set, or whose `GCFG`
build variant is not 5, or whose build is above 8153: current order 0x00 or 0x97 (Reset Collision,
the harvester one). Build 8153 exactly: 0x00 only. Builds below 8153: always. This is
`QueueLimitExemption` in `crates/broodling-core/src/ruleset.rs`. The gate tests the order the unit
is running, not the order being queued: a harvester running 0x97 can re-queue itself
(`order_reset_collision_harvester`, 1.6.7), which is what the BFIX fix is about.

**Callers.**

- `issue_order_*`: `prepare_issue_order` with the caller's `clear`.
  The order stays queued; nothing is activated.
- `issue_immediate_order_*`: set order flag 1 (unit +0xD7), then
  `prepare_issue_order` with `clear` true, then `do_next_queued_order` (1.4). This is "set the
  order now".
- `kill_unit`: see 1.6.1.
- **Commands** (`unit_issue_or_queue_order_by_target_kind`): an order arrives
  immediate unless the command asks to queue **and** the order's rules `queueable` column is 1
  **and** the current order is not one of 0x02, 0x03, 0x17, 0x5D, 0x98, 0xAF (Guard, Player
  Guard, Nothing, Pick Up idle, Patrol, Medic). A queued command does not go through
  `prepare_issue_order`: it is refused if the highlight count is at least 8 or the pool is low,
  with no bypass, and otherwise appended. Neither the refusal nor the append activates anything.

### 1.4 Activating the next order

`do_next_queued_order`:

1. *(A burrowed unit with an AI record (+0x1C8) and a non-empty queue only: a preamble about
   unburrowing, not specified here.)*
2. If the unit is **not interruptible** (unit flags & 0x3000: 0x1000 order not interruptible,
   0x2000 iscript no-break), continue only if the head order is 0x00 (Die). Otherwise, or with an
   empty queue, return. Order flag 1 stays set.
3. Remove the head order (its slot is freed) and take its id, target and fow unit.
4. Unit flags: 0x1000 set if the new order's `interruptible` column is 0, else cleared; 0x8 and
   0x08000000 cleared. Order flag 1 cleared.
5. *(Obfuscated span; read as anti-tamper code with no effect on game state.)*
6. **Order wait = 0** (unit +0xC9) and **move-target update timer = 0** (+0x147).
7. Set the order (`set_object_order_*`), state 0 in every case:
   - target unit: the order target is that unit and its **current** position; fow 0xE4;
   - else fow not 0xE4: the stored position, no unit, that fow unit;
   - else: the stored position, no unit, fow 0xE4.
8. A unit with no AI record has its previous attacker (+0xB8) cleared. The test is the unit's
   AI pointer (+0x1C8), not its owner: a unit with any AI record keeps its previous attacker.
9. **Run to idle** (`unit_reset_unbreakable_iscript`): clear unit flag 0x2000 and
   sprite flag 0x80, then by the main image's current animation start, on every image of the
   sprite: GndAttkInit or GndAttkRpt → GndAttkToIdle; AirAttkInit or AirAttkRpt →
   AirAttkToIdle; CastSpell → WalkingToIdle; SpecialState1 on sprite 0x1E9 → WalkingToIdle;
   AlmostBuilt on sprite 0xEF, 0x8C or 0xC2 → GndAttkToIdle; anything else, nothing
   (`sprite_apply_animation_reset_policy`). Then clear flingy flag 0x8. Each started
   animation steps its script once inline (`iscript.md` 6.1), so this can draw.
10. **Turret.** If the unit is not itself a subunit type and its subunit is one (units.dat flag
    0x10): map the order through the parent's rules row: its return-to-idle order gives the
    subunit's return-to-idle order, its attack-unit order the subunit's attack-unit order, its
    attack-move order the subunit's attack-move order; any other order passes through if its
    orders column 4 is 1, else the subunit gets nothing. With a target unit the subunit gets
    order flag 1, `prepare_issue_order(clear = true)` and `do_next_queued_order`; otherwise
    `issue_immediate_order_at_position_with_unit_id` with the position and fow unit.

The movement interaction is only step 6 and the flags in step 4; the move target itself is left
for the new body to set.

**When activation happens.**

- Immediately, from every `issue_immediate_*` call and from `kill_unit`.
- From a body finishing: `unit_begin_next_queued_or_idle_order` activates the
  queue head with order flag 1 set, or with an empty queue issues the rules' return-to-idle order
  immediately (a unit with an AI record gets 0x9C instead, whoever owns it: the test is the AI
  pointer, `computer-ai-towns.md` 3.8).
  `unit_begin_next_queued_or_idle_order_clearing_flag_1000` clears unit flag
  0x1000 first.
- From main order 0x17 (Nothing) when the queue is not empty (1.6.4).
- From iscript `NoBreakCodeEnd` (`unit_end_unbreakable_iscript`): clear flag 0x2000
  and sprite flag 0x80; if the queue is not empty **and order flag 1 is set**, run to idle and
  activate. Order flag 1 therefore means "an immediate order arrived while the unit could not be
  interrupted".

### 1.5 The active unit's body

`step_active_unit_body`, run for each active-list unit in pass 9 of `kernel.md` 3.2,
and for each revealer in pass 14 (the walk, next unit chosen before the step):

1. Selection-circle flashing, for units that are neither subunits nor hidden. Presentation only.
2. `step_unit_timers`, in this order:
   1. order timer (+0x70), ground, air and spell cooldowns: each decremented if not 0;
   2. shields: if the unit has shields and they are below the rules maximum × 256, add 7 and
      clamp;
   3. **zergling family with ground cooldown 0: order wait = 0**;
   4. the being-healed flag is cleared;
   5. if completed or not hidden: the status-effect counter (+0x1B2) counts 0..7, and on wrapping
      to 0 runs `step_unit_status_effect_timers`;
   6. **an incomplete unit stops here**;
   7. HP regeneration (+4 in 1/256 units while below maximum and above 0, if the rules flag it);
   8. energy for completed spellcasters (+8 to the cap, or cloak upkeep; out of energy while
      cloaking sets the secondary order to 0x17);
   9. move-target update timer: decremented if not 0;
   10. death timer: decremented if not 0, and **`kill_unit` when it goes from 1 to 0** (the rest of
       the timers are skipped);
   11. a Terran landed or lifted building at or below 33% displayed HP takes 20 burn damage
       (`damage_unit(unit, 0x14, none, last attacker, 1)`).
   The timers and status spec owns the detail of 5, 7, 8 and 11.
3. **Main order**, `step_order`, below.
4. **Secondary order**, below.
5. **Subunit.** If the unit has a subunit and is not itself a subunit type: the iscript unit
   context switches to the subunit and `step_active_unit_body` runs on it (timers, its main and
   secondary order, its own iscript step). The iscript **flingy** context is not switched; it
   stays the parent *(read; what it affects belongs to the iscript spec)*.
6. **Iscript.** The unit's sprite runs its images once (`flingy_step_sprite_and_clear_if_empty`);
a sprite left with no images is dropped from the unit.

So a parent's orders run before its turret's, and both before either's animation step.

**`step_order`**, in order:

1. **Before anything else**, each returning without the gate: 0x00 (Die) → `order_die`; 0x30
   (Build Self, Protoss) → `order_protoss_build_self`; 0x81 (Nuke Track) →
   `order_nuke_track`; 0xAE (Warp In) → `order_warp_in`.
2. **Disabled** (unit flag 0x400, or a lockdown, stasis or maelstrom timer):
   `ai_focus_disabled` and return. The wait is not decremented.
3. Not disabled, but unit flag 0x20000 (can move, `unit_has_can_move_flag`) clear
   and 0x8000 (`unit_has_cannot_attack_flag`) set, both in the unit flags word
   (+0x140): run `ai_focus_disabled` and continue. Bit 0x8000 is the **disruption-web flag**: the
   only code that sets it is `unit_set_under_disruption_web` (called only from the
   web pass), and `kernel.md` 3.2 pass 3 clears it on every ground unit each frame before this
   step runs. So only an immobile ground unit standing in a disruption web this frame (a building,
   in practice) takes this branch; an idle building otherwise does **not**. Witnessed: in all
   three captures the Command Center, Nexus, Hatchery, mineral fields and geysers keep order timer
   0 through both early steps, while the disabled doors (0xCD) on Pole Star reload it to 15.
   `ai_focus_disabled` sets the order timer to 15 if it is 0, then, for a locked down,
   maelstrommed or webbed unit, searches 0x280 pixels around it for units with AI to threaten
   (`computer-ai-military.md` 7.5); units without AI are untouched.
4. **Every-frame orders** (1.9, first table). Their body runs, then **control falls through to
   the gate**.
5. **The gate.** Read the order wait and store it minus 1. If the value read was not 0, return.
   Otherwise set the wait to 8, run `update_ai_air_focus_for_unit` (any owner; only units with AI
   react, `computer-ai-military.md` 7.5), clear the AI spell flags (+0xD6), and dispatch the
   gated orders (1.9, second table).

Because step 4 falls through, an every-frame body that activates a new order (order wait 0) has
that order's gated body run in the same call.

**Secondary orders** (after the main order, every frame, no gate): 0x95 (Hallucination) runs
`order_hallucinated` even when disabled; for a disabled unit nothing else runs;
otherwise 0x25 Build Add-On (`order_build_addon`), 0x26 Train (`order_train`),
0x3F Train Fighter (`order_train_fighter`), 0x44 Shield Battery
(`order_shield_battery`), 0x4E Spawning Larva (`order_spawning_larva`),
0x66 Spread Creep (`order_spread_creep`), 0x6D Cloak, 0x6E Decloak,
0x83 Cloaking Nearby Units (`order_cloaking_nearby_units`). Any other
secondary order, 0x17 included, does nothing.

Setting a secondary order (`unit_set_secondary_order`) clears its target and state;
the `_if_changed` variant does nothing when the id is unchanged.

### 1.6 Bodies

#### 1.6.1 Die (0x00) and the death sequence

**`kill_unit`**: drop a carried powerup; clear the queue; set order flag 1;
`prepare_issue_order(Die, target position = the current order target's position, no unit, fow
0xE4, clear)`; `do_next_queued_order`; remove the unit from its AI. Die is not interruptible and
bypasses step 2 of 1.4, so it becomes the order at once, with order wait 0. If the unit's current
order is already Die, `prepare_issue_order` does nothing. `kill_unit_without_death_animation`
 sets order flag 4 first.

**`order_die`** runs every frame from `step_order` (active) or
`step_hidden_unit_frame` (hidden), outside any gate, and has no state test:

1. Order flag 4: hide the unit (`hide_unit`).
2. A subunit: its sprite's main image moves to the front of the parent sprite's image list
   (`transfer_unit_order_to_unit`; the name misleads), the subunit is destroyed and
   the link cleared.
3. Order state = 1.
4. Hidden now: hide (again) and `destroy_unit`.
5. Otherwise a hallucination whose unit flag 0x80000000 is clear: a sound, a lone sprite 0x176 one
   elevation above, then hide and destroy.
6. Otherwise: start the Death animation on the unit (`unit_set_iscript_animation(unit, 1, 1)`,
   which steps it once inline) and `unit_death_cleanup`.

`destroy_unit` destroys the subunit, runs `unit_death_cleanup`, then destroys the sprite.

**`unit_death_cleanup`**, in outline; `death.md` 1.4 to 1.7 has every step with what it writes:

1. Type-specific links: hangar children, a ghost's nuke dot, a nuke silo's missile (killed), a
   missile's silo, a nydus partner (killed), a pylon's aura and pylon list link, workers
   gathering from a dying resource.
2. Transport: a loaded unit is forced out; a dying transport kills its passengers (a bunker tries
   to unload each first).
3. **References** (`remove_references`), for every active unit: a secondary target,
   order target unit, move target unit, previous attacker, related unit or irradiator equal to the
   dying unit is cleared (the stored position is kept), queued orders targeting it are removed
   from the queue, worker and building links and rally targets are cleared; then the hidden list.
   Then bullets' targets and the AI.
4. A subunit type: inserted into the dying list (second position), removed from its player list,
   counters, done.
5. A visible Refinery, Extractor or Assimilator becomes a Vespene Geyser instead
   (`transform_unit(unit, 0xBC)`, order set raw to the geyser's human idle order 0x17, player 11)
   and the function returns: it does not die. In order: an Extractor first loses
   the creep of its footprint at once (`place_unit_creep_area`, `creep.md` 3.4); the completed
   counters drop if it was completed; completed flag off; the transform; the raw order (no
   target, state 0, fow 0xE4); hit points to the geyser's maximum; `unit_changing_player(unit,
   11)`; the sprite's player set to 11 (`apply_to_unit_and_subunit_chain`); completed flag on and
   the completed counters (with score) up. Witnessed for a canceled Extractor (`anthem-long`,
   frame 1921 onward).
6. Otherwise: `stop_moving`; **`end_collision_tracking` (it leaves the unit finder here)** unless
   hidden; invisibility cleared and a cloaked unit decloaked; a landed building cancels add-on,
   research, upgrade and build queue, and Zerg buildings start creep recession; a landing
   building clears its target footprint (`clear_unit_placement_tile_flag`, the call
   site the database names `start_unit_dying_removal`; not a tail call); the path is freed;
   a secondary order 0x26 or 0x3F kills its unit in production; the **secondary order becomes
   0x17**; powerup dropped; selections and counters updated; unlinked from its player list and
   from the revealer, active or hidden list; **inserted into the dying list at the second
   position**.

The unit's own queue is not cleared here; `free_unit` clears it when the dying-list
pass frees the slot, which happens on the first dying-list pass after the unit has no sprite and,
for a creep-flagged unit, after its creep recession allows (`kernel.md` 3.2 pass 5). The flag
is unit flag 0x4000, set when the recession could not register every tile because the
disappearing-creep pool was full; the dying-list pass retries it every fourth call through a
shared timer (`throttled_creep_update`; `creep.md` 4.4).

On the frame of death the rest of the body still runs: the secondary order is now 0x17 so does
nothing, the subunit is gone, and the iscript step advances the Death animation a second time.

#### 1.6.2 Stop (0x01)

`order_stop`, gated: `stop_moving_and_reset_target_waypoint` (mark
pathing stopped, stop the flingy, clamp the move target to the map as in `movement.md` 7.1, store
it as move target and waypoint if it changed, move-target update timer 15, facing target = move
target), run to idle (1.4 step 9), `unit_begin_next_queued_or_idle_order`.

#### 1.6.3 Guard (0x02) and Player Guard (0x03)

Every worker, ground and air combat unit and Egg has Guard as its human idle order
(`units.rs`, `human_ai_idle`); Overlord, Dropship and Shuttle are the exception (1.6.8).

**Guard** (`order_guard`), gated: **order timer = draw over 0..=15, source 0x1D**.
The draw comes first, for every owner. Then for an owner whose slot type is not 1 (computer;
`unit_player_is_computer`) the order id becomes 0x03 directly (state, target and wait
unchanged), so player 11 in melee (slot type 0) gets 0x03 too: witnessed on Pole Star's 8
neutral eggs. *(Computer owners get 0x9C; with an AI whose byte +0x10 is 1, 0xA0; without an AI,
0x03 only for a hero, else 0x9C.)*

**Player Guard** (`order_player_guard`), gated:

1. With a previous attacker and no AI of its own (the test is the unit's own AI pointer,
   `unit->ai == 0`, not the owner's slot type): if the two are enemies and the unit can attack it,
   `attack_unit(unit, attacker, true, false)`, unit flag |= 8, return. Otherwise clear the
   previous attacker. A unit with an AI keeps its previous attacker.
2. If the order timer is not 0, return. Set it to 15.
3. A subunit-type unit sets its facing target to its parent's facing target.
4. If the target acquisition range (`get_target_acquisition_range`: the per-game
   derived value of `map-init.md` 2.8, not the raw units.dat column, plus upgrade bonuses;
   `combat-orders.md` 1.1) is 0, return.
5. `pick_auto_target`: a square query of half-size `range * 32 + 64` (as `i16`)
   around the unit, unclamped (`find_unit_in_square_with_callback` and the border query do not
   clamp), with `range` + 2 in a bunker and no sight-range minimum there; otherwise, for a unit
   with an AI, at least the units.dat sight range. If it yields a target,
   `attack_unit(unit, target, true, false)`. With no candidate it writes only scratch globals.

The combat pass owns `pick_auto_target` and `attack_unit`. No draw was seen in
`pick_auto_target`'s own body.

**A worker with nothing to attack**, the steady state of the opening: its first gated body (the
frame its idle order was issued, since issuing sets the wait to 0) draws once (source 0x1D) for an
order timer of 0..=15 and becomes Player Guard. Thereafter, every 9 frames, Player Guard checks the
order timer, which `step_unit_timers` lowers by one per frame; on the first gate where it reads 0
it is set to 15. Every worker then runs an empty `pick_auto_target`: the derived acquisition range
is 1 for SCV, Probe and Drone alike (the Probe's and Drone's raw 0 is raised by their 32-pixel
weapons), so the query has half-size 96. No further draws. The gate phase is restaggered by the kernel's timer
walks.

#### 1.6.4 Nothing (0x17), Fatal (0xBC) and the inert ids

**Main order 0x17**, gated: if the queue is not empty, `do_next_queued_order` (without setting
order flag 1). Nothing else. It is the human idle order of Command Center, Nexus, every
non-attacking Terran and Protoss building except Pylon, most Zerg buildings, mineral fields and
geysers. **Such a building does, each frame:** its timers (1.5 step 2), which count its order
timer down to 0 and leave it there; then every 9 frames the empty Nothing body. No draws. Its
order timer cycles 15, 14, ..., 0, 15 (the `ai_focus_disabled` reload of 1.5 steps 2 and 3) only
while it is disabled or inside a disruption web.

**Secondary 0x17** does nothing (1.5).

**0xBC** (Fatal) is the order `initialize_unit` writes during creation (`unit-creation.md` 3.2);
it is not in either dispatch table, so a unit holding it runs nothing.

Hidden units return from 0x17 before their gate (1.7), so their wait does not count down.

#### 1.6.5 Move (0x06, also 0x33)

`order_move`, gated:

- State 0: with a target unit, `set_unit_move_target_unit` (`movement.md` 7.1 "to a
  unit", then facing target = the target's position); otherwise `set_unit_move_target_position`
  ("to a point", then facing target = the point). If the call reports success, state
  = 1. It fails only through the computer-player hook.
- State 1: when the unit's position equals its move target (`unit_move_target_reached_state`),
`unit_begin_next_queued_or_idle_order`; a computer-owned unit also clears its
  previous attacker.

#### 1.6.6 Initing Creep Growth (0x65), Spread Creep and Spawning Larva: the Hatchery

Hatchery, Lair, Hive, Creep Colony, Spore Colony and Sunken Colony have 0x65 as their human idle
order.

**0x65** (`order_spread_creep_init`), gated: issue the rules' return-to-idle order
immediately (0x17 for the hatchery family and Creep Colony, 0x12 Tower for Sunken and Spore
Colony; 0x9C for a unit with an AI: the test is `unit->ai`, not the owner), then set the
secondary order to 0x66 if it is not already. Witnessed on anthem's Hatchery in early step 1: the
activation leaves order wait 0, so the same body step's 0x66 runs Spawning Larva, which spawns a
larva (larva timer 37), and the creep timer becomes 15.

**Secondary 0x66** (`order_spread_creep`), every frame:

1. Hatchery, Lair or Hive (0x83..0x85): run the Spawning Larva step below.
2. Creep timer (`u8`, unit +0x118): if not 0, decrement and stop. Else set it to 15 and advance
   the creep spread (`advance_unit_creep_spread(0x85, x, y)`: always with the Hive's type). While
   that reports progress, stop. Progress is 1 (a tile placed) **or 2** (nothing placed, but an
   occupied candidate tile was seen), so a building with a mineral field or other building in its
   creep rectangle stays on 0x66 for good (`creep.md` 3.2, 3.3). When it reports 0, the secondary
   order becomes 0x4E for the hatchery family, else 0x17.

**Secondary 0x4E, Spawning Larva** (`order_spawning_larva`), every frame:

1. Act only if the **order wait is 0** after this frame's main order step, and the owner is not
   player 11. Left alone, that is the frame before each main gate fires, so once every 9 frames;
   any activation (order wait 0) adds an extra one.
2. Count the hatchery's larvae: `find_unit_in_square_with_callback` (half-size 0x100 around the
   hatchery) over units of type 0x23 that are not hidden and whose related unit is this hatchery,
   stopping at 3. With 3, stop.
3. Larva timer (`u8`, unit +0x116): if not 0, decrement and stop.
4. Set the timer to 37 (0x25). Find a position (`find_larva_spawn_position`, `placement.md` 1.7);
   none: timer = 3, stop.
5. `create_unit(0x23, position, owner)` (all of `unit-creation.md` 2 and 3); on failure stop,
   leaving the timer at 37. Otherwise complete it without placement
   (`complete_unit_without_placement`), set its related unit to the hatchery, set its
   parent side into its order state (`larva_set_parent_edge`: signed `i16` tests
   against the hatchery's collision box, `x < left` → 0, else `y < top` → 1, else `x <= right` →
   3, else 2), and register it with the hatchery's AI if any (`hatchery+0x1C8` non-null).

So with fewer than 3 larvae a hatchery spawns one every 38 checks, about every 342 frames.

#### 1.6.7 Reset Collision (0x96) and the harvester's (0x97)

Both run every frame.

**0x96** (`order_reset_collision`): sprite elevation from the rules, ground-unit flag
set, unit flags "normal" and "gathering" cleared, overlapping units marked for collision recheck,
`reset_unit_movement`; with an empty queue, queue the return-to-idle order (`clear` false); then
`unit_begin_next_queued_or_idle_order_clearing_flag_1000`.

**0x97** (`order_reset_collision_harvester`):

- If the queue head is one of 0x4F, 0x51, 0x52, 0x53, 0x55, 0x56, 0x57, 0x58, 0x59 (bit mask
  0x7DD from 0x4F; not 0x50 or 0x54): queue 0x97 again (`clear` false, so it replaces a trailing
  0x97) and activate the head. The harvester keeps a pending collision reset behind its gathering
  orders. This re-queue is what the limit bypass protects.
- Otherwise: clear "normal" and "gathering", mark overlapping units in its collision box for
  recheck, queue the return-to-idle order if the queue is empty, `reset_unit_movement`, and
  activate with `unit_begin_next_queued_or_idle_order_clearing_flag_1000`.

"Normal" is unit flag 0x200000 (no unit collision, the database's `unit_set_is_normal_flag`) and
"gathering" is 0x800000. The return orders 0x54 and 0x5A are outside the mask, so a harvester
runs this reset once on every trip, the frame after mining ends or after leaving a gas building
(`gathering.md` 1.2).

The new order is activated with order wait 0, and since every-frame bodies fall through to the
gate (1.5), its gated body runs in the same frame.

#### 1.6.8 Larva (0x4D) and Pick Up idle (0x5D)

**Larva** (`order_larva`), gated. `H` is the related hatchery.

1. If `H` exists and the larva is not within 10 pixels of it, set the move target to `H`
   (`set_unit_move_target_unit`). "Within" is `unit_is_within_distance_of_unit(larva, 10, H)`:
the collision-box gap of `combat-orders.md` 1.1, not a center distance.
2. If the larva is not at its move target, continue only if the move target has a unit, the
   stored move-target point differs from that unit's position, and the point's tile has no creep.
   Otherwise return. Every creep test here is tile flag 0x00400000 at `(x / 32, y / 32)`, signed
   and truncating (`pixel_tile_matches_flag_masks`), not the tile id.
3. If there is no `H`, or the move target unit is not `H`: if the larva's own tile has no creep,
   `kill_unit` and return.
4. **Draw, source 0x14.** `x = pos.x + (r & 8 ? 10 : -10)`, `y = pos.y + (r & 0x80 ? 10 : -10)`.
5. If `x` (as `u16`) is not below the map width, or `y` not below the height, or `(x, y)` has no
   creep, return.
6. If `H` exists and `(x, y)` is not on the larva's side (order state 0: `x <= box.left`; 1:
   `y <= box.top`; 2: `x >= box.right`; 3: `y >= box.bottom`, with `H`'s collision box, unsigned
   comparisons; another state is a fatal error): if the larva's own position is on its side,
   return; otherwise the target becomes the side's outside point: state 0 `(box.left - 10, H.y)`,
   1 `(H.x, box.top - 10)`, 2 `(box.right + 10, H.y)`, 3 `(H.x, box.bottom + 10)`.
7. `set_unit_move_target_position(x, y)`.

Larva's human idle order is 0x4D; its computer idle order is 0x9C.

**Pick Up idle** (`order_transport_idle`), the human idle order of Overlord, Dropship
and Shuttle, gated: if the order target unit exists and can enter this transport, prepend 0x5E
targeting it and activate. Otherwise a unit with AI takes immediate 0x9C, and any other does
nothing (`aud-5105-f0`, `aud-900-f0`: a computer's map Shuttle and Dropship, which have guard
AI). While a unit is being picked up the transport alternates 0x5E and 0x5D every gate
(`unit-modes.md` 1.5.2).

#### 1.6.9 Other idle orders named by the rules

| Idle order | Units | Body |
|---|---|---|
| 0x04 Turret Guard | turrets | every frame, `order_turret_guard`; combat |
| 0x12 Tower | Missile Turret, Photon Cannon; Sunken and Spore Colony through 0x65 (their return-to-idle order, 1.6.6) | gated, `order_tower_guard`; combat |
| 0x14 Vulture Mine | Spider Mine | gated, `order_spider_mine`; combat |
| 0x32 Carrier, 0x3A Reaver | Carrier, Reaver | gated hangar idle; combat |
| 0x61 Powerup | powerups, beacons' flags | gated, `order_powerup` |
| 0x7C Nuke Train | Nuclear Silo | every frame, `order_nuke_train`; production |
| 0x82 Initializing Arbiter | Arbiter | every frame, `order_init_arbiter`; spells |
| 0x8C Scanner | Scanner Sweep | gated; spells |
| 0xA4 Initing Psi Provider | Pylon | below |
| 0xAF Medic | Medic | gated, `order_medic_idle`; spells |

**0xA4** (`order_init_pylon_power`), gated: if the pylon is not already linked into
the pylon list, link it at the head, add its power aura and set the pylon-refresh flag (`kernel.md`
3.2 pass 12). Then issue the return-to-idle order (0x17) immediately, and then call
`unit_begin_next_queued_or_idle_order_clearing_flag_1000`, which with the now empty queue issues
0x17 immediately a second time. Both activations are draw-free and leave the same state.

- **Linked** means: the pylon is the head (`first_pylon`), or its next or previous
  link is set. The links are unit +0x170 (previous) and +0x178 (next), overlaying the rally
  fields (32-bit +0xF8, +0xFC). Insertion is at the head.
- **The aura** (`add_pylon_aura`): `create_sprite_from_pool(0x141, x, y, player 0)`,
  an ordinary sprite in the tile-row list (not a lone sprite), elevation 1, its pointer stored at
  unit +0x128 even when null. Its main image 0x248's Init adds overlays 0x24A, 0x249 and 0x24B,
  each directly before its creator: four images, one sprite, no draws. Nothing steps it. In a
  replay it is created hidden (sprite flag 0x20) with visibility mask 0 (`sprites.md` 7.3).
- Already linked: no aura and no refresh, but the idle orders are issued the same.

Witnessed on Pole Star's Pylons (`polestar-long`, and every frame of `polestar-f3800`): each
aura reads sprite flags 0x20 and visibility mask 0.

#### 1.6.10 Follow (0x31, gated)

`order_follow`. No draws. `T` = the order target unit.

1. `T` null: the next queued or idle order.
2. A unit with computer AI only: if its own displayed hit points equal its maximum, the next
   order.
3. **State 0**: `set_unit_move_target_unit(unit, T)` (`movement.md` 7.1; it fails only through
   the computer hook, leaving state 0). A Nydus Canal `T` the unit can enter: issue 0x2F at it
   immediately; a Shield Battery `T` that can recharge it: 0x42; either ends the body. Otherwise
   state 1 and fall through.
4. **State 1** (and the end of state 0): if the order timer is not 0, stop. Otherwise order timer
   = 7 (lowered before each body, so the rest runs every 8th frame). Then, in order:
   - `T` is an enemy the unit can attack (`units_are_enemies`, `can_attack_unit`): issue Guard
     (0x02) immediately, without a target (witnessed: Fighting Spirit 2v2 frame 5938,
     `fs2v2-long`).
   - The unit is not in the air and `T` is not in its region group
     (`are_units_in_same_pathing_group`): `stop_moving_and_reset_target_waypoint`;
     the order stays.
   - `T`'s owner (remapped as an observer slot if flagged) has record type 3 or 4 and the unit
     is not within 1 of `T`: `set_unit_move_target_unit(unit, T)`.
   - Not within 0x60 of `T`: `unit_update_move_target_unit_if_ready(unit, T)`.
   - Within 0x60 and `T` is a landed building or the unit's queue is not empty: the next order.
   - Otherwise `stop_moving_and_reset_target_waypoint`; the order stays.

"Within" is `unit_is_within_distance_of_unit` (`gathering.md` 1.3: the gap between
the two collision boxes with right and bottom + 1, `approximate_distance` unsigned). Witnessed:
Pole Star frame 2226, an SCV following another (`polestar-f2200`): state 1, order timer 7 and
move-target update timer 15 after the first body.

### 1.7 Hidden units

`step_hidden_unit_frame`, for each hidden-list unit in pass 10 of `kernel.md` 3.2:

1. A subunit (when the unit is not a subunit type): the iscript unit context switches to it and
   `step_hidden_unit_frame` runs on it first.
2. `step_unit_movement` (the state machine only; no area reveal).
3. `step_unit_timers`.
4. Main order, **with no disabled test** and no `ai_focus_disabled`:
   - Before the gate, each returning without it: 0x00 Die → `order_die`; 0x03, 0x04, 0x16, 0x5C
     → issue immediately 0x05 (Bunker Guard) if the unit is in a bunker, else 0x17; 0x11 →
     `order_power_up_unknown`; 0x1D → `order_infest3`; 0x53 →
     `order_harvest_gas`; 0x61 → `order_powerup`; 0x7D → `order_nuke_launch`;
0x96 and 0x97 as in 1.6.7; **0x17, 0x18, 0xA2, 0xAF, 0xB0 → nothing**.
   - Everything else goes through the same gate as active units (read, decrement, fire on 0, set
     8), then: 0x05 → `order_bunker_guard`; 0x60 → `order_load_unit_ai`;
0x9C → `unit_issue_bunker_guard_order_if_in_bunker`; 0xA1 →
     `order_rescuable_idle`; 0x55 → a call to `unit_is_standard_worker` whose result
     is discarded (no effect); anything else nothing.
5. Secondary order, with no disabled test: only 0x3F, 0x6D and 0x6E run.
6. The iscript step.

### 1.8 Units in other conditions

- **Disabled** (flag 0x400, lockdown, stasis, maelstrom): only the four orders of 1.5 step 1 run;
  the wait is frozen; the order timer is reloaded to 15 at 0; secondary orders other than 0x95
  stop; timers, the subunit and iscript still run.
- **Under construction**: timers stop after the status-effect counter (1.5 step 2.6). The
  construction orders 0x2C, 0x2D (Terran and Zerg) run every frame, 0x30 (Protoss) before the
  disabled test. A building under construction takes the step 3 order-timer reload only while
  it is inside a disruption web.
- **Inside a disruption web** (unit flag 0x8000, set each frame by `kernel.md` 3.2 pass 4; ground
  units only): an immobile one runs `ai_focus_disabled` before its body (1.5 step 3); every
  flagged unit is refused attacks and non-spell bullets (`spells-protoss.md` 1.5).
- **Dying**: on the dying list only; no order runs (`kernel.md` 3.2 pass 5).
- **Hidden**: 1.7.

### 1.9 Dispatch tables

**Every frame, active units** (after the disabled test, before the gate):

| Order | Handler | Address | Family |
|---|---|---|---|
| 0x04 Turret Guard | `order_turret_guard` | | combat |
| 0x16 Turret Attack | `order_turret_attack` | | combat |
| 0x1A Drone Build | `order_drone_build2` | | construction, Zerg |
| 0x1E Build (SCV) | `order_scv_build` | | construction, Terran |
| 0x1F Build (Probe) | `order_probe_build` | | construction, Protoss |
| 0x21 Build (constructing) | `order_constructing_building` | | construction, Terran |
| 0x22 Repair | `order_repair` | | construction, Terran |
| 0x29 Zerg Birth | `order_zerg_birth` | | training and morphing |
| 0x2A Morph (unit) | `order_unit_morph` | | training and morphing |
| 0x2C Build Self (Terran) | `order_terran_build_self` | | construction |
| 0x2D Zerg Build Self | `order_zerg_build_self` | | construction |
| 0x41 Strafe Unit (scarab) | `order_scarab_attack` | | hangars |
| 0x42 Recharge Shields | `order_recharge_shields_unit` | | spells |
| 0x47 Building Land | `order_building_land` | | lift-off and landing |
| 0x48 Building Lift Off | `order_liftoff` | | lift-off and landing |
| 0x4B Research | `order_research_tech` | | research and upgrades |
| 0x4C Upgrade | `order_upgrade` | | research and upgrades |
| 0x58 Harvest | `order_harvest_minerals_interrupted` | | gathering |
| 0x59 Harvest | `order_harvest_minerals_unknown` | | gathering |
| 0x5B Harvest (interrupted) | `order_harvest_interrupted_shield_recharge` | | spells (shield recharge's interrupt marker, not gathering) |
| 0x62 Siege Mode | `order_siege_mode` | | siege |
| 0x63 Tank Mode | `order_tank_mode` | | siege |
| 0x69 Warping Archon | `order_archon_warp` | | spells (archon) |
| 0x6A Completing Archon | `order_archon_summon` | | spells (archon) |
| 0x7C Nuke Train | `order_nuke_train` | | nukes |
| 0x82 Initializing Arbiter | `order_init_arbiter` | | spells |
| 0x96 Reset Collision | `order_reset_collision` | | this spec |
| 0x97 Reset Collision (harvester) | `order_reset_collision_harvester` | | this spec |
| 0x9B CTF COP | `order_ctf_cop_idle2` | | not melee |
| 0xA5 Self Destructing | `kill_unit` | | this spec |
| 0xA6 Critter | `order_critter` | | critters |
| 0xB0 Medic Heal | `order_medic_heal` | | spells (`spells.md` 2.1) |
| 0xB1 Heal Move | `order_medic_move` | | spells (`spells.md` 2.1) |
| 0xB2 Medic Hold Position | `order_medic_hold_position` | | spells (`spells.md` 2.1) |
| 0xB3 Medic Heal (to idle) | `order_medic_heal_to_idle` | | spells (`spells.md` 2.1) |
| 0xB7 Warping Dark Archon | `order_dark_archon_meld` | | spells (archon) |

Plus 0x00, 0x30, 0x81, 0xAE before the disabled test (1.5).

**Gated** (`step_order` second switch):

| Order | Handler | Address | Family |
|---|---|---|---|
| 0x01 Stop | `order_stop` | | this spec |
| 0x02 Guard | `order_guard` | | this spec |
| 0x03 Player Guard | `order_player_guard` | | this spec; acquisition is combat |
| 0x06 Move, 0x33 | `order_move` | | this spec |
| 0x07 Reaver Stop | `order_reaver_stop` | | hangars |
| 0x09, 0x1C, 0x23, 0x36, 0x3C, 0x50, 0x72 | `order_obscured_target` (move to a target, then its order) | | combat |
| 0x0A Attack Unit | `order_attack_unit` | | combat |
| 0x0B Attack Fixed Range | `order_attack_fixed_range` | | combat |
| 0x0C Attack Tile, 0x0D Hover | empty function | | none |
| 0x0E Attack Move | `order_attack_move` | | combat |
| 0x0F | `complete_unit_infestation` | | spells (infestation, `spells.md` 3.7) |
| 0x11 Powerup | `order_power_up_unknown` | | powerups |
| 0x12 Tower | `order_tower_guard` | | combat |
| 0x13 Tower | `order_tower_attack` | | combat |
| 0x14 Vulture Mine | `order_spider_mine` | | combat |
| 0x15 Stay In Range | `order_stay_in_range` | | combat |
| 0x17 Nothing | inline (1.6.4) | | this spec |
| 0x19 Drone Start Build | `order_drone_build` | | construction, Zerg |
| 0x1B Infest Mine | `order_infest` | | spells (infestation, `spells.md` 3.7) |
| 0x1D Infest Mine | `order_infest3` | | spells (infestation, `spells.md` 3.7) |
| 0x20 Build (Protoss) | `issue_probe_build_order`: order becomes 0x1F, state 2, and `order_probe_build` runs inline (scenario `build-0x20`) | | construction, Protoss (`construction.md` 1.4.1) |
| 0x24 Place Add-On | `order_place_addon` | | add-ons |
| 0x2B Morph (building) | `order_building_morph` | | construction, Zerg (`construction.md` 1.5.5) |
| 0x2E Build (nydus exit) | `order_build_nydus_exit` | | construction, Zerg |
| 0x2F Enter Nydus Canal | `order_enter_nydus_canal` | | transports |
| 0x31 Follow | `order_follow` | | 1.6.10 |
| 0x32, 0x38, 0x39 | `order_carrier_idle_attack_unit_or_hold_position` | | hangars |
| 0x34 Carrier Stop | `order_carrier_stop` | | hangars |
| 0x35 Carrier Attack | `order_carrier_attack` | | hangars |
| 0x37 Carrier Ignore (move, then engage; both hangar families) | `order_carrier_move` | | hangars |
| 0x3A, 0x3D, 0x3E | `order_reaver_idle_attack_unit_or_hold_position` | | hangars |
| 0x3B Reaver Attack | `order_reaver_attack` | | hangars |
| 0x40 Strafe Unit (interceptor) | `order_interceptor_attack` | | hangars |
| 0x43 Recharge Shields | `order_recharge_shields_area` | | spells |
| 0x45 Return (interceptor) | `order_interceptor_return` | | hangars |
| 0x46 Drone Land | `order_drone_land` | | construction, Zerg |
| 0x4A Lift Off | `order_lifting_off` | | lift-off and landing |
| 0x4D Larva | `order_larva` | | this spec |
| 0x4F, 0x51 Harvest, Harvest Gas | `order_harvest_or_harvest_gas_move` | | gathering |
| 0x52 Harvest Gas | `order_harvest_gas_start` | | gathering |
| 0x53 Harvest Gas | `order_harvest_gas` | | gathering |
| 0x54, 0x5A Return Gas, Return Minerals | `order_return_resources` | | gathering |
| 0x55 Harvest Minerals | `order_harvest_minerals_move` (its tail is mis-split as `order_harvest_state_machine`) | | gathering |
| 0x56 Harvest Minerals | `order_harvest_minerals_start` | | gathering |
| 0x57 Harvest Minerals | `order_harvest_minerals` | | gathering |
| 0x5C Enter Transport | `order_enter_transport` | | transports |
| 0x5D Pick Up (idle) | `order_transport_idle` | | this spec |
| 0x5E Pick Up (transport) | `order_load_unit_transport` | | transports |
| 0x5F Pick Up (bunker) | `order_load_unit_bunker` | | transports |
| 0x60 Pick Up | `order_load_unit_ai` | | transports |
| 0x61 Powerup | `order_powerup` | | powerups |
| 0x64 Watch Target | `order_watch_target` | | combat |
| 0x65 Initing Creep Growth | `order_spread_creep_init` | | this spec |
| 0x67 Stopping Creep Growth | `order_spread_creep_stop`: the idle order as 0x65 gives it (0x9C with AI, else return-to-idle) at once, then secondary 0x17 if changed (scenario `creep-stop`) | | creep |
| 0x6B Hold Position | `order_hold_position` | | combat |
| 0x6C, 0x88 Hold Position | inline: state 0 stops like Stop and sets state 1; then like 0x17 | | combat |
| 0x6F Unload | `order_unload` | | transports |
| 0x70 Move Unload | `order_move_unload` | | transports |
| 0x71, 0x73, 0x77..0x7A, 0x8E..0x93, 0xB4, 0xB5, 0xB9, 0xBA | `order_cast_spell` | | spells (`spells.md` 1.3) |
| 0x74 Burrow | `order_burrow` | | burrow |
| 0x75 Burrowed | `order_burrowed` | | burrow |
| 0x76 Unburrow | `order_unburrow` | | burrow |
| 0x7D Nuke Launch | `order_nuke_launch` | | nukes |
| 0x7E Nuke Paint | `order_nuke_paint` | | nukes |
| 0x7F Nuke Unit | `order_nuke_unit` | | nukes |
| 0x80 Nuke Ground | `order_nuke_ground` | | nukes |
| 0x84 Place Mine | `order_place_mine` | | combat |
| 0x85 Right Click Action | `order_right_click` | | commands |
| 0x86 Sap Unit | `order_sap_unit` | | combat |
| 0x87 Sap Location | `order_sap_location` | | combat |
| 0x89 Teleport (recall) | `order_recall` | | spells |
| 0x8B Place Scanner | `order_scanner_sweep` | | spells (`spells.md` 2.10) |
| 0x8C Scanner | (unnamed): kills the sweep on order signal 4 | | spells (`spells.md` 2.10) |
| 0x8D Defensive Matrix | `order_defensive_matrix` | | spells (`spells.md` 2.4) |
| 0x94 Hallucination | `order_hallucination` | | spells |
| 0x98 Patrol | `order_patrol` | | move family |
| 0x99, 0x9A CTF COP | `order_ctf_cop_init`, `order_ctf_cop_idle` | | not melee |
| 0x9C..0xA0, 0xA3 | computer AI orders | | computer AI (0x9C, 0x9F: `computer-ai-towns.md` 3.3, 3.7; 0x9D, 0x9E: `computer-ai-military.md` 4.6; 0xA0, 0xA3: `computer-ai-guards.md` 7) |
| 0xA1 Rescue Passive | `order_rescuable_idle` | | not melee |
| 0xA2 Neutral | `order_neutral_idle` | | neutral units |
| 0xA4 Initing Psi Provider | `order_init_pylon_power` | | this spec |
| 0xA7..0xAD traps and doodads | `order_trap`, door and doodad orders | | not melee |
| 0xAF Medic | `order_medic_idle` | | spells (`spells.md` 2.1) |
| 0xB6 Mind Control | `order_mind_control` | | spells |
| 0xB8 Feedback | `order_feedback` | | spells |
| 0xBB Junk Yard Dog | `order_junk_yard_dog` | | critters |

Any id in neither table (0x05, 0x08, 0x10, 0x18, 0x25..0x28, 0x3F, 0x44, 0x4E, 0x66, 0x68, 0x6D,
0x6E, 0x83, 0x8A, 0x95, 0xBC and others) does nothing as a main order. 0x18 (Nothing, not
interruptible) is the turret's order while its tank changes mode (`unit-modes.md` 1.12, 1.13). The
transport, burrow, siege and cloak bodies above are specified in `unit-modes.md`; the hangar,
mine, sap, scanner and nuke bodies (and secondary 0x3F) in `special-units.md`.

## 2. State

Per unit, owned here:

| Field | Offset | Width |
|---|---|---|
| main order, order state, order signal | +0x69, +0x6A, +0x6B | `u8` each |
| order fow unit | +0x6C | `u16` |
| order timer | +0x70 | `u8` |
| order target position, unit | +0x78, +0x80 | `i16` × 2, reference |
| queue head and tail | +0xA8, +0xB0 | |
| highlight count | +0xC8 | `u8` |
| order wait | +0xC9 | `u8` |
| AI spell flags | +0xD6 | `u8`, zeroed at each gate |
| order flags | +0xD7 | `u8`: 1 immediate issue pending, 4 die without animation |
| secondary order, state, target | +0xEA, +0x146, +0x150 | |
| larva timer, creep timer (hatchery family) | +0x116, +0x118 | `u8` each |
| unit flags read and written here | +0x140 | 0x8, 0x400, 0x1000, 0x2000, 0x8000, 0x20000, 0x08000000, 0x80000000 |

Previous attacker (+0xB8) and related unit (+0xC0) are shared with combat and production.

Per game: the order pool's used count. The larva-count accumulator and the AI focus globals are
scratch.

## 3. Ordering and RNG

### 3.1 Draws

| Source | Where | When |
|---|---|---|
| 0x1D | `order_guard` | every Guard body: order timer = draw over 0..=15 |
| 0x14 | `order_larva` | each gated Larva body that gets past steps 2 and 3 of 1.6.8 |
| 0x0C | `do_attack_main` | each weapon fire through `do_attack` (`combat-orders.md` 1.5) |
| 0x0D | `unit_try_stationary_attack` | each stationary fire: Hold Position, Tower Attack, Bunker Guard |
| 0x13 | `pick_random_target` | Hold Position, Tower Guard, Bunker Guard, when the chosen bucket holds 2 or more |
| iscript | run to idle (1.4 step 9), Death (1.6.1) | when an animation is started inline |
| creation | larva spawn (1.6.6) | everything `unit-creation.md` 2 lists for a larva |

No draw was seen in the queue primitives, `prepare_issue_order`, `do_next_queued_order`'s readable
code, Stop, Move, Player Guard's own body, Nothing, the creep orders or the pylon order.

### 3.2 Order within a frame

- A unit's main order runs after its timers and before its secondary order, its turret, and its
  own iscript step (1.5).
- An activation inside a body (order wait 0) is seen by the next order step of that unit: the same
  call if it came from an every-frame body, else the next frame. Spawning Larva also fires on an
  activation frame.
- An activation from outside the unit's step (a command, `kill_unit` from another unit's attack,
  a `NoBreakCodeEnd` in an iscript step) takes effect at the unit's next gate: this frame if the
  unit has not yet been stepped in the body pass, the next otherwise.
- A unit whose death timer expires is killed inside its timers and runs `order_die` in the same
  body step.

### 3.3 Every writer of the order wait

Indexed field references plus the hand-read activation; the obfuscated spans could hide more.

| Site | Address | Value |
|---|---|---|
| main order timer walk (`kernel.md` 3.7) | | 0..7 by list position |
| active gate | | wait − 1 each call; 8 when it fires |
| hidden gate | | the same |
| activation (`do_next_queued_order`) | | 0 |
| `step_unit_timers`, zergling family with ground cooldown 0 | | 0 |
| `order_hold_position`, after a target is found | | 0 |
| `order_bunker_guard`, after a target is found | | 0 |
| `order_reaver_idle_attack_unit_or_hold_position` | | 0 |
| `order_carrier_move` | | 0 |
| `order_ctf_cop_idle` | | 15 |
| `do_attack_main`, weapon cooldown `c` not 0 and wait > `c − 1` | | `c − 1` |
| `do_attack_main`, facing outside the weapon's arc | | 0 |
| `unit_can_fire_weapon`, facing outside the arc | | 0 |
| `unit_try_stationary_attack`, cooldown `c` not 0 and wait > `c − 1` | | `c − 1` |
| `unit_try_stationary_attack`, facing outside the arc | | 0 |
| `order_return_resources` | | 75 |
| `begin_resource_gathering_or_wait` | | 0 |
| `end_unit_disable_effect` | | 15, after its gathering resume, so a resumed worker's 0x57 or 0x53 first runs 16 frames later |
| unit creation | `initialize_unit` | 0 *(inferred: zeroed field range)* |

Saved-game loading and EUD writes also write it; neither is in scope. `order_spawning_larva`
reads it (1.6.6).

## 4. Observability

- **Order id, state, target, fow unit, queue contents, order timer, order wait, secondary order and
  its state** are all synced state and appear in captures. The order timer of every building
  cycles (1.6.4), so it cannot be dropped for idle buildings.
- **The queue's order** is observable through activation order and through the tail trim of 1.3.
- **Highlight count** decides refusals at 8; it is not a plain queue length.
- **Order flag 1** is observable only through `NoBreakCodeEnd` (1.4).
- **Order slot identity** is not observable; only the used count is (`kernel.md` 4).
- **The order wait** is read only by the two gates and Spawning Larva.
- Run to idle restarts animations, which move iscript state and can draw (1.4 step 9).

## 5. Limits and failure

- A pool exhausted during `append_order` or `insert_order_before` drops the order silently (a
  local status message only). Before that, at 90% use, `prepare_issue_order` refuses for any unit
  whose current order is not 0x00 or 0x97.
- **`kill_unit` is subject to that refusal.** It clears the queue, so the highlight count is not
  the problem, but with the pool at 90% or more a unit whose current order is not 0x00 or 0x97 is
  not given Die and keeps its order. Unreachable in ordinary melee; witnessed by `cancel-f590`,
  where a cheat client fills the pool (`death.md` 5).
- A replacing issue to a unit with 8 highlighted queued orders is refused after the tail trim, so
  the queue may shrink and the new order still not be added.
- `insert_order_before` has no pool-low test and no limit for a unit without AI.
- A Larva in an order state above 3 and a Larva-side test with such a state are fatal errors
  ("ChkLarvaStray").
- Every queue walk terminates: each loop removes an order or stops.

## 6. Differences from OpenBW

- **Queue limits in `prepare_issue_order`** (1.3 step 4) and the Reset Collision special case
  (step 3) are absent from OpenBW's `set_queued_order`, which only checks limits on the
  command-queue path, with a fixed 1800 where SC:R uses 90% of capacity (3600 with extended
  limits).
- **Cloak issue path** (1.3 step 5) is implemented; OpenBW stops with "cloak fixme".
- `insert_order_before` refuses for units with AI above 8 highlighted orders; OpenBW has no
  such test.
- **Activation** clears the previous attacker only for units without computer AI; OpenBW clears
  its auto target always. The computer-owned burrow preamble has no OpenBW counterpart.
- **Gate extras**: SC:R calls `update_ai_air_focus_for_unit` and zeroes the AI spell flags at each
  gate firing.
- **0xAE Warp In** runs a body every frame; OpenBW errors. **0x9B** has a body; OpenBW errors.
- **Hidden units**: 0x11 and 0x61 run bodies; OpenBW errors. Gated 0x60, 0x9C and 0xA1 run bodies
  where OpenBW errors on 0x5C, 0x9C and 0xA1; SC:R handles 0x5C before the gate like 0x03.
- **Spawning Larva**: a failed larva creation leaves the timer at 37; OpenBW sets 3 for any
  failure.
- **Initing Creep Growth**: SC:R issues the idle order before setting the secondary order; OpenBW
  sets the secondary first. No observable difference *(inferred)*.
- **Guard** for computer owners picks among 0x9C, 0xA0 and 0x03; OpenBW only has Player Guard.
- **Move**: SC:R stays in state 0 when the move target could not be set (the computer hook);
  OpenBW always advances.
- Everything else compared matches: the every-frame list and its fall-through to the gate, the
  gate itself, the order-timer reload for disabled and webbed immobile units, the tail
  trim, the command-queue exceptions (Guard, Player Guard, Nothing, Pick Up idle, Patrol, Medic),
  the interrupt test at activation and Die's exemption, the flags cleared at activation, the run
  to idle table, the turret order mapping, `order_die`, Stop, Nothing, Larva, Spread Creep and
  Spawning Larva's count and timers, Reset Collision and its harvester form, `NoBreakCodeEnd`.

## 7. Design notes

- The queue holds at most a handful of orders per unit in practice, but the pool count is
  observable, so the engine counts allocations against capacity. Which slot an order takes is
  not observable; `orders.rs` keeps them in an arena of linked slots.
- The order wait can become a wake frame (`kernel.md` 7) once the writer list in 3.3 is complete;
  the writers are few and each is a plain store or a cap.
- Idle buildings (Nothing) only count their order timer down to 0 (cycling it from 15 only while
  disabled or webbed). Built as body-dormant units (`unit-timers.md` 7): a unit at rest with a gated
  order, or disabled by the flag alone, takes a short body step of countdowns and the gate (or
  the disabled reload); the gated body and the secondary order step run only when the gate
  opens, and not at all for Nothing with an empty queue. Any order, queued order or secondary
  order written from outside wakes it.
- The every-frame versus gated split is a property of the order id; a table indexed by id with a
  "before the disabled test", "every frame" or "gated" class reproduces both switches.
- Spawning Larva's count (1.6.6 step 2) needs only how many larvae the square holds, up to 3,
  not their order. Once the finder's generation window is closed (`unit-finder.md` 4.6) a border
  query's result depends on the arrays alone, so the engine tests the slots whose type is Larva
  (`Units::kind_bits`, kept by `Units::set_unit_id` and rebuilt by an import) one by one against
  the query's inclusion rule (`Finder::border_query_holds`) instead of querying. While the
  window is open it runs the query, whose marks and generation are then state.

## 8. Open questions

- The obfuscated span of `do_next_queued_order` (to (unnamed)) is assumed to hold
  only anti-tamper code. Every capture the engine matches activates orders, and none has
  contradicted that.
- The hidden gated 0x55 call to `unit_is_standard_worker` may be identical-code folding of a real
  body; it has no effect as read.
- Which iscript opcodes read the flingy context that a turret's step leaves pointing at the parent
  (1.5 step 5).
- The order of `destroy_unit` on a hidden unit inside the hidden walk, which then continues its
  secondary and iscript step on a unit with no sprite.
