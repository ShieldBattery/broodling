# Built, not witnessed

This lists what is read from the binary and built, but shown by no capture, and whether any replay
of the owner's corpus shows it. An entry marked **no replay in
the corpus** needs someone else's replay, or a scenario written to show it
([`scenarios.md`](scenarios.md)).

How it was searched (2026-12): a temporary probe at each site, counted only while the engine was
still exact, over every capture on disk (`replay_run` and `step_conformance`) and over the soak
corpus as it then was (5124 replays, of which the engine then played the 3136 human melee games;
computer and Use Map Settings games were not yet built). Where a corpus replay reached a site, an
every-frame window around it was captured and enrolled; where a capture already reached it inside
an every-frame window, or inside a whole game that stays exact, it counts as witnessed. Unbuilt
paths and non-stock data are marked inexact instead, and the soak's "every reason" table names
each one a corpus replay reaches. To refresh an entry, add the probe again, run the soak and the
captures, and capture a window where it fires.

## No replay in the corpus

Every behavior the search found in no corpus replay is witnessed by a scenario replay
(`scenarios.md`), the powerup paths (`special-units.md` 1.13) among them: `ctf`, `powerups` and
`powerup-triggers`.

Cancel Nuke (command 0x2E) is witnessed by the scenario `cancel-nuke`. An unburrowed Lurker's
melee hit (`apply_melee_weapon_damage` reading weapon 0x82) is not built and cannot be reached
with the stock data: only iscript's `AttackMelee` calls it, and the
Lurker's script (69) has none (the scripts that do are 4, 20, 29, 31, 163 and 372). Neither a
map nor a replay can change the scripts, so no scenario can stage it.

An animation a script lacks is not non-stock: a map trigger (Set Doodad State) asks any unit for
Disable or Enable. The paths those reach are decoded (`iscript.md` 6.1) and witnessed by the
scenario `doodad-turret`; the 87 of 700 that cannot be kept, and any other missing animation,
report `an animation past its script's count that is not decoded`.

## The unit search's generation window

Built from `unit-finder.md` 4.6; two of its claims are not witnessed.

| Claim | Status |
|---|---|
| The window is closed already at frames 0 to 2 (the first frame closes it) | Assumed: rests on the cursor's hit test running every frame whatever the cursor does (off the window, the window minimized); read, but not whether it is skipped. Witnessed only closed by frame 3 (`query-generation`) |
| A ShieldBattery game, and a relay validating it, starts with the generation at 0 | Confirmed by the project owner (ShieldBattery starts a new game process for every game), not witnessed by a capture |
| A stock client that played or watched something earlier in the same session starts the next with the generation far past 3, so no query misses | Read from code, not witnessed: needs a capture of a second game in one process |

## Non-stock data

Each of these marks data the stock rules never produce, so only a modified game reaches it. No
corpus replay reaches any (the soak reports each one by name). A bullet behavior above 9; a weapon
past the table; a shield overlay with no offset; a flame step of zero; a flame slot drawn from no
states; a sprite or image id out of range; a script running past its last instruction or without
stopping (and the same in test mode); Return without Call; PlaySoundBetween or WaitRandom with an
empty range; PlaySoundRandom with no sounds; SetSpawnFrame beyond direction 31; the legal-position
search off a walled region; a spell order with another animation; ChkLarvaStray with a larva side
above 3; a repair target with no build gain; no warp texture script; a requirement program past its
stream; op 0xFF0D on a unit other than a canal; hotkey group 18 of player 7, or a group added to
when full; an image ended in its own Init or with no script; an overlay offset with no entry; a
doodad unit id out of range.

## Limits the engine cannot reach

The unit finder's result buffer is shared by nested queries in the game (`unit-finder.md` 6). The
engine gives each nested query a buffer of its own that holds every unit, so it never runs out.
An outer result and a nested one that together exceed the game's shared buffer have no defined
result. No case is known in play, and the engine does not mark it.

## ShieldBattery's logic fixes

Built as rules from ShieldBattery's source (`ruleset.rs` `LogicFix`, `live-vs-replay.md` 3.4): the
order queue limits (logic version 1), the gas worker's unwalkable exit (3), the None unit's cost
(4, asked only by the AI), the harvest collision restore (5) and the stalled-walk restart (6).
Two are witnessed acting, both in computer games (`live-vs-replay.md` 3.4): the order queue
limits at version 3 (`fix3404-f1470`) and the harvest collision restore (`aud-4172-f1905`).
**The gas worker's exit, the None unit's cost and the stalled-walk restart are witnessed by no
capture**, and no human game shows any fix acting: `broodling fixes` plays each of the owner's
2253 human replays with a logic version (1 to 4 and 6) with and without its fixes, and no state
digest parts.

The unstarted morph's refusal of orders (8) is witnessed by the scenarios `unstarted-morph` and
`unstarted-morph-control` (`docs/scenarios.md`), the same commands at versions 8 and 7, through
the player commands Stop, Move and Unit Morph. As with every fix here, the capture is of the
stock client under brooddump's copy of ShieldBattery's hook, not of a ShieldBattery client.

The command walk over the commanding player's units alone (9) is witnessed the same way by
`owned-units` and `owned-units-control`, the same commands at versions 9 and 8, through Right
Click (both rallies, the group move and a subunit's attack order), Build and Cancel Nuke, and by
`owned-units-shared` for a shared control team's second player. The other handlers take their
units from the same walk and are not staged one by one.

`ClientOnlySpritePool` (logic version 7) is built from ShieldBattery's source too. The oracle
cannot capture a version 7 client, because brooddump's ShieldBattery playback has no such fix. The
stock controls at the sprite limit (`assets/x64-staging/fog/control32` and `control64`, where the
viewer holds no fog sprites) match at all 50 dumps with the fix forced on, and with no mark
(`tests/client_sprite_pool.rs`). With fog sprites present, version 7's behavior rests on
ShieldBattery's own tests: their limit scenarios, which differ at version 6 and match at 7, and 42
production replays, about 1.1 million frames, identical at both.

## A tech use check of -1 in an order body

Heal's two tests and Place Mine's take a tech use result of -1 as a pass (`production.md` 1.2).
Read from the binary and built. With the stock programs only Place Mine can see -1, from a
Vulture whose player has not researched Spider Mines, and no command gives such a Vulture the
order. Shown by no capture; a scenario needs a Vulture already walking to lay a mine to change to
a player without the research.

## A computer's refused move

A move a unit with AI has refused (`ai_prepare_moving_to`, `computer-ai-towns.md` 3.8) makes Pick
Up (0x60) current in state 0 before the setter returns false. Where the order body tests the
result it returns and Pick Up stays in state 0; where it does not, the body's later writes land on
Pick Up. Read from the binary, built, and shown by no capture; a scenario needs a computer's unit
given the order toward another island while it has a transport. Probe Build and the gather orders
are witnessed (seed 3001, `scn-r5-probe-unload` and its gather window; the gather orders also in
`c4342`, `aud-4342-f70249` f70250 and f72122).

| Order | The game's test | Status |
|---|---|---|
| Patrol (0x98), state 0 | Returns before state 1 and the rest of the body | Unit test |
| Stay In Range (0x15), state 0 out of range | Returns before state 1 | Unit test |
| Right Click Action (0x85) and `order_obscured_target`, state 0 | A state-0 test in each body | Unit test |
| Recharge Shields (0x42), state 0 | A state-0 test | Unit test |
| Enter Nydus Canal (0x2F), state 0 | A state-0 test | Unit test |
| Scarab Strafe Unit (0x41), state 0 at a point | A state-0 test (the target-unit branch does not test) | Unit test, with a Scarab given AI |
| Place Add-On (0x24), state 0 | A state-0 test | Unreachable: a landed building at its point is never refused |
| Interceptor Strafe Unit (0x40), state 5 | A state-5 test | Unreachable: an Interceptor flies |
| Land (0x47) states 0 and 1, Lifting Off (0x4A) | None: state 1 or 2 lands on Pick Up | Unreachable: a flying building is never refused |
| Cast spell, states 0 and on | None: Pick Up takes state 1, and reached state 2 drops it | Not staged |
| Heal Move (0xB1), the heal search | None: Pick Up's order target becomes the heal target | Not staged |
| Enter Transport (0x5C) | None: within 1 the unit still boards | Not staged |
| Larva (0x4D) | None: the body runs on with Pick Up current | Not staged |

The two unreachable gates are read, not witnessed: `ai_prepare_moving_to`'s own tests rule a
refusal out.

- Place Add-On calls the setter only on a landed building, and
  `ai_prepare_moving_to` returns false without the can-move flag, which no building
  is created with (none has Battle Reactions) and landing clears.
- `ai_prepare_moving_to` returns false for a unit in the air (`unit_is_air`), as an
  Interceptor always is.

## Found witnessed by this search

Captured for it, every frame and exact from frame 0: a spore running out (`spore-f30300`, soak #4,
frame 30354); a Reaver dying with a Scarab in flight (`scarab-f10100`, a legacy PvT, 10118);
Carrier Stop recalling Interceptors (`cstop-f23390`, a legacy TvP, 23403); Reaver Stop with a
Scarab out (`rstop-f16790`, 16800); a recharge cut off by a dry battery and an order given during
a recharge (`battery-f6570` 6585 and `battery-f5500` 5513, a 1.09 PvP). None disproved the build.

Already in captures: enemy-only splash passing an own unit and the air splash pick among two or
more (`acid-f19400` 19421, `tvz-f16790` 16795); `kill_unit` refused at a low order pool
(`cancel-f590`); an Archon's summon (`nydus-f27150` 27151); a Zerg building's death receding and a
receding entry refiled (`fs2v2-f10745`); stopping recession, a mine unburrowing at a target and
sweeps ending (whole games); a Reaver's facing retry (`mix-f9495`, `tvp-f20160`); irradiate on a
burrowed unit (`burrow-f20630`); Maelstrom and its expiry (`mael-windows`).

The older status lines at the head of some specs (`vision.md`, `unit-finder.md`,
`pathfinding.md`, `placement.md`, and the first paragraphs of `production.md`, `construction.md`,
`death.md` and `creep.md`) predate the whole-game captures, which compare those subsystems at
every dump to the end; they were not probed one by one.
