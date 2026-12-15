# Computer AI: what is built

What of the computer player the engine builds and what it witnesses, and what it leaves marked.
The data, the start, the frame step and the regions are in `computer-ai.md`; the other parts are
in `computer-ai-scripts.md`, `computer-ai-towns.md`, `computer-ai-abilities.md`,
`computer-ai-placement.md`, `computer-ai-military.md`, `computer-ai-attacks.md`,
`computer-ai-guards.md` and `computer-ai-spells.md`.

## Marks that remain

Every AI mark the engine can still report, one line each; the sections below hold the detail.
**Unwitnessed**: built and reachable, but not staged. **Unreachable**: built, but no stock game
gets there. **Not built**: the game is marked inexact there. **Non-stock**: not built, and
`Inexact::NonStock`: a state no stock game holds, or one whose outcome in the game is recorded
privately.

| Mark | Status | Why |
|---|---|---|
| `wait_finishattack`, `quick_attack` | unreachable | in no stock script; a map brings none |
| `build_bunkers`, `wait_bunkers` | unreachable | as above; nothing else sets region flag 0x02 |
| `build_turrets`, `wait_turrets` | unreachable | as above; nothing else sets region flag 0x10 |
| a computer Siege Tank's detection request | unwitnessed | needs a cyclic target choice |
| an AI Queen ensnaring for detection | unwitnessed | only through the Siege Tank's request |
| a worker with guard or building AI as a repair SCV | unreachable | no worker holds either AI |
| a burrowed loaded AI unit's military order | unreachable | no burrowed unit boards |
| an AI unit's order insertion past 8 highlighted orders | unwitnessed | contrived; a gift |
| an SCV with military or guard AI boarding | not built | recorded privately |
| `fatal_error`, `harass_factor`, `region_size` | not built | in no stock script |
| `eval_harass`, `wait_upgrades`, `prep_down`, `implode` | not built | in no stock script |
| `get_oldpeons`, `target_expansion`, `set_attacks` | not built | only `xMCu`, never run in SC:R |
| `ai_target_expansion` | not built | armed only by `target_expansion` |
| allies_watch past the resource areas | not built | an area record the engine keeps none of |
| an AI defense pass crediting nothing | not built | recorded privately |
| an AI defense list past its end | not built | recorded privately |
| a morph request without a region | not built | recorded privately |
| a town hall position without a resource area | not built | no area to place by |
| an AI choke search past 24 chokes | not built | recorded privately |
| a guard request without a guard | not built | recorded privately |
| a trained unit's producer without building AI | not built | recorded privately |
| a military request without a region | not built | recorded privately |
| an AI script of a player past 7 | non-stock | recorded privately |
| AI of a unit of a player past 7 | non-stock | recorded privately |
| a guard opcode for a player past the eighth | non-stock | recorded privately |
| an AI script that never waits | non-stock | recorded privately |
| an AI script's error path | non-stock | recorded privately |
| an AI script walk onto a freed script | non-stock | recorded privately |
| an AI script walk longer than the pool | non-stock | recorded privately |
| an AI opcode in a game without AI data | non-stock | no AI data to read |
| AI Guard in a game without AI data | non-stock | no AI data to read |
| a computer building with guard or military AI hit | non-stock | recorded privately |
| a building-type unit with other AI removed | non-stock | recorded privately |
| a worker with other AI removed | non-stock | recorded privately |
| a canceled building with other AI reassigned | non-stock | recorded privately |
| an off-map point past the region table | non-stock | recorded privately |
| AI resource needs whose sum wraps to 0 | non-stock | recorded privately |

## 1. Built, witnessed, and marked

**Built and witnessed to the end of a game** (captures under `assets/oracle`, enrolled in
`replay_run`'s `FRONTIERS`, `crates/broodling-oracle/tests/common/frontiers.rs`; a `c<n>` name is
corpus replay n's sparse capture under `assets/oracle/corpus-audit`, compared by the audit,
`docs/audit.md`):

- The opening (scripts, towns, workers, spending, placement, regions): the `ai-*` and `aiaudit-*`
  captures.
- Defense training and military AI, its orders and three draws: `a2-535`, `a2-817`, `a2-2820` and
  the 32 `a2s-*` random-sample games.
- AI Attack Move and AI Harass Move (orders 0x9D, 0x9E): `a2-296`, `a2-603`, `a2-535`, `a2-817`
  and the `a2s-*` games.
- `capt_expand`: `a2-220`, `a2-2208`, `a2-404`.
- The 360-second strength update up to the attack it would prepare: `a2-194` (to 7043, past 5763).
- Attacks (`computer-ai-attacks.md`): `attack_prepare` and `attack_do`, the flood and staging
  search, the force's training, the gathering (state 8) and launch (state 1), the defending
  regions following their next target (states 1, 2), detectors assigned to them, a staging
  unit's death fulfilling its force entry: `atk-18` (to 13000), `atk-22` (to 12500), `atk-4291`,
  `atk-815`; the 360-second dispatch's preparation: `atk-413`, `atk-3597`; an attack cleared
  while its staging region gathers (`clear_ai_attack_region_states`): `atk-417`, `atk-3597`,
  `atk-4291`; a burrowed Lurker
  unburrowing at its region's target: `atk-417`; the move hook skipping the reachability flood
  for a unit of a state-1 or 2 region: `aud-815-f8900`, `aud-4173-f9380`, `atk-4173`.
- Reactions to damage (`ai_unit_was_hit`): `a2-3641`, `a2-4325`.
- Guard AI: requests and expedite `aud-4152-f5460`; Lurker guards with a Hydralisk prerequisite
  and a failed morph `aud-661-f4600`; map guards (Guard, AI Guard 0xA0, Computer AI)
  `aud-900-f0`, `aud-5105-f0`; a guard killed, requested again and filled by a trained Marine
  that walks home by Computer Return (0xA3) `scn-ai-guard-replace`; a guard drawn off by an
  attacker and sent home by Attack Unit's return `scn-ai-guard-return`.
- Upgrade, tech and add-on requests: `aud-4152-f5811` (an upgrade), `aud-4228-f9295` (a tech),
  `aud-391-f4780`, `aud-391-f4821` (a Machine Shop and its parent's idle order).
- A unit's own abilities (`computer-ai-abilities.md` 3): the Shield Battery's recharge
  `aud-3860-f5550`; Lurkers burrowing by the race tail `aud-3943-f10910`; Attack Fixed Range's
  Attack Move `aud-5097-f11780`; the burrowed preamble `aud-4692-f13000`, `aud-4692-f13040`;
  Spider Mines, a guard tank's siege, a damaged Goliath and Dropship following the repair SCV
  (and its repair), a Zergling burrowing, retargeting while burrowed and unburrowing
  `scn-ai-abilities`; Carrier and Reaver fighters and the hangar idle orders' 0x9C
  `scn-ai-abilities-p2`.
- Spell casts (`computer-ai-spells.md`): `ai_spell_cast`'s chains, searches, the spell mark and
  the target marks, and the casting order's test for a unit with AI. Psionic Storm in a corpus
  game (`aud-4418-f18960`, `corpus-audit/c4418` to its end); Restoration and Optical Flare
  `scn-ai-spells-t`; Lockdown, Irradiate and the Yamato Gun `scn-ai-spells-t2`; Hallucination
  `scn-ai-spells-p`; Disruption Web and Feedback `scn-ai-spells-p2`; Plague, Parasite, Spawn
  Broodlings (and `add_broodling_ai`) and Dark Swarm `scn-ai-spells-z`; EMP refused by the casting
  order's own test for a unit with AI `scn-ai-spells-v`; EMP and Defensive Matrix
  `scn-ai-spells-v2`; Ensnare `scn-ai-spells-q`; Mind Control and the cached Medic's map-wide
  Restoration `scn-ai-spells-mc`; Maelstrom `scn-ai-spells-m`; Stasis Field `scn-ai-spells-s`;
  Recall `scn-ai-spells-r`.
- Bunkers and Missile Turrets (`computer-ai-placement.md` 5): a worker placing either, the
  Bunker's choke refresh and region activation, the upkeep's reassignments and requests, Marines
  and Firebats entering (`unit_ai_military`), leaving by their military order with
  `try_unload_unit`'s 0x9C, a bunkered unit's hidden 0x9C: the 18 Terran-computer corpus games
  that stopped at the placement (`corpus-audit`, every dump to their ends); dense
  `aud-2076-f6540` (placement, entering, upkeep), `aud-1663-f9670` (a Turret), `aud-2865-f8365`
  (leaving for an attack), `aud-4408-f9720` (hidden 0x9C). Found with them: an attack's
  hand-over keeps back Science Vessels, Queens, Defilers and High Templar, not Medics
  (`aud-2865-f9480`, `aud-3404-f9300`), and a Medic with AI searches its player's whole list for
  a heal target (`spells.md` 2.1, `aud-2076-f10650`).
- The last script and spending paths (the corpus games each stopped first, to their ends in
  `corpus-audit`, with a dense window): the planner's `panic` expansion script (`c2478`,
  `c2493`, `aud-2478-f14600`); `start_areatown` and a campaign town's building marks (`c5105`,
  `aud-5105-f0` to frame 60); a town's units migrating (`c21`, `c24`, `c28`, `aud-21-f9700`); the
  supply rule with a disabled unit and a signed free supply (`c24`, `c28`, `aud-28-f9200`,
  `aud-5105-f0`); a rich producer's request (`aud-5105-f0`); the transport requests (`c22`,
  `c277`, `c4342`, `aud-277-f15000`, `aud-22-f18300`) and, found with them, an empty build slot's
  gas (`aud-22-f18440`); the Archon and Dark Archon melds (`c18`, `aud-18-f13150`);
  `send_suicide` and its chase, with a trigger-created unit's AI (`c818`, `c900`,
  `aud-818-f5280`, `aud-818-f6000`, `aud-818-f6246`); `clear_combatdata` (`c4225`, `c4226`,
  `aud-4225-f0`); `rush` (`c2259`, `c2330`, `aud-2259-f7850`); `junkyard_dog` and the Junk Yard
  Dog order (`c185`, `aud-185-f0`); scoring a transport by its passengers (`c4711`,
  `aud-4711-f8800`); `defaultbuild_off`, `default_build` and `max_force` (`c5105`).
- Transports (`computer-ai-abilities.md` 4; `c22`, `c277`, `c4692` to their ends): the move
  hook's fetch, Pick Up (0x60) with its path-checked retargeting, the transport's Pick Up (0x5E)
  for a unit with AI, boarding, Move Unload's early unload, the Unload on a transport's own turn
  and when hit loaded, a loaded unit's military order (`aud-4692-f22200`, `aud-4692-f22000`,
  `aud-4692-f22239`, `aud-22-f26383`, `aud-277-f17099`); found with them, a unit that cannot hold
  building AI leaving its record in its town's list when it dies (`aud-4692-f24000`, f24189).
  The script area orders: `enter_transport` (`c5105`, `aud-5105-f209`), `enter_bunker` and
  `exit_transport` (`scn-ai-script-area`).
- Requesting detection (`computer-ai-military.md` 7.7): the flag (`c4342`, `aud-4342-f19694`
  f19695), the region's detector (f32598), a free Science Vessel (`scn-ai-detection`).
- `update_ai_air_focus_for_unit` (`computer-ai-military.md` 7.5): an Interceptor's Carrier
  drawing units with AI, both passes (`c4342`, `aud-4342-f39290` f39298), and a Scout under four
  acid spores (`aud-4342-f39545` f39550).
- An attack prepared by air (`computer-ai-attacks.md` 2): an all-flyer force staged, launched
  and ended (`c4342`, `aud-4342-f44310` f44322 to f47968). Found after it, a computer Queen's
  Spawn Broodlings passing over a Probe: weapon flag 0x20 tests units.dat robotic 0x4000
  (`weapons.md`; `aud-4342-f49605` f49610, `aud-4342-f49000`).

- Staged paths, each a scenario of its own (`scenarios.md`): the Order trigger moving guards'
  homes `scn-ai-trigger-guard`; a Comsat's scan for detection `scn-ai-detection-scan`; a
  computer Nuclear Silo's missile and Nuke Train, and SCVs with worker AI boarding
  (`clear_ai_town_repair_worker`) `scn-ai-terran-town`; a campaign AI's Bunker upkeep at 0x14
  `scn-ai-bunker-campaign`; a campaign AI's attack region, the draw and the largest-region
  fallback `scn-ai-attack-campaign`; the Observer request and its start `scn-ai-observer`; a
  neutral passenger's Pick Up `scn-ai-neutral-pickup`; a guard Ghost's Nuclear Strike
  (`ai_find_nuclear_strike_target`, the silo's missile related to it, the launch time, and Nuke
  Track's retreat to the town) `scn-ai-nuke`; a computer tank's modes (Turret Attack's siege
  decision, `attack_unit`'s unsiege and mode-1 retarget) `scn-ai-tank-siege`, `scn-ai-tank-unsiege`,
  `scn-ai-tank-retarget`; tanks with military AI (a sieged tank's military order, unsieging
  with the order queued, and the race tail's siege, `ai_maybe_order_siege_mode`, at the staging
  region) `scn-ai-tank-military`; a campaign AI's attack region retargeting (state 9: a staging
  region its force cannot walk to, the Space Madness bottom platform) and AI Harass Move behind a
  region's slowest unit `scn-ai-state9`; a cloaked computer unit's decloak on its Computer AI
  turn, alone and after its threat dies `scn-ai-cloak`; a guard Wraith's 1000 for a mobile
  detector `scn-ai-wraith-detector`.
- The trigger utility scripts (`computer-ai-scripts.md` 5.4), each staged for a Use Map Settings
  computer with no other script: `player_ally` and `player_enemy`, a neutral owner included
  `scn-ai-util-alliance`; `switch_rescue` `scn-ai-util-rescue`; `move_dt`
  `scn-ai-util-movedt`; `value_area` `scn-ai-util-value`; `set_gencmd` and `make_patrol`
  `scn-ai-util-patrol`; `nuke_location` on the last in-area enemy tested
  `scn-ai-util-nuke`; `recall_location` `scn-ai-util-recall`; Disruption Web's cast for a human
  in a game with no computer `scn-ai-util-web`.
- The opcodes only the stock campaign scripts hold, each staged through the script that reaches
  it first, started by Run AI Script for a Use Map Settings computer: TB2A's `set_randomseed`
  (the game's seed word, read from the dumps' RNG range), `nuke_rate`, `fake_nuke`,
  `create_nuke` (two silos filled, a third call finding none), `create_unit` (a Ghost cloaked at
  once) and `nuke_pos` `scn-ai-camp-nuke`; `give_money` through TSUP `scn-ai-camp-money`;
  `help_iftrouble` through ZB1F, a mutual ally's region to state 4 and a one-way ally's left
  `scn-ai-camp-help`; `enemyresources_jump` through ZB3A, not taken and then taken
  `scn-ai-camp-enemyres`; `allies_watch` through ZB6A, a start location's free area reserved and
  its script started `scn-ai-camp-watch`.

**Built without a dedicated witness**: the Comsat's turn (a spell cast with no case for it:
nothing but the building's timer, which any Terran computer town with a Comsat runs); a sieged
tank's military order with an enemy in its reach, which retargets rather than unsieges
(`computer-ai-military.md` 2 step 3: `ai_update_attack_target` and `attack_unit`, both
witnessed).

**Built, still reporting**, each with its verdict:

- `wait_finishattack`, `quick_attack`, `build_bunkers`, `wait_bunkers`, `build_turrets`,
  `wait_turrets`: unreachable. No script of the stock `aiscript.bin` or `bwscript.bin` holds
  opcodes 0x11, 0x12, 0x34, 0x35, 0x63 or 0x64 (every script walked from its entry, calls and
  jumps followed), a map cannot bring its own scripts, and nothing else sets region flags 0x02
  or 0x10. **Stock SC:R runs no other script.** Run AI Script and Run AI Script at
  Location pass a four-byte id to `start_ai_script_by_id`, which
  looks it up in `aiscript_bin_data` and then `bwscript_bin_data` and nowhere
  else. Those buffers are written only by `initialize_ai_scripts` (from
  `initialize_ai_state` in `init_game_map`), which reads `scripts\aiscript.bin` and
  `scripts\bwscript.bin` with `read_file_to_engine_buffer`, and freed by
  another function. The reader's `open_file` resolves a relative name in the installed CASC
  data first (`resolve_existing_asset_path_with_extension`,
  `resolve_ngdp_asset_path`) and asks Storm's archives, where a map's MPQ would be, only for a
  name that CASC lacks (`sfile_file_exists`). Both script files are in CASC, so a
  map's own `scripts\aiscript.bin` is never read. The loose-file branch (`Assets\` beside the
  executable, `file_exists`) runs only with CASC off, which is not a stock install.
  The opcodes stay built and marked; they, the flags' requests and the flagged placement could
  go.
- "a computer Siege Tank's detection request" (`attack_unit`'s tail in mode 1):
  a sieged tank's mode-1 retarget must choose a new target, out of its range too, while another
  enemy is in range. Every mode-0 `attack_unit` of a sieged tank with AI that reaches the tail
  comes from `ai_update_attack_target` (the military order's automatic target gives the mode-1
  run the same answer), and the two runs see the same AI target `a` and previous attacker `pa`;
  only the order target differs, `o0` before and the chosen `X` after. With `o0` none the runs
  agree, so `X = pa` and `ai_choose_better_attack_target` must be cyclic: `o0` beats `a` as
  first, `pa` beats `o0` as second, `a` beats `pa` in both orders. Its tests are transitive but
  for two units: a loaded Bunker passes neither armed test, and a Reaver with no Scarab inside is
  unarmed (`has_attack_capability`) yet attacks. The one cycle found: `o0` a loaded Bunker out of
  range, `pa` such a Reaver nearer, `a` an armed enemy no nearer than the Bunker, all out of
  range, another enemy in range. A Watch Target on a target out of range lasts only until
  Watch Target's next run (two frames in `scn-ai-tank-retarget`), the Reaver's Scarab must land
  then, and a guard's `a` is its best-scoring candidate, which the Reaver would be unless it
  stands away from the guard's home. Not staged.
- "a worker with guard or building AI as a repair SCV": unreachable (`computer-ai-abilities.md`
  1: AI flag 0x2 refuses a worker guard AI, a canceled Drone rejoins as a worker). The arm is a
  mark alone: it accepts no unit.
- "an AI Queen ensnaring for detection" (the same request's Comsat branch is witnessed):
  reachable only through "a computer Siege Tank's detection request"
  (`computer-ai-military.md` 7.7), with a Queen of the tank's player able to ensnare; not
  staged, as that is not.
- "a burrowed loaded AI unit's military order": unreachable. Only Enter Transport and Pick Up
  load a unit (`load_unit_into_transport`'s two callers), and both ask
  `unit_can_enter_transport`, which refuses a burrowed passenger. Its body (an
  unburrow and a queued 0x9C) is removed; the mark stays as the assertion.
- "an AI unit's order insertion past 8 highlighted orders" (`orders.md` 1.2): reachable only by
  contrivance. No append passes 8, so a 9th needs the construction reset's Reset Collision or a
  limit-bypassing order, on a unit that then gains AI with its queue and takes an insertion
  (a Use Map Settings gift); not staged.
- "an SCV with military or guard AI boarding" (not built): guard AI is refused to workers; an SCV
  with military AI is only a hallucination's copy or a dispatched SCV. Left.

**Marks the corpus reaches**: none. Every computer replay of the corpus that starts, 1816 on the
64-bit client, matches the real game at every dump to its last frame (`docs/audit.md`, "The whole
corpus on the 64-bit client"). Among them `c4342` holds an attack prepared by air, a
computer transport's failed unload (f58969), a computer Arbiter's assist (f73522), a transferred
worker's strength kept (f51059), a canceled building's AI handed back (by f58040) and Drone Land
waiting on its move (f60436).

## 2. Not built

A game reaching any of these is marked inexact with the name given (`ai_unbuilt`, or the opcode
name of `computer-ai-scripts.md` 5.4).

- **Opcodes**: those `computer-ai-scripts.md` 5.4 lists as not built, by name.
- **The frame step**: `ai_target_expansion` (once armed by the unbuilt `target_expansion`).
- **Scripts**: "allies_watch past the resource areas": an area id of 0, past 249, or past the map's
  areas names no area of the map, and the engine keeps no record for it. The stock ids (ZB6A's 6
  and 9, ZB6B's 8 and 7) are in range on a map with that many areas.
- **Spending**: "an AI defense pass crediting nothing"; "an AI defense
  list past its end"; "a morph request without a region"; "a town hall position without a
  resource area"; "an AI choke search past 24 chokes"
  (`computer-ai-placement.md` 5).
- **Military** (`computer-ai-military.md`): "a guard request without a guard",
  "a trained unit's producer without building AI", "a military request without a region".
- **Unit AI**: "an SCV with military or guard AI boarding".
- **Non-stock** (`Inexact::NonStock`): "an AI script of a player past 7", "AI of a unit of a
  player past 7", "an AI script that never waits", "an AI script's error path", "an AI script
  walk onto a freed script", "an AI script walk longer than the pool", "an AI opcode in a game
  without AI data", "a computer building with guard or military AI hit", "a guard opcode for a
  player past the eighth", "AI Guard in a game without AI data", "a building-type unit with
  other AI removed", "a worker with other AI removed", "a canceled building with other AI
  reassigned", "an off-map point past the region table" and "AI resource needs whose sum wraps
  to 0".

**The target-ignore reset's requests**, built: Open Door (`order_open_door`, `orders/doodad.rs`)
and a building's death (`death.rs`) both set the request flag (`computer-ai.md` 4.4); the
scenario `door-ai-reset` witnesses the door's.

**Where the unbuilt opcodes are.** The stock melee scripts `ZMCx`, `TMCx` and `PMCx`, walked
from their entries through goto, call and return, multirun, the expand and panic spawns and both
arms of every jump, hold none of them. The original game's `ZMCu`, `TMCu` and `PMCu` hold
`get_oldpeons`, `target_expansion` and `set_attacks`, but start only with the Brood War flag
clear, which SC:R never has, so those three stay marked. `fatal_error`, `harass_factor`,
`region_size`, `eval_harass`, `wait_upgrades`, `prep_down` and `implode` are in no stock script
and stay marked.

**The campaign-only opcodes**, built, by the same walk from every script id a trigger can
start (Run AI Script and Run AI Script at Location take any of them): the scripts holding each and
the shortest way in, in frames waited and the gates passed (`start_town` needs a unit of the
player; a blocking opcode is a gate).

| Opcode | Scripts (frames) | Gates on the shortest path |
|---|---|---|
| `nuke_rate` | TB2A (0); THIf, THIx (4) | TB2A none; THIf `start_town` |
| | ZB5A (11259); T12N (15005); ZB8A (34020) | ZB5A three `attack_do`; T12N `wait_build` 1 of 115 |
| `fake_nuke`, `create_nuke` | TB2A (0) | none |
| `set_randomseed` | TB2A, TB7A to TB7F (0) | none |
| `create_unit`, `nuke_pos` | TB2A (1489) | none: a `multirun` and six waits |
| `give_money` | PSUP, PSUx, TSUP, TSUx, ZSUP, ZSUx (4) | `start_town`, a `multirun` |
| `enemyresources_jump` | ZB3A, ZB3B, ZB3C (4) | `start_town` |
| | ZB3E (10008), ZB3D (10012) | `start_town`, an `enemyowns_jump` taken, two `attack_do` |
| `help_iftrouble` | ZB1F (0); TB8B (30); ZB6E (2705) | ZB1F none; TB8B `start_town` |
| `allies_watch` | ZB6A, ZB6B (4) | `start_town`, a `multirun` |

**The unit code's branches for a computer.** Every branch of the unit code that other specs own,
where a computer's unit or a unit with AI differs, is built.
Two still report, as unwitnessed: "a computer Siege Tank's detection request" (`orders/siege.rs`)
and "an AI unit's order insertion past 8 highlighted orders" (`orders.rs`). The rest have no
mark: the combat orders' branches for a unit with AI and the computer's target-ignore test
(`computer-ai-military.md` 5.5); `unit_was_hit` for a victim with AI, on a hit or a miss,
Parasite's and Spawn Broodlings' hooks, and `ai_focus_disabled` (`computer-ai-military.md` 7).
The Arbiter whose AI pointer is set attacks nothing (`combat.rs`), and a Shield
Battery refuses a target with AI in 0x42 or 0x60 or with 0x42 queued first
(`can_shield_battery_recharge`); both are the game's own tests of the AI pointer.

## 3. Cost, measured

Measured on the release build over the owner's corpus (replays by manifest index), each computer
game against a human-only one of the same length (within 2%) and a like number of units. A
computer game takes 0.67 to 1.52 times its pair's step time, median about 1.06; the AI adds 0.26
to 0.30 MiB of heap, flat through play, and 10.6 KB inline. The AI is 5.5% to 21% of a computer
game's step time (median about 9%): `step_ai_frame` 3.5% to 6%, the 0x9C turn 1.7% to 14%
(almost all of it `pick_auto_target` for the AI's target search), reachability 0.1% to 10.4%
before the worklist flood and about 1.5% after it on #413, placement 0.7% to 2.7%.

**Measured and deliberately not done** (a computer game already costs about what its human pair
does; each would add state or restructure code that must then be proven exact):
- A coarse per-player enemy-occupancy grid to reject before `pick_auto_target`'s finder query:
  up to 9% of step time in #413, 1 to 2 µs a call, every 4 frames per military unit.
- Placement's blocked tiles as one bitmap per search instead of a build check per cell: 0.3 to
  0.95 ms per search, a worst-step spike, 0.7% to 2.7% of step time on average.
- Caching placement's path-distance filter by region pair: 55 to 300 µs per search, exact only
  if the region search ignores its endpoints, which is unproven.
- A per-source reachability cache: after the worklist flood, reachability is about 1.5% of #413's
  step time, under the 3% that would justify it.

## 4. Robustness review

Three readers went through every file of `ai/` and the engine's calls into it (`ai_remove_unit`,
`give_ai`, `add_ai_to_trained_unit`, `ai_unit_was_hit`, `ai_refuses_move`,
`ai_issue_military_order`, `reassign_transformed_building_ai`), listing each invariant the code
relies on that nothing checks, and asking whether a hostile but well-formed game breaks it: a Use
Map Settings map's triggers giving, killing, removing and moving a computer's units and buildings
at the worst moments, Run AI Script started twice or on a player mid-script or at an off-map
location, units given to or from a computer, players leaving, the pools running full.

**Four defects, fixed** (the engine's own; each marked or handled as the game defines):
- An off-map point from a trigger or a script (an Order to an off-map location, a guard's home
  there, Run AI Script at an off-map location, `start_areatown`'s fallback) reached
  `Regions::region_at` and panicked. One lookup (`region_at_point`) takes any point: the map's
  region on the map, region 0 off the map within 0 to 8191, `NonStock` beyond it
  (`computer-ai.md` 6.10; `scn-ai-offmap`).
- The script walk after Switch to Rescuable could hang the frame: the freed town's scripts were
  the walk's next, and the pool's unlink moved its head by a different test from the game's.
  Freeing moves the head by identity; a freed script or a walk longer than the pool is
  `NonStock` and stops (`computer-ai-scripts.md` 5.1; unit tests).
- The spending percentages when the needs' sum can wrap to 0: `NonStock`, gas 0 %, the result a
  byte as the game returns it (`computer-ai-towns.md` 2.6; unit test).
- AI data indexed for a player 8 to 11 (a stale record's slot later held by another player's unit,
  or a forged header): `NonStock` at each such site, and a new unit clears its AI pointer as
  `initialize_unit` does (`computer-ai.md` 2.7; unit test).

**Guarded, or cannot happen**, the main invariants: pool indices (fixed pools, LIFO free lists
read as the game's); player below 8 for every script, town and unit with AI (only
`unit_changing_player` changes an owner, and it calls `ai_remove_unit` first; rescue clears AI);
region ids (fewer than 2500 regions, which the region build's merging keeps); the neighbor
buffers (a `u8` count); chokes (at most 21: three per enemy, seven enemies); the defense pass
(each pass credits at least 1, or it is marked); the discard-and-retry recursion (each level
pops a request: at most 63 deep); `move_region_military` onto its own region (the successor is
taken first and the LIFO pool gives the same slot back); the military and guard walks (each
takes its successor before freeing); a dead or given detector, slowest unit or target (cleared
from every computer's regions by `ai_remove_unit`).

**Open, and matching the game** (recorded, not changed): an egg-hatched unit's stale building
record left in its town's list (`c4692` f24189), which a later unit in that slot inherits at a
migration; a heap request whose guard or town record a trigger frees before the next spending
turn, which the game and the engine both then write to.
