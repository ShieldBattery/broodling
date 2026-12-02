# Computer AI: what is built

What of the computer player the engine builds and what it witnesses, and what it leaves marked.
The data, the start, the frame step and the regions are in `computer-ai.md`; the other parts are
in `computer-ai-scripts.md`, `computer-ai-towns.md`, `computer-ai-placement.md`,
`computer-ai-military.md` and `computer-ai-guards.md`.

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
- Reactions to damage (`ai_unit_was_hit`): `a2-3641`, `a2-4325`.
- Guard AI: requests and expedite `aud-4152-f5460`; Lurker guards with a Hydralisk prerequisite
  and a failed morph `aud-661-f4600`; map guards (Guard, AI Guard 0xA0, Computer AI)
  `aud-900-f0`, `aud-5105-f0`; a guard killed, requested again and filled by a trained Marine
  that walks home by Computer Return (0xA3) `scn-ai-guard-replace`; a guard drawn off by an
  attacker and sent home by Attack Unit's return `scn-ai-guard-return`.
- Upgrade, tech and add-on requests: `aud-4152-f5811` (an upgrade), `aud-4228-f9295` (a tech),
  `aud-391-f4780`, `aud-391-f4821` (a Machine Shop and its parent's idle order).

**Built without a dedicated witness**: `attack_clear` and `clear_ai_attack_region_states` (with
no attack launched they change nothing: state 8 is entered only by `attack_prepare` and
`ai_target_expansion`, both marked); the Observer request (no corpus game reaches it while
exact).

**Marks that remain**, by replays of the computer corpus they stop first (`docs/soak.md`): a
computer unit's special ability 36, a computer unit burrowing 20, `attack_prepare` 19, an AI's
spell cast 9, placing an AI bunker or turret 6, `clear_combatdata` 2, `send_suicide` 2, then
single replays: a computer Comsat or Nuclear Silo, a computer SCV's repair, an AI town's units
migrating, an AI's supply with a disabled unit, `attack_do`, scoring a loaded transport as an AI
target, `start_areatown`; and the region states 1, 2, 8, 9 and "an AI's transport requests"
(reached by no replay first).

## 2. Not built

A game reaching any of these is marked inexact with the name given (`ai_unbuilt`, or the opcode
name of `computer-ai-scripts.md` 5.4).

- **Opcodes**: those `computer-ai-scripts.md` 5.4 lists as not built, by name. The area opcodes giving orders: "an AI
  script ordering units"; Disruption Web's cast: "an AI script casting Disruption Web".
- **Scripts and start**: "a campaign AI's town building" (a flag-0x20 town adding a building).
- **The frame step**: `ai_attack_prepare` (an attack the strength comparison would start,
  `computer-ai-military.md` 6.3); `ai_target_expansion` (once armed).
- **Regions**: "an AI region defending or attacking" (states 1, 2, 8, 9), "scoring a loaded
  transport as an AI target", "an AI region's burrowed military at its target".
- **Spending**: "an AI attack force's training" (a region in state 8); "an AI defence pass
  crediting nothing"; "an AI defence list past its end"; "an AI's transport requests" (a Terran
  with a Control Tower or a Protoss, without `transports_off`, that would ask for Dropships or
  Shuttles; its Observers are built); "an AI town's bunkers or turrets"; "an AI's supply with a
  disabled unit"; "a rich AI producer's request"; "an AI meld" (an Archon or Dark Archon request);
  "a morph request without a region"; "placing an AI bunker or turret"; "a town hall position
  without a resource area"; `start_ai_expansion_script_for_town` (a trigger while `panic` is set).
- **Military** (`computer-ai-military.md`): "a guard request without a guard", `add_broodling_ai`,
  "a trained unit's producer without building AI", "a military request without a region", "an
  AI unit leaving a bunker", "a computer sieged tank's military order", "a loaded AI unit's
  military order", "a computer unit entering a bunker", "an AI's spell cast",
  `mark_ai_attack_force_unit_fulfilled`, "an AI unit waiting for a transport retargeting", "a
  computer Wraith scoring a detector", "an AI harass move's slowest unit" (flag 0x20), "a
  computer transport hit while loaded", "an AI requesting detection".
- **Unit AI**: "an AI town's units migrating"
  (`ai_town_try_migrate_and_recycle` with another town to take them), "a damaged computer machine
  seeking an SCV", "a computer Siege Tank's mode", "a computer unit burrowing", "a computer
  unit's cloak", "a computer Overlord unloading", "a computer unit's special ability" (a
  Dropship at full hit points and a Shuttle are built: `computer-ai-guards.md` 8), "a damaged
  computer Dropship", "a computer transport unloading", "an AI detector's region", "assigning an
  AI detector", "an AI unit fetching a transport", "a computer Comsat or Nuclear Silo", "an AI
  unit's burrowed preamble" (`do_next_queued_order` for a burrowed unit with AI and a queue).
- **Non-stock** (`Inexact::NonStock`): "an AI script of a player past 7", "an AI script that
  never waits", "an AI script's error path", "an AI opcode in a game without AI data", "a
  computer building with guard or military AI hit", "a guard opcode for a player past the
  eighth", "AI Guard in a game without AI data".

**Built in part, and reporting.** The branches of the unit code that other specs own, where a
computer's unit or a unit with AI differs; each marks the game inexact by name when a computer
takes it, and the rest runs as for a human:

- "update_ai_air_focus_for_unit", only for a computer's unit under four acid spores or more or an
  Interceptor, as read;
- a computer's Carrier ("a computer Carrier's idle order") and Reaver ("a computer Reaver's idle
  order"), its Nuclear Silo ("a computer Nuclear Silo"), its SCV's repair order ("a computer SCV's
  repair") and a transport's unload ("a computer transport's failed unload", "a computer
  transport's early unload").

**Built, with no mark.** The combat orders' branches for a unit with AI and the computer's
target-ignore test (`computer-ai-military.md` 5.5); `unit_was_hit` for a victim with AI, on a hit
or a miss, Parasite's and Spawn Broodlings' hooks, and `ai_focus_disabled`
(`computer-ai-military.md` 7). The Arbiter whose AI pointer is set attacks
nothing (`combat.rs`), and a Shield Battery refuses a target with AI in 0x42 or 0x60 or with 0x42 queued
first (`can_shield_battery_recharge`); both are the game's own tests of the AI
pointer.
