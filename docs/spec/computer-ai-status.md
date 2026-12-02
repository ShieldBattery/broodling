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

**Built without a dedicated witness**: the Observer request (no corpus game reaches it while
exact); the Comsat's turn (a spell cast with no case for it: nothing).

**Built, still reporting for want of a witness** (`computer-ai-attacks.md` 7): "an AI attack
region retargeting" (state 9), "an AI attack prepared by air", "a campaign AI's attack region",
`wait_finishattack`, `quick_attack`. (`computer-ai-placement.md` 5): `build_bunkers`,
`wait_bunkers`, `build_turrets`, `wait_turrets`, "a campaign AI's bunker upkeep".
(`computer-ai-abilities.md`): "a computer
Arbiter's assist", "a computer transport unloading" (Overlord, Dropship, Shuttle), "a computer
Siege Tank's mode" (the race tail; also a sieged tank's attack), "a computer Nuclear Silo" (the
silo's turn and Nuke Train's 0x9C), "a trigger ordering a computer guard", "a worker with guard or
building AI as a repair SCV".

**Marks that remain**, by replays of the computer corpus they stop first (1815 started; 534 stock
and 1262 ShieldBattery games exact to the end): `start_ai_expansion_script_for_town` 6,
`clear_combatdata`, `rush` and `send_suicide` 2 each, then single replays: an AI meld, an AI
town's units migrating, an AI's supply with a disabled unit, an AI's transport requests,
`junkyard_dog`, scoring a loaded transport as an AI target, `start_areatown`. Of the attacks' own
marks only "an AI attack prepared by air" is reached at all (one replay, after another mark); of
the abilities' only "a computer Arbiter's assist" (one replay, after another mark); no spell or
bunker mark is reached. Of the 18 replays the bunker or turret placement stopped first, 17 run to
their ends and one stops at `rush`.

## 2. Not built

A game reaching any of these is marked inexact with the name given (`ai_unbuilt`, or the opcode
name of `computer-ai-scripts.md` 5.4).

- **Opcodes**: those `computer-ai-scripts.md` 5.4 lists as not built, by name. The area opcodes giving orders: "an AI
  script ordering units"; Disruption Web's cast: "an AI script casting Disruption Web".
- **Scripts and start**: "a campaign AI's town building" (a flag-0x20 town adding a building).
- **The frame step**: `ai_target_expansion` (once armed by the unbuilt `target_expansion`).
- **Regions**: "scoring a loaded transport as an AI target".
- **Spending**: "an AI defence pass crediting nothing"; "an AI defence list past its end"; "an AI's
  transport requests" (a Terran with a Control Tower or a Protoss, without `transports_off`, that
  would ask for Dropships or Shuttles; its Observers are built); "an AI's supply with a disabled
  unit"; "a rich AI producer's request"; "an AI meld" (an Archon or Dark Archon request); "a morph
  request without a region"; "a town hall position without a resource area"; "an AI choke search
  past 24 chokes" (`computer-ai-placement.md` 5); `start_ai_expansion_script_for_town` (a trigger
  while `panic` is set).
- **Military** (`computer-ai-military.md`): "a guard request without a guard",
  "a trained unit's producer without building AI", "a military request without a region", "a
  computer sieged tank's military order", "a loaded AI unit's military order" (outside a
  bunker), "an AI casting Nuclear Strike", "an AI unit
  waiting for a transport retargeting", "a computer Wraith scoring a detector", "an AI harass move's slowest unit" (flag 0x20), "a
  computer transport hit while loaded", "an AI requesting detection".
- **Unit AI**: "an AI town's units migrating"
  (`ai_town_try_migrate_and_recycle` with another town to take them), "a computer unit's cloak"
  (a cloaked unit's decloak: only a cast cloaks one), "an AI unit fetching a transport".
- **Non-stock** (`Inexact::NonStock`): "an AI script of a player past 7", "an AI script that
  never waits", "an AI script's error path", "an AI opcode in a game without AI data", "a
  computer building with guard or military AI hit", "a guard opcode for a player past the
  eighth", "AI Guard in a game without AI data".

**Built in part, and reporting.** The branches of the unit code that other specs own, where a
computer's unit or a unit with AI differs; each marks the game inexact by name when a computer
takes it, and the rest runs as for a human:

- "update_ai_air_focus_for_unit", only for a computer's unit under four acid spores or more or an
  Interceptor, as read;
- a transport's unload ("a computer transport's failed unload", "a computer transport's early
  unload").

**Built, with no mark.** The combat orders' branches for a unit with AI and the computer's
target-ignore test (`computer-ai-military.md` 5.5); `unit_was_hit` for a victim with AI, on a hit
or a miss, Parasite's and Spawn Broodlings' hooks, and `ai_focus_disabled`
(`computer-ai-military.md` 7). The Arbiter whose AI pointer is set attacks
nothing (`combat.rs`), and a Shield Battery refuses a target with AI in 0x42 or 0x60 or with 0x42 queued
first (`can_shield_battery_recharge`); both are the game's own tests of the AI
pointer.
