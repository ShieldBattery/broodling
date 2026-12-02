# Use Map Settings

What a game that uses the map's settings does differently at start: which map sections it
reads, how they change the per-player tables and the rules fields, which units it creates, and
how the map's triggers reach the players. `map-init.md` gives the melee path this builds on;
this spec gives only the differences. The trigger engine itself, waits and the actions come
with the stages after this one.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable; the trigger distribution and
the EUD classification are only in the 32-bit build's annotations, so their addresses are
32-bit. **Witnessed** at frame 0 and over the two early steps by seven captures (`ums-*-zero`
and `notemplate-sb-zero`, five stock and two ShieldBattery): forces and the force alliances,
user-select slots, owned map units with their properties (a lifted building among them), `UNIx`,
`PUNI`, `UPGx`, `TECx`, the fog mask, an out-of-range unit id, a powerup's idle order, and the
distribution of the map's triggers to each player. Not exercised: the old sections (`UNIS`,
`UPGS`, `TECS`, `UPGR`, `PTEC`), nydus and add-on pairs from the map, rescuable and neutral
players.

## 1. Contract

Inputs: the replay header's players and game template, and the map's `CHK`. Output: the same
state as `map-init.md`'s, with the map's tables, units and triggers in it.

A game uses map settings when the template's victory condition (header byte 0x89), starting
units (0x8D) and tournament mode (0x93) are all 0 (`game_uses_map_settings`).
The game type is never tested: a type 10 game with those bytes set would be a melee game, and
a game whose header template is all zero uses map settings whatever its type. Six
ShieldBattery replays of the corpus have such a template; the capture of one
(`notemplate-sb-zero`) shows the game playing it with map settings: no starting units, no
starting minerals, and the map's triggers in place of melee's. Such a replay does not hold the
game that was played, so the loader refuses it as malformed unless its caller opts in
(`game-start.md` 2.1).

Starting minerals are the template's resource value (u32 at header 0x98) when its resource type
(0x8A) is 1, and 0 otherwise; melee replays give 50 through the same rule.

## 2. The sections

### 2.1 Pass 1

- `SIDE`: race 5 marks a slot whose race the user picks ("user select";
  `init_map_from_path`). The lobby records these slots in the replay header
  (`replay_ums_user_select_slots`, header +0x271, 8 bytes), and a replay uses the header's,
  not its map's: replays whose header has none create no starting units even where `SIDE`
  says 5 (`notemplate-sb-zero`).
- `FORC` (20 bytes): each player's force, four name strings, and four flag bytes at 16: 1
  random start, 2 allied, 4 allied victory, 8 shared vision.
- A replay's players come from its header (`copy_replay_players`); nothing is drawn for them.

### 2.2 Pass 2

The table depends on the map's version (`VER`). Handlers run in table order, each once per
section of its tag, in file order; a required tag that is missing fails the load, and each
handler requires an exact size.

| Version | Table |
|---|---|
| 0x3B, 0x3F | `STR MTXM THG2 MASK UNIS UPGS TECS PUNI UPGR PTEC [UNIx UPGx TECx PUPx PTEx] UNIT UPRP MRGN TRIG` |
| 0x40 | `[STR] [STRx]`, then as 0x3F |
| 0xCD | `STR MTXM THG2 MASK UNIx UPGx TECx PUNI PUPx PTEx UNIT UPRP MRGN TRIG COLR` |
| 0xCE | `[STR] [STRx]`, then as 0xCD |

Brackets mark optional tags. Version 0x3B reads 64 locations, the others 255.

### 2.3 Rules fields

`UNIx` (0x1048 bytes) and `UNIS` (0xFD0): for each unit type in **descending** id order whose
use-default byte is 0, hit points (u32 at 0xE4), shields (u16 at 0x474), armor (u8 at 0x63C), build
time (0x720), minerals (0x8E8) and gas (0xAB0) are overwritten. Its weapons are those of its first
subunit, or its own when it has none (0xE4): ground and air, skipping 0x82. Each takes damage (u16
array at 0xE40) and bonus (0xF44 in `UNIx`, 0xF08 in `UNIS`). `UNIS` has 100 weapon entries; a unit
whose weapon is past them has no defined result, so it is refused.

`UPGx` (0x31A) and `UPGS` (0x256): for each upgrade whose use-default byte is 0, six u16
arrays after the flags (at 0x3E and 0x2E, each a column of the upgrade count): mineral base and
factor, gas base and factor, time base and factor.

`TECx` (0x18C) and `TECS` (0xD8): the same with four arrays after the flags: minerals, gas,
time, energy.

The per-game overrides are carried only by a game whose map changes a field from the shipped
tables; every other game reads the shared tables (`RulesOverrides`). The unit strength table is
built before the map sections (`init_game_map` calls it right after `init_units`), so type
strengths use the shipped hit points, shields and damage, never the overrides.

### 2.4 Per-player tables

`PUNI` (0x1644): unit availability per player [12][228], a global column at 0xAB0 and
use-default bytes at 0xB94. `PUPx` (0x90E) and `UPGR` (0x6D4): maximum level, starting level,
global maximum, global start and use-default, at 0, 0x2DC, 0x5B8, 0x5F5, 0x632 (`UPGR`: 0,
0x228, 0x450, 0x47E, 0x4AC). `PTEx` (0x688) and `PTEC` (0x390): available, researched, global
available, global researched and use-default, at 0, 0x210, 0x420, 0x44C, 0x478 (`PTEC`: 0,
0x120, 0x240, 0x258, 0x270).

A player's value is its own when its use-default byte is 0, otherwise the global one. Maximum
levels and availability are written for every upgrade and tech; a starting level past the 46
original upgrades, and research past the 24 original techs, only in a Brood War game.

### 2.5 The rest

- `MASK`: no size check. For each tile, the low u16 of the tile flags becomes `m | m << 8`: the
  map's explored and visible bits. It runs after `THG2` and before `UNIT`, whose visibility
  pass reads it.
- `UPRP` (0x500): 64 property records of 20 bytes, for Create Unit with Properties.
- `MRGN`: 255 (or 64) locations of 20 bytes: left, top, right, bottom, string, flags.
- `TRIG`: a multiple of 2400 bytes; see section 4.
- `COLR` (8 bytes): player colours, presentation only.

## 3. Start

In the order `init_game_map` and its caller run them:

1. **Alliances** (`reset_trigger_alliance_matrix`). Melee's base first. Rescuable
   (3) and neutral (7) players get alliance 1 across their whole row and column. Then, for each
   force, its human players: alliance 0 if the force is not allied, otherwise 1, or 2 with allied
   victory; a player's own entry is skipped when the alliance is 0. Shared vision is set among
   them, or cleared, by flag 8.
2. **Doodads** (`THG2`): units are created for every owner, not only player 11. Doors are
   player 11's either way.
3. **Units** (`UNIT`, `map-init.md` 3.6): the melee filter is skipped. A user-select slot keeps
   only types whose group flags mark them neutral (0x80). Nydus and add-on pairs are linked as
   that section says.
   - A unit id of 228 or more reaches `create_unit`, which draws once and fails when the
     position is off the map (an all-0xFF entry). On the map it is refused as non-stock.
   - A lifted map unit (`map-init.md` 3.8, state 0x4): the shadow's y offset becomes 0x2A when
     the last image draws as a shadow (function 0xA); animation 0x0D is forced; collision
     tracking ends; flags 0x2 clear, 0x10000 set, 0x20000 cleared and set again unless a subunit,
     and movement reset; elevation 12; the air flag set and movement reset again; collision
     tracking begins.
4. **Starting units**: none, except for user-select slots, which get melee's.
5. **Triggers** (`distribute_chk_trigger_to_players`), per record in file
   order, through its 27 player bytes: byte k of 0 to 7 gives player k if active; 17 gives every
   active player; 18 to 21 give the active players of force k − 17. Copies go to each list's
   head and the list runs from its tail, so each list runs in file order. Melee's victory
   triggers are not added. Until the trigger engine is built, a game marks itself inexact the
   first time a map trigger runs.

## 4. Orders only map units reach

- **Powerup** (0x61, `order_powerup`), gated, and run every frame while hidden. A
  hidden powerup is shown. Then `find_unit_in_adjacent_square`: the first unit
  of the border query within ±0x18 of its position that is a completed worker, not burrowed,
  not a hallucination, carrying no powerup, and for a flag (0xD7) not its own player's. With
  one found the worker picks it up; that pickup is not built yet and marks the game inexact.
- **Rescue Passive** (0xA1, `order_rescuable_idle`), gated. While its order timer
  is non-zero, nothing; otherwise the timer becomes 1 and the border query within ±0x40 is
  walked for the first unit a human player owns. That player rescues the unit, or every unit of
  its player for an active town hall. The rescue is not built and marks the game inexact. No
  replay in the corpus has a rescuable player.

## 5. Refusals

A game is refused at start, with its reason, when:

- **An EUD map**: a Deaths condition (0x0F) or Set Deaths action (0x2D) whose player is 12,
  27 or more, or whose unit is 0xE9 or more. Such a trigger reads or writes
  memory outside the death table, so its effect is the game's memory layout, not its rules.
  Lifting it needs a model of the 32-bit layout the EUD emulation in SC:R maps those addresses
  onto, one mapped address at a time.
- **Transmission or Center View under stock playback**: an enabled action 7 or 10. Outside
  multiplayer these wait until the viewer's portrait finishes or the screen arrives, which the
  local interface ends (`live-vs-replay.md` 2.3); a replay has no such interface to model.
  Under ShieldBattery playback, and live, the game is multiplayer and they wait the action's
  own time. Lifting it needs the stock replay viewer's interface timing, captured.
- **A map version with no table**, or a `UNIS` unit whose weapon is past the section's.

A game with a computer player is refused as melee's is, until the computer AI is built.

## 6. Corpus

Of the corpus's 183 Use Map Settings replays, 11 are EUD maps and 30 have a computer slot in the
map; 17 carry ShieldBattery's `Sbat` section and are captured in its mode. With the six zero-
template replays and two of other game types whose template uses map settings, 147 start: 129
under stock playback and 18 under ShieldBattery's. Of the rest, 20 are refused for a computer
player, 23 for Transmission or Center View under stock playback and one for its `UNIS`; every
EUD map is among them. The common pattern is a few triggers over user-select slots with force
flags 1, 14, 15, 15. No replay has a rescuable player; neutral players appear only on two maps
refused for Transmission.

## 7. Open questions

- The wait cadence of a Wait action, and how the forced early runs it triggers line up with the
  frame (the trigger engine's stage).
