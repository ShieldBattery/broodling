# Game start: from a new game to the first counted frame

The order of work here fixes the order of random draws, so it decides the state every later frame
starts from. This spec covers the order and the RNG state of each phase. What each phase does
internally belongs to that subsystem's own spec.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*. The two object steps at frame counter 0 are also witnessed (section 4). Addresses
are for that executable; function names are the Binary Ninja database's. **Witnessed:** the
state at `init` (section 2 steps 5 to 8) by the frame-0 comparison (`unit-creation.md`, Status) on
every capture with a replay and an `init` dump (`tests/frame0.rs` finds them), with the RNG seed
equal, for example after 538 draws from the replay seed on Pole Star, 490 on Anthem (ZvP), 446
on Dragon's Lair (ZvP) and 798 on Fighting Spirit (a 2v2 Top vs Bottom), the counters and
countdowns at their initial values, and no fog sprites.

## 1. Contract

Given a seed, a map, the players and the pool limits, game start produces the state the first
counted frame begins from. That state already includes two full object steps.

A live game and its replay produce the same state: the RNG is reseeded after the only phases that
differ between them (section 3.2).

## 2. The sequence

All of this runs inside `game_loop`. The RNG is enabled for the whole of
`init_game` and disabled when it returns.

1. **Pool limits** are applied.
2. **Frame counter** is set to 0.
3. **Seed.** A live game takes the wall-clock time in seconds, which a multiplayer game gets
   from the host's `0x48` lobby command (`lobby.md` 1); a replay takes the value in its header.
   The RNG is seeded.
4. **Player set-up**, which draws: random races are resolved, and a new live game also
   randomizes colors, start slots and the start location order, in that order (`lobby.md` 4,
   witnessed by ShieldBattery replays from the first draw after the seed to the last). A replay
   copies its players from the header and skips the randomizing.
5. **The RNG is seeded again with the same seed.** Every draw so far is discarded. That no path
   skips this is *(inferred)*; one block before it is obfuscated. The reseed (`reset_synced_rng`)
has no static caller and `init_game` is reached through obfuscated code, so its
   place relative to `init_game_map` was not read. The captures settle it for a replay: the draws
   from the replay seed to the `init` state are exactly those of map initialization (section 3.2),
   so nothing between the reseed and `THG2` draws.
6. Starting resources (from the game template, 2.1), hotkeys and the alliance matrix are reset;
   trigger runtime and the lurker hit ring are initialized. These do not draw *(inferred)*.
7. **Map initialization** (`init_game_map`), section 3.
8. The victory condition's triggers are loaded (2.1), and AI is started for computer players.
9. The RNG is disabled.
10. **The vision countdown is set to 1**, then **two object steps run** (section 4).
11. The frame loop begins.

### 2.1 The game template

The game type and its settings reach the simulation only through the **game template**
(`GameTemplate`, 32 bytes, packed) in the game data at +0x6D. A replay's header holds it from 0x81,
and `restore_game_data_from_replay_header` copies it back. The header's own game
type at 0x3C (game data +0x28) is read by no simulation code: its readers are the UI, the lobby,
the replay browser, saving and player colors. `game_loop` backfills it from the template when it
is 0, only while recording (skips this in playback).

| Header | Template | Field | Read by the simulation |
|---|---|---|---|
| 0x81 | +0 | game type (u16) | `is_top_vs_bottom_game` (0x0F) for the alliance matrix and the start; the shared control command remap |
| 0x83 | +2 | sub type (u16) | no |
| 0x85 | +4 | sub type display and label (u16 each) | as one u32, the Greed and Slaughter targets |
| 0x89 | +8 | victory condition | the trigger file, `game_uses_map_settings` |
| 0x8A | +9 | resource type | starting resources |
| 0x8B | +0xA | standard unit stats | no |
| 0x8C | +0xB | fog of war | no |
| 0x8D | +0xC | starting units | `create_starting_units`, the team version, the `UNIT` filter, `game_uses_map_settings` |
| 0x8E | +0xD | fixed positions | the live start-slot shuffle (`lobby.md` 4); a replay skips it |
| 0x8F | +0xE | player types allowed | whether melee AI starts for computers |
| 0x90 | +0xF | allies allowed | `alliances_allowed` |
| 0x91 | +0x10 | team count | `is_team_game` with `is_multiplayer` (3.1 step 5) |
| 0x92 | +0x11 | cheats allowed | `recv_cheat` |
| 0x93 | +0x12 | tournament mode | `alliances_allowed`, `game_uses_map_settings` |
| 0x94 | +0x13 | victory value (u32) | no |
| 0x98 | +0x17 | mineral value (u32) | starting minerals |
| 0x9C | +0x1B | gas value (u32) | no |

The values, from the database's enums:

- **Victory condition:** 0 map default, 1 melee, 2 high score, 3 resources (Greed), 4 capture the
  flag, 5 sudden death, 6 slaughter, 7 one on one. `initialize_game_victory_triggers`
   loads one trigger file (2.2) for a game that does not use the map's settings.
- **Resource type:** 0 map default, 1 fixed value, 2 to 5 low, medium, high and income.
  `initialize_player_starting_resources` gives all twelve players
  `mineral_value` as minerals and cumulative minerals for a fixed value, and 0 for anything else.
  Gas always starts at 0: `gas_value` is never read.
- **Starting units:** 0 map default, 1 workers only, 2 workers and a center (3.1 step 5).
- **`game_uses_map_settings`**: victory condition 0, starting units 0 and tournament
  mode 0. Such a game is Use Map Settings whatever its game type: `UNIT` places every eligible
  unit of the map, `THG2` places every unit doodad, the map's rules sections, `MASK`, `MRGN`,
  `UPRP` and `TRIG` are read (`map-init.md` 3.5), and the map's forces set the alliances.

**Engine.** `GameTemplate` in the setup holds every field. A game that uses the map's settings
starts from the map's sections, which the loader reads into the setup (`map-settings.md`). Without
them, the refusals at start are listed in `refusals.md`.

**A malformed template.** The game validates nothing in the header but the `is_replay` byte, the
compressed blocks' sizes and checksums, the engine byte against the expansion, and the map
(`load_replay_file_contents`; a failed block reports `maperrorINVALID`, or
`maperrorHIGHERVERSION` once the engine byte is set). It plays whatever template it is given.
Some ShieldBattery builds wrote replays with an all-zero template, and without the seed the game
was played with: the game plays such a file as Use Map Settings with no starting units and no
resources, which is not the game that was played. The loader therefore refuses a template that no
lobby can make, unless its caller opts in (`LoadOptions::accept_malformed`) to get the game's own
reading:

- game type 0 (`Malformed::EmptyTemplate`);
- a game type other than the header's at 0x3C (`Malformed::GameTypeMismatch`), which a lobby
  writes from the same template.

Of the corpus's replays that `broodrep` reads, six have an all-zero template, all
ShieldBattery games whose header says Melee at 0x3C, and none has a template whose game type
disagrees with 0x3C. Every other template has melee or one-on-one victory, a fixed 50 minerals
and workers and a center, or is Use Map Settings (game types 10, 16 and 20); all of them allow
cheats, and four Top vs Bottom games are tournaments. Witnessed: `notemplate-sb-zero`
(`map-settings.md`) and `corpus-audit/c3686`, two-player melee games with an all-zero template,
which start in the real game with only player 11's units and every player's minerals 0.

### 2.2 The victory trigger files

`initialize_game_victory_triggers`, after `init_game_map` and the computer AI's
start, picks a file by the victory condition:

| Victory | File |
|---|---|
| 1 Melee, 7 One on One | `triggers\Melee.trg` |
| 3 Greed | by the u32 at +4 compared with literals: 2500, 5000, 7500 or 10000 gives `Greed2500.trg` to `Greed10000.trg` |
| 6 Slaughter | by the u32 at +4: 15, 30, 45 or 60 gives `Slaughter15.trg` to `Slaughter60.trg` |
| 5 Sudden Death | `triggers\SuddenDeath.trg` |
| 4 Capture the Flag | the beacons, then `triggers\CTF.trg` |
| 0, 2, and anything above 7 | none: nothing is loaded and nothing cleared (`victory-none`) |

The u32 at +4 is the sub type's display word and its label word, so the label must be 0 to match.
Greed or Slaughter with any other value returns without loading or clearing anything; what its
caller does with that failure is in obfuscated code and unread, so the engine refuses such a
game (`refusals.md`). No lobby writes one. `initialize_trigger_runtime` marks the
trigger players active earlier, whatever the victory condition, so a game that loads no file has
them marked too.

`load_builtin_victory_trigger_file` clears every player's trigger list, reads the
file, and hands each 0x960-byte record to `distribute_chk_trigger_to_players`, the
distribution a map's `TRIG` gets (`map-settings.md` 3): each record to the active players its
player bytes name (0 to 7, 17 every active player, 18 to 21 a force). Every stock file names
byte 17 alone. Nothing else of the start depends on the victory condition, and the only other
simulation reader is `eliminate_defeated_player` (`death.md` 1.8).

The files are game data, baked by `cargo xtask gen-rules` into `broodling_rules::generated::trg`
from the extracted `triggers\*.trg`; the engine's hand-written Melee.trg is tested equal to the
baked one. Each uses only conditions and actions the trigger engine has (`map-settings.md` 6):
Greed's set each player's ore to 50, show the Greed leaderboard and give the victory to a player
holding the target in both ore and gas; Slaughter's set the countdown to the minutes, show the kills
leaderboard and, when it runs out, give the victory to the player with the most kills; each also
has melee's defeat (no buildings) and victory (no opponents). Sudden Death's kill every unit of a
player who has lost a Hatchery, Lair, Hive, Command Center or Nexus (Deaths at least 1; a
canceled building is no death) and give that player the defeat, and the victory to one with no
opponents; its other part is in `eliminate_defeated_player`, whose units die instead of going to
player 11 (`death.md` 1.8). Capture the Flag's set the countdown to 600 seconds and, past 601
seconds, kill every unit of a player who commands no Flag and give it the defeat; beside melee's
two, as Sudden Death's elimination does.

**The beacons** (Capture the Flag). Before `CTF.trg`, players 7 down to 0 whose slot is human or
computer each get a beacon (a shared control game gives one per team, to its
representative player, which the engine does not build and marks):
`create_capture_the_flag_beacon_for_player` takes the first worker from the head of
the player's unit list (none: no beacon), places beacon 0xC5 plus the player's race with
`ai_place_building_near(worker, type, start location, no remembered failure, radius 0x40)`
(`computer-ai-towns.md`; none: no beacon), creates it with `create_unit` and completes it where it
stands (`complete_unit_without_placement`; its direction is fixed, so no draw beyond the
creation's). Each beacon is made before the next player's search, so it can block a later one.
For a beacon the search reads no computer state but the AI regions, which `initialize_ai_state`
zeroes for all eight players at every map init, so for a human its region filter keeps every
cell; the engine, which keeps no AI state in a game without computers, takes them as zeroed.
The build check applies the player's fog: what its starting units have revealed. The beacons'
orders are in `special-units.md` 1.13.

Witnessed by the scenarios `greed`, `slaughter`, `sudden-death` and `ctf-game` (`scenarios.md`).

## 3. Map initialization

### 3.1 Order

1. Terrain is initialized. Every tile starts hidden and unexplored for every player
   (`vision.md` 1.10).
2. Pools are initialized: images, sprites, lone and fog sprites, flingies, bullets, orders, then
   units. See the kernel spec for the free lists this produces.
3. **Map sections are processed in a fixed order set by the game, not by the file.** For a game
   that does not use the map's settings (2.1; `map-init.md` has each step in full):
   1. Strings.
   2. Tiles (`MTXM`). The tile flags and the pathing regions are built inside this step, before
      any doodad or unit exists.
   3. Doodads (`THG2`) in file order: lone sprites, and the entries that are units. In melee
      only entries owned by player 11 become units. The cursor marker (lone sprite 0x13E) already
      exists by then: `init_lone_and_fow_sprite_free_lists` creates it in step 2,
      right after the image and sprite pools, as lone record 0 and the game's first sprite, at
      (0, 0) for player 0, and hides it (flag 0x20, visibility 0; `map-init.md` 3.2). It heads the
      lone sprite list in real `init` dumps, with every doodad inserted after it (`sprites.md`
      7.1). Its Init makes no draw.
   4. Units (`UNIT`) in file order (`read_chk_unit_section`). Unless the template's
      starting units are map default, only player 11's mineral fields, geysers and critters are
      created; every other entry is skipped with no draw, and start location entries only fill
      the start location table. With map default starting units, in a game that
      uses the map's settings or not, every entry of an active slot (types 1 to 4, 7) or of
      player 8 and above is created (witnessed outside map settings by the scenario
      `map-units`); the map's other sections are still not read, `THG2` still makes only player
      11's unit doodads, and the alliances are melee's. Each created unit has its properties applied.
      Afterwards nydus canals and add-ons are paired, visibility is updated for every active
      unit, and the pylon refresh is flagged.
   5. Colors, in newer map versions. No simulation effect.
4. Tile and foliage state is rebuilt.
5. **Starting units** (`create_starting_units`), for players **7 down to 0** whose
   slot is human or computer, by the template's starting units (2.1). With workers and a center
   (2) each player gets, in order:
   1. The main building: any unit in its footprint is killed, the building is created and
      finished, its creep is set up, and a starting larva is attempted twice.
   2. An overlord, if the player is Zerg.
   3. Four workers.

   Workers only (1) creates just the four workers; map default (0) creates nothing, except, in a
   game that uses the map's settings, workers and a center for a slot the map lets its player
   choose the race of (`is_ums_user_select_slot`). **Shared control games** use another function:
   `initialize_starting_units_and_camera` calls `create_team_game_starting_units`
    when `is_team_game` (the binary's name for a shared control game)
   holds, else `create_starting_units`. `is_team_game` is `is_multiplayer` (byte (unnamed))
   **and** the template's team count `num_teams` (template +0x10) not 0. It is chosen by the team
   count, not the game type: **Top vs Bottom (type 0x0F) has a team count of 0 and takes the melee
   path above** (witnessed: `fighting-spirit-2v2` matches at `init` and after both early steps).

   **Stock playback of a shared control game plays as melee.** Stock playback does not set
   `is_multiplayer` (the same byte `update_trigger_victory_states` tests, `death.md` 1.10, where
   replays keep winners' lists), so `is_team_game` is false there and none of the shared control
   machinery runs: `create_starting_units` gives every human slot of the header its own base at
   its own start location, supply maxima are the melee 400 for every player (`count_team_race_slots`),
Melee.trg goes to every active slot (`next_active_player_id` walks
   slots, not the main-player table), and each player's commands act as that player. Witnessed: a
   four-player Team Melee replay (2 teams of 2) matches at `init`, after both early steps, and at
   every dump to its end, frame 31300.

   *Live shared control games, for the record (read, not witnessed):* `remap_players_for_team_game`
   (`lobby.md` 4.4) keeps each team's main player (game +0xDC, `u8[4]`, team t at +0xDB+t; it is
   not in the replay header) in a start-capable slot, and the team function gives that player,
   teams 1 upward, the main building of the race of the team's first lobby slot (an overlord for
   Zerg) and **four workers per team**, not per teammate, whose races cycle over the team's
   lobby block. Supply maxima are `max(1, slots of that race in the team) * 400` for each main
   player and 0 for everyone else. A teammate's commands run as the main player
   (`process_received_game_commands`) but select into the teammate's own selection;
   only main players get triggers and are counted, and a leave eliminates the team only when no
   connected human remains on it. The team function reads the template's starting units as the
   melee one does: the building and the Overlord need workers and a center, the workers need
   either.
6. AI pathing state is rebuilt. No draws.

A replay reads the map from the copy stored inside it. A live game reads the map file. Both go
through the same section handlers.

### 3.2 Draws

Because of the reseed in step 5 of section 2, the draw sequence starts at map initialization and
is identical for a live game and its replay.

- Pool, terrain and pathing set-up make no draws.
- **Every unit creation draws**: once before allocation, once when the slot is initialized, and
  once more on finishing if the unit's direction is the "random" value 32.
- Creating an image runs its iscript, which can draw *(inferred)*.
- So doodad units, map units, starting units and larvae all draw, in creation order.
- Creep set-up draws once per spread step that places a tile (source 0x1A), so once per tile
  grown; the last step draws nothing (`creep.md` 3.3). For a starting Hatchery this is between
  its creation and its larvae.
- A map unit's properties can draw through the animations they start (`map-init.md` 3.8).

## 4. The two early object steps

After `init_game` returns, one function calls `step_objects`, updates the HUD, and
does both again, before the frame loop starts. It is the only direct caller of `step_objects`.

During these two steps:

- The RNG is enabled, as in any object step, and draws happen normally.
- The frame counter reads 0 throughout. It is not incremented.
- No replay command executes, no network turn runs and the trigger step does not run.
- That the HUD update between them touches no simulation state is *(inferred)*; it is
  obfuscated.

**Witnessed in full.** `crates/broodling-oracle/tests/early_steps.rs` starts the engine from each
capture's replay, runs the two early steps and compares the whole state after each with the
game's dumps (`s000001` and `s000002`): every unit, flingy, sprite, image, list, finder entry,
tile and path record, all equal, the AI's resource-area byte included (`map-init.md` 3.11).
The draw counts from the seed agree after each step: 564 and 564 on Pole
Star (runA and runB; step 1 makes 26 draws, 16 Guard bodies and two per Kakaru, step 2 none), 503
and 504 on Anthem (step 1 makes 13, including a third larva; step 2 makes one, that larva's first
Larva body), 465 and 466 on Dragon's Lair, 829 and 832 on Fighting Spirit (Top vs Bottom). This
also confirms that the HUD update between the steps changes nothing the
comparison covers.

What follows from this:

- **Commands tagged frame 0** execute after both early steps, in the first loop iteration, while
  the counter still reads 0.
- **Vision.** The first early step is a refresh step. The second resets the countdown to 100. The
  next refreshes are on the 101st and 201st object steps, when the frame counter reads 99 and
  199. What the first refresh resets and reveals is in `vision.md` 1.10.
- **Order timers.** The first main order timer walk is on the 10th object step, when the counter
  reads 8.
- In general, after the Nth object step the counter reads N - 2.

## 5. Differences

- **Replay against live game.** Only the seed source, where the players come from, the skipped
  randomizing and the map source differ. None affects the draw sequence after the reseed.
- **Saved games** skip the counter reset and much of the above. Out of scope.
- **Use Map Settings** games process more map sections around the four above
  (`map-settings.md`).

## 6. Design

- Constructing a game runs everything up to and including the two early steps, so the state a
  caller first sees is the one frame 0's commands apply to.
- The engine keeps one counter, the frame counter. The step-counted timers are initialized so
  that they land on the frames given in section 4.
- **Two ways in.** Everything from map initialization on takes resolved players as its input:
  each slot's race, color and start location.
  - A **replay** supplies them already resolved, so the draws before the reseed are never
    simulated.
  - A **lobby configuration**, which is what a relay has, supplies unresolved choices. A separate
    resolution step runs the game's own randomizing (random races, team slots, start locations)
    from the seed, in the game's order, and hands over the resolved players. It needs the same
    RNG and nothing else from the engine, and its draws are discarded by the reseed exactly as
    in the game. That step is the `broodling-lobby` crate.

  The core never knows which way a game came in. It is not a mode: the choice is made by which
  constructor the caller uses, and both produce the same resolved input. The one thing that does
  reach the core is the ruleset, which a live game and a replay resolve differently
  (`broodling-core`'s `GameSource`).
- **Terrain is shared.** The terrain (tile flags, regions, contours) depends on the map's tiles
  alone and no step writes it, so `Game::start_on` and `LiveGame::start_on` take it from the
  caller, who may build it once per map and hand the same one to every game on it (the CLI's
  corpus commands do, `terrains.rs`); `Game::start` builds its own. A copy or an import shares it
  too. Building it is most of what starting a game costs.
- **A check this gives for free.** A lobby configuration resolved with a game's seed must equal
  what that game's replay records. `broodling-lobby`'s `tests/shieldbattery.rs` makes this check
  against ShieldBattery replays, which record the seed and the resolved players but not the
  lobby, so it searches the lobbies that fit.

## 7. Open questions

- Whether the HUD update between the early steps is free of simulation effects. The early-step
  comparison finds no effect on the state it covers (section 4).

Lobby resolution is specified in `lobby.md`, and unit creation, including the starting units, in
`unit-creation.md`.
