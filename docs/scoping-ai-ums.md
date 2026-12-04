# Scoping: computer players and Use Map Settings

A scoping written when the soak refused, of the owner's 5124 replays, 1795 at start for a
computer player and 185 for a game type that is not melee (183 Use Map Settings). Both are built
since: the computer AI in `crates/broodling-core/src/ai/` (`spec/computer-ai.md` and the
`computer-ai-*.md` specs), Use Map Settings and its triggers in
`crates/broodling-core/src/triggers/` (`spec/map-settings.md`), and every such replay that
starts matches the real game to its last frame (`audit.md`). What this document still holds that
the specs do not is the profile of the corpus (1, 2.4, 3.3) and the size of each part in the
binary (2.2, 3.2). Its readings of the binary came before the specs, which supersede them
(`spec/computer-ai.md` 9 lists the corrections).

It was a reading, not a spec: the binary (SC:R 13515, 64-bit database, read by two Opus
subagents), ShieldBattery's `rollback/ranges.rs` (its inventory of synced AI ranges), and
aggregates over the owner's folder (a scratch tool reading each replay's header and its map's
`TRIG`; counts only). Effort was given in **units**: what one agent had taken for a subsystem the
size of the hangar family, including its witnesses, about a few hours.

## 1. The corpus

**Replays with a computer slot: 1826** (the soak's 1795, plus 31 it refuses first for another
reason).

| | replays |
|---|---:|
| Melee / One on One / Free For All | 1495 / 109 / 10 |
| Top vs Bottom / Team Melee / Team Free For All | 168 / 13 / 1 |
| Use Map Settings | 30 |
| exactly one computer / two / three or more | 1516 / 172 / 138 |
| exactly one human / none (computers only) / two or more | 1558 / 136 / 132 |
| shorter than 1 minute | 1480 |
| 1 to 5 minutes | 267 |
| 5 to 20 minutes / longer | 77 / 2 |
| with `Sbat` (ShieldBattery playback) | 1269 |

Computers by race: 1004 Zerg, 709 Protoss, 675 Terran. **Four replays in five end inside their
first minute**, so most of them are games abandoned or tested early; only 79 run past five
minutes.

**Use Map Settings: 183 replays.**

- **Computers and protection:** 30 have a computer slot, and 11 use death counters out of range
  (players past 27 or units past 227), the signature of an EUD map.
- **ShieldBattery playback:** only 17 have `Sbat`, so most UMS witnesses are stock playback.
- **Map sections:** every map has `FORC`, `MRGN`, `PUNI` and `UPRP`; 179 have the extended
  rules sections (`UNIx`, `UPGx`, `TECx`, `PUPx`, `PTEx`); 137 have a briefing (`MBRF`).
- **Trigger counts:** 95 maps have 1 to 20 triggers, 30 have 21 to 100, 32 have 101 to 500, and
  25 have more than 500.

| condition | maps | action | maps |
|---|---:|---|---:|
| Always | 177 | Set Resources | 180 |
| Command | 177 | Victory | 177 |
| Elapsed Time | 124 | Run AI Script | 165 |
| Bring | 35 | Defeat | 162 |
| Switch | 33 | Display Text, Play WAV (UI) | 96, 77 |
| Score | 31 | Comment, Wait | 45, 45 |
| Accumulate | 27 | Kill Unit, Create Unit | 39, 38 |
| Deaths | 22 | Preserve, Kill Unit at Location, Set Switch | 35, 33, 33 |
| Never | 21 | Move Location, Set Invincibility, Center View | 32, 32, 31 |
| Countdown | 16 | Remove Unit, Leaderboard Points | 31, 30 |
| Kill, Opponents | 11, 11 | Create Unit with Properties, Move Unit | 29, 29 |
| Command the Most at, Highest Score | 3, 3 | Remove at Location, Set Alliance | 28, 28 |
| | | every other action | 25 or fewer |

**Which AI scripts the maps run:**
- *Whitelisted for human players:* shared vision on or off for a player (`+Vi0..7`, `-Vi0..7`),
  and enter or exit a transport (`EnTr`, `ExTr`).
- *Computer-only:* Junkyard Dog (`JYDg`, the most common id), suicide attacks (`SuiR`), and a
  few others.

**A small set covers most maps.** Taking the UI-only actions as free, these ten cover all the
triggers of **141 of the 183 maps**:
- conditions: Always, Command, Elapsed Time;
- actions: Set Resources, Victory, Defeat, Run AI Script, Set Doodad State, Wait, Set Alliance.

Adding Countdown and Preserve covers the same set. Past 141 each added condition or action
completes at most one more map.

## 2. Computer AI

### 2.1 Parts

- **Start-up.** `initialize_ai_state` (in `init_game_map`) builds the pools, the
  region tables, the scripts and the towns; `rebuild_ai_pathing_state` cuts the region arrays to
  the map and rebuilds the resource areas. It computes no chokes: those are found per town at
  `start_town` and for placement (`computer-ai.md` 6). In melee,
  `start_custom_level_ai_for_computer_players` starts, for each computer slot, the
  race's melee script (`ZMCx`, `TMCx`, `PMCx` in Brood War) in a box around its start location.
  Scripts come from `aiscript.bin` (and `bwscript.bin` for the campaign); maps name a script, they
  never carry one. Both files are embedded in `broodling-rules` (generated).
- **The script interpreter.** `step_ai_scripts` steps every script whose wait has
  run out; `step_ai_script` has **113 opcodes** in one function of about 10 KB.
  - Flow: goto, call, wait, jumps, multirun, stop.
  - Towns and economy: start_town, expand, build, train, upgrade, tech, farms_timing, give_money,
    define_max.
  - Defense: defensebuild, defenseuse, guard placement.
  - Attacks: attack_prepare, attack_do, harass, target_expansion.
  - Campaign and cheat opcodes.
  - The decompiler's control-flow graph is broken by anti-disassembly bytes; the cases were
    mapped by linear disassembly.
- **Per-player AI** (8 × 0x6E8 bytes, untyped in the database):
  - available and reserved resources;
  - a 63-entry max-heap of spending requests;
  - unit limits;
  - the defense tables;
  - attack force and timers.
- **Towns** (`AiTown`, 512 bytes, pool of 100): workers and buildings, gas, a 100-entry
  request list. `step_ai_towns` runs worker transfers, supply and bunkers.
- **Unit AI** (`unit.ai`), four kinds:

  | Kind | Record size | Pool |
  |---|---:|---|
  | Guard | 48 B | 1000 |
  | Worker | 40 B | 1000 |
  | Building | 80 B, with a 5-slot train queue | 1000 |
  | Military | 40 B | 1000, one pool shared by every player |

- **Regions** (`AiRegion`, 80 bytes, one per pathing region per player): state, strength
  estimates, targets. A state machine (`ai_step_region`) handles reinforcements and
  attacks.
- **Per frame** (`step_ai_frame`, inside `step_objects` before the unit steps):
  - the scripts;
  - 333 region steps across players 0 to 7, over a fixed 2499 regions;
  - the resource areas (already built, every 451 frames);
  - every 8 frames (every 38 once 4500 elapsed seconds have passed: the countdown reloads 7 or
    37 and is read before its decrement, and the threshold is game seconds, not frames), the
    spending of **one** player in turn (towns, guards, military training), the expansion
    planner and the attack waves.
- **Where the AI enters the rest of the game:**
  - the computer idle order (`order_computer_ai`) and six other AI orders;
  - damage (`ai_unit_was_hit`);
  - acquisition (`ai_update_attack_target`, `ai_should_ignore_target`);
  - death and ownership changes (`ai_remove_unit`, `give_ai`);
  - creation (`add_ai_to_trained_unit`);
  - construction (`prepare_ai_build_unit`, the placement search);
  - the cost check's committed costs.

  No command writes AI state.
- **Spells:** `ai_spell_cast` with about 50 target finders and filters.
- **Placement and expansion:** `ai_place_building` is a grid search with path,
  spacing and choke filters; `ai_choose_expansion_resource_area` picks expansions.

### 2.2 Size

- **Functions:** about 440 named AI functions, plus many unnamed fragments.
- **Machine code:** about 160 KB in all. The core (scripts, towns, spending) is about 66 KB,
  regions and military about 50 KB, spells about 25 KB, placement about 19 KB.
- **Synced state:** a few hundred KB, most of it the per-player region tables (80 bytes × regions
  × 8) and the military pools.

For scale: about as much code as the engine's orders and combat together.

### 2.3 RNG and order

These draw directly:
- the `random_jump` opcode;
- `ai_issue_military_order`: 3 draws each time a military unit is sent to a region. That
  happens for every unit trained for the army, and again every 3 frames for idle military
  units. Overlords are not among them: they get building AI from their town, not military AI;
- the Overlord's patrol leg (`choose_ai_patrol_target_position`, one draw), from its first leg
  after `start_town`;
- the spider-mine position (3);
- spell casting (1);
- attack preparation (1).

`set_randomseed` writes the seed the game started from, not the synced generator's state, so it
reseeds nothing. Units under AI then run ordinary orders that draw: the Guard each computer
worker passes through on its way to 0x9C, a larva's wander. **The economy draws**: through the
Overlord's patrol, `random_jump` and those orders; towns, spending, the heap and placement draw
nothing themselves (`computer-ai.md` 7).

### 2.4 Witnesses

The owner's folder has 1826 replays with computers:
- **Short games:** 1480 end within a minute; they witness the opening economy and nothing else.
- **Longer games:** 267 cover 1 to 5 minutes, the first army and scouting; 79 run past 5
  minutes, into attacks.
- **Mode:** 1269 play as ShieldBattery playback.

Captures work as for any melee game: brooddump dumps the AI's ranges (ShieldBattery's `ranges.rs`
lists them), and the oracle imports and compares them (`broodling-oracle` `compare/ai.rs`).

### 2.5 Staged plan

The plan's four stages are built: the data model and start (A0), the first minute (A1), the
first army (A2), and attacks, spells and the remaining opcodes (A3). What is built and witnessed
is in `spec/computer-ai-status.md`.

## 3. Use Map Settings

### 3.1 Parts

**Trigger dispatch** (`execute_player_triggers`, already modeled for melee):
- **Conditions:** 24 slots, 21 handlers. Most read state melee games already have (unit counts,
  resources, kills, scores, deaths, elapsed time). Use Map Settings adds switches (256 bits), the
  countdown, and Bring (units in a location).
- **Actions:** 60 slots, 47 handlers, about 30 of which touch synced state:
  - create, kill, remove, move and give units, and order them;
  - modify hit points, energy, shields, resources and hangar;
  - set resources, score, switches, countdown and deaths;
  - move a location, set alliances, set a doodad state, set invincibility;
  - wait, preserve, draw;
  - run an AI script.

**Shared machinery:**
- the player-group iterators (current, all, allies, enemies, forces, neutrals), about 16;
- the location queries over `for_each_unit_in_area`, whose order decides which units "up to N"
  picks;
- the unit-count caches.

The handlers mostly call functions melee games use too: `create_unit`, `kill_unit`, `move_unit`
with the placement search, `set_unit_player`, `issue_order_at_position`, `apply_unit_properties`.

**Waits and cadence:**
- A Wait sets a per-player timer in milliseconds. `step_triggers` counts the timers down by the
  frame's duration every frame, and **a wait ending, or the countdown reaching zero, forces the
  next trigger run**.
- So UMS trigger runs are not the melee 31-frame cycle. Wait(0) ("hyper triggers") gives a run
  every few frames; the cadence is in `spec/map-settings.md` 6, and Wait with its forced runs is
  witnessed there.
- The duration playback passes for a frame is the viewer's speed setting's frame time divided by
  the replay speed multiplier (`spec/live-vs-replay.md` C4).

**Live versus replay** (`live-vs-replay.md` 2.3):
- Outside multiplayer, Transmission and Center View start a wait that **only the viewer's own UI
  completes** (a portrait timer, a screen scroll), and only for the viewer's player. Viewer input
  may cancel it. Pause and Unpause act only outside multiplayer.
- So a stock replay of a map that uses Transmission (1 map) or Center View (31) depends on who
  watches it and how. In multiplayer, as in ShieldBattery playback, all of these are plain timed
  waits.

**Per-map rules data.** The UMS section table replaces the melee one:
- **`UNIx`, `UPGx`, `TECx`** overwrite the **global** rules tables for the game: unit hit points,
  shields, armor, build time, costs and weapon damage; upgrade and tech costs and times. The
  engine's rules are generated constants, so it keeps per-game copies of the overridable fields
  (`crates/broodling-core/src/rules_overrides.rs`).
- **`PUNI`, `PUPx`, `PTEx`** set the per-player availability, maximum and starting levels, which
  the engine already holds per player.
- **Other sections:** `MRGN` (255 locations), `UPRP` (64 unit property sets for Create Unit with
  Properties) and `TRIG` (copied to each player, group or force it names).
- **`TRIG` itself:** its main handler is obfuscated, so the loader's own reading is taken from
  captures (the distribution is witnessed, `spec/map-settings.md`). Its first pass flags EUD
  maps, which run on SC:R's EUD emulator; the engine refuses them (`spec/refusals.md`).

**Start of a game:**
- forces from `FORC`: alliances and shared vision among each force's humans;
- the map's player types kept: computers, rescuable players (a new idle order), neutrals;
- pre-placed units owned by players;
- no starting units except a user-selectable slot's worker and center;
- no `Melee.trg`;
- the UMS lobby: forces, user-select slots, random start within a force.

The briefing runs before the game, with no synced effect *(inferred)*. No command is UMS-only.

**AI scripts.** Run AI Script on a human player runs only 21 whitelisted scripts: shared vision
on or off, enter and exit a transport, enter a bunker, and two more. These run through the
script interpreter, with a handful of opcodes, but no computer AI.

### 3.2 Size

- **Functions:** about 180, mostly small: 21 conditions, 47 actions, about 60 support functions,
  about 35 runtime functions, and about 20 for map sections and forces.
- **Synced state:**

  | State | Size |
  |---|---|
  | Locations | 5 KB |
  | Switches | 32 B |
  | Deaths | 11 KB, the existing count block |
  | Unit property sets | 1.3 KB |
  | Countdown, waits and leaderboard settings | tens of bytes |
  | Trigger copies | 2400 B each per player |

- **Trigger copies:** only a trigger's run state and one wait bit change, so the bodies can be
  shared.

### 3.3 Witnesses

The 183 maps include 153 without a computer and 172 without EUD. Only 17 have `Sbat`, so most
witnesses are stock playback, where the 32 maps with Transmission or Center View are suspect; the
other 141 or so are not affected by it. Captures work as for melee: brooddump dumps the trigger
state (switches, locations, waits, deaths), and the oracle compares it
(`broodling-oracle` `snapshot/triggers.rs`).

### 3.4 Staged plan

The plan's four stages are built: starting a UMS game (U0), the trigger engine (U1), the
141-map slice of Set Resources, Set Doodad State, Set Alliance and Run AI Script (U2), and the
remaining actions (U3). The refusals that remain at start (EUD maps, and under stock playback a
Transmission or Center View of player 0) are in `spec/map-settings.md` 5.

## 4. Recommendation

Use Map Settings through U2 was recommended first, for its bounded cost and its reuse of what
melee games already had, then the computer AI. Both are built.
