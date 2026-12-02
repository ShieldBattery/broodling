# Built, not witnessed

A hand-maintained companion to [`unbuilt.md`](unbuilt.md), which `step_conformance` writes and
which maps what is not built. This lists what is read from the binary and built, but shown by no
capture, and whether any replay of the owner's corpus shows it. An entry marked **no replay in
the corpus** is what someone else's replay is needed for.

How it was searched (2026-12): a temporary probe at each site, counted only while the engine was
still exact, over every capture on disk (`replay_run` and `step_conformance`) and over the soak
corpus (5124 replays, of which the engine plays the 3136 human melee games). Where a corpus
replay reached a site, an every-frame window around it was captured and enrolled; where a capture
already reached it inside an every-frame window, or inside a whole game that stays exact, it
counts as witnessed. Unbuilt hooks and non-stock data report themselves instead: the soak's
"every reason" table names each one a corpus replay reaches. To refresh an entry, add the probe
again, run the soak and the captures, and capture a window where it fires.

## No replay in the corpus

| What | Spec | Built from |
|---|---|---|
| Modify Unit Resource Amount (no Use Map Settings replay of the corpus has one) | `map-settings.md` 6 | `trigger_set_unit_resource_amount` |
| Set Doodad State with Disable and Enable Doodad, Open and Close Door (20 replays hold one; those that start never run it, the rest are refused for a computer player or player 0's Transmission or Center View) | `map-settings.md` 4, 6 |, `order_disable_doodad`, `order_enable_doodad`, `order_open_door`, `order_close_door` |
| Move Unit of a landed building (no replay that starts moves one) | `map-settings.md` 6 | `clamp_trigger_moved_unit_position` |
| Transmission and Center View of a player other than 0 under stock playback, a wait with no end (every stock replay with one has a computer player or gives one to player 0) | `map-settings.md` 5 | |
| Lockdown: the effect, its expiry and the disable | `spells.md` 2.5, `unit-timers.md` 3.4 | `apply_lockdown`, `unit_expire_lockdown` |
| Feedback | `spells-protoss.md` 1.6 | `order_feedback` |
| Ensnare: the explosion, the tick and the expiry | `spells.md` 3.3, `unit-timers.md` 3.3 |, `unit_expire_ensnare` |
| Restoration on ensnare, irradiate, lockdown, maelstrom, acid spores, a parasite, blindness or a hallucination (only plague is witnessed) | `spells.md` 2.8 | `restore_unit` |
| A caster disabled mid-cast (left in state 2) | `spells.md` 1.6 | `disable_unit` |
| A hallucination killed by EMP | `spells.md` 2.6 | |
| Burrowing under a defensive matrix, ensnare or plague (irradiate is witnessed) | `unit-modes.md` 1.9, `unit-timers.md` 3.4 | |
| A Nydus Canal that already has an exit failing op 0xFF0D | `production.md` 1.2 | |
| A unit leaving a Nydus Canal with no room at the exit | `unit-modes.md` 1.8 | |
| A Medic's heal search on Patrol | `combat-orders.md` 1.7 | |
| A Shield Battery that is disabled during a recharge | `spells-protoss.md` 1.11 | `order_recharge_shields_unit` |
| A Spider Mine triggering on a burrowed unit | `special-units.md` 1.2 | |
| The receding creep pool running out at a death, and the dying pass's retry | `creep.md` 4.4 | `throttled_creep_update` |

Not built, and no corpus replay reaches them either: Cancel Nuke (command 0x2E), an unburrowed
Lurker's melee hit.

## Non-stock data

Each of these marks data the stock rules never produce, so only a modified game reaches it. No
corpus replay reaches any (the soak reports each one by name). A bullet behaviour above 9; a weapon
past the table; a shield overlay with no offset; a flame step of zero; a flame slot drawn from no
states; an animation with no entry in its script; a sprite or image id out of range; a script
running past its last instruction or without stopping (and the same in test mode); Return without
Call; PlaySoundBetween or WaitRandom with an empty range; PlaySoundRandom with no sounds;
SetSpawnFrame beyond direction 31; the legal-position search off a walled region; a spell order
with another animation; ChkLarvaStray with a larva side above 3; a repair target with no build
gain; no warp texture script; a requirement program past its stream; op 0xFF0D on a unit other than
a canal; hotkey group 18 of player 7, or a group added to when full; an image ended in its own Init
or with no script; an overlay offset with no entry; a doodad unit id out of range.

## ShieldBattery's logic fixes

Built as rules from ShieldBattery's source (`ruleset.rs` `LogicFix`, `live-vs-replay.md` 3.4): the
order queue limits (logic version 1), the gas worker's unwalkable exit (3), the None unit's cost
(4, asked only by the AI), the harvest collision restore (5) and the stalled-walk restart (6).
**None is witnessed, and no replay in the corpus shows one acting**: `broodling fixes` plays each
of the 2253 replays with a logic version (1 to 4 and 6) with and without its fixes, and no state
digest parts (rerun for this list).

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
