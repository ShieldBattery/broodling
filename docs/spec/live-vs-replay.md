# Live games, stock playback and ShieldBattery playback

The 13515 simulation does not behave the same in a live game and in a replay of that game. Most
captures are of **stock playback**: brooddump plays the replay in an unmodified client; the rest
are of ShieldBattery's playback, which brooddump reproduces (section 4). This spec inventories
every place the difference reaches synced state, says which of the game's own two flags each one
reads, and says how the engine chooses between them (section 5).

Marking as elsewhere: **read** means read in the 13515 binary, or in
ShieldBattery's source for section 3; *(inferred)* marks a conclusion; **witnessed** marks a claim
a capture backs.

## 1. The two flags and three modes

The binary tells the cases apart with two flags:

| Flag | Set by |
|---|---|
| `is_replay` | `set_replay_mode`, from `select_map_entry`: true for a replay entry |
| `is_multiplayer` | the network game set-up (no direct xref; written through indirect code). ShieldBattery writes it for every game it runs, replays included (section 3) |

Three combinations occur in practice:

| Mode | `is_replay` | `is_multiplayer` | Who | Witnessed |
|---|---|---|---|---|
| **Stock playback** | 1 | 0 | an unmodified client watching a replay; brooddump; the engine, for a replay without `Sbat` | every stock capture |
| **ShieldBattery playback** | 1 | 1 | ShieldBattery watching a replay, with its init and dispatch changes (section 3); brooddump's ShieldBattery mode; the engine, for a replay with `Sbat` | the ShieldBattery-mode captures (section 4) |
| **Live** | 0 | 1 | the game as played; a relay driving the engine's `LiveGame` | through replays fed as turn streams (`live-play.md` 7): every dump of the ShieldBattery-mode captures but where a departure resolves differently |

The local player, the viewer's vision and the viewer's Battle.net session are a third kind of
input: they differ between clients and between viewers, and section 2 marks where they reach the
simulation.

## 2. Inventory

Ordered by how much of a typical replay each touches. "Flag" is what the code tests; the three
mode columns follow from it, except where ShieldBattery overrides the stock code (marked SB).

### 2.1 Every game

| # | Where | Flag | Stock playback | Live | ShieldBattery playback | Synced effect | Status |
|---|---|---|---|---|---|---|---|
| A1 | `handle_game_player_departure` | `is_replay` | Reached only from `recv_leave_game` with net −1: result byte 2, trigger timer untouched | Player `Pu` from the net id (`net_player_to_unique` in shared control, else `net_player_to_game`); net player marked left; trigger timer set to 1 (observers too); a 0x57 recorded under the storm id; reason 0x40000006 gives result 1, any other 2 (the two functions' annotated names are swapped); `+0x2C72[net]` = 1 on a drop; `+0xF1` the Storm player count (`live-play.md` 4) | As stock, except that SB's own dispatcher sets the trigger timer to 1 on a replayed Leave Game (SB) | Trigger phase (so victory and elimination frames); result byte 1 vs 2; `+0xF1` storm player count | Read; witnessed in both playback modes (`polestar-f14495` 14528, `polestar-sb-f14495`, `sbteam-full` 1350 and 1398); the live side matches ShieldBattery playback in every capture with a "left" departure (`live-play.md` 7), and a drop's result 1 is not witnessed (`ffa7-sb-end` plays back 2) |
| A2 | `update_trigger_victory_states`  | `is_multiplayer` | Every trigger list kept | A player whose per-run state is not 0 or 4 loses its list | As live | Trigger lists, so later Defeat runs and unit-count cache copies | Read; witnessed in both playback modes (`death.md` 1.10; the winner's list freed, section 4.2) |
| A3 | Selection-history stamps (`record_selection_history_snapshot`) read `game_frame_count` | neither: network turns | One turn per frame: the stamp reads frame + 1 | One increment per network turn; turns run during a pause | As stock (SB stamps frame + 1) | Which history group a snapshot overwrites, when two fall in one paused frame *(inferred)* | Read; stock side witnessed (`commands.md` 3.6) |
| A4 | Shared vision: `can_change_shared_vision_between_players` | `is_replay` | Always accepted | Observer, template, tournament and matchmaker tests; one refusal drops the command | As stock | Vision word `+0xFC`: the command is recorded whether or not it acts (`add_to_replay_data` runs after every handler), so a refused live command plays back as accepted | Read; stock side witnessed (`pvt-long` 10580); live side built, not witnessed |
| A5 | Alliance: `alliances_allowed` in `recv_alliance` | neither: the **viewer's** matchmaker session | Accepted (the viewer has no session) | Refused in a matchmade game | As stock | Alliances `+0xE544`, only for a matchmade game that recorded an alliance command | Read; stock side witnessed (`ffa7-long` 1237) |
| A6 | Version gates: `check_order_supply_available`, `active_order_can_bypass_queue_limits`, `check_unit_requirements` | `is_replay` (a live game has no `BFIX`/`GCFG`) *(inferred)* | The replay's `BFIX`, `GCFG` and build (`subsystems.md`, version gates) | Newest rules | As stock, but SB replaces `prepare_issue_order` and gates its own logic fixes (section 3.4) | Which orders may queue | Read; witnessed on legacy replays (`ffa8-*`) |
| A7 | Game start (`game_loop`) | `is_replay` | Seed, players, map and pool limits (`LMTS`) from the replay | Lobby: random races, colors, slots, start order; seed from the `0x48` record; default or EUD pool tables | As stock for the header; then the SB init of section 3.2 | None if the reseed holds and `LMTS` matches | Read; stock side witnessed (frame 0 of every capture) |
| A8 | Brood War flag (game +0x10350) | neither: the client's own flag | The viewer's | The creator's | The viewer's | Every Brood War rule | Read; not witnessed |
| A9 | Command dispatch: `step_replay_commands` vs `process_received_game_commands` | `is_replay` | `command_user` = `unique_command_user` = the record's own slot; one command per call | `command_user` = `game_player_id_for_net_player` (the team's main player in a shared control game); `unique_command_user` = the issuer's slot; a whole turn per call | SB's own `process_replay_commands`: `command_user` = the team's main player for game types 0x0B to 0x0D, else the slot; unique = the slot (SB) | Melee: none. Shared control: who owns and spends | Read |
| A10 | Pause 0x10/0x11, game speed 0x0F | `is_multiplayer` | Never recorded; 0x0F sets the replay speed | Pause freezes frames; 0x0F ignored | As live | Only A3 | Read |
| A11 | Cheat 0x12: `apply_cheat_flags_and_grant_resources` | `is_multiplayer` | Applied when the template enables cheats | Ignored | As live | Resources, upgrades, `cheat_flags` | Read; never in stock melee |

### 2.2 Shared control games (Team Melee 0x0B, Team Free For All 0x0C, Team Capture the Flag 0x0D)

In these the players of a team control one set of units and buildings. All of the paths below
sit behind `is_team_game` (the binary's name for a shared control game) =
`is_multiplayer` and the template team count (`num_teams`, template +0x10, header 0x91) not 0.
Under stock playback none runs, and a shared control game plays as melee with every human slot
its own player (`game-start.md` 3.1 step 5;
witnessed to the end of a four-player Team Melee replay, `team11-long`).

| # | Where | Live (and ShieldBattery playback, with the SB init) | Synced effect |
|---|---|---|---|
| B1 | `remap_players_for_team_game` (lobby, `lobby.md` 4.4) | Main players placed in start-capable slots; non-main computers deleted; non-main humans moved to inactive slots | Player slots and types. A replay header already holds the remapped table |
| B2 | Main-player table, game +0xDC `u8[4]` (team t at +0xDB+t; 0xFF an absent team) | Written by the remap; **not in the replay header**; nothing at replay start writes it | Feeds B4 to B8 |
| B3 | Starting races, game +0xD0 `u8[12]` (the lobby races before the remap) | Written by `cache_initial_player_types_and_races` on the live start path; not in the header | Feeds B4, B5 |
| B4 | `create_team_game_starting_units` | Teams ascending: each main player gets the main building of the race of the team's first lobby slot (an overlord for Zerg) and **four workers per team**, whose races cycle over the team's slots, all at the main player's start location | Starting units, unit slots, RNG draws |
| B5 | `count_team_race_slots` | Each main player's supply maximum per race = `max(1, slots of that race in its team) * 400`; everyone else 0. Players per team 4, 3 or 2 for 2, 3 or 4 teams; past index 8 the team's first slot is read | Supply maxima |
| B6 | Command users (remap tail) | A teammate's commands act as the main player (ownership, requirements, spending) and select into the teammate's own selection | Ownership, resources, selections |
| B7 | `next_active_player_id` (tests `is_multiplayer` itself) | Walks the main-player table: only main players get Melee.trg, count as opponents and are resolved | Triggers, victory |
| B8 | `eliminate_defeated_player(p)` | Every slot whose force (player info +0x0A) is p's: a human becomes 0x0A, a computer 0x0B; then p's own units go to player 11. p need not be a main player, and an empty slot has a force too | Slot types, unit owners |
| B9 | Departure in shared control (A1, section 3.5) | Live: the leaver's force is counted after the leaver is marked left; with nobody connected the **team's main player** (`net_player_to_game`) is marked, so the team is eliminated. On the replay side the player it marks is the **force byte** of the command user, not the player (3.5): live and playback part at a shared control departure | Which slot is eliminated, result bytes |
| B10 | Capture the Flag beacons (`initialize_game_victory_triggers`) | One beacon per team at the main player | CTF only |

### 2.3 Rarer paths (Use Map Settings triggers)

| # | Where | Flag | Stock playback | Live | Synced effect |
|---|---|---|---|---|---|
| C1 | `trigger_action_transmission` and Center View | `is_multiplayer` | A wait with no end for the trigger's player; only the **local** player's (`local_player_id`: the first open slot of the playing client's lobby, `sprites.md` 8.3) is ended, by the portrait's wall-clock timer or the screen scroll's arrival | Transmission waits its duration; Center View completes | Trigger waits and phase (`map-settings.md` 5) |
| C2 | Trigger pause and unpause actions | `is_multiplayer` | Pause the game, and the replay with it (`set_replay_paused`); `step_triggers` still runs and its waits tick, but the leaderboard, elapsed seconds and countdown skip | Ignored | Countdown, elapsed seconds, trigger phase |
| C3 | `cancel_current_trigger_wait` | `is_multiplayer` | **Viewer input** may cancel the local player's wait and set the trigger timer to 1 | Never | Trigger phase |
| C4 | The trigger wait's elapsed ticks (`get_current_game_speed_frame_delay`) | `is_replay` | The **viewer's** speed setting's frame time divided by the replay speed multiplier (`apply_replay_speed`); witnessed at 16x, 2 ms. ShieldBattery playback counts as live (section 3.2 item 6) | The lobby speed's frame time, or a game name's speed tag's | Wait timers, trigger phase (`map-settings.md` 6) |

### 2.4 Local only (no synced effect)

The pylon aura's hidden flag (`power.md`), the hallucination draw mode, fog sprites (they follow
the viewer's vision and use the sprite and image pools: counted, not compared), the lone doodad
mask with "show entire map", the initial camera, and the UI notices keyed on
`!is_replay && owner == local_player_id`. The result-check timer (`trigger_result_check_timer`) is
the client's end-of-game dialog clock: Victory, Defeat and Draw set it to 45 (1 while a trigger
pauses the game), and so does `update_trigger_victory_states` when it defeats `local_player_id`
because another player won. Only outside a replay does `step_triggers` count it down, reloading 45
at 0 and opening the victory or defeat dialog from the local player's result; nothing synced reads
it. A replay's dumps hold it as written, which the engine models with the replay's local player;
live, each client has its own, and the engine neither counts it down nor writes the local player's
forced defeat. The `game_frame_count` reads inside simulation code are integrity checks and change
nothing.

## 3. ShieldBattery

Read in `shieldbattery/game/src` and `broodrep/src/shieldbattery.rs`.

### 3.1 The `Sbat` section

Appended to the replay file after the game writes it (`replay.rs` `add_shieldbattery_data`):
format version, exe build, ShieldBattery version, **`team_game_main_players` (`u8[4]`, read from
game +0xDC when the replay closes; `[0, 0, 0, 0]` means "not a shared control game", 0xFF an absent
team)**, **`starting_races` (`u8[12]`, game +0xD0)**, the game id, user ids, and from later
formats the game logic version, the disabled logic fixes and the random picks. On read, a main
player of 8 or more other than 0xFF clears the whole table.

### 3.2 Playback

ShieldBattery plays a replay **with `is_multiplayer` set for the whole replay**:
`remaining_game_init` (`bw_scr.rs`, about line 5406) writes it for every game it runs, and
`game_state.rs` (about line 331) runs it for replays too, through a one-player local Storm
session and the multiplayer lobby path (`create_lobby`, `init_network_player_info`,
`ready_lobby_for_start`). So **ShieldBattery playback takes every `is_multiplayer` branch of
section 2, not only the shared control path**, and every `is_replay` branch on its replay side.

On top of the flag:

1. **Shared control init.** A hook just before `init_unit_data` (`game_thread.rs`
   `before_init_unit_data`, about line 1048): when `team_game_main_players` is not `[0, 0, 0, 0]`,
   it writes game +0xDC and game +0xD0 from `Sbat` and recomputes every supply maximum with
   `team_game_max_supplies`. Its comment says the game has computed team supplies already by then:
   with the flag set the shared control init runs, but from values a replay cannot rebuild, so the
   three are overwritten. `team_game_max_supplies` is the rule of B5: `max(1, count) * 400` per race
   for each main player, 0 for everyone else, 4, 3 or 2 players per team, and the third team of a
   three-team game counting its first slot again. It agrees with `count_team_race_slots` as read.
2. **Command routing** (B6, A9): ShieldBattery replaces `step_replay_commands` with its own
   `process_replay_commands`, which sets `command_user` to the team's main player for game
   types 0x0B to 0x0D.
3. **Leave Game** (A1): a replayed Leave Game sets the trigger timer to 1, as the live path does.
4. **Senders.** `process_replay_commands` runs a command only if `unique_player_for_storm` finds
   its sender's Storm id among `players[0..8]` and `players[12..16]`. A replay restores its
   header's twelve records into slots 0 to 11, and an observer's record (slot id 0x80 and up) is
   past slot 7 in every ShieldBattery replay of the corpus (5 have one), so an observer's commands
   are dropped whole: its Leave Game neither runs nor sets the trigger timer. Witnessed: soak #882
   (`sbobs-f0`), whose observer leaves at frame 6 and whose trigger timer then keeps the phase it
   had. Under stock dispatch the engine runs such a command as the record's slot id
   (`commands.md` 1.1).
5. **Reader.** The replacement `step_replay_commands` (`game_thread.rs`) reads each record itself
   and keeps no static batch buffers, so a held batch past 512 bytes runs whole where stock
   playback runs its tail from stale buffers (`commands.md` 1.1), and a section's trailing
   fragment never runs. The engine decodes the stream with the reader of its dispatch
   (`LoadedReplay::commands`). Two more differences are read from its code and not built, since
   no ShieldBattery replay at hand shows either: the loop runs every record whose tag is at or
   before the counter in one step, where the engine runs a lagging batch one per step, and it
   hands the end of the replay to the stock function only once no command data remains.
6. **Trigger waits** (C4). A hook at the entry of `step_triggers` (`replay_playback.rs`
   `trigger_step_elapsed_ms`) passes a replay's trigger step the frame time the game was played
   at in place of the viewer's: the header speed's, or a speed tag's from the header's game name
   for a replay with no `Sbat` section (`map-settings.md` 6). So a replay's waits end on the
   same frames at every replay speed, and on the frames they ended on in the game. It is not a
   logic fix and no replay selects the earlier behavior. The frame time is no part of the
   engine's dispatch: it is the setup's `trigger_frame_ms`, which the loader sets.

### 3.3 What a ShieldBattery shared control replay gives the engine

`team_game_main_players` and `starting_races`, with the header's remapped player table and the
template's team count, are everything B2 to B9 read: the main-player table directly, the races of
each team's lobby block for the starting units and the supply rule, and the force of every slot for
B6 to B8. So **a ShieldBattery shared control replay is enough to run the live shared control start
and command routing**; such a replay without `Sbat` (one recorded outside ShieldBattery) is not,
since its main players were never saved.

The owner's folder holds 54 replays of the shared control types, 45 of them with `Sbat` main
players. The `team11` captures are of one of the other nine: a Battle.net replay with no `Sbat`
section.

### 3.4 Everything else ShieldBattery changes

- **Logic fixes** (ShieldBattery's `replay.rs` `LogicFix`, gated by the replay's
  `game_logic_version` and `disabled_logic_fixes`): order queue limits (from version 1, through
  its replacement of `prepare_issue_order`), the gas worker's unwalkable exit (3), the None unit's
  cost (4), the harvest collision restore (5), the stalled-walk restart (6), the client-only
  sprite pool (7; `sprites.md` 8.2), the unstarted morph's refusal of orders (8;
  `production.md` 1.4) and the command walk over the commanding player's units alone (9;
  `commands.md` 3.7). Playback uses the replay's version and mask; a live
  ShieldBattery game uses the current one. The engine builds each from ShieldBattery's source,
  as its own `LogicFix` (`crates/broodling-core/src/ruleset.rs`). **Two are witnessed, both in
  computer games**: `broodling fixes <dir>` plays every replay with a logic version twice, with
  and without its fixes; over the owner's 2253 human replays (versions 1 to 4 and 6) no state
  digest parts, and that run measured no computer games. The order queue limits act in a
  computer game at version 3: corpus #3404 parts at frame 1499 with them and with the gas
  worker's exit taken away, and does not part without them (`fix3404-f1470`, every frame 1470 to
  1530, all equal). Probed in the human run: the queue limits are reached only by game-inserted
  0x97 orders, which the stock limit also exempts; the harvest restore runs about 1600 times and
  never finds a non-harvest order queued behind; the stalled-walk test sees 12 candidates, none
  held by an attack animation; no gas worker leaves from unwalkable ground. The harvest restore
  is witnessed by `aud-4172-f1905` (frames 1910 to 1911: SCVs sent to a bare geyser with attack
  moves queued behind). The unstarted morph's refusal is witnessed by the scenarios
  `unstarted-morph` and `unstarted-morph-control`, version 8 against 7, and the command walk by
  `owned-units`, `owned-units-control` and `owned-units-shared`, version 9 against 8
  (`docs/scenarios.md`). ShieldBattery hooks the whole 0x97
  body, so the move to the front follows the activation of the head harvest order; moved before
  it, the reset is the order activated, and the worker stays in 0x97 for good.
- **Command filter**, live and playback: commands with a unit tag outside the pool are dropped.
- **Live only**: team-force games' alliances and vision written directly, alliance changes
  disabled by the template, base colors randomized (synced draws), the team-remap backup of
  the map's player types.

### 3.5 A departure in a ShieldBattery shared control replay

`recv_leave_game` calls `handle_game_player_departure(-1, command_user, reason, false)`, and
ShieldBattery's dispatch has set `command_user` to the team's main player (section 3.2 item 2).
On the replay side (`net` −1) the function reads the player info at `command_user` and keeps
its force byte (+0x0A) in the variable the other path overwrites with the player. Under
`is_team_game` it is not overwritten, so:

1. `count_connected_human_players_on_team(force)` counts the slots of that force
   whose type is still human (2) and whose storm id is an active net player
   (`is_active_game_net_player`: below 8 and `net_players[id]` state 1). During
   playback the one active net player is the viewer, at storm id 0. ShieldBattery's replay
   session registers it there (`game_state.rs`: `create_lobby`, whose `init_game_network`
   clears the table, then `init_network_player_info(local, 0, 1, 5)`, whose `init_net_player`
   writes state 1, "almost certainly" at storm id 0), and nothing clears it again. brooddump's
   single-player path has the same entry active (witnessed below). A replay's player table keeps
   the original lobby's storm ids, so the slot with storm id 0 counts as connected while it is
   human. Nothing else synced reads the net players.
2. `mark_trigger_player_dropped` or `_departed` runs with **the force number as the player**:
   that slot's trigger list is cleared, and if its result byte is 0 it is set (2, or 1 for
   reason 0x40000006) and `eliminate_defeated_player` runs on it, which eliminates every slot
   of **that slot's** force (B8).
3. `clear_player_selection(command_user)`: the main player's selection, not the leaver's.

Witnessed in `sbteam-full`, a Team Melee of force 1 (slots 0 and 1, main
0, storm ids 0 and 1) against force 2 (slot 3, main 3, storm id 2), with empty slot 2 in force
1. Slot 3 leaves at 1350: force 2 counts nobody connected and marks player 2, whose force is
1, so slots 0 and 1 become 0x0A; slot 2's result is 2. Slot 1 leaves at 1398: force 1's
storm-0 slot is no longer human, so it marks player 1, result 2. Slot 0 keeps result 0 and its
units, slot 1 keeps its selection, and slot 3 wins (result 3, its list freed by A2).

The count decides `sbteam2-flags` (another position of the corpus, a one-against-one Team Melee:
slot 0 with storm id 0 in force 1, slot 3 in force 2). Both leave at frame 50, slot 0 first: force 1
still holds a connected human, slot 0 itself, so nothing is marked; then slot 3's force 2 marks
player 2, whose force 1 is eliminated (slot 0 becomes 0x0A), and slot 3 wins at 53 with slot 1's
result still 0. Of the owner's shared control replays with `Sbat`, 13 reach such a counted departure
first.

### 3.6 The captures

The captures from before section 4 are of stock playback, so for every ShieldBattery replay
among them the engine reproduces a playback ShieldBattery itself does not do; they stay
enrolled as stock. Of the fourteen games that match to their end, ten are ShieldBattery replays with `Sbat` (Pole Star, Anthem, Dragon's Lair, the
Fighting Spirit 2v2, the seven-player free for all, and the `tvz`, `pvt`, `pvz`, `ptz` and
`pvp` games; game logic version 3 for the first seven, 6 with fix bit 0 disabled for the last
three), and four are not (`mix`, `tvp`, `tvt` and `tvz2`; nor are `team11`, `tvb6` and `ffa8`).
For the ten, the faithful ShieldBattery result differs from the witnessed one wherever section 2
reads `is_multiplayer` (A2 at a victory, A10, A11) and wherever a logic fix of their version is
on. Each of the ten also has a ShieldBattery-mode capture of its ending, enrolled in that mode
and matched to its last frame: `polestar-sb-f14495`, `anthem-sb-f14195`, and `<game>-sb-end` (the
last 120 frames) for the other eight.

## 4. A witness for the other side

brooddump starts a replay on the stock single-player path (`is_replay` set, `select_map_entry`
with no lobby, `init_game_network(0)`), so `is_multiplayer` stays 0. With
`BROODDUMP_SB_PLAYBACK=1` (`tools/capture.ps1 -SbPlayback`, which records `sb-playback` in the
capture's `mode` file) it plays a replay as ShieldBattery does:

1. `is_multiplayer` is set on entry to `init_unit_data`, and stays set.
2. There, when `Sbat` has main players (any of the four not 0, whatever the template's teams),
   game +0xDC, game +0xD0 and the supply maxima are written as section 3.2 item 1 does. With no
   teams in the template every maximum becomes 0; ShieldBattery saves four zeros from such a
   game, and the engine marks a replay that has main players and no teams.
3. A replayed command of a shared-control game runs as its team's main player; a replayed Leave
   Game sets the trigger timer to 1; a replayed command runs with the turn count at frame + 1
   (section 3.2).
4. ShieldBattery's logic fixes, each by the replay's game logic version and disabled mask, and
   the replay-playback part of its command filter (section 3.4). Which were active is written
   to `dumps/sb-playback.txt` in the capture.
5. In a shared control game the trigger-active flags are rewritten as the walk with the flag set
   gives them (section 4.1). Without the rewrite a capture has the slots' flags instead ({0, 1,
   3} in `sbteam`, where ShieldBattery has {0}).
6. ShieldBattery's replay reader in place of SC:R's (section 3.2 item 5), which
   `dumps/sb-playback.txt` records as `replay_reader=shieldbattery`. The oracle decodes a
   capture's commands with the reader of its mode. A ShieldBattery playback capture without
   that line was made under SC:R's reader, and stands only because its replay decodes the same
   under both.

### 4.1 Why the flag is set at `init_unit_data`

ShieldBattery has the flag set from the start of the process. In `init_game` (read in the 32-bit
build; the 64-bit one is obfuscated) the flag first chooses the seed: clear, a replay takes
`set_game_random_seed(header seed)`; set, single-player set-up and the seed are skipped and the
game keeps the seed a lobby's `0x48` record left. brooddump has no lobby, so a flag set before
that point gives the wrong seed (tried: every state differs from frame 0). Every other reader
between the seed and `init_unit_data`, in order:

| Reader | With the flag set | brooddump |
|---|---|---|
| `copy_replay_players` then `resolve_random_player_races` (`is_team_game`) | Copies each computer slot's race to its force, but only for a slot whose race is still random (`lobby.md` 4.1 pass 2); a replay header holds resolved races, so nothing changes. Its draws are discarded by the reseed | Same state |
| `cache_initial_player_types_and_races` | Not flag-dependent; game +0xD0 holds the header's races in both | Overwritten from `Sbat` (item 2) |
| `finalize_new_game_players` (colors, `remap_players_for_team_game`) | Never runs for a replay, flag or not | Same |
| Local player's race, the allied storm-id mask, the chat recipient, skins, network timing | Local or cosmetic | Absent; no synced effect |
| `count_team_race_slots`, inside `init_game_map` before `init_unit_data` | Team supply maxima from the unrestored table | Overwritten (item 2), as ShieldBattery overwrites it |
| `initialize_trigger_runtime` (reached through a table, before `init_unit_data`: brooddump's walk saw the flag clear) | `player_trigger_active_flags` from `next_active_player_id`, which in a shared control game walks the main-player table not yet restored, all zero: only player 0 is flagged | Recomputed the same way at item 2, before the restore (item 5) |

`initialize_starting_units_and_camera`, which creates the shared control start, comes after
`init_unit_data` in `init_game_map`, so it runs with the flag set and the restored table in both.
So for a replay the flag at `init_unit_data` gives ShieldBattery's synced state. If a future
reader is found, the point to set it instead is on return from `copy_replay_players`: replay-only,
after the seed is read.

### 4.2 What the flag changes, witnessed

Captures of the same frames in both modes, compared with
`crates/broodling-oracle/tests/mode_diff.rs`:

| Window | What differs from stock |
|---|---|
| Pole Star, init to frame 400, and frames 4395 to 4600 | nothing |
| Pole Star, frames 14495 to 14575 (a leave, then the victory) | the trigger timer from the leave (A1), so the trigger phase, the victory frame (14531 against 14542), the winner's trigger list freed (A2), and the unit-count caches |
| Anthem, frames 14195 to 14273 (a leave, then the victory) | the same, victory at 14229 against 14232 |
| A ShieldBattery Team Melee replay, `init` and both early steps | the shared control start (B2 to B7): main players `[0, 3]`, one base per team, other teammates owning nothing, no triggers for them |
| The same replay, frames 1300 to 1400 (`sbteam-full`: both leaves, then the victory) | section 3.5: the empty slot 2 and slot 1 marked, the whole of force 1 eliminated by the first leave of the other team, no unit changing owner, the leaver's own selection kept |
| Another Team Melee, frames 40 to 130 (`sbteam2-flags`: two leaves in one frame) | section 3.5: the first leaver's force still holds the storm-0 human, so nothing is marked; the second marks its force byte |

### 4.3 Selection circles

In a ShieldBattery-mode capture of a shared control game a teammate's selection gives the capturing
viewer a dashed selection circle (`add_shared_team_selection_visual`, behind
`is_team_game`, for a teammate of `local_unique_player_id`). The circle comes from a fixed pool
of 80 outside the image pool (`init_images`) and sits in the sprite's image list, so the snapshot
passes it (`snapshot::unsynced`). It runs iscript 0x121 and nothing in the simulation reads it:
local only.

## 5. The engine's modes

The engine mirrors the binary's two tests rather than naming consumers. `GameSetup`
(`crates/broodling-core/src/setup.rs`) carries:

- `source: GameSource`: `Replay` for every game started from a replay, which is the binary's
  `is_replay`, and `Live` otherwise.
- `multiplayer: bool`, the binary's `is_multiplayer`.
- `shared_control: Option<SharedControl>`, the main-player table and the starting races, from
  `Sbat` (or from a live lobby).
- `dispatch: Dispatch`, `Stock` or `ShieldBattery`: whether a replayed command acts as its own
  slot (stock) or as its team's main player, whether a replayed Leave Game resets the trigger
  timer, whether an observer's commands are dropped, and whether a held batch past 512 bytes
  marks the run (section 3.2 items 2 to 5).
- `logic: LogicVersion`, the ShieldBattery logic version and disabled fixes, which the ruleset
  resolves into the active `LogicFix`es (`subsystems.md`, Later goals).

The three modes are then:

| Mode | `source` | `multiplayer` | `shared_control` | `dispatch` | `logic` |
|---|---|---|---|---|---|
| Stock playback | `Replay` | false | none | Stock | stock rules |
| ShieldBattery playback | `Replay` | true | from `Sbat` when it has main players | ShieldBattery | the replay's version and mask |
| Live (relay) | `Live` | true | from the lobby | not used: `LiveGame` takes the command users from its net player tables | the game's version |

`broodling-load` chooses: a replay with an `Sbat` section loads as **ShieldBattery playback**, any
other as stock playback. That is the faithful result for a ShieldBattery replay, team or not, and
for a ShieldBattery shared control replay it is the only one that plays the game as it was played.
Either way its trigger waits count down as the game was played, which is ShieldBattery's
playback of any replay, unless `LoadOptions::replay_speed` asks for stock playback's count by
the viewer's speed (`map-settings.md` 6).
The oracle tests take each capture's recorded mode (section 4), and the soak reports the two
populations in separate columns. A shared control game (`multiplayer` and a team count) plays B4 to
B9: the shared control start (`crates/broodling-core/src/start/shared_control.rs`), the main
players' supply maxima, the two command users (`command/exec.rs`), the main-player trigger walk,
the elimination of a whole force and the departure of section 3.5.
