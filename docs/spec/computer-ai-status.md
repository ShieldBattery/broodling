# Computer AI: what is built

What of the computer player the engine builds and what it witnesses, and what it leaves marked.
The data, the start, the frame step and the regions are in `computer-ai.md`; the other parts are
in `computer-ai-scripts.md`, `computer-ai-towns.md`, `computer-ai-abilities.md`,
`computer-ai-placement.md`, `computer-ai-military.md`, `computer-ai-attacks.md`,
`computer-ai-guards.md` and `computer-ai-spells.md`.

## 1. Built, witnessed, and marked

The table is updated with each landing.

**Built and witnessed to the end of a game** (captures under `assets/oracle`, enrolled in
`crates/broodling-oracle/tests/replay_run.rs`):

- The opening (scripts, towns, workers, spending, placement, regions): the `ai-*` and `aiaudit-*`
  captures.
- Defence training and military AI, its orders and three draws: `a2-535`, `a2-817`, `a2-2820` and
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

**Built without a dedicated witness**: the Observer request (no corpus game reaches it while
exact); the Comsat's turn (a spell cast with no case for it: nothing).

**Built, still reporting for want of a witness** (`computer-ai-attacks.md` 7): "an AI attack
region retargeting" (state 9), "a campaign AI's attack region", `wait_finishattack`,
`quick_attack`. (`computer-ai-placement.md` 5): `build_bunkers`,
`wait_bunkers`, `build_turrets`, `wait_turrets`, "a campaign AI's bunker upkeep".
(`computer-ai-abilities.md`): "a computer
Arbiter's assist", "a computer Siege Tank's mode" (the race tail; also a sieged tank's attack), "a
computer Nuclear Silo" (the silo's turn and Nuke Train's 0x9C), "a trigger ordering a computer
guard", "a worker with guard or building AI as a repair SCV", "a computer transport's failed
unload" (the redirect), "an AI SCV boarding", "a neutral unit's Pick Up".
(`computer-ai-military.md`): "an AI requesting detection" (a Queen's Ensnare or a Comsat's
scan), "a burrowed loaded AI unit's military order". (`orders.md` 1.2): "an AI unit's order
insertion past 8 highlighted orders" (`insert_order_before`'s refusal, read).

**Marks that remain**, by replays of the computer corpus they stop first (1815 started; 546 stock
and 1268 ShieldBattery games exact to the end): none. The one that did, "an AI attack prepared by
air", is witnessed; past it `c4342` matches to f51050 and first differs, unmarked, at f51100:
player 2's region 48 needs 16 less ground strength in the engine (`aud-4342-f51000`); it next
leaves the contract at 58122 (the non-stock "a worker with other AI removed"). Reached at all
before, each only in `c4342` past an earlier difference: "a computer Arbiter's assist" and "a
computer transport's failed unload"; no spell, bunker or order insertion mark is reached.

## 2. Not built

A game reaching any of these is marked inexact with the name given (`ai_unbuilt`, or the opcode
name of `computer-ai-scripts.md` 5.4).

- **Opcodes**: those `computer-ai-scripts.md` 5.4 lists as not built, by name. Disruption Web's
  cast: "an AI script casting Disruption Web".
- **The frame step**: `ai_target_expansion` (once armed by the unbuilt `target_expansion`).
- **Spending**: "an AI defence pass crediting nothing"; "an AI defence list past its end"; "a morph
  request without a region"; "a town hall position without a resource area"; "an AI choke search
  past 24 chokes" (`computer-ai-placement.md` 5).
- **Military** (`computer-ai-military.md`): "a guard request without a guard",
  "a trained unit's producer without building AI", "a military request without a region", "a
  computer sieged tank's military order", "an AI casting Nuclear Strike", "a computer Wraith
  scoring a detector", "an AI harass move's slowest unit" (flag 0x20).
- **Unit AI**: "a computer unit's cloak" (a cloaked unit's decloak: only a cast cloaks one), "an
  SCV with military or guard AI boarding".
- **Non-stock** (`Inexact::NonStock`): "an AI script of a player past 7", "an AI script that never
  waits", "an AI script's error path", "an AI opcode in a game without AI data", "a computer
  building with guard or military AI hit", "a guard opcode for a player past the eighth", "AI Guard
  in a game without AI data", "a building-type unit with other AI removed" and "a worker with other
  AI removed".

**Built in part, and reporting.** The branches of the unit code that other specs own, where a
computer's unit or a unit with AI differs; each marks the game inexact by name when a computer
takes it, and the rest runs as for a human. None is left.

**Built, with no mark.** The combat orders' branches for a unit with AI and the computer's
target-ignore test (`computer-ai-military.md` 5.5); `unit_was_hit` for a victim with AI, on a hit
or a miss, Parasite's and Spawn Broodlings' hooks, and `ai_focus_disabled`
(`computer-ai-military.md` 7). The Arbiter whose AI pointer is set attacks
nothing (`combat.rs`), and a Shield Battery refuses a target with AI in 0x42 or 0x60 or with 0x42 queued
first (`can_shield_battery_recharge`); both are the game's own tests of the AI
pointer.
