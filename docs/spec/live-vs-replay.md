# Live games, stock playback and ShieldBattery playback

The 13515 simulation does not behave the same in a live game and in a replay of that game. Every
capture this project has is of **stock playback**: brooddump plays the replay in an unmodified
client. This spec inventories every place the difference reaches synced state, says which of the
game's own two flags each one reads, and proposes how the engine chooses between them.

Marking as elsewhere: **read** means read in the 13515 binary (64-bit addresses), or in
ShieldBattery's source for section 3; *(inferred)* marks a conclusion; **witnessed** marks a claim
a capture backs.

## 1. The two flags and three modes

The binary tells the cases apart with two flags:

| Flag | Address | Set by |
|---|---|---|
| `is_replay` | dword | `set_replay_mode`, from `select_map_entry`: true for a replay entry |
| `is_multiplayer` | byte | the network game set-up (no direct xref; written through indirect code). ShieldBattery writes it for every game it runs, replays included (section 3) |

Three combinations occur in practice:

| Mode | `is_replay` | `is_multiplayer` | Who | Witnessed |
|---|---|---|---|---|
| **Stock playback** | 1 | 0 | an unmodified client watching a replay; brooddump; **the engine today** | every capture |
| **ShieldBattery playback** | 1 | 1 | ShieldBattery watching a replay, with its init and dispatch changes (section 3) | none |
| **Live** | 0 | 1 | the game as played; the relay | none |

The local player, the viewer's vision and the viewer's Battle.net session are a third kind of
input: they differ between clients and between viewers, and section 2 marks where they reach the
simulation.

## 2. Inventory

Ordered by how much of a typical replay each touches. "Flag" is what the code tests; the three
mode columns follow from it, except where ShieldBattery overrides the stock code (marked SB).

### 2.1 Every game

| # | Where | Flag | Stock playback (engine today) | Live | ShieldBattery playback | Synced effect | Status |
|---|---|---|---|---|---|---|---|
| A1 | `handle_game_player_departure` (branch) | `is_replay` | Reached only from `recv_leave_game` with net −1: result byte 2, trigger timer untouched | Player from the net id; `schedule_trigger_execution_immediate` sets the trigger timer to 1; reason 0x40000006 gives result 1 (`mark_trigger_player_departed`); `+0x2C72[net]` = 1 on a drop | As stock, except that SB's own dispatcher sets the trigger timer to 1 on a replayed Leave Game (SB) | Trigger phase (so victory and elimination frames); result byte 1 vs 2; `+0xF1` storm player count | Read; stock side witnessed (`polestar-f14495` 14528) |
| A2 | `update_trigger_victory_states` | `is_multiplayer` | Every trigger list kept | A player whose per-run state is not 0 or 4 loses its list | As live | Trigger lists, so later Defeat runs and unit-count cache copies | Read; stock side witnessed (`death.md` 1.10) |
| A3 | Selection-history stamps (`record_selection_history_snapshot`) read `game_frame_count` | neither: network turns | One turn per frame: the stamp reads frame + 1 | One increment per network turn; turns run during a pause | As stock (SB stamps frame + 1) | Which history group a snapshot overwrites, when two fall in one paused frame *(inferred)* | Read; stock side witnessed (`commands.md` 3.6) |
| A4 | Shared vision: `can_change_shared_vision_between_players` | `is_replay` | Always accepted | Observer, template, tournament and matchmaker tests; one refusal drops the command | As stock | Vision word `+0xFC`, only if a refused command was recorded *(inferred: it is not)* | Read; stock side witnessed (`pvt-long` 10580) |
| A5 | Alliance: `alliances_allowed` in `recv_alliance` | neither: the **viewer's** matchmaker session | Accepted (the viewer has no session) | Refused in a matchmade game | As stock | Alliances `+0xE544`, only for a matchmade game that recorded an alliance command | Read; stock side witnessed (`ffa7-long` 1237) |
| A6 | Version gates: `check_order_supply_available`, `active_order_can_bypass_queue_limits`, `check_unit_requirements` | `is_replay` (a live game has no `BFIX`/`GCFG`) *(inferred)* | The replay's `BFIX`, `GCFG` and build (`subsystems.md`, version gates) | Newest rules | As stock, but SB replaces `prepare_issue_order` and gates its own logic fixes (section 3.4) | Which orders may queue | Read; witnessed on legacy replays (`ffa8-*`) |
| A7 | Game start (`game_loop`) | `is_replay` | Seed, players, map and pool limits (`LMTS`) from the replay | Lobby: random races, colours, slots, start order; seed from the `0x48` record; default or EUD pool tables | As stock for the header; then the SB init of section 3.2 | None if the reseed holds and `LMTS` matches | Read; stock side witnessed (frame 0 of every capture) |
| A8 | Brood War flag (game +0x10350) | neither: the client's own flag | The viewer's | The creator's | The viewer's | Every Brood War rule | Read; not witnessed |
| A9 | Command dispatch: `step_replay_commands` vs `process_received_game_commands` | `is_replay` | `command_user` = `unique_command_user` = the record's own slot; one command per call | `command_user` = `game_player_id_for_net_player` (the team's main player in a team game); `unique_command_user` = the issuer's slot; a whole turn per call | SB's own `process_replay_commands`: `command_user` = the team's main player for game types 0x0B to 0x0D, else the slot; unique = the slot (SB) | Melee: none. Team games: who owns and spends | Read |
| A10 | Pause 0x10/0x11, game speed 0x0F | `is_multiplayer` | Never recorded; 0x0F sets the replay speed | Pause freezes frames; 0x0F ignored | As live | Only A3 | Read |
| A11 | Cheat 0x12: `apply_cheat_flags_and_grant_resources` | `is_multiplayer` | Applied when the template enables cheats | Ignored | As live | Resources, upgrades, `cheat_flags` | Read; never in stock melee |

### 2.2 Team games (Team Melee 0x0B, Team Free For All 0x0C, Team Capture the Flag 0x0D)

All of these sit behind `is_team_game` = `is_multiplayer` and the template team
count (`num_teams`, template +0x10, header 0x91) not 0. Under stock playback none runs, and a
team game plays as melee with every human slot its own player (`game-start.md` 3.1 step 5;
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
| B8 | `eliminate_defeated_player` | Every slot of the team's force changes type; the main player's units go to player 11 | Slot types |
| B9 | Departure team branch (A1) | The team is eliminated only when no connected human remains on it | Elimination timing |
| B10 | Capture the Flag beacons (`initialize_game_victory_triggers`) | One beacon per team at the main player | CTF only |

### 2.3 Rarer paths (Use Map Settings triggers)

| # | Where | Flag | Stock playback | Live | Synced effect |
|---|---|---|---|---|---|
| C1 | `trigger_action_transmission` | `is_multiplayer` *(inferred)* | Waits with no timeout until the **local** portrait finishes | Waits its duration | Trigger waits and phase |
| C2 | Trigger pause and unpause actions | `is_multiplayer` | Pause the game: `step_triggers` and its countdowns skip | Ignored | Countdown, elapsed seconds, trigger phase |
| C3 | `cancel_current_trigger_wait` | `is_multiplayer` | **Viewer input** may cancel the local player's wait and set the trigger timer to 1 | Never | Trigger phase |
| C4 | The trigger wait's elapsed ticks | game speed | Playback speed *(open)* | Game speed *(open)* | Wait timers |

### 2.4 Local only (no synced effect)

The pylon aura's hidden flag (`power.md`), the hallucination draw mode, fog sprites (they follow
the viewer's vision and use the sprite and image pools: counted, not compared), the lone doodad
mask with "show entire map", the initial camera, and the UI notices keyed on
`!is_replay && owner == local_player_id`. The `game_frame_count` reads inside simulation code
are integrity checks and change nothing.

## 3. ShieldBattery

Read in `shieldbattery/game/src` and `broodrep/src/shieldbattery.rs`.

### 3.1 The `Sbat` section

Appended to the replay file after the game writes it (`replay.rs` `add_shieldbattery_data`):
format version, exe build, ShieldBattery version, **`team_game_main_players` (`u8[4]`, read from
game +0xDC when the replay closes; `[0, 0, 0, 0]` means "not a team game", 0xFF an absent
team)**, **`starting_races` (`u8[12]`, game +0xD0)**, the game id, user ids, and from later
formats the game logic version, the disabled logic fixes and the random picks. On read, a main
player of 8 or more other than 0xFF clears the whole table.

### 3.2 Playback

ShieldBattery plays a replay **with `is_multiplayer` set for the whole replay**:
`remaining_game_init` (`bw_scr.rs`, about line 5406) writes it for every game it runs, and
`game_state.rs` (about line 331) runs it for replays too, through a one-player local Storm
session and the multiplayer lobby path (`create_lobby`, `init_network_player_info`,
`ready_lobby_for_start`). So **ShieldBattery playback takes every `is_multiplayer` branch of
section 2, not only the team path**, and every `is_replay` branch on its replay side.

On top of the flag:

1. **Team init.** A hook just before `init_unit_data` (`game_thread.rs` `before_init_unit_data`,
   about line 1048): when `team_game_main_players` is not `[0, 0, 0, 0]`, it writes game +0xDC
   and game +0xD0 from `Sbat` and recomputes every supply maximum with `team_game_max_supplies`.
   Its comment says the game has computed team supplies already by then: with the flag set the
   team init runs, but from values a replay cannot rebuild, so the three are overwritten.
   `team_game_max_supplies` is the rule of B5: `max(1, count) * 400` per race for each main
   player, 0 for everyone else, 4, 3 or 2 players per team, and the third team of a three-team
   game counting its first slot again. It agrees with `count_team_race_slots` as read.
2. **Command routing** (B6, A9): ShieldBattery replaces `step_replay_commands` with its own
   `process_replay_commands`, which sets `command_user` to the team's main player for game
   types 0x0B to 0x0D.
3. **Leave Game** (A1): a replayed Leave Game sets the trigger timer to 1, as the live path does.

### 3.3 What a ShieldBattery team replay gives the engine

`team_game_main_players` and `starting_races`, with the header's remapped player table and the
template's team count, are everything B2 to B9 read: the main-player table directly, the races
of each team's lobby block for the starting units and the supply rule, and the force of every
slot for B6 to B8. So **a ShieldBattery team replay is enough to run the live team start and
team control**; a team replay without `Sbat` (one recorded outside ShieldBattery) is not, since
its main players were never saved.

The owner's folder holds 54 team-type replays, 45 of them with `Sbat` main players. The
`team11` captures are of one of the other nine: a Battle.net replay with no `Sbat` section.

### 3.4 Everything else ShieldBattery changes

- **Logic fixes** (`replay.rs` `LogicFix`, gated by the replay's `game_logic_version` and
  `disabled_logic_fixes`): order queue limits (from version 1, through its replacement of
  `prepare_issue_order`), the gas worker's unwalkable exit (3), the None unit's cost (4), the
  harvest collision restore (5) and the stalled-walk restart (6). Playback uses the replay's
  version and mask; a live ShieldBattery game uses the current one.
- **Command filter**, live and playback: commands with a unit tag outside the pool are dropped.
- **Live only**: team-force games' alliances and vision written directly, alliance changes
  disabled by the template, base colours randomised (synced draws), the team-remap backup of
  the map's player types.

### 3.5 The captures

All captures are of stock playback, so for every ShieldBattery replay among them the engine
reproduces a playback ShieldBattery itself does not do. Of the fourteen games that match to
their end, ten are ShieldBattery replays with `Sbat` (Pole Star, Anthem, Dragon's Lair, the
Fighting Spirit 2v2, the seven-player free for all, and the `tvz`, `pvt`, `pvz`, `ptz` and
`pvp` games; game logic version 3 for the first seven, 6 with fix bit 0 disabled for the last
three), and four are not (`mix`, `tvp`, `tvt` and `tvz2`; nor are `team11`, `tvb6` and `ffa8`).
For the ten, the faithful ShieldBattery result differs from the witnessed one wherever section 2
reads `is_multiplayer` (A2 at a victory, A10, A11) and wherever a logic fix of their version is
on.

## 4. A witness for the other side

brooddump starts a replay on the stock single-player path (`is_replay` set, `select_map_entry`
with no lobby, `init_game_network(0)`), so `is_multiplayer` stays 0. Reproducing ShieldBattery
playback behind an option takes, from the ShieldBattery source:

1. Read `Sbat` from the replay before launch.
2. Set `is_multiplayer` to 1. ShieldBattery sets it right after `choose_snp` and builds a
   multiplayer lobby and a one-player Storm session around it; brooddump has neither, and
   `select_map_entry` without a lobby or the Storm turn receive may not survive the flag.
   Cheapest to try first: write the flag later, on entry to brooddump's existing `init_game`
   hook, which is after the lobby and network set-up and before `init_unit_data`. If the turn
   loop then stalls, answer the turn receive as ready in replay mode; porting ShieldBattery's
   lobby creation is the last resort.
3. Hook `init_unit_data` (`init_units`, already resolved by brooddump's analysis) and, when the
   main players are set, write game +0xDC, game +0xD0 and the supply maxima as section 3.2 does.
4. Route team commands as section 3.2 item 2, by hooking `step_replay_commands` (already
   resolved) or `process_game_commands`.

Step 2 alone, on any existing capture, gives a second witness of every `is_multiplayer` branch
in section 2 for the same replay; steps 3 and 4 add the team path, on one of the 45
ShieldBattery team replays. It is feasible; whether the flag survives brooddump's launch path is
the one unknown, and it is answered by trying step 2 first.

## 5. Proposal

The engine mirrors the binary's two tests rather than naming consumers. `GameSetup` gains:

- `replay: bool`, the binary's `is_replay`: true for every game started from a replay.
- `multiplayer: bool`, the binary's `is_multiplayer`.
- `team: Option<TeamInit>`, the main-player table and the starting races, from `Sbat` (or from
  a live lobby).
- `dispatch: Dispatch`, `Stock` or `ShieldBattery`: whether a replayed command acts as its own
  slot (stock) or as its team's main player, and whether a replayed Leave Game resets the
  trigger timer (section 3.2 items 2 and 3).
- `logic: LogicVersion`, the ShieldBattery logic version and disabled fixes (already a
  `Ruleset` concern, `subsystems.md` later goals).

The three modes are then:

| Mode | `replay` | `multiplayer` | `team` | `dispatch` | `logic` |
|---|---|---|---|---|---|
| Stock playback | true | false | none | Stock | stock rules |
| ShieldBattery playback | true | true | from `Sbat` when it has main players | ShieldBattery | the replay's version and mask |
| Live (relay) | false | true | from the lobby | not used: commands come per net player | the game's version |

`broodling-load` chooses: a replay with an `Sbat` section loads as **ShieldBattery playback**,
any other as stock playback. That is the faithful result for a ShieldBattery replay, team or
not, and for a ShieldBattery team replay it is the only one that plays the game as it was
played. The oracle tests set stock playback explicitly, since every capture is of it, until
brooddump's option (section 4) gives ShieldBattery-mode captures. Until the logic fixes are
built, a ShieldBattery replay whose version turns one on reports the run inexact at the first
place the fix would act, not silently.
