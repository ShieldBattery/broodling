# Use Map Settings

What a game that uses the map's settings does differently at start: which map sections it
reads, how they change the per-player tables and the rules fields, which units it creates, and
how the map's triggers reach the players and run. `map-init.md` gives the melee path this
builds on; this spec gives only the differences, and the trigger engine both share.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable; the trigger distribution and
the EUD classification are only in the 32-bit build's annotations. **Witnessed** at frame 0 and over
the two early steps by seven captures (`ums-*-zero` and `notemplate-sb-zero`, five stock and two
ShieldBattery): forces and the force alliances, user-select slots, owned map units with their
properties (a lifted building among them), `UNIx`, `PUNI`, `UPGx`, `TECx`, the fog mask, an
out-of-range unit id, a powerup's idle order, and the distribution of the map's triggers to each
player. Not exercised: the old sections (`UNIS`, `UPGS`, `TECS`, `UPGR`, `PTEC`). Nydus and add-on
pairs from the map, a unit placed as a hallucination, a unit type's own `UNIx` costs, and rescuable
and neutral players (`rescue`, `neutral-idle`) are exercised by scenario replays
(`docs/scenarios.md`). The trigger engine is witnessed by four whole stock replays played to their
end (`ums-4683-full`, `ums-4666-full`, `ums-4910-full`, `ums-4918-full`; dumps around the trigger
runs early on, then sparse): Always, Command, Bring, Switch and Elapsed Time; Victory, Defeat,
Preserve, Wait with its forced runs, Set Switch, Set Resources, Set Alliance Status, Run AI Script
with the vision scripts, and the interface-only actions. The unit actions are witnessed by seven
more replays played to their end (`ums-4223-trap`, `ums-4224-trap`, `ums-4830-run`, `ums-4851-run`,
`ums-4932-run`; `ums-4223-f500` every frame 500 to 700; `ums-4227-zero` at `init` and over the early
steps): Create Unit and Create Unit with Properties (hangar counts among the properties), Give Units
to Player, Move Unit, Kill and Remove Unit and their location forms, Modify Unit Hit Points and
Energy, Set Invincibility, Move Location, Order and Set Score; the traps' orders; and map units
placed cloaked and burrowed. Scenario replays witness the rest (`docs/scenarios.md`): Set Doodad
State with the doodad and door orders (`doodad-state`), Move Unit of landed buildings
(`move-building`), Modify Unit Resource Amount (`resource-amount`), and the endless waits of
Transmission and Center View for players other than 0 (`viewer-waits`).

The engine implements the sections of section 2, the start of section 3, the orders of section
4, and the conditions and actions of section 6 (`crates/broodling-core/src/triggers/`), except
for these cases, each of which marks the run inexact by name:

- Pause Game or Unpause Game run for a human outside multiplayer;
- the "at most" form of Command or Bring of unit None, marked at the start (section 6);
- an Order destination past location 255, or a Move Unit destination at a multiple of 256.

The start refuses an EUD map, by intent, and Transmission or Center View of the replay's local
player under stock playback (section 5).

## 1. Contract

Inputs: the replay header's players and game template, and the map's `CHK`. Output: the same
state as `map-init.md`'s, with the map's tables, units and triggers in it.

A game uses map settings when three bytes of the game template, which a replay's header holds
from 0x81, are all 0 (`game_uses_map_settings`): the victory condition (template
+8, header byte 0x89), the starting units (+0xC, header 0x8D) and the tournament mode (+0x12,
header 0x93). Nothing else is tested, the game type included: a type 10 game with any of those
bytes set would be a melee game, and a game whose header template is all zero uses map settings
whatever its type.

Six ShieldBattery replays of the corpus have an all-zero template, written by a ShieldBattery
bug that also left out the real seed; such a replay is malformed. The capture of one
(`notemplate-sb-zero`, which plays it as SC:R does) shows the game playing it with map settings:
no starting units, no starting minerals, and the map's triggers in place of melee's. The
loader refuses such a replay as malformed unless its caller opts in (`game-start.md` 2.1).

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
use-default byte is 0, hit points (u32 at 0xE4), shields (u16 at 0x474), armor (u8 at 0x63C),
build time (0x720), minerals (0x8E8) and gas (0xAB0) are overwritten. Its weapons are those of
its first subunit, or its own when it has none (0xE4): ground and air, skipping 0x82. Each takes
damage (u16 array at 0xE40) and bonus (0xF44 in `UNIx`, 0xF08 in `UNIS`). `UNIS` has 100 weapon
entries; a unit whose weapon is past them has values the engine cannot know, so it is refused.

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
- `TRIG`: a multiple of 2400 bytes; distributed as section 3 step 5 says. Several `TRIG`
  sections are read in file order into one list, one of 0 bytes included (`scn-trigsplit-two-obj`,
  `scn-trigsplit-three`, `scn-trigsplit-control-obj`, `scn-trigsplit-empty-obj`). The size holds
  for each section on its own: two sections each half a record, or one of 2403 bytes, are refused
  (`refusals.md`).
- `COLR` (8 bytes): player colors, presentation only.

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
   - A cloaked map unit (state 0x1) whose type has a cloaking tech the player may use
     (`unit_cloaking_tech_id`: Personnel Cloaking for the Ghost family and Infested
     Kerrigan, Cloaking Field for the Wraith family; `check_tech_use_requirements`, so a non-hero
     needs the tech researched) is cloaked at once (`unit_set_cloaked`: an
     invisibility effect, draw function 3, flags 0x300, the Cloak secondary order, detection to
     compute). A burrowed one (0x2) that may use Burrowing plays SpecialState2, is hidden as a
     spider mine is (`hide_spider_mine`: burrowed and passively cloaked, the burrowed sprite at
     elevation 1), cloaked the same way, passes through units (0x200000) and gets Burrowed (0x75)
     at once. Neither draws, and neither plays the burrowing animation.
   - A lifted map unit (`map-init.md` 3.8, state 0x4): the shadow's y offset becomes 0x2A when
     the last image draws as a shadow (function 0xA); animation 0x0D is forced; collision
     tracking ends; flags 0x2 clear, 0x10000 set, 0x20000 cleared and set again unless a subunit,
     and movement reset; elevation 12; the air flag set and movement reset again; collision
     tracking begins.
4. **Starting units**: none, except for user-select slots, which get melee's.
5. **Triggers** (`distribute_chk_trigger_to_players`, 32-bit build), per record in file
   order, through its 27 player bytes: byte k of 0 to 7 gives player k if active; 17 gives every
   active player; 18 to 21 give the active players of force k − 17. Copies go to each list's
   head and the list runs from its tail, so each list runs in file order. Melee's victory
   triggers are not added. Each copy keeps the record's flags and current action as the file
   has them.
   After a copy is made the game reads nothing of its record but the conditions and the
   actions, less each action's flag 1, which is the copy's own (the game copies the record per
   player). So a record is identified by those: two records equal in them are one record to a
   run, and the engine points every copy at the first such record in file order. A game dump,
   which holds each copy's record without its file position, maps back to the same index.

## 4. Orders only map units reach

- **Powerup** (0x61, `order_powerup`), gated, and run every frame while hidden. A
  hidden powerup is shown. Then `find_unit_in_adjacent_square`: the first unit
  of the border query within ±0x18 of its position that is a completed worker, not burrowed,
  not a hallucination, carrying no powerup, and for a flag (0xD7) not its own player's. With
  one found the worker picks it up (`special-units.md` 1.13).
- **Rescue Passive** (0xA1, `order_rescuable_idle`), gated, and run on its order
  wait while hidden (`orders.md` 1.7). While its order timer is non-zero, nothing; otherwise the
  timer becomes 1 and the border query within ±0x40 of its position is walked for the first unit
  whose owner's slot type is 2 (human); the rest of the query is not read, so of several humans'
  units in reach the first in the query's order rescues. With one, its owner `q` rescues:
  - An active town hall (`unit_is_active_town_hall`): every unit of the rescuable player's list,
    from its head, each next read before acting, removed and dying ones skipped (subunits and
    hidden units are not), however far from the rescuer.
  - Anything else: the unit alone.

  Each rescued unit goes through `unit_changing_player(u, q, 1)` (`death.md` 1.8)
  alone, not `set_unit_player`: no tech or upgrade carried over, no queue or research
  canceled, and its sprite keeps the rescuable player. Then it is issued Bunker Guard (0x05)
  in a bunker, and otherwise its units.dat human idle order, a passenger of any other transport
  too. Alliances do not change: a rescuable player is allied both ways with everyone already.
  The sound and selection flash (`handle_local_player_unit_rescue_sound`) return
  at once in a replay and touch only the local player's view otherwise, and `refresh_ui` is UI.
  No draw.

  A rescuable unit placed beside a human's unit is rescued in the first early step, its first
  gated run. Witnessed: `scn-rescue` (a town hall bringing its player's far units at the start,
  a Marine walking up, two humans' Marines beside one Medic). No replay in the corpus has a
  rescuable player.

- **Traps** (`order_trap`, the idle order 0xA7 of 0xCB and 0xD1 to 0xD5), gated.
  State 0 hides the trap: it passes through units (0x200000), a floor trap's sprite drops to
  elevation 0, flags 0x300 are set with no invisibility effect, and its detection is to be
  computed. State 1, every 15 frames of its order timer, searches with `pick_random_target` (the
  Tower Guard search, one draw when the best bucket holds more than one); with a target the trap
  is shown again (the collision flag and flags 0x300 cleared, a floor trap back at its elevation)
  and gets Reveal Trap (0xAB) at once, then its attack order (Tower Attack) on the target and Hide
  Trap (0xAA), queued. Reveal plays SpecialState1 and Hide SpecialState2, each waiting for the
  animation's signal; Hide attacks again at once if a target is still in reach, and otherwise ends
  in the idle order, which hides the trap.
- **Disable Doodad** (0xAD, `order_disable_doodad`) and **Enable Doodad** (0xAC),
  gated, which Set Doodad State issues to any unit. On a disabled unit (0x400 or a
  lockdown, stasis or maelstrom timer) either just goes on: an empty queue gets the idle order,
  then the next order begins. A unit that cannot be interrupted (0x2000) waits. Otherwise the
  Disable or Enable animation, and Floor Missile Trap, the doors and Floor Gun Trap (0xCB, 0xCD to
  0xD1) drop to elevation 1 or go back to their type's. A door (0xCD to 0xD0) then gets Open or
  Close Door before its queue (the sound is local). Any other unit being disabled gets flags
  0x300 and 0x400 at once (no invisibility effect, detection to compute), then goes on as above;
  being enabled it only goes on, so a unit that is not a trap stays cloaked (from the read).
  A unit whose script has no Disable (or Enable) animation, such as a Missile Turret (which a
  corpus map disables this way), runs whatever its header's slot past the count names:
  `iscript.md` 6.1, witnessed by the scenario `doodad-turret`.
- **Open Door** (0xA8) and **Close Door** (0xA9), gated, wait for
  signal bit 1 of the animation. Open: the door passes through units (0x200000), drops to
  elevation 1, gets its idle order and 0x400. Close: it collides again at its type's elevation,
  gets its idle order, and the units it overlaps are marked for the collision recheck
  (`mark_overlapping_units_for_collision_recheck`). Neither touches tiles, regions or pathing,
  and pathing ignores doors in every state. Open then requests the computer AI's
  target-ignore reset (`request_ai_target_ignore_reset`, `computer-ai.md` 4.4), whatever the
  door's owner: the scenario `door-ai-reset`.
- **CTF COP Init** (0x99, a beacon's) and the other capture-the-flag orders: `special-units.md`
  1.13.

## 5. Refusals

A game is refused at start, with its reason, when:

- **An EUD map**: a Deaths condition (0x0F) whose comparison is below 12, or Set Deaths action
  (0x2D) whose modifier is below 12, whose player is 12, 27 or more, or whose unit is 0xE9 or
  more. Every slot of a record is tested, disabled ones
  and those past a type 0 too. With a comparison or modifier of 12 or more the trigger is a
  normal map's: the condition is false and the action writes nothing (witnessed:
  `scn-trig-eud-cmp12`). Such a trigger reads or writes
  memory outside the death table, so its effect is the game's memory layout, not its rules.
  Lifting it needs a model of the 32-bit layout the EUD emulation in SC:R maps those addresses
  onto, one mapped address at a time.
- **Transmission or Center View of the local player under stock playback**: an enabled action 7 or
  10 with a location among the distributed triggers of the replay's local player, checked once they
  are distributed. Outside multiplayer either starts a wait with no end for its human player
  (0xFFFFFFFF, which the timers skip), and only the local player's is ever ended: by the portrait's
  timer (`ctrl_set_timer`, wall-clock milliseconds) or the smooth scroll's arrival (stepped at most
  every 11 ms of wall clock, and only while the window has focus), each through
  `complete_local_player_trigger_wait`, or by the viewer's keys
  (`cancel_current_trigger_wait`). Both actions test the trigger's player against `local_player_id`:
  only for it does the portrait or the scroll start. In stock playback that is the first open slot
  of the lobby the playing client joins (`GameSetup::replay_local_player`, `sprites.md` 8.3): with
  the map's settings the first `OWNR` of 6, so slot 0 only when no computer or other fixed slot
  comes first (scenario `replay-local-player`). So another player's wait never ends, which the
  engine models, and the local player's ends on the viewer's clock, which no replay holds. Where the
  engine cannot tell the local player (no `OWNR`, or no open slot) the start refuses nothing, and a
  human's Transmission or Center View marks the run inexact when it starts its wait. Under
  ShieldBattery playback, and live, the game is multiplayer: Transmission waits its own time and
  Center View completes.
- **A map version with no table**, or a `UNIS` unit whose weapon is past the section's.

A game with a computer player starts: its computers start no script (flag 0x20, `computer-ai.md`
3.4), run what the map's triggers start, and keep guard AI for their map units. An AI case the
engine does not implement marks the game inexact.

## 6. The trigger engine

`step_triggers` runs after the object step, every frame:

1. **Waits** (`update_trigger_timers_and_leaderboard`): for each player 0 to 7
   whose wait is active and not endless (0xFFFFFFFF), the timer loses the frame's milliseconds.
   A timer that would reach or pass 0 ends: inactive, 0, and the execution timer is set to 1.
2. **Leaderboard timer**: reload-or-decrement with period 16.
3. **Elapsed tick**: reload-or-decrement with period 16. On reload the elapsed seconds (game
   +0xE608) count one, and a non-zero countdown (+0xE604) not paused (+0xFF5C) counts down one;
   reaching 0 sets the execution timer to 1.
4. **Execution timer**: decremented; when it read 0 it reloads to 30 and the lists run. So the
   lists run every 31 frames from frame 2, and the frame after a wait or countdown ends.

**The frame's milliseconds** (`get_current_game_speed_frame_delay`) are
`game_speed_frame_delays[s]`, indexed by the local `"speed"` setting `s`. Live, that is the lobby's
speed: 167, 111, 83, 67, 56, 48, 42 for speeds 0 to 6. SC:R's lobby plays a game whose name holds
a speed tag, `#X1` to `#X5`, at 36, 29, 21, 12 or 1 instead, whatever the setting. It reads the
tag at the name's first `#` only: an `X` of either case follows it, then the level, and whatever
comes after the level is ignored (`#X12` is level 1, `a#b #X3` has no tag). A game ShieldBattery
starts never goes through that lobby, and its name is not read.

**Stock playback** counts by the viewer instead. `apply_replay_speed` rewrites the table: each
entry divided by the replay speed multiplier (1, 2, 4, 8 or 16; unsigned), or for speed 0
multiplied by it, and `s` is the viewer's own setting, not the header's speed. It does not read
the name. **So under stock playback a replay with a Wait plays out differently at different
viewing speeds**: the waits end on different frames, and on the game's own only at its speed at
1x, and never for a tagged game unless a viewing speed happens to have the tag's frame time.

**ShieldBattery playback** counts by the game: it passes the trigger step the frame time the game
was played at, whatever the viewer's speed (`trigger_step_elapsed_ms` in its
`replay_playback.rs`). That is the frame time of the header's game speed (42 for a speed above
6), or, for a replay with no `Sbat` section, the tag's when the header's game name holds one. The
header keeps the first 23 bytes of the name, so a tag that starts later is lost and such a game
counts as untagged. The header's speed is the one the game started at: a single-player game that
changed speed counts at its first throughout. Only the waits follow this; nothing else synced
reads the frame time.

The engine takes the frame time as an input (`UmsSetup::trigger_frame_ms`). The loader gives the
one the game was played at (`played_frame_ms`), which is also ShieldBattery's playback of any
replay, unless `LoadOptions::replay_speed` asks for stock playback at a replay speed. Witnessed:
two whole replays with waits, captured under stock playback at 16x, match only with 2. Under
ShieldBattery playback the scenarios `wait-rate` (at 16x and at 1x), `wait-rate-tag` and
`wait-rate-tag-sb` match with 42, 21 and 42, and replays with waits captured at 16x match at
the frame time their games were played at.

A run clears the victory states, marks the unit-count cache stale, and for each active player
in `next_active_player_id` order sets the current player and runs its list; then the current
player is 8 and, if any list was non-empty, the states are resolved (`map-init.md` 3.10).

**One trigger** (`execute_player_triggers`):

1. Flag 8 (done): skipped.
2. Not running (flag 1 clear): the conditions in order. A disabled one (+0x11 flag 2) is
   skipped, type 0 ends them, and a type of 24 or more or a false condition fails the trigger,
   which is left untouched. All held: the current action becomes 0.
3. Flag 1 is set; flag 2 (ignore Defeat) puts the player's state at 4.
4. Actions from the current one: a disabled one (+0x1C flag 2) is passed over; type 0 ends
   them; a type of 60 or more completes without running; an action that does not complete
   leaves the trigger running at that action, to resume there at the next run without testing
   its conditions.
5. Done: a preserved trigger (flag 4) gets action 0 and loses flags 0x51; any other gets flag 8.

**Player groups** (`trigger_for_each_*`; conditions sum over the members, actions apply to each):
0 to 11 a player; 13 the current player; 14 foes, 15 allies, 16 neutrals: the active players
other than the current one whose alliance from it is 0, 2 or 1; 17 all players, the active ones
then 8 to 11; 18 to 21 the active players of force 1 to 4; 22 to 25 none; 26 the active players
other than the current one not mutually allied for victory with it. A per-player value of
player 12 or more is 0, and actions write only players below 8.

**Conditions** (comparisons 0 at least, 1 at most, 10 exactly, any other false):
countdown, elapsed seconds, accumulate (ore, gas or both), kills and deaths (a type, or the men,
building and factory score rows for 229 to 232, 229 being men and buildings), score (total,
units, buildings, both, kills, razings, both, custom), opponents, switch (2 set, 3 cleared),
always, never and the briefing (false). Command and the most and least conditions copy the
whole map's unit counts into the cache unless it holds them; Command counts every unit for at
most and completed units otherwise; the most and least conditions compare the current player's
completed count, kills, score or resources with every active player's.

**Unit 228, None**, in a condition (witnessed: `scn-trig-none`): the engine gives the player's
Marine deaths for Kills of None, and 0x01010101 for Deaths of None in a map that leaves the
original game's techs available (how the engine derives it in general is recorded privately);
Set Deaths of None writes nothing. The completed count of None (Command, Bring other than at
most, and the most and least conditions) is the player's Marines in the cache, complete or not.
The "at most" form of Command or Bring of None has no value in the engine, and a game whose
lists hold one is marked inexact at the start. A Kill Unit records no death.


The location conditions (Bring, Command the Most at, Command the Least at; location 0 is false)
fill the cache with one location's counts instead, unless it holds them
(`prepare_trigger_unit_count_cache_for_location`): every count zeroed, then each
unit whose box meets the location (`find_units_intersecting_rect`, the corners cut to 16 bits)
counts unless the location's elevation flags exclude it (ground units at low, middle and high
ground by flags 1, 2, 4; air units by 8, 0x10, 0x20), it is a hallucination or it is a subunit.
It counts its type, a factory, and men (the men flag, an egg, a cocoon or a lurker egg) or else
a building. A completed unit also counts its type and its factory and men or building flags as
completed, and through them its transport's passengers (unchecked), the fighters inside its
hangar, a carried powerup (a flag as a unit of its own) and a silo's ready missile. A query of
the other kind refills the cache. Within a run only Kill Unit, Remove Unit, their location forms,
Move Location and Move Unit mark it stale, so a count can be stale after another action that
changes units, such as Create Unit (from the 64-bit read; not yet witnessed).

**Actions**: Victory (3), Defeat (2) and Draw (5) set the player's state for a
human or computer and the result-check timer to 45; Defeat and Draw do not complete while the
state is 3 or 4. Preserve sets flag 4. Wait: while any wait of the player is active it does not
complete; its own flag 1 set, it clears it and completes; otherwise it starts the player's wait
and sets the flag. Transmission is a wait of its time adjusted by its modifier in multiplayer;
outside it, it and Center View wait with no end (section 5).
Set Switch (one draw for randomize, bit 7 setting it), Set Countdown Timer (clamped to 0 to
359999), Pause and Unpause Timer, Set Resources (setting also sets the cumulative count, adding
adds to it, subtracting stops at 0), Set Deaths (Any unit writes nothing), the leaderboard
actions (their settings at +0xE618 and a refresh on the next frame) and Set Mission Objectives
(+0xE5D4) write what they name. Play WAV, Display Text, Minimap Ping, Talking Portrait, the
speech mutes, Comment and the debug-mode actions touch only the viewer's interface. Set Alliance
Status (`trigger_set_alliance_for_player_selector`) sets the current player's
alliance with each group member other than itself to 1, 2 or 0 (any other status); a non-zero
value different from its alliance with itself then replaces every non-zero entry of its row. A
group's members are tested as the walk reaches them, after the earlier members' changes, and
player 12 writes the next row's first entry. Then `fix_weapon_orders_for_related_targets`, as the
alliance command does.

**The unit actions** (Status names their witnesses). A location is the low byte of
the action's location, 1 to 255; 0 does nothing. Its units are those `find_units_intersecting_rect`
returns for its corners cut to 16 bits, collected before any is acted on; the location's
elevation flags exclude a unit as for the counts. The owner test (`trigger_player_selector_matches_unit_owner`)
is membership of the group; the type filter is a type or any unit, men, buildings or factories
by the group flags 8, 0x10, 0x20 (no egg or hallucination rule).

- **Create Unit** (44) and **with Properties** (11) are one handler: `count` times
  (0 is once), for each member of the group below 8, one unit at the location's center (mineral
  fields and the geyser for player 11), through `create_unit_at_clamped_map_position`: a type of 228
  or more, or without StarEdit availability bit 2, makes nothing; the box is clamped into the map,
  its edges found on 16 bits and the shift applied to the 32-bit center, so a center outside the
  16-bit range keeps its high bits (x 40000 is pulled to 65536 plus the left extent, and -40704 well
  past the left edge); the snap below compares on 32 bits, and a point still off the map makes
  nothing, `create_unit`'s draw spent (`scn-offmap-building`: at x 40000 a Supply Depot snapped to
  the right edge and refused, a Marine off the map; at -40704 a Supply Depot at the left edge); a
  building is snapped to the tile grid and refused where `check_unit_type_building_placement` fails,
  which tests no fog, adds occupied tiles to the terrain mask and has no creep, psi or geyser rule;
  creep as a created building spreads or needs it; `finish_unit` (a unit with no room is killed with
  its death animation); an add-on goes to player 11, a Terran building links a matching add-on, the
  pylon refresh, and 1500 or 5000 for a mineral field or geyser. The `UPRP` record the param names
  (1 to 64) is then applied as a map unit's properties are. The seed the handler saves and restores
  is not the synced generator's: draws go on as usual.
- **Give Units to Player** (48) and **Modify Unit Hit Points, Energy, Shield Points, Resource
  Amount and Hangar Count** (49 to 53) share a walk (`trigger_apply_to_matching_units`): units
  until `count` (0 for 65535) have taken the edit. Give takes a unit of another player that is
  not a hallucination, resource, hangar child or add-on, and hands it over with its gas
  building's worker, passengers, hangar children, add-on, add-on in construction and nydus
  partner. Hit points: the percentage of the type's, at least 1/256, and a hallucination's or
  Broodling's timer shortened. Energy: a spellcaster that is not a hallucination. Shields: a type
  with shields. Resources: a resource container, the mineral animation with it. Hangar: a
  Carrier or Reaver gets up to the count (param, 32 bits) more fighters while the fighter's
  requirements allow, every try counted whether `create_unit` made the fighter or not. A failed
  try leaves the hangar as it was, so every try left fails alike, each spending the draw: with
  the pool full a count of 3000 is 3000 draws (`scn-hangar-full-pool`, two units, 6000 at
  frame 3). The engine takes the remaining tries' draws at once, as a jump of the generator.
- **Move Unit** (39): up to `count` (0 for 999999) units of the source location that are not dying,
  a building landing or lifting off, a nuclear missile, Dark Swarm, a resource or a trap or door, to
  the destination's center (a param of 0 does nothing; otherwise its low byte less 1 is the
  destination, and for a multiple of 256 the engine marks the run, for a reason recorded privately;
  `scn-destination-256` stays staged): the references to it, its bullets' and its collision tracking
  are dropped and its movement reset, but it stays shown and in place in the active list
  (`detach_unit_references_and_reset_movement(unit, 0)`: the list move and the hiding only happen
  for 1); it is moved, placed near the point or put back, `unhide_unit_and_activate`, and a
  completed unit begins its next order. A landed building takes another path, counted whether it
  moves or not (`clamp_trigger_moved_unit_position`), given the center on 32 bits where
  any other unit takes it on 16: an unfinished one stays; the point is clamped and snapped as Create
  Unit's (`scn-offmap-building`: a Barracks sent to x 40000 stays, one sent to -40704 lands at the
  left edge), and the building stays unless `check_unit_type_building_placement`, with no builder,
  takes the tiles (so its own footprint and add-on block a nearby spot) and its box is inside the
  map. A Terran building drops its add-on and cancels one under construction, and an add-on leaves
  its parent (the first active unit whose add-on it is). Then it is detached in place, moved
  (`move_unit` may still pull it up from the bottom edge), activated, and a Terran building takes a
  matching neutral add-on at the new site. The old site's creep starts receding as a completed
  building's would (a full pool stops that scan, and nothing retries it); a creep spreader lays its
  creep and gets the spread secondary order, a building that needs creep gets its footprint's; then
  the pylon refresh. The building keeps its orders; its larvae lose it, as every reference to it is
  cleared, and a Bunker's passengers keep their old positions.
- **Kill Unit** (22), **Remove Unit** (24) and their location forms (23, 25), each member of the
  group with its own count (0 or the whole-map forms, 999999): without a location the player's
  unit list (subunits and dying units skipped), with one the location's units, a transport's
  matching passengers and a worker's powerup first without counting. Kill is `kill_unit`; Remove
  hides first (a transport at a location is killed without its death animation instead). A
  carried powerup that matches goes through its carrier instead: the carrier's cargo is
  cleared and the powerup dies without its death animation, Kill or Remove alike
  (`unit_remove_cargo_and_carrier_state`, `special-units.md` 1.13).
- **Set Invincibility** (43): the location's units, and each passenger of a matching owner's
  transport: set (4), cleared unless the type always has it (5) or toggled (6).
- **Move Location** (38): the location in param centered on the first unit of the source that
  matches (a worker's powerup, or else a member's unit, a transport by a passenger, or the type),
  else on the source's center, then pushed back into the map.
- **Order** (46): every unit of the source that can move and is not a nuclear missile, a hangar
  child, a building landing or lifting off, or a rescuable or unused player's, gets Move (0), Patrol
  (1), Attack Move (2) or else Nothing to the destination's center (the whole param less 1, not its
  low byte; past 255 the engine marks the run, as for Move Unit): unburrowing and queued for a
  burrowed unit, at once if its requirements allow for any other. A unit with guard AI so given Move
  or Attack Move takes the destination as its home (`computer-ai-abilities.md` 2).
- **Set Score** (27): units, buildings, kills, razings or custom; total spreads a quarter
  (rounded up) over the first four, units and buildings or kills and razings a half each;
  subtracting stops at 0.
- **Set Doodad State** (42): the first unit of the location that the owner and type
  take, as Move Location's (`trigger_find_unit_at_location`), door or not. Enable (4) on a
  disabled one clears 0x400 and issues Enable Doodad at once; Disable (5) on one that is not
  issues Disable Doodad; Toggle (6, and 0) does whichever applies; other modifiers nothing. No
  draw, and the cache is left as it is.

Set Next Scenario (41) keeps the next campaign map's name, which no step reads. Pause and Unpause
Game act only outside multiplayer, for a human: they pause the game, the replay with it under
stock playback. The engine marks the run inexact there (`refusals.md`). No replay in the corpus
has an enabled one.

**Run AI Script** and **at Location** (location 0 does nothing):
`start_ai_script_by_id`. The scripts any player may run
(`ai_script_ids_without_player_type_gate`: EnBk, EnTr, ExTr, DWHe, PB3F, +Vi0 to
+Vi7, -Vi0 to -Vi7) are created for the current player; any other needs a computer player (or a
neutral one for Rscu) and otherwise does nothing. A script comes from `aiscript.bin`'s directory
(16-byte entries) when its pos there is non-zero, else from `bwscript.bin` (8-byte entries);
PB3F is the only one from `bwscript.bin`. Created scripts take a record of the AI script pool
(100; a full pool drops the script) at the head of its active list, with the location's
rectangle as their area, or zero (`computer-ai.md` 3.3).

The next object step runs them (`step_ai_frame`, after the receding creep and
before the vision refresh and the units; `step_ai_scripts`), newest first, whatever
the owner, through the interpreter of `computer-ai.md` 5 running the game's own scripts,
decoded. In them each of these scripts is one opcode and `stop`: `sharedvision_on N` and `_off N` (0x57,
0x58; N of 12 or more takes the error path) set or clear the owner's bit in player N's vision
word (`game + 0xfc + N * 4`), so the owner receives N's vision. Nothing is
refreshed: a cloaked unit's detection follows at its next 30-frame recompute, through a
detector's owner's word or its own owner's (`vision.md` 1.8), and tiles and sprite visibility at
the next refresh frame or move (`vision.md` 1.2; `scn-ai-human-vision`, three humans).
`enter_transport`, `exit_transport` and `enter_bunker` (0x55, 0x56, 0x29) order the owner's
units, or transports, that `find_unit_borders_rect` finds in the area, which is empty without a
location (`computer-ai-abilities.md` 4: Enter Transport into the nearest Bunker or transport,
Move Unload at itself; `aud-5105-f209`; for a human in a game with no computer, EnBk and ExTr
in `scn-ai-script-area`, EnTr in `scn-ai-human-entr`); `disruption_web` (0x67, DWHe and PB3F)
has the owner's first idle Corsair (order 2, 0x9C or 0xA0) with the energy cast at the area's
center (`scn-ai-util-web`, `scn-ai-human-pb3f`). A human's units leave Guard (2) for Player Guard on their
first order step, so a human's Corsair is found only on the frame it was made: a trigger that
creates one and runs DWHe in the same run. The other trigger utility scripts (Enmy, Ally, Rscu,
MvTe, VluA, StTg, StPt, NuHe, ReHe; `computer-ai-scripts.md` 5.4) need a computer, or a neutral
player for Rscu.

## 7. Corpus

Of the corpus's 183 Use Map Settings replays, 30 have a computer slot in the map, and 17 carry
ShieldBattery's `Sbat` section and play in its mode. The soak (`docs/soak.md`) refuses 23 for the
local player's Transmission or Center View under stock playback and one for its `UNIS`; none is an
EUD map (section 5), and the six zero-template replays are refused as malformed by default. Every
other one, computer games included, plays to its end with nothing unbuilt reached, at the frame
time it was played at. Every stock replay with a Transmission or Center View has a computer
player or gives one to player 0, so the endless wait of another player is witnessed only by the
scenario `viewer-waits`. The common pattern is a few triggers over user-select slots with force
flags 1, 14, 15, 15. No replay has a rescuable player; neutral players appear only on two maps
refused at start.

The eight corpus replays that first reached Create Unit (3), Give Units to Player, Move Unit, the
traps' order (2) and cloaked or burrowed map units are the witnesses of Status, and every one of
them matches its capture to the end.

## 8. Open questions

- Whether a CHK record's flags reach its copies unchanged: `initialize_trigger_runtime` clears
  flags 0x9 of the copies it finds, but it runs before the map's records are distributed.
