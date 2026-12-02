# Computer AI: a unit's own abilities

What a computer's unit does on its Computer AI turn (0x9C, `computer-ai-towns.md` 3.3) by
its type: `ai_try_special_ability_by_unit_type` before the AI kind's branch and the race
tails after it; and the order bodies' branches for a unit with AI that they lead into. The
engine is `crates/broodling-core/src/ai/abilities.rs`, with the order bodies named below.
Witnesses and the marks that remain are in section 3 and `computer-ai-status.md`.

## 1. Special abilities and race tails

`ai_try_special_ability_by_unit_type` (`ai/abilities.rs`), true ending the turn.
First, a cloakable type (units.dat flag 0x200) in secondary 0x6D with no target to fear
decloaks (secondary 0x6E) and goes on to its type (reporting "a computer unit's cloak": only the
AI's casts, not built, cloak one). Then by type:

- **Vulture**, with Spider Mines usable: `find_ai_spider_mine_position`: of the
  player's regions in state 4 or 5 with flag 0x01 or 0x40 (index order), one drawn (`rand(0x2C) %
  n`), its centre moved by `(rand(0x2D) & 0x1FF) - 0x100` and `(rand(0x2E) & 0x1FF) - 0x100`,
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
  Unload if loaded (true), else false. **Overlord**: Unload if loaded. The Unload reports "a
  computer transport unloading" (only the AI's transport use, not built, loads one).
- **Arbiter**: the first unit of its player in the 0x280 border box around it with a previous
  attacker and not a building: Attack Move (0x0E) to it; true. Reports "a computer Arbiter's
  assist" (an Arbiter with AI reaches the spell cast first).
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
move target with the tech, Siege Mode (reports "a computer Siege Tank's mode": no witness). A
burrowable type: `ai_try_ability_from_unit_state` (its rdtsc preamble anti-tamper
code that changes no game state): not burrowed, not a Drone, in 0x9C or 0x02 at its move target,
Burrowing usable: immediate Burrow (0x74).

**The repair SCV search** (`find_nearest_unit_in_ai_search_bounds`): the finder's
nearest search from the unit over the map, the unit excluded, for a worker of its player, not in
a transport, with AI, that is its own town's repair SCV (+0x20 of a worker record, the town;
+0x48, the repair SCV). A military record's +0x20 is a region whose +0x48 is never a unit; a
worker type with guard or building AI reports "a worker with guard or building AI as a repair
SCV". The SCV then repairs what follows it (3.5); Repair (0x22) for an SCV with AI stops when its
target can move and no longer has the SCV as its order target, and stays in state 1 while its
move is refused.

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
  2.8).
- **The Order trigger** (46, `trigger_order_unit_callback`): a unit with guard AI
  given Move (0x06) or Attack Move (0x0E) takes the destination as its home (guard +0x22, +0x24),
  after the order, burrowed or not (reports "a trigger ordering a computer guard": no witness).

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
- `aud-3860-f5550`: a Shield Battery's Recharge Shields from 5556, to the game's end (6103).
- `aud-3943-f10910`: computer Lurkers burrowing by the race tail (10918), to the end (10992).
- `aud-5097-f11780`: a computer Lurker's Attack Fixed Range moving on by Attack Move (11786), to
  the end (26424).
- `aud-4692-f13000`, `aud-4692-f13040`: a burrowed guard Lurker in Attack Fixed Range given
  Attack Move, Unburrow inserted before it (13047).
