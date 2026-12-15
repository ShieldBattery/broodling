# Computer AI: a unit's own abilities

What a computer's unit does on its Computer AI turn (0x9C, `computer-ai-towns.md` 3.3) by
its type: `ai_try_special_ability_by_unit_type` before the AI kind's branch and the race
tails after it; and the order bodies' branches for a unit with AI that they lead into. The
engine is `crates/broodling-core/src/ai/abilities.rs`, with the order bodies named below.
Witnesses and the marks that remain are in sections 3 and 4 and `computer-ai-status.md`.
Section 4 is a unit with AI fetching, boarding and leaving a transport.

## 1. Special abilities and race tails

`ai_try_special_ability_by_unit_type` (`ai/abilities.rs`), true ending the turn.
First, a cloakable type (units.dat flag 0x200, `unit_is_cloakable`) in secondary 0x6D with
nothing to fear decloaks: `unit_set_secondary_order_if_changed(unit, 0x6E)`, and the turn goes
on to its type. Nothing to fear is, in this order: `ai_can_target_attack_this(unit, none)` false
(its order target, an enemy that can hit it from where it stands, or a loaded enemy Bunker); no
previous attacker; `find_nearest_enemy_attacker_unit` none, the finder's nearest
search around the unit over the 0x100 box (`unit-finder.md` 4.4) for another unit that is its
enemy (`units_are_enemies(unit, c)`) and has attack capability; and its order not one of the Nuke
orders 0x7B to 0x81. A map's cloaked unit and a hit's reflex (`computer-ai-military.md` 7.2) both
leave a computer's unit in 0x6D. Then by type:

- **Vulture**, with Spider Mines usable: `find_ai_spider_mine_position`: of the
  player's regions in state 4 or 5 with flag 0x01 or 0x40 (index order), one drawn (`rand(0x2C) %
  n`), its center moved by `(rand(0x2D) & 0x1FF) - 0x100` and `(rand(0x2E) & 0x1FF) - 0x100`,
  clamped to the map; refused off the Vulture's ground group, in an unwalkable region, or with a
  Spider Mine of the player in the 0x60 border box around it. Found: immediate Place Mine (0x84)
  there; true. Place Mine for a unit with AI waits in state 0 while the move is refused, and ends
  once it stops short (reached state not 0) out of range.
- **Siege Tank** with guard AI that does not go home (`ai_try_return_home(unit, 0)`, which may
  issue Computer Return and give false), Tank Siege Mode usable and an empty queue: immediate
  Siege Mode (0x62); true.
- **Dropship** damaged (displayed): its town's repair SCV nearest it on the whole map (below):
  found, Follow (0x31) it, or Unload (0x6F) if loaded; true. None, or at full hit points, and a
  **Shuttle**: the nearest town region (`ai_try_retreat_to_nearest_town_region`; true), else
  Unload if loaded (true), else false. **Overlord**: Unload if loaded (`aud-4692-f22239` f22312,
  `aud-22-f26383` f29510).
- **Arbiter**: the first unit of its player in the 0x280 border box around it with a previous
  attacker and not a building: Attack Move (0x0E) to it; true (`c4342` f73522,
  `aud-4342-f73515`).
- **Carrier, Reaver**: one Interceptor or Scarab as the Train Fighter command asks it
  (`train_fighter`: requirements, `prepare_build_unit`, paid at once; secondary 0x3F unless one
  is in production); false, so the turn goes on.
- **Missile Turret, Spore and Sunken Colony, Photon Cannon**: immediate 0x12 (Tower Guard); true.
- **Shield Battery**, energy 50 or more (displayed): the first unit of the player's list it can
  recharge (`can_shield_battery_recharge`), with no previous attacker, not in an AI attack region
  (`unit_is_in_ai_attack_region(unit, 0)`: military AI in region state 1, 2, 8 or 9;
  with 1 only states 1, 2) and with 40 shields or fewer (displayed, signed): immediate Recharge
  Shields (0x43) at its position; false either way.

Then the tails (`order_computer_ai`), by the unit's type: a mechanical type of
Terran race (`unit_race`, not its owner's race), not in an AI attack region, damaged (displayed),
able to move, unplagued, unirradiated and not a worker looks for its town's repair SCV and
Follows it; **with or without one the turn ends there**. A Siege Tank:
`ai_maybe_order_siege_mode`, outside a campaign (flag 0x20), in 0x9C or 0x02 at its
move target with the tech, Siege Mode (`scn-ai-tank-military` 5917: tanks with military AI
standing in their staging region; a guard tank has sieged by its own guard siege before). A
burrowable type: `ai_try_ability_from_unit_state` (its rdtsc preamble anti-tamper
code that changes no game state): not burrowed, not a Drone, in 0x9C or 0x02 at its move target,
Burrowing usable: immediate Burrow (0x74).

**The repair SCV search** (`find_nearest_unit_in_ai_search_bounds`): the finder's
nearest search from the unit over the map, the unit excluded, for a worker of its player, not in
a transport, with AI, that is its own town's repair SCV (+0x20 of a worker record, the town;
+0x48, the repair SCV). A military record's +0x20 is a region whose +0x48 is never a unit; a
worker type with guard or building AI reports "a worker with guard or building AI as a repair
SCV", which no game reaches: units.dat AI flag 0x2, set on every worker, refuses guard AI
(`add_guard_ai_to_unit`, `give_ai`), a trained worker takes worker AI first, and a
Drone whose building is canceled rejoins its town as a worker (`construction.md`). The SCV then
repairs what follows it (`computer-ai-towns.md` 3.5); Repair (0x22) for an SCV with AI stops
when its target can move and no longer has the SCV as its order target, and stays in state 1
while its move is refused.

**Burrowed (0x75) with AI** (`order_burrowed`): past the gate, when the order timer
is 0 it is reloaded to 7 and `ai_spell_cast(unit, 0)`, else `ai_update_attack_target(unit, 0, 1,
0)`. **The preamble of `do_next_queued_order`**: a burrowed unit with AI whose queue head is not
0, 0x75, 0x76 or 0x9C, not a Spider Mine, and not a Lurker with Guard (0x02) or 0x0B at the
head, gets Unburrow (0x76) inserted before the head at its position, and the clearing call
(`unit_begin_next_queued_or_idle_order_clearing_flag_1000`) starts it.


## 2. The order bodies' branches for a unit with AI

Each tests the unit's AI pointer (or, where named, its owner's slot type); a human's unit never
takes them.

- **Attack Fixed Range** (0x0B, `order_attack_fixed_range`, the Lurker's attack): a
  unit with AI takes `pick_auto_target` as its order target each time (no `update_attack_target`)
  and, its target out of range, takes Attack Move (0x0E) to the target's position instead of the
  next order (`combat-orders.md`, Attack Fixed Range). A burrowed Lurker so given 0x0E unburrows
  first (the preamble above).
- **Repair** (0x22) and **Place Mine** (0x84): section 1.
- **The hangar idle orders** (0x32, 0x38, 0x39 Carrier; 0x3A, 0x3D, 0x3E Reaver; and 0x37 for
  both, `order_carrier_move`): when the hangar step is not ready to launch, a unit
  with AI whose order timer is 0 takes immediate 0x9C (0x37 still rewrites a Reaver with a target
  to 0x3D after it). 0x37's first move waits in state 0 while refused.
  `unit_update_hangar_target_and_check_launch_ready`: a target that cannot be
  reached at once is dropped under Hold or flag 0x08000000, except by a **computer's** unit (slot
  type) with flag 0x8 (set by `ai_update_attack_target` for a hangar user out of range), which
  walks to it; a refused walk is not ready.
- **Nuke Train** (0x7C): its missile done, a silo with AI takes 0x9C (`computer-ai-towns.md`
  2.8; `scn-ai-terran-town`).
- **The Order trigger** (46, `trigger_order_unit_callback`): a unit with guard AI
  given Move (0x06) or Attack Move (0x0E) takes the destination as its home (guard +0x22, +0x24),
  after the order, burrowed or not (witnessed, `scn-ai-trigger-guard`).

## 3. Witnesses

- `scn-ai-abilities` (scenario `ai-abilities`, a melee Terran computer under Medieval Man, as a
  melee game takes no tech settings from the map): a damaged Dropship and a damaged Goliath
  following the repair SCV, which repairs them; a guard Vulture laying a mine (33) and giving up
  its second short of the spot (133); a guard Siege Tank sieging (41); a Zergling burrowing at
  home (17), retargeting while burrowed, unburrowing by the preamble to attack player 0's Marine
  (620) and burrowing again (663). Matches to 890.
- `scn-ai-abilities-p2` (scenario `ai-abilities-p`, a melee Protoss computer): a Carrier and a
  Reaver training one fighter a turn, then fighting a Marine and going back to 0x9C. Matches to
  697.
- `scn-ai-cloak` (scenario `ai-cloak`, Use Map Settings): two computer Ghosts placed cloaked.
  The one alone decloaks on its first turn (27: secondary 0x6D to 0x17, status 0x100 gone); the
  other, beside a human Marine, stays cloaked while it shoots it and decloaks on its first turn
  after the kill (100). Matches to 297.
- `aud-3860-f5550`: a Shield Battery's Recharge Shields from 5556, to the game's end (6103).
- `aud-3943-f10910`: computer Lurkers burrowing by the race tail (10918), to the end (10992).
- `aud-5097-f11780`: a computer Lurker's Attack Fixed Range moving on by Attack Move (11786), to
  the end (26424).
- `aud-4692-f13000`, `aud-4692-f13040`: a burrowed guard Lurker in Attack Fixed Range given
  Attack Move, Unburrow inserted before it (13047).

## 4. Transports

**The fetch.** `ai_prepare_moving_to` (`computer-ai-towns.md` 3.8) asks
`find_available_transport_for_unit(unit, &out)` over the player's units in list
order. A completed, movable transport (`unit_can_transport_units`) whose order target is the unit
is out at once, true. Otherwise one with three quarters of its displayed hit points or more
(`max * 3 / 4`, signed, truncated) or full shields makes the result true; of those the unit can
enter, not in 0x5E or 0x6F, and in 0x70 only toward the region of the unit's own order target,
the nearest is out (`approximate_distance`, strictly less, from 99999999, between the unit's
**exact position** (1/256 pixels) and the transport's pixel position, as read). A true result
with no transport out still refuses the move. The hook then puts the current order back with its
target (fog type 0xE4) in front of the queue (`issue_order_with_target` into an empty queue,
else `insert_order_before` the head), Pick Up (0x60) at the refused point before it, a turret
Nothing, `unit_begin_next_queued_or_idle_order_clearing_flag_1000` and status 0x08000000 on the
unit and its subunit field. `insert_order_before` refuses a unit with AI above 8 highlighted
orders (`orders.md` 1.2).

**Pick Up (0x60)** (`order_load_unit_ai`), gated, also in the hidden pass: a neutral
unit (player 11) takes Nothing loaded, else its return-to-idle order: a passenger waiting in
Pick Up keeps it when its transport is given away, as a loaded unit takes no idle order
(`scn-ai-neutral-pickup`). Loaded: nothing. Else `ai_update_attack_target(unit, 0, 0, 1)` (the
path check, `computer-ai-military.md` 5.1) true returns. An order target that is a hallucination, an
Overlord without Ventral Sacs, no transport, or not targeting the unit is cleared; with none the
search above writes the order target, a false result begins the next order and no transport
waits. The unit unable to enter clears its target. Within 1: `load_unit_into_transport`, the
transport takes immediate Move Unload (0x70) to the unit's order point and, with AI, a queued
Move (0x06) to where it stands. Otherwise the transport gets 0x5E prepended and activated (each
gate; `unit-modes.md` 1.5.2, where a transport with AI waits in state 1), and, the transport's
position reachable (`ai_unit_can_reach_position`: the reachability flood from the
unit's region), the unit faces it and follows it (`unit_update_move_target_unit_if_ready`).

**Boarding.** `load_unit_into_transport` calls `clear_ai_town_repair_worker`: an
SCV with AI stops being its town's repair SCV, the town read from the record's +0x20
(`scn-ai-terran-town`: two SCVs with worker AI sent in by `enter_transport`). For a record that
holds no town (military or guard AI) the engine reports "an SCV with military or guard AI
boarding". A loaded unit's military order is 0x9C at most (`computer-ai-military.md` 2).

**Move Unload (0x70)** for a transport with AI, after its move: on the point's
elevation (`get_terrain_elevation_at_position` of both), within 0xCA0 of it
(`unit_position_in_range`) and with it reachable (`ai_unit_can_reach_position`, the flood from the
transport's region), and carrying no worker, it unloads early: unless a Reaver is aboard and the
point is 0x200 or more away, or a passenger has no place (`find_transport_unload_position`, which
moves each passenger it tries onto the transport, every one before the first that fails), Unload
(0x6F) is prepended and activated.

**Unload (0x6F)** that fails for a transport with AI, not a landed building:
`redirect_ai_transport_after_failed_unload`: of the ground neighbors of its region,
the last in AI state 4, 5, 8 or 9, else the last in state 0, else the last of any other state,
else its own region; an unwalkable one sends it to the nearest town region
(`ai_try_retreat_to_nearest_town_region`), any other gets immediate Move Unload to its center
(witnessed, `c4342` f58969, `aud-4342-f58955`).

**The script area orders** (`computer-ai-scripts.md` 5.4), each of the owner's units the border
query over the script's area finds, in finder order, any owner: `enter_bunker`
(`order_owned_units_in_rect_into_bunker`) Enter Transport (0x5C) into the nearest
Bunker of its player over the map (`find_nearest_owned_bunker_for_unit`: none while
the player has no completed one), when it can enter it; `enter_transport`
(`order_ai_units_in_rect_to_enter_transports`) Enter Transport into the nearest
transport of its player it can enter (`transport_can_load_ai_unit`);
`exit_transport` (`order_ai_transports_in_rect_to_unload`) a transport Move Unload
targeting itself.

**Witnesses.** `aud-4692-f22200` (every frame from 22200: Zerglings refused, the Overlords
fetched, a passenger's 0x60 retargeting with the path check and its transport's 0x5E ended),
`aud-4692-f22000` and `aud-4692-f22239` (boarding, an Overlord's Unload on its turn, Move Unload
unloading early, loaded units' military orders, to 22483); `aud-22-f26383` (Shuttles fetched
for Zealots and Dark Templar, early unloads, a Shuttle hit while loaded, to 29511);
`aud-277-f17099` (to 17323); `corpus-audit` `c22`, `c277` and `c4692` to their ends.
`aud-5105-f209` (`enter_transport` for a campaign town's Dragoons and Shuttle at 210, to 470);
`scn-ai-script-area` (`enter_bunker` and `exit_transport` for a human's units, to 118).
