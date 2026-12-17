# Scenario replays

A scenario is a replay written for one behavior: a Use Map Settings game on a map bundled with
the game, with the units, tech and commands that reach the behavior within a few frames. The real
game plays it, `tools/capture.ps1` captures it, and the capture is enrolled like any other. It is
the validation ladder's third rung (`subsystems.md`), and the way to empty `unwitnessed.md`
without waiting for someone's replay to happen to show a thing.

What is committed is the description (`scenarios/<name>.txt`) and the tool
(`crates/broodling-scenario`). The replays it writes go to `assets/scenarios/` and their captures
to `assets/oracle/scn-<name>/`, neither tracked.

```
cargo run --release -p broodling-scenario -- scenarios\lockdown.txt assets\scenarios\lockdown.rep
tools\capture.ps1 -Replay assets\scenarios\lockdown.rep -OutDir assets\oracle\scn-lockdown `
    -Boundaries "init,early,objects" -Frames "8-30,500,1060-1072" -ExitFrame 1073
```

A third argument to the tool names the folder the base maps are read from; the default is a
standard install's `Maps`. Only the bundled maps are used, by file name, so a scenario names no
file of anyone's.

**Old replays.** The thirteen scenarios captured first wrote `UNIx`'s weapon columns as 0; the
tool writes weapons.dat's values there, which no type with its default settings reads. Their
captured replays (kept in each capture's folder) differ from what the tool writes today in those
bytes only.

**Captures.** A dump of frame F is taken at step F + 2, so `-ExitFrame` must be at least the last
frame wanted plus 2.

**Enrolling.** The oracle tests hold a capture only once it is enrolled, and enrollment takes the
capture by name: `BROODLING_ENROLL=scn-lockdown` on the release run of `frame0`, `early_steps`,
`round_trip`, `step_chain` and `step_conformance` (built with the `captures` feature) adds its
rows to their tables and nothing else (`README.md` has the command). Its `FRONTIERS` row in
`tests/common/frontiers.rs` is written by hand.

**Digests.** A new or changed scenario, once its capture matches and is enrolled, gets its line in
`scenarios/digests.tsv` by regenerating the file (5), in the same commit:

```
cargo run --release -p broodling-cli --bin broodling -- scenario-digests --out scenarios/digests.tsv
```

The diff should touch only that scenario's line. Another line that changes means the engine
reaches another state in that scenario, and is held to the rule in 5.

**Budget.** A dump is about 2.9 MB on a 64 by 64 map, so a capture is held to about 150 MB: every
frame only around the events, a sparse frame or two across a long timer, a map no larger than 64
by 64, and `end` no later than the behavior needs. One behavior a scenario: rows that share a
stage and cannot interact may share one, each placed far enough from the others and named in its
comment. Before a row leaves `unwitnessed.md`, a probe at its site (as that file describes) shows
the scenario reaches it. Three computer-AI captures are over the budget: `scn-ai-spells-z` (212
MB), `scn-ai-spells-t2` (181) and `scn-ai-spells-p2` (178). Each holds three or four casts by
one computer, whose casters share the player's spell mark and so cast in turn, and every frame
around each cast's choice, order and effect.

**A scenario is judged only against its capture.** If the engine does not match it, that is a
finding about the engine or about a reading of the binary, never a reason to change the scenario
until it passes.

## 1. The description

Line-based, `#` starting a comment; the full grammar is in `crates/broodling-scenario/src/scenario.rs`.

```
map (2)Space Madness.scm                  # the base terrain
seed 0x5eed                               # the header's random seed
end 1300                                  # the replay's last frame
player 0 terran                           # a human; every other slot is empty
tech 0 0x01                               # player 0 has Lockdown researched
unit ghost    0x01 0 288 240 energy=100   # name, type, owner, x, y, UNIT properties
unit dropship 0x0b 0 400 240
at 8  0 select ghost                      # frame, player, command
at 10 0 order 0x73 dropship               # a targeted order on a named unit, or at x y
```

Locations and triggers are written as `location name left top right bottom`, then
`trigger <owner>`, its conditions (`if <id> field=value ...`) and actions (`do <id>
field=value ...`), and `end`; the fields are in `crates/broodling-scenario/src/triggers.rs`. The
owner is a player 0 to 7, `all`, `force1` to `force4`, or `current` (byte 13, Current Player,
which the game's distribution gives to no one). A location's name stands for its number in
`location`, and in `param` for the actions that take a destination.

**Forces.** `player <n> <race> force=<1 to 4>` puts a player in another force than the first:
the header slot's force byte, which the game reads in every game type, and the player's `FORC`
byte. A trigger's force fields and owners, and a shared control game's teams, follow it.

**Shift selects.** `at <frame> <player> selectadd <names>` and `selectremove <names>` write the
13515 client's 0x64 and 0x65.

**Unit property records.** `props <n> <properties>` writes record n (1 to 64) of `UPRP` with a
`unit` line's property words, for Create Unit with Properties (action 11, `param=<n>`).

**Pool limits.** A line `limits legacy` leaves out the `LMTS` section, so the game plays the
replay on the legacy pools (2500 sprites, 5000 images, 1700 units); `limits sprites=2600` sets
one pool's limit (`images`, `sprites`, `lone`, `units`, `bullets`, `orders`, `fog`) and keeps the
others extended, which the game accepts since it checks each pool's range alone. Without the line
the tool writes the extended limits as a 13515 game does (2 below).

**Cheats.** A line `cheats` sets the game template's +0x11 to 1, which is all the game needs
to run a Cheat command (0x12): `recv_cheat` tests only the template, and under stock playback
the game is not multiplayer, so the word is applied (`cheats.md`). The command is written raw,
`raw 12` and the word in four bytes, little-endian. A ShieldBattery-mode capture would ignore it.

**Computer players.** `player <n> <race> computer` makes a computer slot (header type 1, `OWNR`
5, no storm id). Its units run the computer AI from the start, so a scenario that needs only a
slot that is not human leaves it without units. `player <n> <race> neutral` and `... rescuable`
make a neutral (type 7) or rescuable (type 3) slot, that type in both the header and `OWNR`, with
no storm id and so no commands; a Use Map Settings game keeps it (`map-init.md` 2.8).

**Force flags.** `force <n> [random] [allied] [victory] [vision]` sets force n's `FORC` flags (1,
2, 4 and 8), which ally the force's humans and share their vision at the start
(`map-settings.md`); a force without a line has none.

**Other game types.** `template <game type> subtype= value= victory= resources= units= minerals=
teams=` writes the header's game template (`game-start.md` 2.1) and its game type at 0x3C for a
game that does not use the map's settings: Greed is `template 6 subtype=1 value=2500 victory=3
resources=1 units=2 minerals=50`. Such a game places only start locations (`unit name 0xd6 owner
x y`) and the map's neutral units, and gives each player its starting units there; a `unit`
line of a player's type then names the starting unit of that type and owner nearest it.

**The map's own units.** A line `mapunits` keeps the base map's `UNIT` entries (its start
locations, resources and any other units) ahead of the scenario's, whose instance ids then follow
the map's highest. With a melee template (`template 2 subtype=1 victory=1 resources=1 units=2
minerals=50`), that is a melee game on any bundled map as the map sets it out.

**Raw and split sections.** `trigsplit <n>` writes the triggers as two `TRIG` sections, the first
n in one and the rest in the next. `section <name> <hex bytes>` writes a `CHK` section as given
(the name padded to four characters, any size, none at all included), after every section the
tool writes, in the order of the lines; with `TRIG` or another name the tool writes, the map then
holds that section twice. They stage what a map may hold and the tool never writes on its own:
several `TRIG` sections, a duplicated section, an odd size.

**ShieldBattery playback.** A line `shieldbattery [logic=3] [disabled=0]` writes ShieldBattery's
`Sbat` section (format 2, raw rather than in a block, as ShieldBattery writes it): the client
build, the game logic version and the fixes turned off, and for a template with teams each
team's main player (its first human) and its lobby slots' starting races (its humans' races in
turn, which the start's workers cycle over); a template without teams has no main players, four
zeros, as ShieldBattery saves from such a game. Such a replay plays as ShieldBattery plays it, a
template with teams as shared control, and is captured with `tools\capture.ps1 -SbPlayback`; a
team's units then belong to its main player, so `unit` lines name them as that player's.

**The game's name.** A line `name <text>` sets the header's game name, 1 to 23 ASCII characters
taken to the end of the line: a `#` there is part of the name, so the line has no comment. A
`#X1` to `#X5` tag in it is the frame time SC:R's lobby played the game at, which counts the
trigger waits of a replay without a `shieldbattery` line (`map-settings.md` 6). Without the line
the name is the tool's own.

Units are named for the commands. The tool writes the replay once without commands, starts it in
the engine, and takes each named unit's tag from the unit of its type and owner nearest its
placement. The engine builds the input only: if it named a unit wrongly, the real game would run
the command on no unit, and the capture would show it. A unit placed where it has no room is
killed at start, as in any map, so place ground units on open ground: a start location of the
base map is always open. A unit the start does not create gets no name, and a command naming it
is refused.

The map is a Brood War (`VER` 205) Use Map Settings `CHK` with the base map's `DIM`, `ERA`,
`MTXM`, `THG2` and `VCOD`, and the rest written by the tool: the players, every unit available,
the units.dat, upgrade and tech defaults, the scenario's tech and upgrades as the player's own
columns, its units, Anywhere, all fog, and one trigger record no player gets. With map default
victory and no triggers nothing ends the game early, and in a replay a victory or defeat would not
end playback anyway (`step_triggers` checks results only outside a replay), so one human player is
enough.

The crate is its own because it is a tool, not part of the engine: it depends on
`broodling-load` and `broodling-core` to name units, on `broodmap` to read the base map, and on
`flate2` and `crc32fast` for the file. Only `broodling-cli` depends on it, to build the replays
whose digests it lists (5).

## 2. What the game requires of a replay

Read from the 13515 loader and writer, then proven by the game playing the replays the tool
writes. The tool writes the 1.21 format, the one the client writes (`save_replay`).

- **The file.** The block `seRS`, then a raw `u32` (not a block): the offset of the tagged
  sections. Then blocks: the header (0x279 bytes), the commands' size and the commands (no block
  when the size is 0), the map's size and the `CHK`, the player names (0x480). Then the tagged
  sections `SKIN`, `LMTS`, `BFIX`, `CCLR`, `GCFG`, each a tag, a `u32` size and a block.
- **A block** (`read_compressed_block`): a checksum, a chunk count, then each chunk's
  stored size and bytes. Chunks are 0x2000 bytes before compression, the last one shorter; one is
  stored raw exactly when its stored size equals that, and is otherwise a zlib stream. The
  checksum is CRC-32 over the whole uncompressed data without the final inversion (`zlib.crc32 ^
  0xFFFFFFFF`), and a mismatch refuses the load. A block of size 0 is refused.
- **The header.** +0 Brood War (1); +1 the end frame; +7 0x48; +8 the random seed; +0x3C the game
  type (0x0A); +0x40 the turn rate (clamped to 0 above 0x18); **+0x46 non-zero**, the only field
  whose absence refuses the load; the game template at +0x81, with map default victory and
  starting units; then twelve slots of 0x24 bytes at +0xA1: id, storm id, type, race, force, name.
  Nothing compares the header's map name or size with the map.
- **The tagged sections** are optional, but each changes the rules when missing: no `GCFG` reads
  as build 0, which selects the old requirement, queue and supply rules in playback (the version
  gates of `subsystems.md`); no `LMTS` gives the legacy pools. The tool writes what a 13515 game
  does: `BFIX` 4, `GCFG` with build 13515 and variant 5, `LMTS` with the extended pools.
- **The map** is read from the replay alone; no file on disk is needed. `VCOD` must be the game's
  own, so it is copied from the base map. `MRGN` must hold 255 locations, `TRIG` a multiple of
  2400 bytes.
- **The commands** (`read_replay_command_data`): per frame, the frame, a byte count,
  then the commands, each a user byte and its bytes, whose length the game takes from its own
  table. The user byte is matched against the slots' storm ids; a command with no match is
  skipped. Commands at or past the header's end frame never run, and playback ends at the end
  frame, not when the commands run out. Select is written as 0x63 and an order as 0x61, the forms
  a 13515 client sends, with a target unit's tag and no fog type (0xE4).

## 3. The scenarios

| Scenario | Shows | Capture |
|---|---|---|
| `lockdown` | Lockdown cast by a Ghost on a Dropship of its own: the cast at frame 12, the bullet, the effect and the disable at 24, the timer, its expiry at 1070 | `scn-lockdown` (110 MB): every frame 8 to 30 and 1060 to 1071, and 500; matches to its end |
| `feedback` | Feedback by a Dark Archon on a Science Vessel with 100 energy: the cast at 15 and the drain and damage at 25 | `scn-feedback` (68 MB): every frame 9 to 30; matches |
| `medic-patrol` | A Medic patrolling past an injured Marine finds it on its order timer (frame 66) and heals it to full (116) | `scn-medic-patrol` (54 MB): 30, every frame 62 to 72 and 114 to 118; matches |
| `mine-burrowed` | A Spider Mine placed with the map burrows, finds a burrowed enemy Zergling (71), chases it and kills it (98 to 103) | `scn-mine-burrowed` (71 MB): 30, 60 to 63, 68 to 74, 95 to 105; matches |
| `emp-hallucination` | Two hallucinations of a Zealot (made at 20) killed by a Science Vessel's EMP Shockwave (65) | `scn-emp-hallucination` (51 MB): 18 to 21, 42 to 46, 62 to 68; matches |
| `burrow-effects` | Three Zerglings, matrixed, ensnared and plagued, burrowing together (88): the matrix absorbs its own remainder and keeps its value, the ensnare and plague overlays go | `scn-burrow-effects` (65 MB): 18 to 27, 82 to 92; matches |
| `battery-disabled` | A Shield Battery recharging an Archon loses its Pylon (36) and its power (37); the Archon leaves (38) | `scn-battery-disabled` (48 MB): 14 to 19, 33 to 41; matches |
| `cast-disabled` | A Battlecruiser locked down while charging the Yamato Gun (35): no shot, the order ending 15 frames after the lockdown ends (1078, 1093) | `scn-cast-disabled` (96 MB): 10 to 14, 33 to 37, 500, 1076 to 1096; matches, and corrects `spells.md` 1.6 |
| `nydus-exit-refused` | A canal placed with its exit (the map's pair link) refused a second exit by op 0xFF0D | `scn-nydus-exit-refused` (17 MB): init, 9 to 12; matches |
| `nydus-no-room` | A Zergling entering a canal whose exit is walled in by mineral fields: every placement fails from 31, and it is put back | `scn-nydus-no-room` (37 MB): 28 to 38; matches |
| `creep-pool` | Nine Hatcheries killed within frames: their creep fills the pool of 1024 receding tiles (50), and the next is held in the dying list and retried | `scn-creep-pool` (87 MB): 36 to 62, 100; matches |
| `restoration` | Restoration on ensnare, irradiate, lockdown, maelstrom, acid spores, parasite, blindness and a hallucination, one station each (on 19 to 28, off 90 to 99) | `scn-restoration` (79 MB): 18 to 29, 88 to 100; matches |
| `cancel-nuke` | A Nuclear Missile trained on the map's own settings (no cost, one frame), launched by a Ghost's Nuke Paint (42), and the strike canceled while it climbs (80): the Ghost idles (81), the missile kills itself (88) | `scn-cancel-nuke` (79 MB): 8 to 14, 40 to 44, 78 to 90; matches, with Cancel Nuke built for it |
| `resource-amount` | Modify Unit Resource Amount at the first trigger run: two of three mineral fields in a location to 30 | `scn-resource-amount` (20 MB): 1 to 4; matches |
| `trig-extreme-locations` | Locations with extreme 32-bit edges at the first run (2), two stations: Move Location of a rectangle from -0x70000000 to 0x70000000, its right and bottom edges wrapping to 0xE0000000; Bring of a Marine in a location whose x edges cut to 16 bits are -30000 and -100, which the area query's zero-extended scan end reaches | `scn-trig-extreme-locations` (21 MB): 1 to 4; matches, once the scan end was zero-extended |
| `trig-none` | Conditions of unit 228, None: Deaths of player 0 exactly 0x01010101 (2); Kills of player 0 at least 1 once its Marine is shot (33); Command of player 1 at least 2 with one Marine finished and one in training (33) | `scn-trig-none` (86 MB): 1 to 4, 8 to 12, 30 to 36, 40, 50, 60 to 66, 80, 96; matches, once the values were built |
| `trigsplit-two`, `trigsplit-control` | Two triggers in two `TRIG` sections (`trigsplit 1`), and in one as a control: both run in file order at the first run (2), deaths 6, switches 1 and 2, a Marine then a Firebat | `scn-trigsplit-two-obj`, `scn-trigsplit-control-obj` (38 MB each): init, 0 to 10; match |
| `trigsplit-empty`, `trigsplit-three` | The same after a first `TRIG` section of 0 bytes; and three sections, the third raw (`section TRIG`) adding 100 and a Ghost: deaths 106, switches 0x7, Marine, Firebat, Ghost | `scn-trigsplit-empty-obj`, `scn-trigsplit-three` (38 MB each): init, 0 to 10; match |
| `trigsplit-halves`, `trigsplit-odd` | Raw `TRIG` sections each half a record, and one of 2403 bytes | refused: the game loaded no game from either, and the engine and the tool refuse them (`refusals.md`) |
| `trig-eud-cmp12` | A Deaths condition and a Set Deaths of player 27 with comparison and modifier 12, beside a Victory: not an EUD map, the game plays it, the switch stays clear and player 0 wins (2) | `scn-trig-eud-cmp12` (21 MB): 1 to 4; matches, once the classification took the comparison and modifier |
| `doodad-state` | Set Doodad State on a door of player 11 (opens at 26, closes at 84) and a Floor Missile Trap (disabled at 3, enabled at 64) | `scn-doodad-state` (65 MB): 1 to 4, 24 to 28, 62 to 67, 82 to 86; matches |
| `door-ai-reset` | The `doodad-state` door with a computer slot, so the game keeps AI state: Open Door (26) requests the computer AI's target-ignore reset, and the next reset tick (315) takes it, reloading the seventh-tick count to 6 where it would have counted down to 4 | `scn-door-ai-reset` (60 MB): 1 to 4, 24 to 28, 312 to 320; matches, once Open Door's request was built |
| `doodad-turret` | Set Doodad State on a Missile Turret, whose script has no Disable animation: the bytes its slot past the count names, the sprite they make, the turns, and the frameset growing every second frame past its 16-bit wrap (`iscript.md` 6.1) | `scn-doodad-turret` (93 MB): 1 to 5, 32 to 36, 64 to 70, 1000, 10000, 23080 to 23090; matches, once built |
| `move-building` | Move Unit of a Command Center (its Comsat left neutral), a Pylon (out of its Cannon's reach) and a Spawning Pool (its old creep receding to 59) | `scn-move-building` (40 MB): 1 to 4, 8 to 10, 57 to 60; matches |
| `hangar-full-pool` | Modify Unit Hangar Count of 3000 on a Carrier and a Reaver with the unit pool full (3398 Observers): every try spends its draw and makes nothing, 6000 draws at the first trigger run (3) | `scn-hangar-full-pool` (21 MB): 1 to 6; matches, with the tries left taken at once |
| `offmap-building` | Create Unit and Move Unit of a landed building to locations centered at x 40000 and -40704: at 40000 a Supply Depot and a Marine are not made and a Barracks stays; at -40704 a Supply Depot is made and a Barracks lands at the left edge (3) | `scn-offmap-building` (21 MB): 1 to 6; matches, once the clamp kept the center's high bits |
| `destination-256` | Move Unit and Order with param 256 | `scn-destination-256` (29 MB): 1 to 6, 10, 20, 38; kept in staging, not enrolled: the engine marks the run at the action |
| `viewer-waits` | Transmission for player 1 and Center View for player 2: endless waits, the actions after them never run | `scn-viewer-waits` (26 MB): 1 to 4, 100, 300; matches |
| `wait-rate` | The rate of a trigger wait under ShieldBattery playback: Waits of 2 and 3 seconds, each followed by a Set Resources. A game at Fastest counts 42 ms a frame: the ore is set at 51, the gas at 124, at every replay speed | `scn-wait-rate` at 16x and `scn-wait-rate-1x` at 1x, both with `-SbPlayback` (60 MB each): 1 to 4, 48 to 54, 121 to 127; match |
| `wait-rate-tag` | The same under the name `UMS #X3 waits`, with no `Sbat` section: the tag's 21 ms a frame, the ore at 99 and the gas at 243 | `scn-wait-rate-tag` with `-SbPlayback` (60 MB): 1 to 4, 96 to 102, 240 to 246; matches |
| `wait-rate-tag-sb` | The tagged name in a ShieldBattery game: the name is not read, 42 ms a frame as in `wait-rate` | `scn-wait-rate-tag-sb` with `-SbPlayback` (60 MB): 1 to 4, 48 to 54, 121 to 127; matches |
| `cheat-grants` | Show Me the Money, Whats Mine Is Mine, Breathe Deep and Something for Nothing: each to both human slots and not to the computer's | `scn-cheat-grants` (54 MB): 7 to 22; matches |
| `cheat-cwal` | Operation CWAL: an SCV trained, Stim Packs researched, Infantry Weapons upgraded and a Supply Depot built at 16 times the speed | `scn-cheat-cwal` (110 MB): 9 to 20, 30 to 33, 84 to 90, 115 to 127; matches |
| `cheat-gathering` | The Gathering: a Defensive Matrix from a Vessel with no energy, a Ghost cloaked with none and no upkeep, a Medic healing with none | `scn-cheat-gathering` (68 MB): 8 to 16, 19 to 24, 44 to 48, 60; matches |
| `cheat-requirements` | Medieval Man (Lockdown cast unresearched; Stim Packs refused to research), Modify the Phase Variance (a Medic with no Academy), Food for Thought (a Marine with no supply) | `scn-cheat-requirements` (76 MB): 8 to 26, 31 to 34, 40; matches |
| `cheat-vision` | Black Sheep Wall and War Aint: the tile writes when Black Sheep Wall changes, and the skipped reset on refresh frames | `scn-cheat-vision` (93 MB): around 8, 110, 199, 210, 299, 310 and 320; matches |
| `cheat-results` | Game Over Man undone by Staying Alive at each trigger run; then There Is No Cow Level: player 0 (the local player) wins and player 1 is eliminated (64) | `scn-cheat-results` (57 MB): 1 to 3, 31 to 35, 62 to 66, 94 to 97; matches |
| `cheat-power` | Power Overwhelming: plague ticks, a stim's cost and a building's burn, all from no player, do nothing; a human's attack still lands | `scn-cheat-power` (90 MB): 6 to 24, 30 to 34, 46 to 50; matches |
| `ctf` | Capture the flag, two stations: four beacons make their flags at 600 game seconds (9601 to 9607); one SCV takes a flag (9636) and delivers it to its own beacon (9790); another takes one (9638), is killed by a trigger (9860), and the flag put down on 0x11 goes home (12831) | `scn-ctf` (96 MB): 1, 5000, 9600 to 9608, 9635 to 9639, 9700, 9788 to 9791, 9858 to 9862, 11000, 12829 to 12832; matches |
| `powerups` | Powerups, four stations: a flag beacon moved by the Build command (0x9B, 10); a Drone carrying a Mineral Chunk morphs, and the chunk is put down and sent home (106); an SCV carrying minerals takes the Khalis Crystal and loses them (172); a trigger's Kill Unit naming a carried Uraj Crystal clears its carrier instead (188) | `scn-powerups` (74 MB): 1 to 3, 9 to 13, 104 to 108, 170 to 174, 186 to 190; matches |
| `powerup-triggers` | Triggers reaching carried powerups (64), three stations: a flag carrier given to the flag's player drops it on 0x11; one given to player 11 drops it and takes it up again (65); Remove Unit at Location naming a carried Uraj Crystal clears its carrier | `scn-powerup-triggers` (40 MB): 1, 2, 62 to 70; matches |
| `greed` | A Greed game (template victory 3, target 2500): greed2500.trg for both players; Show Me the Money (40) puts both past the target, and the next run (64) gives both the victory | `scn-greed` (49 MB): 1 to 3, 32 to 35, 40 to 42, 63 to 66; matches |
| `victory-none` | A victory condition above 7 (9): no trigger file, so workers-only players are not defeated at the first run; the trigger players are still marked active | `scn-victory-none` (29 MB): 1 to 3, 32 to 35; matches, once the engine marked them in a game that loads no file |
| `map-units` | Map-default starting units in a melee game: the map's units of the active slots and player 11 placed with their properties (a Command Center at half hit points), an empty slot's skipped, no starting units | `scn-map-units` (29 MB): 1 to 3, 32 to 35; matches |
| `ctf-game` | A Capture the Flag game (victory 4): each player's beacon placed at the start by the computer's building search; flags at 600 seconds; player 0's SCV takes player 1's flag (9786) and delivers it (9905); the next run kills player 1's units and defeats it (9911), and its elimination kills rather than gives; player 0 wins (9942) | `scn-ctf-game` (111 MB): 1 to 3, 8 to 11, 9600 to 9608, 9784 to 9788, 9903 to 9913, 9940 to 9943; matches |
| `sudden-death` | A Sudden Death game (victory 5): player 2 leaves (40) and its units are killed, not made neutral (41); a canceled Command Center (103) is no death to the town hall trigger (126) | `scn-sudden-death` (69 MB): 1 to 3, 39 to 44, 101 to 105, 125 to 131; matches |
| `slaughter` | A Slaughter game (victory 6, 15 minutes): slaughter15.trg sets the 900-second countdown (2); the Drones kill an attacking SCV (207); at the countdown's end (14401) player 1, with the most kills, wins | `scn-slaughter` (60 MB): 1 to 4, 204 to 209, 7000, 14398 to 14404; matches |
| `ai-guard-replace` | A melee computer's map Marine guard killed (397), asked for again as a kind-2 request (443), trained (490 to 851), filling the record and walking home by Computer Return (861 to 974) | `scn-ai-guard-replace` (136 MB): 200 to 1098 in windows around each step; matches |
| `ai-guard-return` | A Use Map Settings computer's map Marine guard chasing a Vulture out of its home's region, sent home by Attack Unit (176) and guarding there again (240) | `scn-ai-guard-return` (107 MB): 34 to 300 in windows; matches |
| `ai-abilities` | A melee Terran computer under Medieval Man (a melee game takes no tech from the map): its guards' own abilities on Computer AI turns: a damaged Dropship and Goliath follow the repair SCV (0, 31), a Zergling burrows (17), a Vulture lays a mine (33), a tank sieges (41); the burrowed Zergling unburrows to attack a Marine (620) and burrows again (663) | `scn-ai-abilities` (142 MB): 1 to 3, 15 to 19, 30 to 43, 95 to 97, 155 to 157, 209 to 211, 300, 500, 615 to 623, 660 to 665, 700, 890; matches |
| `ai-abilities-p` | A melee Protoss computer's guard Carrier and Reaver with empty hangars training a fighter each turn, then fighting a Marine and going back to Computer AI | `scn-ai-abilities-p2` (133 MB): 1 to 3, 18 to 22, 38 to 42, 139 to 142, 300 to 500, 560 to 640 every 4th, 660 to 697; matches |
| `ensnare` | Ensnare cast by a Queen on an enemy Zergling: the explosion (23), the tick every 8 frames, the expiry (622) | `scn-ensnare` (107 MB): every frame 10 to 31 and 612 to 624, and 300; matches, after the engine's dispatch of order 0x92 was found missing |
| `infest` | A Queen infesting a Command Center at 40% that trains an SCV with one queued: she goes in (61), the Command Center's 0x0F gates, and it becomes player 0's Infested Command Center (98), both SCVs refunded to the infester and the one in production left incomplete; she comes out (121); the new owner trains an Infested Terran (202) | `scn-infest` (147 MB): 8 to 16, 54 to 66, 93 to 101, 115 to 125, 200 to 206; matches, once Infestation was built |
| `infested-terran` | Infested Terrans: a plain Attack (0x0A) running its attack animation from the file's offset 0 (38), an attack-move reaching Sap Unit and detonating by a Marine (61), a Sap Location given directly detonating at its point (50); an Infested Command Center lifting off | `scn-infested-terran` (200 MB): 8 to 50, 58 to 80, 100, 108; matches, once the sap orders and the entries of 0 were built |
| `irradiate-loaded` | Irradiated units loaded beside others, three stations: a Vulture into a Dropship holding a Marine (62), a Marine into a Bunker holding a Marine (64), a Marine into a Dropship holding a Marine and a Medic beside an enemy Zergling (65); each tick hits the organic passengers alone, the Vulture's included, whatever their distance | `scn-irradiate-loaded` (127 MB): 14 to 22, 60 to 90, 100, 116; matches, once built |
| `waiting-worker-disabled` | An SCV waiting at a mineral field is locked down and the one mining it is moved away (81), so the field is released past the disabled waiter; when the lockdown ends (1102) the waiter takes the field at once; a second pair, its holder left in place, is the control | `scn-waiting-worker-disabled` (147 MB): 38 to 50, 80 to 86, 1098 to 1126; matches, once built |
| `egg-twin-effects` | A Zergling egg irradiated, ensnared and plagued: the first Zergling keeps the overlays through its birth image (108, the image switch reapplies every effect), and its twin takes the effects, credit included, reapplied in the game's order (about 125) | `scn-egg-twin-effects` (125 MB): 8 to 20, 104 to 112, 120 to 138; matches, once the twin's reapply and the image switch's were built |
| `cancel-nuke-train` | Cancel Train on a Nuclear Silo building its missile (30): the missile refunded in full and killed, the Silo's link cleared and its Nuke Train back to state 0 | `scn-cancel-nuke-train` (80 MB): 8 to 14, 28 to 45; matches, once built |
| `hallucination-reaver` | Hallucination on a Reaver with a Scarab in flight: each copy takes a hallucinated copy of every Scarab, the one in flight included, into its own hangar, and launches them | `scn-hallucination-reaver` (169 MB): 8 to 34, 60 to 76, 96 to 108; matches, once built |
| `turret-no-slot` | A Siege Tank trained with one unit slot free (3396 Observers fill the pool): from frame 10 each frame the body takes the slot, finds none for its turret and is destroyed, and the Factory tries again, its queue and resources kept | `scn-turret-no-slot` (65 MB): 8 to 10, 14 to 30; matches, once built |
| `hangar-attack` | Attack (0x0A) as a targeted order to a Reaver and a Carrier: each keeps 0x0A, heads for its target once, then stops where it stands (Reaver 18, Carrier 20) because a unit with no weapon for its target counts as in range | `scn-hangar-attack` (158 MB): 8 to 40, 60 to 70, 100 to 108; matches, once `is_outside_attack_range`'s no-weapon test was built |
| `ai-spells-t` | A melee Terran computer's Medics on AI Guard turns: one at full energy flares a human Science Vessel (12), the other restores a Goliath a human Ghost locked down (60), after the spell mark of the first cast runs out | `scn-ai-spells-t` (142 MB): 1 to 3, 6 to 20, 28 to 34, 58 to 76, 120, 250, 397; matches |
| `ai-spells-t2` | A melee Terran computer's Battlecruiser fires the Yamato Gun across the map at a human Missile Turret (10), its Vessel, with energy for Irradiate alone, irradiates a human Marine (12), its Ghost locks down a Vulture attacking its Marine (97) | `scn-ai-spells-t2` (181 MB): 1 to 3, 6 to 30, every 4th 32 to 88, 90 to 105, 200, 397; matches |
| `ai-spells-p` | A melee Protoss computer's High Templar at full energy hallucinates its Scout (20); the copies take military AI | `scn-ai-spells-p` (102 MB): 1 to 3, 8 to 34, 60, 150, 297; matches, after the copies' AI was found missing |
| `ai-spells-p2` | A melee Protoss computer's Corsair webs a human Marine shooting its Scout (11); its Dark Archon, with energy for Feedback alone, feeds back a human Vessel at full energy (92) | `scn-ai-spells-p2` (178 MB): 1 to 3, 6 to 30, every 4th 32 to 84, 85 to 100, 150, 297; matches |
| `ai-spells-z` | A melee Zerg computer's Defiler plagues three human Goliaths (8), a Queen parasites a human Vessel (15), a burrowed Defiler swarms over a Zergling a human Marine shoots (60, unburrowing first), a Queen spawns Broodlings on a Goliath and queues a Move (79); the Broodlings join a region's military | `scn-ai-spells-z` (212 MB): 1 to 3, 6 to 40, every 2nd 42 to 80, every 10th 90 to 200, 300, 397; matches, after the not-burrowed requirement and the Broodlings' AI were found wrong |
| `ai-spells-v` | A melee Terran computer's Vessel at full energy chooses EMP at a human Zealot among four (13) and its order refuses it (14): a computer's EMP asks its target for 100 shields or energy shown; it chooses the same Zealot each turn and never reaches Defensive Matrix | `scn-ai-spells-v` (127 MB): 1 to 3, 11 to 18, every 2nd 20 to 34, 35 to 38, 88 to 93, every 10th 100 to 130, 133 to 139, 200, 297; matches, once `spell_order_is_invalid`'s branch for a caster with AI was built |
| `ai-spells-v2` | The same Vessel's EMP on a human Archon (10, shields gone 32), then, after the spell mark, Defensive Matrix on its Goliath at half hit points attacking a human turret (69, on 115) | `scn-ai-spells-v2` (124 MB): 1 to 3, 8 to 15, every 3rd 17 to 29, 30 to 35, 67 to 72, every 10th 80 to 110, 112 to 118, 200, 297; matches |
| `ai-spells-q` | A Use Map Settings (campaign) Zerg computer's Queen with 80 energy, short of Spawn Broodlings, ensnares four human Hydralisks walking past to attack (14, on 30) | `scn-ai-spells-q` (93 MB): 1 to 3, 6 to 20, every 2nd 22 to 28, 29 to 33, 60, 150, 297; matches |
| `ai-spells-mc` | A melee Protoss computer's Dark Archon mind-controls a human Medic (25, given 35); `give_ai` caches it, and its own search empty, it restores the computer's Zealot a human Queen parasited, found over the map (37, on 154) | `scn-ai-spells-mc` (130 MB): 1 to 3, 7 to 10, 23 to 40, every 25th 60 to 135, 145 to 156, 200, 297; matches |
| `ai-spells-m` | A melee Protoss computer's Dark Archon at full energy, with no Feedback or Mind Control target, maelstroms four human Hydralisks walking past to attack (25, on 32) | `scn-ai-spells-m` (93 MB): 1 to 3, 6 to 10, 22 to 40, 60, 150, 297; matches |
| `ai-spells-s` | A melee Protoss computer's Arbiter with 100 energy puts four human Hydralisks walking past to attack in stasis (13, on 21) | `scn-ai-spells-s` (85 MB): 1 to 3, 6 to 26, 40, 100, 297; matches |
| `ai-spells-r` | A melee Protoss computer's Arbiter with 150 energy, in a safe region with no Stasis target, recalls its shieldless Reaver attacking a human Command Center across the map (20, arriving 48) | `scn-ai-spells-r` (99 MB): 1 to 3, 6 to 10, 18 to 24, every 3rd 26 to 44, 45 to 52, 100, 297; matches |
| `ai-script-area` | Run AI Script at Location for a human, the game's only player (no computer): EnBk sends two Marines into the nearer of two Bunkers (3), ExTr has a Dropship carrying two Firebats Move Unload at itself and put them out | `scn-ai-script-area` (139 MB): 2 to 6, every 4th 8 to 40, every 2nd 56 to 118; matches |
| `ai-detection` | A cloaked human Ghost shoots a Use Map Settings computer's guard Marine (14): flag 0x100, and the computer's free Science Vessel sent to the Marine by Computer Return | `scn-ai-detection` (111 MB): 12 to 36, every 25th 40 to 290; matches |
| `ai-trigger-guard` | The Order trigger on a Use Map Settings computer's guards (64): a Marine moved and a burrowed Zergling attack-moved (unburrowing first) take the destination as home and guard there | `scn-ai-trigger-guard` (136 MB): 1 to 3, 60 to 76, every 6th 80 to 200, 250 to 398; matches |
| `ai-detection-scan` | A cloaked Ghost shoots a Terran computer's guard Marine: its Comsat scans the Ghost (29); another shoots a Zerg computer's Zergling, whose Queen with Ensnare is passed over (the Marine and Zergling flee) | `scn-ai-detection-scan` (125 MB): 1 to 3, 24 to 40, every 12th 48 to 288; matches |
| `ai-terran-town` | A Use Map Settings Terran town (Te5H): its Nuclear Silo queues a free missile and takes Nuke Train (63), Computer AI again when it is done (165); EnTr sends two SCVs with worker AI into the Dropship (128, 146) | `scn-ai-terran-town` (119 MB): 1 to 3, 60 to 66, every 2nd 126 to 150, 162 to 168, every 25th 175 to 375; matches |
| `ai-bunker-campaign` | A Use Map Settings Terran computer (Zer1): EnBk puts a guard Marine in its Bunker, and the town's upkeep, at a campaign AI's 0x14 (123), takes another guard into the Bunker's region | `scn-ai-bunker-campaign` (111 MB): 1 to 3, every 6th 42 to 114, 120 to 126, every 6th 130 to 190, 250, 298; matches |
| `ai-attack-campaign` | A Use Map Settings Zerg computer (Ter3) prepares an attack (758) on two targets: one staged by the largest-region fallback, then the campaign draw between them; state 8 and its training | `scn-ai-attack-campaign` (88 MB): 1 to 3, 754 to 766, every 30th 780 to 1080, 1098; matches |
| `ai-observer` | A Use Map Settings Protoss town (PARE): the spending turn asks for two Observers, the Robotics Facility starts each (208, 253) | `scn-ai-observer` (147 MB): 1 to 3, 140, 180, 200 to 212, 248 to 258, 264 to 272, 310 to 318, 350, 398; matches |
| `ai-neutral-pickup` | A computer Reaver ordered far by a trigger waits in Pick Up (0x60) for its Shuttle and boards (138); the Shuttle is given to player 12 and the neutral passenger's Pick Up gives it Nothing | `scn-ai-neutral-pickup` (142 MB): 1 to 3, 60 to 68, every 8th 72 to 128, 132 to 141, 158 to 168, every 40th 200 to 360, 398; matches |
| `ai-nuke` | The `ai-terran-town` town (Te5H) with a guard Ghost: once the silo's free missile is done, an AI Guard turn chooses Nuclear Strike at a human Missile Turret out of the Ghost's sight, the map's nearest enemy scoring 800 (171: Nuke Paint, the turret marked, the missile related to the Ghost, the launch time set); the Ghost walks into range and launches (227), tracks the missile and, when it falls, retreats to its town (534); the missile detonates (586) and the turret dies (591) | `scn-ai-nuke` (149 MB): 1 to 3, 160 to 172, 224 to 234, 280, 400, every 2nd 528 to 536, 548, 564, 580, 586 to 598, 640, 757; matches, once the cast and Nuke Track's retreat were built |
| `ai-tank-siege` | Reduced from round 3's seed 1211: a Use Map Settings Terran computer with no script, its map tank a guard with Tank Siege Mode; once player 0's walking Drone is in the sieged turret's range but not its own, Turret Attack's siege decision gives the tank Siege Mode with Watch Target queued on it (65), the tank sieges (76), watches the Drone (140) and kills it | `scn-ai-tank-siege` (118 MB, Proving Grounds 128 by 128): 1 to 3, 62 to 70, 74 to 80, 100, 136 to 152; matches, once built |
| `ai-tank-unsiege` | A Use Map Settings computer's map tank placed sieged acquires player 0's Zergling inside its minimum range with no other enemy in range: `attack_unit`'s tail gives it Tank Mode with Stay In Range queued on the Zergling (8); it unsieges (116), kills the Zergling and its guard siege sieges it again (205) | `scn-ai-tank-unsiege` (155 MB): 1 to 12, 14 to 18, 50 to 55, 112 to 122, 190 to 197, 201 to 212; matches, once built |
| `ai-tank-retarget` | As `ai-tank-unsiege` with a Drone in range: the tail's mode-1 `ai_update_attack_target` keeps the Zergling, so the tank holds its Watch Target and stays sieged (8), back to Computer AI (10) and so on while the Zergling bites | `scn-ai-tank-retarget` (108 MB): 1 to 12, 16 to 30, 43 to 48, 99 to 102; matches, once built |
| `ai-tank-military` | A melee Terran computer (TMCx, its town built) whose 24 map tanks, guards, siege at home; at 360 seconds the strength update dispatches them: each sieged tank's military order gives Tank Mode with AI Attack Move queued (5763); at the staging region the tanks stand in Computer AI and the race tail sieges them (5917) | `scn-ai-tank-military` (97 MB): 1 to 3, 3000, 5000, 5760 to 5768, every 40th 5800 to 5880, 5900 to 5928 in steps, 5944 to 5947; matches, once built |
| `ai-state9` | The `ai-attack-campaign` computer (Ter3) with its only target, a Supply Depot, on the Space Madness bottom platform, a ground group of its own: the staging region is there too (758); two guard Zerglings join it under AI Harass Move behind the region's slowest unit (763) and, unable to walk there, retarget (787) to a human Medic on their platform, whose region goes to state 9; it ends with the force complete and no target region (907) | `scn-ai-state9` (153 MB): 1 to 3, 757 to 766, every 4th 770 to 782, 784 to 792, every 25th 800 to 1075, 901 to 912, 1098; matches, once the harass move's slowest-unit helpers were built |
| `ai-cloak` | Two Use Map Settings computer Ghosts placed cloaked: the one alone decloaks on its first Computer AI turn (27); the other, beside a human Marine, stays cloaked while it shoots it and decloaks once it is dead (100). Reduced from generated seeds 1202 and 1223 | `scn-ai-cloak` (88 MB): 1 to 3, 22 to 32, 95 to 106, 150, 297; matches, once the decloak was built |
| `ai-wraith-detector` | A Use Map Settings computer's guard Wraith picks a human Science Vessel with no energy (score 2, and 1000 for an active mobile detector) over a Dropship at 10% (score 8) and attacks it (17). Reduced from generated seed 1242 | `scn-ai-wraith-detector` (108 MB): 1 to 3, 14 to 32, 58 to 68, 150, 297; matches, once the bonus was built |
| `ai-util-alliance` | Ally then Enmy for a Use Map Settings computer: allied (2) to player 0, one way, by the Marine in the area (3); enemy (0) to player 0 and to player 11, by an SCV and a mineral field (65) | `scn-ai-util-alliance` (60 MB): 1 to 6, 30, 60 to 70, 100, 118; matches, once built |
| `ai-util-rescue` | Rscu: the computer becomes rescuable (type 3), allied both ways with every player, and its guard Marine, SCV and Supply Depot lose their AI and take Rescuable Idle (34) | `scn-ai-util-rescue` (52 MB): 1 to 3, 30 to 40, 60, 90, 118; matches, once built and the dump reader kept the AI state |
| `ai-util-movedt` | MvTe: the computer's Dark Templar (a guard) and Zeratul leave their AI and join the military of the region at the area's center (3), and walk there (134, 155); its Zealot stays | `scn-ai-util-movedt` (99 MB): 1 to 6, 30, 60, every 10th 70 to 130, 131 to 137, 150 to 158, 200, 300, 398; matches, once built |
| `ai-util-value` | VluA: the computer's region at the area's center to state 5, needing 200 ground and air strength (3), which then decays | `scn-ai-util-value` (55 MB): 1 to 6, 64 to 68, 124 to 128, 200, 398; matches, once built |
| `ai-util-patrol` | StTg stores the patrol area (3); StPt, after its wait, sends the computer's two guard Marines in its area on Patrol to that area's center (67), not its Supply Depot | `scn-ai-util-patrol` (60 MB): 1 to 5, 62 to 72, 100, 150, 200, 298; matches, once built |
| `ai-util-nuke` | The `ai-nuke` town (Te5H) with no target its Ghost would choose: NuHe (219) gives the Ghost Nuke Paint on the farther of two human Marines, the last in-area enemy the search tested (220); launch (293), detonation (663), both Marines dead (668) | `scn-ai-util-nuke` (116 MB): 1 to 3, 162 to 167, 218 to 222, 291 to 295, 400, 594 to 597, 661 to 670, 758 to 762, 778; matches, once built |
| `ai-util-recall` | ReHe: the computer's guard Arbiter casts Recall at the area's center (34) and its two Zealots there are taken to it (61), then go home by Computer Return | `scn-ai-util-recall` (94 MB): 1 to 3, 30 to 40, 56 to 66, 70 to 74, 150, 298; matches, once built |
| `ai-util-web` | DWHe for a human in a game with no computer: a Corsair made by the same trigger run, still in Guard, casts Disruption Web at the area's center (34, web 58); the map's Corsair, in Player Guard, is passed over | `scn-ai-util-web` (77 MB): 1 to 3, 30 to 40, 55 to 64, 100, 198; matches, once built |
| `ai-camp-nuke` | TB2A for a Use Map Settings Terran computer: `set_randomseed` (the game's seed word to 123456789), `nuke_rate` 8, `fake_nuke` and three `create_nuke`, filling both silos (3); its first multirun's `create_unit` makes a Ghost, cloaked at once, and `nuke_pos` gives it Nuke Paint with the second silo's missile (1493), then a second Ghost the first silo's (1533) | `scn-ai-camp-nuke` (56 MB, Proving Grounds 128 by 128 for TB2A's points): 1 to 4, 1491 to 1496, 1531 to 1536, 1543; matches, once built |
| `ai-camp-money` | TSUP's `give_money`: 100 minerals become 2100, 600 gas stays (8) | `scn-ai-camp-money` (40 MB): 1 to 3, 6 to 12, 40, 80, 118; matches, once built |
| `ai-camp-help` | ZB1F's `help_iftrouble` after VluA: the region in state 5 for the computer goes to state 4 for player 0, allied both ways (34), and stays 0 for player 2, allied one way | `scn-ai-camp-help` (46 MB): 1 to 4, 30 to 38, 60, 118; matches, once built |
| `ai-camp-enemyres` | ZB3A's `enemyresources_jump 2000 0` on player 0, the first active enemy unit's owner: not taken (7, 58), then taken once player 0 has 2000 minerals: the attack force and its preparation (109) | `scn-ai-camp-enemyres` (63 MB): 1 to 3, 5 to 9, 56 to 59, 106 to 112, 200, 298; matches, once built |
| `ai-camp-watch` | ZB6A's `allies_watch 6`: the free area of slot 5's start location reserved and a script for it started (8), which starts a town there (9) | `scn-ai-camp-watch` (43 MB): 1 to 3, 5 to 12, 40, 100, 198; matches, once built |
| `ai-human-vision` | +Vi1 and -Vi1 run by player 0, a human, in a game of three humans: player 1's vision word 0x2 to 0x3 (3) and back (158); player 2's Observer beside player 1's Science Vessel detected by 0x7 at its recompute (29), 0x6 at the first after (by 180); player 1's Observer, by no detector, 0x3 (29) and 0x2 (by 182); the sprites take player 0's bit on the refresh frame (99) and lose it on the next (199) | `scn-ai-human-vision` (114 MB): 1 to 4, 27 to 34, 97 to 101, 152 to 160, every 2nd 178 to 190, 197 to 202; matches |
| `ai-human-entr` | EnTr run by a human, no computer: the four units in the area take Enter Transport (3), each into the nearer of its player's Dropship and Shuttle (Marines into the one, a Firebat and a Zealot into the other, boarded 25 to 33); the other human's nearer Dropship and a Marine outside the area are passed over | `scn-ai-human-entr` (99 MB): 1 to 9, every 3rd 12 to 75, 100, 150, 198; matches |
| `ai-human-pb3f` | PB3F (`bwscript.bin`) for a human, no computer, staged as `ai-util-web`: the Corsair the same trigger run made casts Disruption Web (34, web 58) | `scn-ai-human-pb3f` (77 MB): 1 to 3, 30 to 40, 55 to 64, 100, 198; matches |
| `ai-offmap` | A trigger's point off the map, (3000, 500) on a 64 by 64 map, which is in region 0, for a Use Map Settings Terran computer with a town (Te5H): VluA gives region 0 needs of 200 and no state (2); the Order trigger's Move there for two guards is not refused for a transport, its target clamped, and the point becomes their home (33); the Marine killed (126), its record asks for a Marine, its prerequisites in region 0 (187) | `scn-ai-offmap` (145 MB): 1 to 4, 28 to 40, 60, 92 to 104, every 8th 108 to 196, 250, 300, 398; matches, once the AI's region lookup took any point |
| `order-nothing` | Order Nothing (command 0x1D) to a moving Marine: order 0x17 at once (17), the Marine coasting on | `scn-order-nothing` (73 MB): 8 to 30; matches, once built |
| `creep-stop` | Order 0x67 as a targeted order to a Sunken Colony on its Hatchery's creep: its idle order again, the secondary order left 0x17 | `scn-creep-stop` (57 MB): 8 to 24; matches, once built |
| `nuke-nonsilo` | Train a Nuclear Missile from a Command Center: refused by the Silo's pending mismatch whatever op 0xFF10 reads, nothing spent | `scn-nuke-nonsilo` (34 MB): 8 to 16; matches, once built |
| `powerup-own` | Powerup (0x61) as a targeted order to a Marine of one's own: refused by op 0xFF19 | `scn-powerup-own` (34 MB): 8 to 16; matches, once built |
| `build-0x20` | Build with order 0x20 from a Probe: 0x1F at state 2, the walk, and the Pylon placed (56) | `scn-build-0x20` (121 MB): 8 to 30, 40 to 56; matches, once built |
| `build-0x24` | Build with order 0x24 and a type that is no add-on, two stations: an SCV with a Supply Depot, a Command Center with an SCV (paid for); each held in 0x24 state 0 | `scn-build-0x24` (74 MB): 8 to 30; matches, once built |
| `hotkey-full-last` | Hotkey add to player 7's full group 17: the groups unchanged, as the game leaves them | `scn-hotkey-full-last` (29 MB): 8 to 14; matches, once built |
| `cloak-targeted` | Cloak (0x6D) as a targeted order to a moving Wraith with Cloaking Field: the Move put back behind Cloak and taken again at once, no cloak, no energy spent | `scn-cloak-targeted` (73 MB): 8 to 30; matches, once built |
| `stale-target-addon` | A Command Center lifts off (its Comsat Station to player 11), a Marine attacks the Comsat, the center lands back (116) and takes it again: the Marine's target cleared, the Marine idle | `scn-stale-target-addon` (113 MB): 8 to 12, 40 to 44, 60 to 64, 100 to 121; matches, once built |
| `sap-first-run` | An Infested Terran on Guard chases a hallucinated SCV that attacked it and acquires it with Sap Unit (141): the order's state 0 falls through into state 1 in the same run. Found by a generated scenario (seed 117), reduced | `scn-sap-first-run` (152 MB): 1 to 10, 50, 100, 130 to 168; matches, once the fall-through was built |
| `query-third-search` | A map's Carrier with Interceptors, beside an Observer and a Dark Templar of its own and a Devourer of the enemy's: the two cloaked placements make the process's first two border queries and an area query leaves the Devourer marked 3, so the Carrier's fallback target search at the first early step, the third, misses it and it does not launch at frame 0 (unit-finder.md 4.6). Found by a generated scenario (seed 19), reduced | `scn-query-third-search` (99 MB): 1 to 30, 40, 48; matches whole, once the generation was built; the early step's pair imports without the marks and is a known difference |
| `query-generation` | The same layout with the Carrier made by a trigger: its search at frame 3 is the simulation's third, yet the game launches, as the frame loop's own searches have counted the generation past it (unit-finder.md 4.6) | `scn-query-generation` (99 MB): 1 to 30, 40, 48; matches |
| `hallucinated-hangar` | Map units placed hallucinated with a hangar count: a Carrier's Interceptors are killed at init (the hangar cleared), a Reaver's Scarabs are made hallucinations and hit for nothing; both die of the timer (about 1350). Found by generated scenarios (seeds 22, 41), reduced | `scn-hallucinated-hangar` (141 MB): init, 1 to 6, 8 to 40, 1346 to 1353; matches, once built |
| `robotic-target` | Spawn Broodlings as a human's targeted order, three stations: at a Probe (10) and a Reaver (12), units.dat robotic (0x4000), refused by weapon target flag 0x20 with no energy spent; at a Vulture, cast (15), the Vulture killed and two Broodlings made (25) | `scn-robotic-target` (105 MB): init, 8 to 40, 60; matches, once the flag test read 0x4000 rather than 0x20000 (requires creep) |
| `cloaked-scourge-death` | Scourge cloaked by their own Arbiters die: the Death overlay's next image reads the ended main image (sprites.md 3.4). sc1's record is taken by that image (21); sc2 and sc3, killed together (36), read their free records and copy the decloak draw function. Found by generated scenarios (seeds 243, 400), reduced. The Arbiter's first scan is the third border query and misses sc1 (unit-finder.md 4.6), so the frame-0 pair is an import limit | `scn-cloaked-scourge-death` (91 MB): init, 18 to 24, 34 to 55; matches, once the record was followed |
| `replay-viewer-start` | The replay viewer's mask through the start (`sprites.md` 8.3): map placement draws player 0's placed Dark Templar as detected and player 1's as undetected (the local player's bit alone); a Ghost made cloaked by Create Unit with Properties at the first trigger run and a Zealot an Arbiter cloaks at the first early step are drawn by 0xff, which the replay UI sets before the first step. Found by the exact draw-function comparison (7 kept captures, seeds 16, 19, 20, 91 among them) | `scn-replay-viewer-start`: init, 1 to 10, 20, 28; matches, once placement drew by the local player's bit |
| `replay-local-player` | Slot 0 a computer and the human in slot 1: the replay's local player is the first open slot of the lobby the playing client joins, so 1, and placement draws player 1's Dark Templar as detected and the computer's as undetected | `scn-replay-local-player`: init, 1 to 10, 20, 28; matches |
| `defeat-vision` | A Defeat for All Players after 30 game seconds, with player 1's burrowed Lurker (made by Create Unit with Properties) beside its Arbiter: in the replay each defeat takes the player's bit out of the viewer's `local_visions` (0xff to 0xfc), and the Lurker's draw function follows the smaller mask at 511. Found by generated scenarios (seeds 1756, 1513), reduced | `scn-defeat-vision` (115 MB): init, 1 to 10, then to 558 with 505 to 516 dense; matches, once the defeat cleared the viewer's bit |
| `shared-control` | Shared control under ShieldBattery playback (`shieldbattery`, Team Melee): team 1's two humans command its one base's SCVs, Probes and Command Center under their own storm ids, on the same frame and on alternate frames, through Select Add and Remove, a hotkey group one assigns and both recall, and both training from the Command Center; team 2 works alone. Captured with `-SbPlayback` | `scn-shared-control` (108 MB): init, 1 to 10, then 22 more to 300; matches, and the live driver's hashes equal the game's at every dump |
| `neutral-idle` | Neutral (0xA2) on neutral (type 7) slots, each made enemy of player 0 by its own trigger, three stations: a neutral Marine attacked turns its player computer (35): it attacks back, the Siege Tank's turret, sent at a previous attacker already forgotten, falls back to Turret Guard, every unit takes its return-to-idle order and guard AI; a Pylon hit by a Dark Templar forgets the unseen attacker and its player stays neutral; a Goliath given to a neutral player by trigger takes Neutral (64) and, attacked, turns that player computer (137) | `scn-neutral-idle` (156 MB): init, 1 to 3, 10 to 16, 26 to 40, 62 to 66, 78 to 80, 90 to 92, 130 to 140, 145 to 147, 200, 296; matches, once 0xA2 was built and a game with a neutral slot kept the AI state |
| `rescue` | Rescue Passive (0xA1), three stations: a human SCV beside a rescuable Command Center rescues every unit of its player at the first early step, the far Supply Depot and Siege Tank included; a Marine walks up to a rescuable Firebat (49); two allied humans' Marines beside one Medic, the first of the border query (player 1's) takes it. Each keeps its sprite's player | `scn-rescue` (80 MB): init, 1 to 3, 8 to 12, 44 to 58, 80, 118; matches, once the rescue was built |
| `unstarted-morph` | ShieldBattery's `UnstartedMorphRefusesOrders` (`shieldbattery logic=8`), three stations: a larva given Unit Morph and Stop in one turn refuses the Stop and is an egg (11); a Hydralisk in its attack animation given Unit Morph twice queues the order and is charged once, the second command refused by the tech use check (14, 15); another given Unit Morph (17) then Move (18) refuses the Move and is an egg when the animation ends (22). Captured with `-SbPlayback` | `scn-unstarted-morph` (88 MB): init, 1 to 3, 8 to 30, 40, 55; matches |
| `owned-units` | ShieldBattery's `CommandsReachOnlyOwnedUnits` (`shieldbattery logic=9`), player 0 commanding with player 1's unit in its selection's first slot, six stations: a right click with player 1's Command Center alone leaves its rally point (10); with player 0's own sets it (14); with player 1's and an SCV leaves the rally point and moves the SCV to the point, as a selection of one (18); Build with player 1's Command Center and an SCV is single, and the SCV starts a Supply Depot (24, placed 53); a right click on a Supply Depot with player 1's Siege Tank leaves its turret on the depot it was shooting (42); Cancel Nuke with player 1's Ghost leaves its strike (80). Captured with `-SbPlayback` | `scn-owned-units` (132 MB): init, 1 to 3, 8 to 26, 40 to 46, 60, 78 to 90, 96; matches |
| `owned-units-control` | The same game at logic version 8, the game's own rule: the rally point of player 1's Command Center is the point (10) and then the next (18), where the SCV moves by the offset of a group of two; Build is refused, the selection not single (24); the tank's turret takes its attack order on the other depot and shoots it, the tank itself refused (42); the Ghost's strike is canceled and the missile kills itself (80). Captured with `-SbPlayback` | `scn-owned-units-control` (132 MB): init, 1 to 3, 8 to 26, 40 to 46, 60, 78 to 90, 96; matches |
| `owned-units-shared` | The same fix under shared control (Team Melee, `shieldbattery logic=9`), the commands sent by team 1's second player: a right click with team 2's Hatchery leaves its rally point (10), with the team's Command Center sets it (14), with the Hatchery and one of the team's SCVs moves the SCV (18): the owner is tested against the team's main player, not the sender's slot. Captured with `-SbPlayback` | `scn-owned-units-shared` (78 MB): init, 1 to 3, 8 to 24, 40, 56; matches |
| `unstarted-morph-control` | The same game at logic version 7, the game's own rule: the Stop replaces the larva's Unit Morph, its cost gone and the Drone left in its build queue (11); the Hydralisk is charged for both commands, two Lurkers in its build queue and one egg (15); the other's Move clears the queued Unit Morph and it walks off, the cost gone (18). Captured with `-SbPlayback` | `scn-unstarted-morph-control` (88 MB): init, 1 to 3, 8 to 30, 40, 55; matches |

## 4. Generated scenarios

The named scenarios above each stage what someone thought to stage. Generated ones stage what
nobody thought of: `scenario-gen <first seed> <count> <out folder>` writes, from each seed, a
scenario of three stations 400 pixels apart on (2)Space Madness. Each station is a random draw of
two to five units a side (every race, spellcasters with energy, burrowed, cloaked and hallucinated
units, Carriers and Reavers with a hangar, damaged units and shields), half the time with a
building, a Command Center or Factory with its add-on among them. A quarter of the stations are
made by Create Unit with Properties at the first trigger run (`props` records, the same property
words), so that `apply_unit_properties` also runs after the frame loop has started; their units are
left to themselves. The others open with loads into transports, morphs (Lurker, Guardian,
Devourer), a worker's build and a building's training, then take six to fourteen commands a client
could send, mostly onto the other player's units and often queued: right clicks, targeted orders
(the common ones, every spell, and now and then any order id), the one-byte commands, Train, Unit
and Building Morph, Research, Upgrade, Cancel Train, Lift Off and hotkeys, including what the
interface would not offer for that unit (`crates/broodling-scenario/src/generate.rs`, whose command
lists the `play_orders` fuzz target can share). Every player has every tech and 2000 of each
resource. Seeds 1 to 200 were drawn by the first, sparser version.

`tools\scenario-pilot.ps1 -First 1 -Count 200` builds each seed's replay, captures it with a dump
every 50 frames to frame 400, and compares it whole with the oracle's `audit`. A match and a
run the engine marks inexact first (`unbuilt`) are recorded and their captures deleted; a
divergence keeps its capture in `assets\scenarios\gen\c<seed>`. Results are one line a seed in
`assets\scenarios\gen\results.tsv`. A divergence is narrowed to its station and first frame and
reduced to the smallest scenario that still shows it; that reduced scenario, once it leads to a
fix, joins the named ones above.

The eight dumps are spread evenly to the scenario's `end` (every 50 frames to 400, every 87 to 696
for a 700-frame seed), and each results line ends with the seed's kind: its `# Kind:` line, or
`v2` for seeds 1 to 600. Those seeds' results are recorded, so their text is pinned by a test
(a hash over all 600) and never changes.

### 4.1 Round 3

Seeds from 601 (`generate/round3.rs`) move to Blizzard melee maps with terrain: Lost Temple and
Proving Grounds (`ladder/`) and River Crossing. Their stations sit at sites picked offline from
each map's terrain, committed as coordinates only (`generate/sites.rs`, which says how): ramps
48 to 64 px wide with a point at the top and the bottom, cliffs with a high and a low point 96 to
160 px apart and a long walk between, chokes 32 to 64 px wide with a point on each side, and a
4 by 3 tile building spot by each point. A single Zergling and Dragoon crossed every ramp and
choke both ways in the engine before they were kept. Each scenario's stations are 704 px apart.
Every kind keeps the per-station script above, with at least a third of each station's commands
after frame 150 and all by `end - 20`.

| Seeds | Kind | Stations |
|---|---|---|
| 601 to 1000 | `terrain` | A cliff (one player high, one low, mostly ranged units), a ramp's two sides, a choke's two sides, or a group move: 6 to 12 of one player's ground units sent across a ramp or choke in one to three groups by right click, Move or Attack Move, past an enemy holding the middle or a building narrowing it now and then, and back after frame 150. A Zerg side often has a Hatchery, Creep Colony or Sunken Colony on its spot, with Drones ordered to build beside it on the creep; other races now and then a Barracks, Bunker, Missile Turret, Nexus, or a Pylon and Photon Cannon. Both players have random weapon, armor and shield levels (0 to 3) and speed and range upgrades, and every tech. Ends at 400 |
| 1001 to 1200 | `workers` | Bases at open areas of the same maps: a main building (Hatchery, Command Center, Nexus), two to four mineral fields of player 11 (some with a few trips' worth), the gas building placed alone where its geyser would be with the geyser's resources (it is created complete and becomes a Vespene Geyser when it dies), four to eight workers sent onto minerals and gas, a transport half the time, and the other player's units below. Then Return Cargo, Stop, Hold, re-gathering, workers attacked or loaded into the transport, and the gas or main building, placed damaged, killed mid-harvest. Ends at 700 |
| 1201 to 1400 | `computer` | The terrain stations with player 1 a computer slot, whose units take their guard AI; only player 0's commands are written, as a computer's slot has no storm id |

### 4.2 Round 4

Seeds from 1401 (`generate/round4.rs`) bring triggers, the other game types and shared control;
seeds 1 to 1400 keep their text (a test pins all of them by hash).

From 2201 each 800 seeds mix every kind of rounds 3 and 4, weighted toward triggers and computer
owners: 440 `triggers`, 120 `computer`, 40 `terrain`, 20 `workers`, 20 of each game type and 100
`shared`. Their trigger seeds add to the table's: player 1 is a computer one seed in two; any
trigger may run Run AI Script or Run AI Script at Location, a computer's own any stock script (at a
location seven times in ten), any other owner's one of the 21 scripts the game runs for a player of
any type (`UNGATED`) or, one time in eight, any stock script, which the game runs only for its
computers; forces 1 and 2 take random flags half the time each; and one seed in ten adds a neutral
or rescuable slot in 2 to 7 with 1 to 4 units near a station.

| Seeds | Kind | What |
|---|---|---|
| 1401 to 1880 | `triggers` | Round 3's terrain stations and scripts, ending at 700, under a Use Map Settings trigger set (`generate/trigger_set.rs`): 4 to 8 locations on placed units, over stations and over each other's corners; 4 to 10 triggers of 1 to 3 conditions (Always, Bring, Command, Deaths, Kills, Accumulate, Elapsed Time, Switch, Countdown Timer, Score, Opponents; at least, at most, exactly) and 1 to 5 actions (Create Unit, with Properties too; Kill and Remove Unit, at a location too; Move Unit, Move Location, Give Units, Order; Modify Unit Hit Points, Shields, Energy, Resource Amount, Hanger Count; Set Deaths, Resources, Switch, Countdown Timer, Score, Alliance Status; Set Doodad State, Set Invincibility; Wait, Preserve Trigger). Fields name players 0 and 1, Current Player, All Players and both forces; owners are 0, 1, all, a force, now and then Current Player. Player 1 is in force 2 half the time. One seed in six makes player 1 a computer, and only those run AI scripts (player 1's first trigger does). Victory, Defeat and Draw end only triggers that also test Elapsed Time for 23 game seconds or more: a game second is 16 frames, so none fires before frame 368. A test holds every field to the trigger tables' ranges |
| 1881 to 2040 | `greed`, `slaughter`, `suddendeath`, `ctf` | 40 seeds each (`generate/games.rs`): the game type's template (Greed's target 2500 to 10000, Slaughter's 15 to 60 minutes, so each loads a baked trigger file), 2 to 4 players at a round 3 map's start locations (`generate/starts.rs`, with each base's minerals and geyser as the map places them), starting minerals 50 to 3000, and each start's units named where the start puts them. Workers mine, a worker is trained or a larva morphed, a building is started, a few stops, holds and right clicks, attacks across after frame 150, and one seed in four a player other than 0 leaves. Ends at 700 |
| 2041 to 2200 | `shared` | Team Melee (`template 11 subtype=1 value=2 victory=1 resources=1 units=2 teams=2`, as a real one's header holds), Team Free For All (12) one seed in four, on Lost Temple or Proving Grounds, with `shieldbattery`: team 1 players 0 and 1, team 2 player 2 or players 2 and 3 (`force=2`). Each team has one base, its main player's: the main building of its first lobby slot's race and four workers over its slots' races, named as the main player's. Both humans of a team command those units under their own storm ids: on the same frame, on alternate frames, through Select Add and Remove, a hotkey group one assigns and both recall, both training from the same building, and each its own orders and an attack across. Half the teams ally first. Ends at 400 |

**Playback mode.** Every generated kind but `shared` (`v2`, `terrain`, `workers`,
`computer`, `triggers` and the four game types) is captured by stock playback. Shared control
exists only under ShieldBattery playback (`game-start.md` 3.1 step 5): under stock playback every
human slot gets its own base and its commands act as its own player, so a stock capture of a team
template tests the wrong thing. The `shared` seeds carry `shieldbattery`, and the pilot captures
a seed with that line by ShieldBattery playback and records `sb` against it (`stock`
otherwise). A ShieldBattery scenario's frame holds its commands by storm id descending, as a live
game runs and records its turns: the replay path follows the file's order, so another order
would be one no live game produces (the live driver's hashes differed from the game's on
`scn-shared-control` until it was so).

A dump on these maps (128 by 128 tiles, River Crossing 96 by 256) is about 4.3 MB: eight dumps,
as the pilot spreads them over a 700-frame seed, cost 34 to 36 MB and 15 to 40 seconds a seed, as
round 3's `workers` seeds did.

### 4.3 Round 5

Seeds 3001 to 3920 (`generate/round5/`) are the computer side, which rounds 3 and 4 reach only in
short games with one computer. Each scenario's `# Frames:` line gives the frames the pilot dumps
in place of its eight even ones, and the pilot marks a seed with a computer `cpu` in its results.

| Seeds | Kind | What |
|---|---|---|
| 3001 to 3240 | `melee` | A melee template on one of 24 bundled melee maps (classic, ladder and Brood War, islands among them) with the map's own units (`mapunits`): 2 to 4 players of random races, at least one computer and one human, the humans giving no commands. Ends at 6000 to 20000, dumped every 500 frames and at the last |
| 3241 to 3400 | `relations` | Two to four computers with towns at a round 3 map's starts, each starting its race's Expansion Custom Level script and setting its alliance status toward each other half the time (enemy, allied, allied victory), so a pair can be one-way; a third of the seeds change a pair mid-game by a timed trigger or by the Enmy and Ally scripts at the other's town. The human slot holds an Overlord. Ends at 3000 |
| 3401 to 3560 | `towns` | A campaign town script (one of the scripts listed before the melee ones, the Brood War campaign's included) run at a location on a start by a computer of its race, with that race's town there half the time and its resources set; both sides' units 120 to 300 px out, the human's ordered about. Ends at 3000 |
| 3561 to 3680 | `give` | Round 3's stations with player 1 a computer, then Give Units over seven stations in ten at 6 to 30 game seconds, the human's to the computer three times in four and else the other way; half the computers run their melee script. Ends at 1500 |
| 3681 to 3880 | `pressure` | Round 3's computer stations, each with two of the computer's units of each other race and a spellcaster of each race for the human, who casts the generator's spells at them after frame 150. Ends at 1000 |
| 3881 to 3920 | `passive` | Round 3's stations with a neutral or rescuable slot's units at each middle and a squad of the human's sent to them and ordered to attack them; half the neutral players make player 0 their enemy at the start. Ends at 1500 |

The Use Map Settings kinds are dumped every 10 frames to 100, then every 250 (`relations`,
`towns`) or 100.

**Sampled.** A pilot of the first 10 seeds of each kind: the five Use Map Settings kinds matched
50 of 50, and are not run further while Use Map Settings is low priority. Of the melee 10, 7
matched; 3002 and 3007, on Gladiator 1.1, differed at frame 0 until the tool wrote a map's tiles
whole (that map's last `MTXM` is short); and 3001 diverged at frame 11731 on a computer's Probe
just unloaded with a build order.

**Melee, in full.** All 240 seeds ran: 227 matched to their last dump, at about 35 seconds and 90
MB a capture, and 13 diverged, all on the computer's side. In 11 of the 13, 3001 among them, a
computer's worker (a Probe, SCV or Drone) went to order state 1 in the engine while the game kept
it at 0: the engine advanced an order after a refused move, which the game leaves in state 0
(`unwitnessed.md`, A computer's refused move). All 11 are on Island Hop, Archipelago or
Triumvirate. The other two are a Zerg computer's own state (3052 on Boxer, 3124 on Lost
Civilization); 3052's was a Lurker request budgeted at its full supply. With both fixed, all 13
match to their last dump, and `scn-r5-probe-unload`, `scn-r5-gather-refused` and
`scn-r5-lurker-supply` are enrolled as witnesses.

## 5. Digests without the captures

The captures stay on the machine that made them, so the oracle tests are built only with the
`captures` feature, and fail without the captures. The scenarios stand in for them elsewhere:
`scenarios/digests.tsv` holds the engine's state digest (`Game::digest`) of each scenario every 25
frames and at its last frame, and `crates/broodling-cli/tests/scenario_digests.rs` builds each
scenario's replay in memory from its text and the base map, plays it and compares. It needs only
the repository and the maps a StarCraft: Remastered install bundles (`BROODLING_MAPS`, by default a
standard install's `Maps`); without them it prints a notice and passes, and with
`BROODLING_REQUIRE_MAPS=1` it fails instead. A difference is reported by scenario, from the last
equal entry's frame to the first differing one's. The test takes about 15 seconds in a debug build
on many cores and under two minutes on one; `broodling scenario-digests` writes the file in a few
seconds in release.

A line is evidence where the scenario's capture is enrolled and matches the real game at every
dump (its `FRONTIERS` row in `tests/common/frontiers.rs`, which is that capture's last dump): an
engine that reaches the same digests reaches the states the capture verified. The digests between
and after the capture's dumps are pinned, not verified. Lines marked `unverified` are regression
pins only (`UNVERIFIED` in `crates/broodling-cli/src/scenario_digests.rs`):

- `destination-256`: its capture is kept in staging, not enrolled; the engine leaves the exact
  contract at the action, and the line records that.
- `trigsplit-halves`, `trigsplit-odd`: the real game loads no game from either, so there is no
  capture; the tool refuses them too, and the line records `refused:build`.

A scenario is marked `verified` unless it is on that list, and the oracle's
`the_scenario_digests_mark_verified_the_scenarios_with_a_frontier` (`tests/scenario_frontiers.rs`)
holds the marks to `FRONTIERS` in a plain `cargo test`, with no capture or map needed: it fails
when a `verified` scenario's capture has no frontier, when an `unverified` one's has, and when a
scenario with a frontier has no line. So a new scenario goes on the list until its capture is
enrolled. Its `SCENARIO_CAPTURES` names the captures not called `scn-<scenario>`.

**When a digest changes.** A changed line means the engine reaches another state in that
scenario. Before the file is regenerated, the change is verified against the real game: the
oracle tests (`replay_run`, `step_conformance`) pass over that scenario's capture. Regenerating
without that would make the file record whatever the engine does, and defeat it. The digest
hashes the exported state's field names as well as its values, so a change that only renames or
reorders exported state changes every line; it is verified and regenerated the same way.

The generated scenarios (4) are not listed. Their captures were deleted once they matched, so no
enrolled capture holds today's engine to them, and a seed that found something was reduced to a
named scenario, which is listed. A seed whose text is kept in `scenarios/` is listed like any
other.
