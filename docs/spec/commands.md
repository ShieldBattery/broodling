# Commands and selection

Player commands are the only input to the simulation after game start. This spec covers how a
command stream becomes calls into the simulation:

- where in a frame commands run, and in what order;
- the command table: ids, lengths and handlers;
- the per-player selection and hotkey state the commands act on;
- how each order-issuing command picks units, validates them and works out each unit's target.

It stops at "this unit is given order X with target Y, queued or not". The order queue and the
order bodies belong to `orders.md`.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*. Rows marked "summary" were read by a delegated pass at the level given and not
re-checked line by line. Addresses are for that executable and
function names are the Binary Ninja database's. Ids are hex as the game uses them: commands are
bytes, orders are `u8`, unit types are `u16`.

**Witnessed** by `crates/broodling-oracle/tests/opening.rs`, which plays the commands of a Pole
Star replay (two captures, runA and runB) through the engine and compares the full state after
the object step and after the trigger step of every frame 96 to 104 (36 points):

- the timing rule of 1.1 (a batch tagged F runs before the counter goes from F to F + 1), over
  the replay's first 104 frames, including two players' batches;
- Select (3.2): single units of the player's own, a single non-owned mineral field in slot 0, and
  groups of four workers with their history snapshot (3.6);
- Hotkey assign (3.5, groups 1 and 3); recall is not in these frames;
- Right click (4.2) with no target (the Move path through group movement, 4.1) and on mineral
  fields (the worker resolver, 0x55), for SCVs (action 5) and Probes (action 4);
- Train (4.4): the reservation, the immediate spend and secondary order 0x26;
- the per-player selections, all 144 hotkey groups and the history stamps, at all 36 points.

Other rules cite their own witnesses where they are stated. Beyond those, the whole-replay
captures that `crates/broodling-oracle/tests/replay_run.rs` matches to their last dump
(`polestar-long`, `tvz-long`, `ffa7-long` and the rest) carry the commands of ordinary play.

## 1. Contract

### 1.1 Execution model

**Replay** (`step_replay_commands`). Each loop iteration of `step_game_logic` runs these
steps in order:

1. replay commands;
2. the network turn (`advance_turn_timer_and_step_network`);
3. if the game is paused, the rest of the iteration is skipped;
4. otherwise the frame counter (`game+0x14c`) is incremented and the object step and triggers run.

The replay command step:

1. If the frame counter `F` (`u32`, compared signed) is at or past the replay's end frame, the
   replay ends and nothing runs.
2. Batches are read with `read_replay_command_data`. A batch is every consecutive
   on-disk record with the same frame tag; the writer splits a frame into records of under 255
   bytes (`add_to_replay_data`). After a record, while bytes remain, the reader
   peeks the next `u32` as the following tag and stops the batch when it differs. A section can
   end in a fragment shorter than a record header (one build-13515 replay ends in the three bytes
   of a LeaveGame with no header). It is read as a batch only on a step whose frame is past the
   last full batch's, so it is inert when that batch is at or past the frame before the replay's
   end; otherwise its tag and size are not in the file, and the engine cannot know them.
   `broodling-load` drops an inert fragment and refuses any other. ShieldBattery's reader runs
   no fragment (`live-vs-replay.md` 3.2 item 5), so under it every fragment is dropped.
3. **At most one batch is read per step.** The reader keeps the next batch's frame `N`, which
   starts as -1 (`reset_replay_command_state`).
   - When `F > N`, the next batch is read.
   - If its tag is `<= F`, it runs now.
   - Otherwise it is held and runs on the step where `F == N`.
   - Tags are increasing in any replay the game wrote. If a tag lags the counter, its batch runs
     late, one batch per step.
4. Inside a batch, commands run **in file order**. Each record is `user: u8` then the command,
   with the command's length from `game_command_length` (section 2.1).
5. For each command, `user` is matched against the storm id field (+4) of the replay's player
   table: 12 player entries, then 4 observer entries (ids 0x80 to 0x83), each 0x24 bytes. The
   first match sets both `command_user` and `unique_command_user` to that entry's first `u32`. A
   command with no match is skipped; the following commands still run.
6. Each command is passed to `process_commands` **on its own**, with exactly its own
   length and `player = 1`.
7. The RNG is enabled for the whole batch and disabled after it. `command_user` is then restored
   to the local player.

**Held batches over 512 bytes.** Each call builds its batch descriptor afresh over static
buffers: 512 bytes of command data and 512 `u32` lengths directly
after it, with the user bytes in a table of 524 just before.
`read_replay_command_data` copies each command's bytes and length there, until a record whose
size plus the data read so far is 512 or more: before that record the batch moves to a heap copy
(the data and the length table regrown together), and the rest is written there. The heap copy
is freed when the call returns. A batch that runs in the call that read it runs
whole. A **held** batch runs on a later call, from a descriptor over the static buffers again: the
commands before the moving record are intact, and each later one runs as its own user with
whatever length an earlier batch left at its index, over whatever bytes earlier batches left at
the running offset (`process_commands` with length 0 does nothing). Only batches past 512 bytes
move. A cheat client spamming one-byte commands writes them, and so can a game of many players
whose opening commands land on one frame.

What the reader runs past the moving record is not the game that was played, which ran every
command of the batch. The engine does not follow it. Under stock playback `broodling-load`
decodes such a batch whole and puts a marker before the moving record's commands
(`Command::StaleBatch`), which marks the run inexact on the step the batch runs. Only the
comparison with a capture of stock playback follows the buffers (`broodling-oracle`, `stale.rs`),
because the capture holds what the reader ran; a held batch with more commands than that model
follows cannot be compared.

ShieldBattery playback reads with ShieldBattery's own reader, which keeps no static buffers
(`live-vs-replay.md` 3.2 item 5): a held batch runs whole and the run stays exact. brooddump
runs that reader in its ShieldBattery playback (`live-vs-replay.md` 4), so a capture is decoded
with the reader of its mode.

Witnessed in ShieldBattery playback by `sbreader-long` (ShieldBattery game
`01a1ffbc-8892-7412-b6cf-43dc7cbd9bed`, eight players, exact from frame 0 to its end): its frame
10 batch, 643 bytes in three records and held, runs all 60 of its commands.

The buffers are witnessed by `cancel-f590` (a build-10145 TvZ, soak #4, by a cheat client, every frame 590 to
620 chained from frame 0): from frame 595, 300 Cancel Morph commands on a Supply Depot under
construction in batches of three records; the third record moves each batch, and in the batches
that are held (a frame after one with no commands) its 116 cancels are dropped, so each such
frame refunds 184 times, not 300. And by `restore-f22690`, exact from frame 0 across the rest:
at frame 2314 a held batch's last three commands, a queued order, a Select and a Hotkey recall,
run as the batch two frames before left them: the same queued order, then that batch's Hotkey
recall in place of the Select, then nothing (a zero length).

**Live game** (`process_received_game_commands`, called from `step_network`):

- Storm ids are walked **7 down to 0**. Observer storm ids are not walked, so an observer's turn
  data is never executed.
- A player runs only if its net flags have 0x20000 (turn received). For that player:
  - `command_user` = `game_player_id_for_net_player(storm id)`;
  - `unique_command_user` = `unique_player_id_for_net_player(storm id)`;
  - the player's whole turn buffer goes to `process_commands` in one call, with `player = 0`.
- After each player, a live game requires exactly one sync command (0x05 or 0x37) to have been
  counted in that block. Otherwise the player is flagged as desynced. This has no simulation
  effect.
- The RNG is enabled for all players' blocks together.

So within one frame, live order is "storm 7 to 0, each player's block in send order". A replay
records each command at the moment it runs, tagged with the current frame counter. Replay file
order is therefore exactly the live execution order.

**Inside `process_commands`**, a loop over the buffer:

1. While playing back a replay (`is_replay`) and called from the network path
   (`player == 0`), only ids 0x05, 0x08, 0x10, 0x11, 0x37, 0x55, 0x56 and 0x5d are dispatched. These
   are the viewer's own keep-alive, pause and speed commands. Any other id is skipped by its
   table length.
2. Otherwise the id is dispatched through the jump table.
3. **Malformed input ends the call.** An id below 5 or above 0x69, an id with no handler (section
   2.1), or a length check that goes negative returns from `process_commands` at once.
   - Live: **the rest of that player's turn is dropped.**
   - Replay: each call holds one command, so only that command is dropped.
4. After each handled command, `add_to_replay_data` records it, unless the game is not recording,
   or the command is ≥ 256 bytes, or its id is one of 0x37, 0x05, 0x06, 0x07, 0x08, 0x10, 0x11,
   0x55, 0x5f, 0x66.

**Command context.** Handlers read two globals:

- `command_user`: the game player id. Ownership tests and requirement checks use it.
- `unique_command_user`: indexes the selection and hotkey arrays.

In a melee game the two are equal. Live, they come from two storm-id maps and differ only in a
shared control game, where `command_user` is the team's main player (`live-play.md` 1); the live
round trip (`live-play.md` 7, witness 1) holds the engine to that against real games.

### 1.2 Live turns and frames

A live game runs network turns on their own clock:

- Each loop iteration subtracts 1000 from `turn_timer_accumulator`. While the accumulator is above
  0, there is no turn.
- Otherwise `step_network` runs. On success it adds `turn_duration_by_speed[speed]`, and the turn
  counter `game_frame_count` goes up by one.
- `recompute_turn_durations` sets the duration per speed:
  - multiplayer: `max(1000, (int)(1e6 / (frame_delay_ms(speed) * turn_rate) + 0.5))`;
  - otherwise, which includes replay playback: 1000.
  - `turn_rate` is `game_data.turn_rate`, taken from 1..24 and otherwise from the storm provider's
    default, capped at 24. Commands 0x5f and 0x66 change it.
- At the fastest speed (42 ms per frame) with a turn rate of 24, a turn runs every frame. With
  lower rates a turn runs every `D / 1000` frames, fractions accumulating.
- If no turn is ready, the accumulator is restored and the game waits: the iteration ends with no
  frame stepped (read in the frame loop's disassembly, `live-play.md` 1).

What matters for the engine: **commands delivered by a turn execute in the frame where that turn
is processed, before that frame's counter increment.** The relay knows which frame that is,
because it is the frame counter at that moment. That is the value a replay records. The latency
between sending and delivery is transport and out of scope.

### 1.3 Pause

Pause (0x10) and resume (0x11) are **never recorded in a replay**. While a live game is paused:

- the frame counter does not advance and no object step or trigger step runs;
- network turns keep running, so other commands (selections, hotkeys, orders) still execute and
  are recorded with the frozen frame tag.

Pause itself is therefore invisible to a replay simulator. The commands issued during the pause
simply appear as a larger batch on one frame. A relay must not step frames while the live game is
paused.

## 2. The command table

### 2.1 Lengths and dispatch

`game_command_length` gives the length of a command in a replay:

- 0x09 to 0x0b: `2 + 2 * count`;
- 0x63 to 0x65: `2 + 4 * count`, where `count` is byte +1;
- anything else: a `u32` table in the executable. -1 there means no length.

The replay reader trusts these lengths, and no replay this build writes holds an id with -1, so
`broodling-load` refuses one (`refusals.md`).

The live dispatcher checks lengths itself:

- fixed lengths, as in the table below;
- 0x09 to 0x0b and 0x63 to 0x65: `2 + k * count` against the bytes left, `k = 2` or `4`;
- 0x06 and 0x07: a 5-byte header plus a NUL-terminated name of up to 28 characters, with
  control characters rejected;
- 0x37: **7 bytes in the dispatcher, 1 in the table.** It is never recorded, so the mismatch is
  harmless.

Every handled id runs its handler with a pointer to the command (byte 0 is the id). All tags are
resolved by `unit_from_unique_id` (5.3 of `kernel.md`, and section 3.1 here).

"Sim" says whether the command can change simulation state in a melee game with only human
players:

- **yes**: it does;
- **no**: UI, network or replay viewer only;
- **leave**: changes player state, see section 4.13.

| Id | Name | Length | Handler | Sim | Notes |
|---|---|---|---|---|---|
| 0x05 | Keep alive | 1 | inline | no | counts as the turn's sync command |
| 0x06 | Save game | 5 + name | `recv_save_game` | no | not recorded |
| 0x07 | Load game | 5 + name | `recv_load_game` | no | not recorded |
| 0x08 | Restart game | 1 | `recv_restart_game` | no | not recorded |
| 0x09 | Select | 2+2n | `recv_select` | yes | 3.2 |
| 0x0a | Shift select | 2+2n | `recv_select_add` | yes | 3.3 |
| 0x0b | Shift deselect | 2+2n | `recv_select_remove` | yes | 3.4 |
| 0x0c | Build | 8 | `recv_build` | yes | 4.5 |
| 0x0d | Shared vision | 3 | `recv_shared_vision_command` | yes | 4.12 |
| 0x0e | Alliance | 5 | `recv_alliance` | yes | 4.12 |
| 0x0f | Game speed | 2 | `recv_game_speed` | no | index ≥ 7 ignored; ignored in multiplayer |
| 0x10 | Pause | 1 | `recv_pause_game` | no | 1.3; spends a pause credit in the game struct |
| 0x11 | Resume | 1 | `recv_resume_game` | no | 1.3 |
| 0x12 | Cheat | 5 | `recv_cheat` | no | ignored unless the template allows cheats, and in multiplayer (4.12) |
| 0x13 | Hotkey | 3 | `recv_hotkey` | yes | 3.5 |
| 0x14 | Right click | 10 | `recv_right_click` | yes | 4.2 |
| 0x15 | Targeted order | 11 | `recv_targeted_order` | yes | 4.3 |
| 0x18 | Cancel construction | 1 | `recv_cancel_build` | yes | 4.9 |
| 0x19 | Cancel morph | 1 | `recv_cancel_morph` | yes | 4.9 |
| 0x1a | Stop | 2 | `recv_stop` | yes | 4.6 |
| 0x1b | Carrier stop | 1 | `recv_carrier_stop` | yes | 4.6 |
| 0x1c | Reaver stop | 1 | `recv_reaver_stop` | yes | 4.6 |
| 0x1d | Order nothing | 1 | `recv_order_nothing` | yes | 4.6 |
| 0x1e | Return cargo | 2 | `recv_return_cargo` | yes | 4.6 |
| 0x1f | Train | 3 | `recv_train` | yes | 4.4 |
| 0x20 | Cancel train | 3 | `recv_cancel_train` | yes | 4.9 |
| 0x21 | Cloak | 2 | `recv_cloak` | yes | 4.7 |
| 0x22 | Decloak | 2 | `recv_decloak` | yes | 4.7 |
| 0x23 | Unit morph | 3 | `recv_unit_morph` | yes | 4.8 |
| 0x25 | Unsiege | 2 | `recv_unsiege` | yes | 4.6 |
| 0x26 | Siege | 2 | `recv_siege` | yes | 4.6 |
| 0x27 | Train fighter | 1 | `recv_train_fighter` | yes | 4.4 |
| 0x28 | Unload all | 2 | `recv_unload_all` | yes | 4.6 |
| 0x29 | Unload | 3 | `recv_unload` | yes | 4.10 |
| 0x2a | Merge archon | 1 | `recv_merge_archon` | yes | 4.11 |
| 0x2b | Hold position | 2 | `recv_hold_position` | yes | 4.6 |
| 0x2c | Burrow | 2 | `recv_burrow` | yes | 4.7 |
| 0x2d | Unburrow | 2 | `recv_unburrow` | yes | 4.7 |
| 0x2e | Cancel nuke | 1 | `recv_cancel_nuke` | yes | 4.9 |
| 0x2f | Lift off | 5 | `recv_lift_off` | yes | 4.7 |
| 0x30 | Research | 2 | `recv_research` | yes | 4.8 |
| 0x31 | Cancel research | 1 | `recv_cancel_research` | yes | 4.9 |
| 0x32 | Upgrade | 2 | `recv_upgrade` | yes | 4.8 |
| 0x33 | Cancel upgrade | 1 | `recv_cancel_upgrade` | yes | 4.9 |
| 0x34 | Cancel addon | 1 | `recv_cancel_addon` | yes | 4.9 |
| 0x35 | Building morph | 3 | `recv_building_morph` | yes | 4.8 |
| 0x36 | Stim | 1 | `recv_stim` | yes | 4.7; draws |
| 0x37 | Sync | 7 | inline | no | checks the native sync value live; not recorded |
| 0x55 | Latency | 2 | `recv_latency` | no | not recorded |
| 0x56 | Replay speed | 10 | unnamed; calls `apply_replay_speed` | no | replay viewer only |
| 0x57 | Leave game | 2 | `recv_leave_game` | leave | acts only in replays (4.13) |
| 0x58 | Minimap ping | 5 | `recv_minimap_ping` | no | |
| 0x5a | Merge dark archon | 1 | `recv_merge_dark_archon` | yes | 4.11 |
| 0x5c | Chat | 82 | `print_text` | no | sender byte at +1, 80 bytes of text |
| 0x5d | Replay seek | 5 | `begin_replay_seek` | no | `u32` frame; replay viewer only |
| 0x5f | Turn rate | 2 | `recv_turn_rate` | no | not recorded |
| 0x60 | Right click (extended) | 12 | `recv_right_click_extended` | yes | 4.2 |
| 0x61 | Targeted order (extended) | 13 | `recv_targeted_order_extended` | yes | 4.3 |
| 0x62 | Unload (extended) | 5 | `recv_unload_extended` | yes | 4.10 |
| 0x63 | Select (extended) | 2+4n | `recv_select_extended` | yes | 3.2 |
| 0x64 | Shift select (extended) | 2+4n | `recv_select_add_extended` | yes | 3.3 |
| 0x65 | Shift deselect (extended) | 2+4n | `recv_select_remove_extended` | yes | 3.4 |
| 0x66 | Dynamic turn rate | 4 | `recv_dynamic_turn_rate` | no | enabled byte, turn rate, latency; not recorded |

**Ids with no handler** end the call (1.1): every id below 0x05 or above 0x69, and 0x16, 0x17,
0x24, 0x38 to 0x54 (the 1.16 lobby commands 0x3c to 0x48 among them), 0x59, 0x5b, 0x5e and
0x67 to 0x69.

**Extended forms.** 0x60 to 0x65 and 0x62 are the 1.16 commands with each unit tag widened from
`u16` to `u32`. That is the only difference; legacy tags are zero-extended into the same code.

| Command | Fields |
|---|---|
| 0x14 | `x: u16` +1, `y: u16` +3, `tag: u16` +5, `fow_type: u16` +7, `queue: u8` +9 |
| 0x60 | `x` +1, `y` +3, `tag: u32` +5, `fow_type` +9, `queue` +0xb |
| 0x15 | as 0x14, then `order: u8` +9, `queue` +0xa |
| 0x61 | `x` +1, `y` +3, `tag: u32` +5, `fow_type` +9, `order` +0xb, `queue` +0xc |
| 0x0c | `order: u8` +1, `x_tile: u16` +2, `y_tile: u16` +4, `unit_type: u16` +6 *(offsets from `broodrep`; the handler reads them through a struct whose layout was not checked byte by byte)* |
| 0x13 | `operation: u8` +1, `group: u8` +2 |

Which form a client sends depends on the unit limit. A tag only fits in 16 bits under the legacy
limit (`kernel.md` 5.3).

### 2.2 Unit tags

`unit_from_unique_id` resolves a tag `t` (`u32`):

1. Tag 0 means no unit.
2. `s = 13` if the configured unit capacity is above 1700 (0x6a4), else 11.
3. The candidate is pool slot `(t & ((1 << s) - 1)) - 1`.
4. It is the unit only if that slot is not removed and not dying (order 0x00 in state 1), and its
   5-bit use counter (unit +0xe9) equals `t >> s`. A tag with bits above the counter set
   therefore never matches.
5. An index of 0, or above the capacity, names no slot of the pool. No valid client sends one,
   and ShieldBattery drops a live command that holds one (`live-play.md` 2); the engine treats it
   as no unit.

## 3. Selection and hotkeys

### 3.1 State

- **Selections** (`selections`): 8 players × 12 unit slots, indexed by
  `unique_command_user`. A selection is a prefix of non-empty slots; every writer keeps it
  compacted. Slot order is the order every command iterates.
- **Hotkey groups**: 18 groups × 12 `u32` tags per player, in the game struct at
  `game + 0xd70 + ((player * 18 + group) * 12 + i) * 4`.
  - Groups 0 to 9 are the number keys.
  - Groups 10 to 17 are the **selection history**: snapshots of recent selections, recallable
    by command (SC:R's client recalls them to reselect a recent group containing a unit,
    `activate_recent_selection_hotkey_containing_unit`).
  - Tags are stored, not pointers, so a dead unit's tag stays in a group until a recall or add
    drops it.
- **History stamps** (`selection_hotkey_last_used_frames`): 8 `u16` per player, one per history
  group, outside the game struct.

Players 8 to 11 have no selection. `clear_player_selection` and `add_unit_to_player_selection`
refuse player ≥ 8.

### 3.2 Select (0x09, 0x63)

1. If `count > 12`, the command does nothing. In the legacy form a larger count has no defined
   result; the engine does nothing there as well.
2. Clear the selection.
3. For each tag in order, with `slot` starting at 0:
   - The tag must resolve to a unit (2.2).
   - The unit must not already be in the selection.
   - The unit must not be type 0x0E (Nuclear Missile).
   - Then `add_unit_to_player_selection(unit, unique_command_user, slot)` is called;
     on success `slot += 1`. It fails if the sprite is hidden (`unit_is_hidden`, sprite flag
     0x20) or `slot ≥ 12`.
   - **Slot 0 takes any unit**: an enemy, a building, a mineral field.
   - **Slot ≥ 1** also needs `unit_can_be_group_selected(unit)` and `unit.player == command_user`.
4. If the final `slot > 1`, take a history snapshot (3.6).

**`unit_can_be_group_selected`** is false for:

- a building (units.dat flag 0x1);
- a single-entity unit (flag 0x800, powerups);
- status 0x400 (disabled);
- a lockdown, stasis or maelstrom timer that is non-zero;
- types 0xCB to 0xD5 (traps and doors), 0x0D (Spider Mine), 0x24 (Egg), 0x59, 0x5A, 0x5D to 0x60
  (critters), 0xCA (Dark Swarm) and 0x69 (Disruption Web).

### 3.3 Shift select (0x0a, 0x64)

Summary:

- If `count > 12`, nothing happens.
- `slot` = the current selection size. If `slot + count > 12`, the whole command is refused.
- Each tag is added as in 3.2, starting at `slot`, with the same duplicate, ownership and
  group-selectable rules. An empty selection's first unit is again unrestricted.
- If the selection size afterwards is above 1, a history snapshot is taken (3.6). It is taken even
  if nothing was added.

### 3.4 Shift deselect (0x0b, 0x65)

Summary:

- If `count > 12`, nothing happens.
- Each resolved unit is removed from the selection (`remove_unit_from_player_selection_array`):
  later slots move down one, order kept. There are no ownership checks.
- If the selection size returned by the **last** removal attempt on a resolved unit is above 1,
  a history snapshot is taken.

### 3.5 Hotkeys (0x13)

If `group > 18`, nothing happens. Note the bound: **group 18 is accepted** and addresses the next
player's group 0 *(no client sends it)*. Player 7 has no next player, so the engine marks group 18
there.

| Operation | Effect |
|---|---|
| 0 | Assign: `update_selection_hotkey(group, replace = 1)` |
| 1 | Recall: `recall_selection_hotkey(group)` |
| 2 | Add: `update_selection_hotkey(group, replace = 0)` |
| other | nothing |

**Assign and add** (`update_selection_hotkey`):

1. Assign clears the group's 12 tags.
2. Add first resolves the group's first tag. If that unit exists and is not group-selectable,
   the command does nothing. The group's count `n` is its number of leading non-zero tags; dead
   units' tags count.
3. Walk the selection in slot order and stop at the first empty slot **or the first unit not
   owned by `command_user`**. For each unit, with `n` the count so far (it grows as tags are
   stored):
   - Assign appends its tag.
   - Add skips it if its tag is already among the first `n`. It appends it if `n == 0`, or if it is
     group-selectable.
4. A tag is written at index `n` **before** the test for 12, and the loop stops once `n` reaches
   12. So adding to a full group writes one tag past it, over tag 0 of the next group in the array
   (the next player's group 0 after group 17). Witnessed: a legacy 1.16 replay at 17815
   (`turret23-f17810`), where an add to a full group 1 put a unit into group 2. Player 7's group 17
   has no next group to take the tag, so the engine leaves the groups as they are. Witnessed:
   scenario `hotkey-full-last`, the 144 groups unchanged by the add.

**Recall** (`recall_selection_hotkey`):

1. `n` = the group's leading non-zero tags. If `n == 0`, nothing happens and the selection is kept.
2. Clear the selection. Before it does, the game walks the selection (3.7) up to the first unit
   whose tag is not in the group, to tell whether the recall changes anything. That answer is
   not simulation state, and the engine does not make this walk: its one other effect is the
   walk's purge, which finds nothing, since a unit leaves every selection where it is hidden,
   dies or is removed *(inferred)*.
3. Walk the group with an index `i` from 0 while `i < n`. For tag `i`:
   - It is **dropped from the group** if:
     - it does not resolve;
     - or its owner is not `command_user`;
     - or it is hidden;
     - or it is not group-selectable while `n > 1`.
   - Dropping is a swap-remove: `n -= 1`, `group[i] = group[n]`, `group[n] = 0`. The index does not
     advance, so the moved tag is tested next.
   - Otherwise the unit is added at the next selection slot (3.2's rules) and `i += 1`.
4. Recall **rewrites the group**: dead and invalid entries leave it, and its order changes.
5. Group ≥ 10: the group's history stamp is set to `(u16)game_frame_count`.
6. Group < 10: take a history snapshot (3.6).

A non-group-selectable unit (a building) survives recall only when it is the last entry left.

### 3.6 History snapshots

`record_selection_history_snapshot`, and the same code inline in recall:

1. Choose the history slot `s` in 0..7 with the smallest stamp. The scan runs 7 down to 0 with a
   strict `<`, so ties go to the highest index; with all stamps 0, slot 7 is chosen.
2. Clear group `10 + s`.
3. Copy the selection's tags in slot order, stopping at an empty slot or the first unit not owned
   by `command_user`.
4. Set the stamp to `(u16)game_frame_count`.

**This leaks the network turn counter into simulation state.** It does not leak the counter's
value, only its order:

- Stamps only rise, and live commands of one frame share one turn. So which slot is chosen depends
  only on the order of earlier snapshots, with snapshots in the same frame tying.
- The live counter and the playback counter differ in two ways that could break this:
  - the `u16` stamp wraps after 65,536 turns, which in a replay is 65,536 frames;
  - whether the counter is 0 when frame 0's commands run (a tie with the initial zeros).

**The playback value.** `game_frame_count` is incremented only in `step_network`
and in the campaign briefing handshake. In `step_game_logic` the replay commands
run first, then `advance_turn_timer_and_step_network`, then the frame
counter increment and the object step; in playback a turn runs every iteration. So while a
frame F's replay commands run the counter reads F + 1:

- **Witnessed** on Pole Star (runA, runB): `game_frame_count` reads frame + 1 at every dump from
  frame 96 to 104 (both boundaries); the Select commands of frames 15 and 51 left stamps 16 and 52
  (player 0's and player 3's history slot 7), and the engine's stamp of frame + 1 matches every
  stamp and history group at all 36 compared points.
- **Inferred**: that frame 0's commands see 1, not 0. The counter is 0 at `init` and the two
  early object steps touch neither counter, so one increment must come between game start and the
  first iteration. The only candidate found is the tail of the lobby `step_network` call that
  handles the start-game turn; the code around it is obfuscated, so this is not confirmed.

The engine therefore stamps a replay's commands with frame + 1. A live game (`LiveGame`) stamps
with its own turn counter, which counts network steps (`live-play.md` 1, 2).

### 3.7 How units leave a selection

`remove_from_selections` removes a unit from all 8 selections, compacting each. It
is called from:

- `hide_unit` (so loading into a transport or bunker, and any other hide);
- `unit_death_cleanup`;
- `set_unit_player` (ownership change);
- the burrow-state and removal paths.

Iteration also purges lazily. `next_command_selected_unit` walks the selection from
slot 0. A unit that is removed or dying (order 0x00, state 1) is removed from all selections and
the same slot is read again. An empty slot ends the walk.

**ShieldBattery's `CommandsReachOnlyOwnedUnits` (game logic version 9)** hooks the walk: a unit
whose player is not `command_user` is passed over, and the walk goes on to the next slot.

- The game's own walk reads each slot first, so the purge still sees every unit.
- A passed-over unit keeps its slot. The selection is not changed; only what a handler is given
  is.
- The test is against `command_user`, the player the command acts as (in a shared control game
  the team's main player), not `unique_command_user`, whose selection is walked.
- Only slot 0 can hold such a unit (3.2), so a selection whose first unit is the commanding
  player's walks the same at every version.
- The readers that do not walk are unchanged: Select and its shift forms, hotkey assign and add,
  recall's rebuild and the history snapshot read the slots themselves.

Every handler of section 4 takes its units from the walk, so under version 9 each acts on the
commanding player's units alone. Witnessed by the scenarios `owned-units` (version 9),
`owned-units-control` (version 8) and `owned-units-shared` (version 9, the commands sent by a
team's second player), `docs/scenarios.md`.

Leaving the game clears that player's selection (4.13).

## 4. Order-issuing commands

**Common pieces:**

- "The selection" means the walk of 3.7, in slot order: under ShieldBattery's game logic
  version 9, only the units of `command_user`.
- "Single" means the walk yields exactly one unit. Under version 9 a selection of another
  player's unit and one of the commanding player's is single.
- The queue flag is honored only through `unit_issue_or_queue_order_by_target_kind`. It queues
  when the flag is set, orders.dat allows queueing for the order, and the unit's current order is
  not one of 0x02, 0x03, 0x17, 0x5d, 0x98, 0xaf. Otherwise the order is issued immediately. The
  queue limits and their version gate (`subsystems.md`, Version gates) are `orders.md`'s.
- **Ownership is enforced by the requirement checks, not by the handlers:**
  - `check_order_requirements` rejects, in order: an order id of 0xBD or more; a unit whose player
    is not `command_user`; an incomplete unit (except for orders 0x27 and 0x28); a disabled unit; a
    burrowed unit (except a lurker, or order 0x76); and a **busy unit**: an SCV (7) in Constructing
    (0x21) for any order but Stop (1), a ghost-family unit in 0x81, and types 0x44 and 0x3F in 0x6A.
    It then runs the orders.dat requirement program (none: refused). The busy gate makes a
    constructing SCV ignore right clicks, targeted orders, Hold Position, Return Cargo and builds;
    only Stop reaches it (witnessed: Pole Star frame 7193, `polestar-f7095`, an SCV finishing a
    Missile Turret kept building through a right click on minerals).
  - `check_tech_use_requirements` checks owner, completed, not disabled, not a
    hallucination and the tech available, then the techdata use program. It has no current-order
    refusal like the one above.
  - `check_unit_requirements` checks owner, completed, not disabled, the unit
    available, build queue slot 4 free, then the units.dat program. It holds the build 6342 gate.
  - A refused unit is skipped silently; the error message is UI only.
- `unit_set_user_action_flag(unit, 1)` marks a unit that took a command.

### 4.1 Group movement

**Preparing** (`prepare_command_selection_movement`). Called once before the per-unit
loop, with `allow_adjust` = 1 for right click and orders.dat "can be obstructed" (a table in the
executable) for a targeted order.

Over the selection (the walk of 3.7, so under ShieldBattery's game logic version 9 a unit of
another player in slot 0 is not counted, and the others' destinations follow), counting only
units with a sprite (`k` of them), with sprite positions as `i16` widened to `i32`:

- the sums `sx`, `sy`;
- `min_x`, `min_y`, starting at 0x7fffffff;
- `max_x`, `max_y`, starting at 0;
- `area` = Σ collision width × height (`i32`);
- `ground` = whether any unit has pathing flag 1.

If `k == 0`, stop. Then:

1. `size = trunc(sqrt(2.0 * area))` (`cvttsd2si`, equal to the integer square root at these
   magnitudes).
2. `anchor = adjusted = requested`.
3. If `ground` and `allow_adjust`:
   - The center is `(sx / k, sy / k)` (`u32` division, truncated to `u16`).
   - `k == 1`: `adjust_unit_position_to_walkable_pathing(first unit, &adjusted)`.
     If the unit type fits at `adjusted` (`placement.md` 1.1), nothing changes. Otherwise the
     point is moved, with the unit's **sprite** position as the origin and its units.dat
     collision extents as the box.
   - `k > 1`: `adjust_sized_position_to_walkable_pathing(center, &adjusted, size, size)`:
     - If a `size × size` box fits at `adjusted`, nothing changes. To fit:
       - `x - size/2 >= 0` and `x - size/2 + size < W`;
       - the same in y, against `H`, with no 32-pixel margin;
       - the point is walkable;
       - the box is clear of contours with extents `((size-1)/2, (size-1)/2, size - size/2 - 1,
         size - size/2 - 1)`.
     - Otherwise it is moved, with the center as the origin and extents `size/2` and
       `size - size/2`.
   - Both end in `adjust_position_to_walkable_pathing(origin, &adjusted, box)`,
     which makes no draw:
     1. `R` = the point's **tile-primary** region (`get_tile_primary_pathing_region`:
        a split tile's mask-clear region) if the point is walkable (`placement.md` 1.1 step 2)
        and that region's group equals the group of the tile-primary region at the origin.
     2. Otherwise `R = find_last_reachable_pathing_region(origin, point)`: the
        point's region (minitile-resolved, `get_region`) if it is the origin's;
        else the long path of `pathfinding.md` 1.4 from the origin to the point, and `R` is the
        last region of its route (so with both in one group the point's own region, with
        different groups the last region of the origin's group before the route leaves it), or
        the point's region if the search returns nothing.
     3. **Always** snap the point into `R` (`initialize_pathing_position_search`,
        `pathfinding.md` 1.7.1): even a walkable point that needed no search lands on its tile's
        center `(tx * 32 + 16, ty * 32 + 16)`.
     4. Nudge it off unwalkable region tiles with the box (`pathfinding.md` 1.7.2), writing the
        point directly: the first passing spiral point, or, if every test fails, the snapped
        point minus (40, 40), where the spiral ends.

     Witnessed: Pole Star frame 963, a Probe sent to an unreachable point (`polestar-long`).
   - Clamp `adjusted` to `0..=W-1` and `0..=H-1`.
4. If `k >= 2`:
   - **Inside the group**: if `requested` is within `min..=max` on both axes (inclusive), set
     flag 4 and offset `(0, 0)`.
   - **Otherwise, with ground units**: set flag 8. If `max_x - min_x <= 0xc0` and
     `max_y - min_y <= 0xc0`, set `offset = anchor - (sx / k, sy / k)` and flags 1 and 2.
   - **Otherwise, air only**: the same with a limit of 0x100.

**Per-unit destination** (`compute_command_selection_unit_destination`). With
`ref = adjusted` for a ground pather and `anchor` (the requested point) otherwise, and `p` the
unit's sprite position:

1. `dest = requested`.
2. Flag 4: `dest.x = clamp(p.x, ref.x - 32, ref.x + 32)`, and the same for `y`.
3. Otherwise: flag 1 gives `dest.x = p.x + offset.x`, and flag 2 gives `dest.y = p.y + offset.y`
   (`i16` wrapping).
4. Clamp to the unit type's move bounds:
   - `x < left` becomes `left`; `x >= W - right` becomes `W - right - 1`;
   - `y < top` becomes `top`; `y >= H - bottom - 32` becomes `H - bottom - 33`.
5. **Air units are done.** For a ground pather, `R = region at ref`:
   - If the type fits at `dest` and the region at `dest` is `R` or one of `R`'s ground neighbors
     (`get_pathing_region_ground_neighbors`), keep `dest`.
   - Otherwise walk from `dest` towards `ref`:
     - `d = approximate_distance(dest, ref)`, or 1 if 0;
     - `step = d >= 8 ? d / 4 : d`, then `min(step, 16)`;
     - for `t = step, 2*step, ...` while `t <= d`: `probe = dest + (ref - dest) * t / d`, with each
       axis a signed `i32` division truncated to `i16`. The first probe that fits and lies in `R`
       or a ground neighbor of `R` is the destination.
     - If none does, the destination is `ref`.

The per-unit step is used only when the order has no target unit and no fog type. A fog-typed
point is used as given.

### 4.2 Right click (0x14, 0x60)

`recv_right_click` → `issue_right_click_to_command_selection`:

1. If `x >= W` or `y >= H` (unsigned), nothing happens.
2. `target` = the tag's unit or null. Prepare group movement (4.1, `allow_adjust = 1`).
3. **Fog target.** If there is no target and `fow_type != 0xe4`, and the tile at `(x, y)` is
   visible to `command_user`:
   - Visible means the tile flag bit `command_user` is clear.
   - `target = find_unit_in_square_0x60(x, y, fow_type)`. This is the first unit, in
     unit finder order within ±0x60, of exactly that type whose placement box contains `(x, y)`:
     `(pw/2 - x + ux) <u pw` and the same in y.
   - The fog type is then dropped, whether or not a unit was found.
   - On a fogged tile the fog type is kept.
4. For each selected unit:
   1. `action` = `get_unit_right_click_action`:
      - a burrowed lurker: 3;
      - otherwise the units.dat right-click action;
      - but 0 on a landed building that can rally becomes 2.
      - A hallucination with action 4 or 5 uses 1.
   2. The secondary-order global is set to 0x17.
   3. `order = resolver[action]` (table below). Resolvers see a per-unit copy of
      the target.
   4. 0x17: skip the unit.
   5. 0x27 (rally to unit): if `unit_can_rally`, `unit_set_rally_target_from_unit(unit, target)`
      with the command's target (after the fog lookup of step 3), then the next
      unit. It writes rally unit (+0x178) = the target, or the unit itself when the target is
      null, and rally point (+0x170, +0x172) = that unit's **sprite** position. This comes before
      step 6, so a building may rally to itself.
   6. Otherwise, if the unit is the target itself: skip.
   7. 0x28 (rally to point): if it can rally, `unit_set_rally_position(unit, x, y)` (rally
      unit null, rally point the raw command point), then the next unit.

      **Neither rally checks requirements or sets the user action flag** (both jump past step
      11). Witnessed: the Nexus rallies of Pole Star frames 581 and 758 (`polestar-long`, rally
      fields decoded from the dumps at 32-bit unit +0xF8 point, +0xFC unit). So through
      ShieldBattery's game logic version 8 steps 5 and 7 write the rally of any building the walk
      yields, and from version 9 only of `command_user`'s (3.7; `owned-units-control` and
      `owned-units`, frame 10).
   8. 0x08 (attack): if the unit has a subunit, the subunit is first issued its units.dat
      attack-unit order on the target, honoring the queue flag. **This happens before the
      parent's requirement check.** Then `order` becomes the parent's attack-unit order. Witnessed:
      Siege Tanks right-clicking an enemy, TvZ frame 15498 (`tvz-long`). The subunit of a unit
      the check then refuses has taken its order all the same: through ShieldBattery's game logic
      version 8 that includes a unit of another player, which from version 9 the walk does not
      yield (3.7; `owned-units-control` and `owned-units`, frame 42).
   9. `check_order_requirements(order, command_user, unit)`. On failure, skip.
   10. Issue the order, through `unit_issue_or_queue_order_targeting_unit` or
       `unit_issue_or_queue_order_at_position`, both into
       `unit_issue_or_queue_order_by_target_kind`:
       - with a target: on the target unit. The stored position is the **target's current
         position**, never the click point, on both the immediate path
         (`issue_immediate_order_targeting_unit`) and the queued one
         (`append_order_targeting_unit`);
       - otherwise at the point: the fog type, if any, with the raw point; else the 4.1
         destination (`compute_command_selection_unit_destination`);
       - immediate (`issue_immediate_order_by_target_kind`: order flag 1, a
         replacing `prepare_issue_order`, `do_next_queued_order`) unless the queue rule of
         section 4's common pieces holds; a queued order is appended at the tail with nothing
         activated, or refused at 8 highlighted orders or a low pool.
       - The binary then reads the secondary-order global to issue a
         second order the same way. **No resolver writes it** in build 13515: its only writes
         are the 0x17 of step 2 and one in `resolve_and_issue_unit_right_click_order`,
         also 0x17. This branch is dead.
   11. Set the user action flag: `unit_set_user_action_flag(unit, 1)` stores
       bit **0x02** of unit +0xD7 (`and 0xfd`, then `or` the value times 2), the byte whose bit
       0x01 is "order flag 1" (orders.md 1.3, 1.4). It runs only after the requirement check
       passed. Its one reader, `unit_get_user_action_flag`, is movement state
       0x11 after a path is built: a set flag is cleared and, for movement type 2, rolls the
       path's reaction delay (`movement.md` 4.3, 4.4); `unit_stop_movement_for_pathing`
       also clears it.

**Resolvers**:

| Action | Resolver | Result |
|---|---|---|
| 0, 6 | `resolve_no_command_right_click_order` | 0x17 (nothing) |
| 1 | `resolve_move_attack_right_click_order` | see below |
| 2 | `resolve_move_only_right_click_order` | see below |
| 3 | `resolve_attack_only_right_click_order` | target that is not a beacon, not a single-entity type and an enemy: 0x08; else units.dat return-to-idle order |
| 4 | `resolve_harvest_right_click_order` | worker resolver; if it gives 0xbd or there is no target: action 1 |
| 5 | `resolve_harvest_repair_right_click_order` | see below |

**Action 1** (move or attack):

1. A landed building gives 0x17.
2. With a target that is neither a beacon nor a single-entity type, in this order:
   - an enemy (`units_are_enemies`, which reads a player 11 unit's owner from its sprite, so a
     defeated player's unit given to player 11 is still an enemy; witnessed `audit4973-f9500`
     9579, where Mutalisks attack such a unit rather than follow it) gives **0x08**;
   - a target that can transport units, where this unit can enter it, gives **0x5c**;
   - an unburrowed target gives **0x31** (follow);
   - otherwise **0x06** (move).
3. With no target: a fog type gives **0x85**; otherwise **0x06**.

**Action 2** (move, no attack):

1. A landed building that can rally gives **0x27** with any target (itself, an enemy or
   anything else), **0x28** without; one that cannot rally
   gives 0x17.
2. With a target, in this order:
   - this unit is a transport (`unit_can_transport_units`: not a hallucination, an Overlord only
     with Ventral Sacs, some space provided) and passes `check_order_targeting(0x5e)`
     (target not null, the target is this unit's player's and
     could enter it; `x`, `y` passed as 0 and unread): **0x5e** (an Overlord without Ventral
     Sacs right-clicking a unit, Fighting Spirit 2v2 frame 6);
   - the target is a transport this unit can enter: **0x5c**;
   - the target is unburrowed:
     - a queen passing `check_tech_targeting(tech 0x0c)`: **0x1b** (infest); else 0x31 below
       (witnessed, a 13515 three-player melee, frame 11270);
     - a medic (0x22): **0xb1**;
     - anything else: **0x31**.
   - otherwise **0x06**.
3. With no target: a queen with a fog type gives **0x85**; otherwise **0x06**.

**Worker resolver** (`resolve_worker_resource_right_click_order`):

- A single-entity target gives 0x06.
- A mineral field gives **0x55**, or 0x06 if the worker carries a powerup.
- A completed gas building usable by this worker, or a Vespene Geyser (0xBC), gives **0x51**, or
  0x06 with a powerup.
- An active town hall of the worker's own player gives **0x5a** when carrying minerals and
  **0x54** when carrying gas.
- Anything else gives 0xbd.

**Action 5** (harvest and repair, SCV). With no target: action 1. The worker resolver runs first;
a result other than 0xbd is final. Otherwise, by target:

1. **A landed, incomplete building.** Action 1 if:
   - it belongs to another player;
   - or it is not Terran (`unit_race`: group flag 0x1 gives 0, else 0x4 gives 2, else 0x2
     gives 1, else 4);
   - or it is an add-on;
   - or its builder (`unit_related`) exists and its order target is this building.

   Otherwise **0x21** (resume construction).
2. **Any other target**, in this order:
   - Not allied (`alliance[unit.player][target.player] == 0`): action 1.
   - Not a building, and a transport this unit can enter: **0x5c**.
   - `check_order_targeting(unit, 0x22, target, x, y)` passes: **0x22** (repair).
     For 0x22 it passes when the target is Terran, mechanical (units.dat flag 0x40000000),
     completed, and its hit points (`i32`, signed) are below the units.dat maximum. There is no
     owner or alliance test and no exclusion of the repairer itself.
   - Else a transport this unit can enter: **0x5c**.
   - Else action 1.

Witnessed: Pole Star frame 2225, an SCV right-clicked on another own SCV at full hit points
gets Follow (0x31) through action 1 (`polestar-f2200`).

**What the command changes immediately** (not through an order): rally targets and points; the
subunit's attack order; the user action flag.

**Order 0x85, Right Click Action** (`order_right_click`, gated), what a fogged
right-click becomes. The fog type is the unit's order fow field (+0x6C), written only when an
order is activated (`do_next_queued_order`: the queued fow for a positional order, else 0xE4).

- State 0: `set_unit_move_target_position(order target)`; state 1 (state 0 is kept only if the
  computer hook refuses). No can-move test.
- State 1: if the tile at the target is still fogged to the owner (flag bit `player` set),
  nothing: the unit walks on, and waits there indefinitely. Once visible,
  `resolve_and_issue_unit_right_click_order`: the right-click action as in step
  4.1, `find_unit_in_square_0x60(x, y, fow)` (called whatever it finds), the resolver with fow
  0xE4; 0x17 → `stop_moving_and_reset_target_waypoint`, begin next; 8 → the attack-unit order;
  the order requirements (a failure leaves 0x85 in state 1, so it retries); 0x27 and 0x28 set the
  rally as in steps 4.5 and 4.7 and leave 0x85 running; anything else is **prepended** (on the
  unit with its position, or at the point) and activated through begin next, so orders queued
  behind 0x85 survive.

Witnessed: Pole Star frame 4862 (`polestar-long`), an SCV right-clicking a fogged Vespene Geyser
(fow 0xBC) gets 0x85, exact through frame 5100; and a Probe right-clicking a fogged mineral
field (fow 0xB2) on Anthem, frame 2407 (`anthem-long`), exact through frame 2500. The 8 case
gives the subunit no order, unlike step 4.8. Two independent readings of `order_right_click` and
`resolve_and_issue_unit_right_click_order` (the Pole Star and Zerg branches) agreed on every point.

### 4.3 Targeted order (0x15, 0x61)

`recv_targeted_order` → `issue_targeted_order_to_command_selection`:

1. If `x >= W` or `y >= H`, nothing happens. **Orders 0x74 and 0x76 (burrowing and unburrowing)
   are refused** before anything else. Positions are passed sign-extended here, zero-extended in
   right click; the bound check makes that moot.
2. Prepare group movement (4.1) with the order's can-be-obstructed flag. This runs even if the
   order is then refused.
3. **Refused orders** (a byte table in the executable for ids up to 0x9b; above 0x9b all are
   allowed):
   0x00, 0x0f, 0x14, 0x19, 0x1d, 0x1e, 0x1f, 0x20, 0x21, 0x24, 0x2e, 0x47, 0x48, 0x49, 0x50 to
   0x53, 0x55 to 0x59. A refused order does nothing.
4. For each selected unit:
   1. Requirements: if orders.dat gives the order a tech (not 0x2c),
      `check_tech_use_requirements(tech)`; otherwise `check_order_requirements(order)`. Failure:
      skip.
   2. The unit being its own target is allowed only for:
      - a landed building with 0x27 or 0x28;
      - the defiler family with 0x77;
      - a transport with 0x70.

      Otherwise skip.
   3. The unit must have a right-click action other than 0 (after 4.2's building adjustment), or
      be a landed building issuing 0x27, 0x28, 0x43 or 0x5f. A unit whose current order is 0x7d
      is skipped, unless the order is 0x00.
   4. Order rewriting:
      - **Medic** (0x22) with 0x0e or 0x08: the order becomes 0xb1.
      - **0x08 for any other unit**: the order becomes the units.dat attack-unit order with a
        target, or the attack-move order without one. If that is 0x17, the unit is skipped. A
        unit with a subunit gives the subunit the same choice from the subunit's type.
   5. 0x27: if it can rally, rally to the target. 0x28: rally to `(x, y)`. Set the user action
      flag.
   6. Anything else: issue on the target, or at the point (a fog type with the raw point,
      otherwise the 4.1 destination). Then the subunit's order, if any, the same way, honoring
      the queue flag, and at the **parent's** destination (the call reuses the context the
      parent's computed): a turret's own position and ground flag do not enter it (witnessed
      `audit4901-f34900` 34906, a Siege Tank's turret). Set the user action flag. Witnessed: sieged tanks given an attack on the
      ground at Pole Star frame 10414 (`polestar-long`, exact through 10500).

Tech energy, range and target validity are **not** checked here, apart from the requirement
programs. They are the order body's. Witnessed: the Nexus rally-to-point targeted orders (0x28)
of Pole Star frames 581 and 758 (`polestar-long`). The orders.dat column read as "can be
obstructed" is the generated tables' `UNKNOWN_10` *(the column's identity is OpenBW's naming:
`can_be_obstructed` is the tenth flag; not checked against the executable's table)*.

### 4.4 Train (0x1f) and train fighter (0x27)

**Train** (`recv_train`):

1. The selection must be single.
2. `check_unit_requirements(type, command_user, unit)` must pass.
3. `type` must be ≤ 0x69.
4. `prepare_build_unit(unit, type)`:
   - The build queue is 5 slots, read circularly from `current_build_slot`.
   - Take the first empty slot (0xe4).
   - `check_unit_resources_and_supply(player, type, check_supply, 1)`, where `check_supply` is
     whether that slot is the current one. Supply is only checked for the unit that will start
     now.
   - If it passes: write the type into the slot. If the type is not a building, **minerals and
     gas are spent now** (`spend_cached_resources`).
   - A full queue or a failed check refuses the command.
5. On success, the secondary order becomes 0x26 if it is not already
   (`unit_set_secondary_order_if_changed`).

**Train fighter** (summary): every selected unit with a hangar.

- The fighter is 0x49 for the carrier family, 0x55 for the reaver family.
- `check_unit_requirements(fighter)`, then `prepare_build_unit`, which spends at once.
- Then secondary order 0x3f, unless hangar training is already active (secondary state 2,
  `unit_hangar_training_is_active`). The queue entry and the spend still happen in
  that case. The set is `unit_set_secondary_order`, not the `_if_changed` variant:
  target and state are cleared even when the order is already 0x3f, so a Carrier repairing in
  state 3 restarts at state 0.

### 4.5 Build (0x0c)

`recv_build`:

1. The selection must be single.
2. The tile must be within the map: `x_tile < game+0xe4` and `y_tile < game+0xe6`.
3. `check_build_command_requirements`:
   - 0x19, 0x1e, 0x1f, 0x20, 0x24: `check_unit_requirements(type)` then
     `check_order_requirements(order)`;
   - 0x2e, 0x47: the unit's own type must equal `type`, then the order requirements;
   - 0x9b: the same as 0x2e when `game+0xe608 <= 0x258`. The field is the elapsed game
     seconds, which the trigger step counts once every 16 frames (`map-init.md` 3.10; witnessed
     on Pole Star, 6 at frame 96), so the test is "within the first 600 game seconds";
   - anything else is refused.
4. `execute_build_command`. The placement player is **the unit's owner**, not
   `command_user`.
   - **Not an add-on**: `update_building_placement_state(unit, player, x_tile, y_tile, type,
     ...)`, the placement validation `placement.md` 1.11 names. On success, build at
     `(x_tile * 32 + pw / 2, y_tile * 32 + ph / 2)`.
   - **Add-on**: validate the add-on at the tile. Then validate the builder at the tile minus the
     add-on offset (`units_dat_placement_dimensions[0x7a + type] / 32`). Build at the builder's
     center there.
5. `issue_build_order`. Build orders are never queued.
   - 0x47 (land): immediate order at the point.
   - A drone in order 0x46 that cannot be interrupted, or in 0x1a: nothing.
   - A nydus canal with 0x2e, or any unit with 0x9b: immediate order at the point.
   - Otherwise `check_unit_resources_and_supply(player, type, 1, 1)` must pass. Then:
     - immediate order at the point;
     - the build queue is cleared (`clear_build_queue`: all five 0xE4 and the current slot 0;
       witnessed on a Command Center building a Comsat Station, Pole Star frame 9981);
     - a builder or a type that is no building gets `prepare_build_unit(builder, type)`, which
       spends only for a type that is no building (a Command Center given 0x24 with an SCV pays
       for it);
     - a building builder of a building records it as the add-on type
       (`unit_set_build_addon_unit_id`).

Neither step looks at the order beyond 0x47, 0x2E and 0x9B, so every order step 3 lets through is
issued as it is. A Probe given 0x20 takes it, and 0x20's body (`issue_probe_build_order`) writes
Probe Build (0x1F) at state 2 raw and runs it, so the Probe walks to the point and places the
building. A unit given 0x24 with a type that is no add-on stays in 0x24 state 0 (`construction.md`
1.6.1). Witnessed: scenarios `build-0x20` and `build-0x24`.

Placement validation and its failure codes (`handle_build_placement_result`) belong
to the placement spec.

### 4.6 Simple orders (summary)

Every selected unit, in slot order, passing `check_order_requirements` for the order:

| Command | Order | Queue |
|---|---|---|
| Stop 0x1a | 0x01 | honored |
| Carrier stop 0x1b | 0x34 | immediate |
| Reaver stop 0x1c | 0x07 | immediate |
| Order nothing 0x1d | 0x17 (witnessed: scenario `order-nothing`) | immediate |
| Return cargo 0x1e | 0x5a when carrying minerals, 0x54 when carrying gas; others skipped (witnessed, Pole Star frames 1139 to 3029) | honored |
| Hold position 0x2b | by type: carrier family 0x39, reaver family 0x3e, queen family 0x6c, suicide units 0x88, medic 0xb2, else 0x6b | honored |
| Siege 0x26 | 0x62, tank family not already in 0x62, tech 5 | honored |
| Unsiege 0x25 | 0x63, siege family not already in 0x63, tech 5 | honored |
| Unload all 0x28 | 0x6f: the order requirements of 0x6f, whose program is the single op 0xFF18 (`unit_can_transport_units`), then `transport_has_loaded_units` (any of the 8 slots resolves); witnessed, Pole Star frame 11985 | honored |

### 4.7 Abilities (summary)

**Cloak (0x21).** Every selected unit:

- The tech is 0x0a for the ghost family and unit 0x33, 0x09 for the wraith family; other units
  fail.
- `check_tech_use_requirements` must pass.
- `start_cloaking`: if not cloaked and energy ≥ `techdata energy << 8`, **spend the
  energy now** and set secondary order 0x6d.

**Decloak (0x22).** The same check, then secondary order 0x6e.

**Burrow (0x2c).** Every burrowable unit (units.dat 0x100000) with tech 0x0b that is not burrowed
and not already in 0x74: order 0x74, queue honored.

**Unburrow (0x2d).** Every burrowable unit with tech 0x0b: `begin_unburrow`. It
acts only in 0x74 or 0x75 or on a lurker, and issues 0x76 at once. The queue flag is ignored.
A lurker gets unit flag 0x1000 first, and 0x74 and 0x75 are not interruptible, so the issue only
queues 0x76; the activation comes from the `unit_begin_next_queued_or_idle_order_clearing_flag_1000`
call that follows (`unit-modes.md` 1.10).

**Lift off (0x2f).** `x: i16` +1, `y: i16` +3.

- The selection must be single (no second live unit after the first), and in this order: no
  active or queued construction (`unit_has_active_or_queued_construction`: the
  current build slot not 0xE4, or a landed unit in secondary 0x25 or order 0x1F on an incomplete
  target), not researching (+0x114 = 0x2C), not upgrading (+0x115 = 0x3D), landed, and a
  flying-building type (units.dat special flag 0x20).
- Order 0x48 requirements must pass (`0xFF17` flying-building type, landed).
- `x` and `y` are compared signed with `W` and `H` (pixels), so negative values pass.
- Effect: immediate 0x48 at `(x, y)` (fow 0xE4), then the return-to-idle order appended
  (`clear = 0`, not activated) at `(x, y - 42)`. Witnessed, Pole Star frame 4563.

**Stim (0x36).** Every selected unit with tech 0 (`try_activate_stim`), if
`hp > 0xa00`:

- **one RNG draw (source 0x1f)** to pick the sound;
- `damage_unit(unit, 0xa00, ...)`;
- if the stim timer is below 37, it becomes 37 and the speed is updated.

A unit already above 37 still takes the damage and the draw.

### 4.8 Morph, research, upgrade (summary)

**Unit morph (0x23).** Every selected unit:

- Hydralisk (0x26) to 0x67 needs tech 0x20.
- Larva (0x23) and mutalisk (0x2b) need `check_unit_requirements(target)`.
- Anything else is refused.
- If the current order is not 0x2a and `prepare_build_unit` succeeds, which spends minerals and
  gas now: immediate 0x2a.
- Until 0x2a first runs the unit takes other orders, which lose the morph and its cost; under
  ShieldBattery's game logic version 8 it takes none (`production.md` 1.4).

**Building morph (0x35).** The selection must be single; unit and target both in 0x82..=0x98, and
`check_unit_requirements(target)`.

- `prepare_build_unit` runs **before** the "already in 0x2b" test, so an already-morphing
  building gains a second queue entry.
- Then immediate 0x2b. Buildings are not charged here; the morph order does that
  (`order_building_morph`, `production.md` 1.3).

**Research (0x30, `u8` tech) and upgrade (0x32, `u8` id).** The selection must be single and pass
`check_tech_research_requirements` or `check_upgrade_requirements`.

- `start_research` or `start_upgrade`:
  - sets the tech or upgrade and its timer;
  - **spends now**;
  - sets the researching or upgrading bit;
  - plays iscript animation 0x13.
- Then immediate order 0x4b or 0x4c.

### 4.9 Cancels (summary)

| Command | Who | Effect |
|---|---|---|
| Cancel construction 0x18 | single, owned | `cancel_unit`: only an incomplete unit not removed and not type 0x2c; refund in `cancel_unit_impl` (`production.md` 1.6) |
| Cancel morph 0x19 | every selected unit owned by `command_user` | `cancel_unit` |
| Cancel train 0x20 | single, completed, owned, not 0x23, 0x2b, 0x26, 0x83, 0x84, 0x8d or 0x8f | see below |
| Cancel research 0x31 | single owned building | `cancel_research`: full refund, clears the state, animation 0x14; the order is left to finish on its next body (`production.md` 1.6) |
| Cancel upgrade 0x33 | single owned building | `cancel_upgrade`: full refund of the current level's cost |
| Cancel addon 0x34 | single, completed, owned, constructing an add-on (`unit_is_constructing_secondary_target`) | `cancel_addon_construction` → `cancel_unit(add-on)` |
| Cancel nuke 0x2e | every selected unit of the Ghost family (`unit_is_ghost_family`: 0x01, 0x10, 0x63, 0x64, 0x68), **no ownership check** of its own: under ShieldBattery's game logic version 9 the walk yields only `command_user`'s (3.7; `owned-units-control` and `owned-units`, frame 80) | `cancel_unit_nuclear_strike`: when its connected unit is a Nuclear Missile, both links are cleared; no refund. The missile, climbing, kills itself at its next gate and the Ghost's track ends (`special-units.md` 1.12). Witnessed by the scenario `cancel-nuke` (`docs/scenarios.md`) |

**Cancel train** reads a `u16` slot:

- 0xfe: cancel the last queued unit (`cancel_last_queued_unit`).
- 0xff: nothing.
- Any other value: `cancel_queued_unit(unit, slot)`:
  - Refused if `slot > 4` or the slot is empty.
  - Slot 0 with a unit already in production cancels that unit.
  - Otherwise a non-building type is refunded through `refund_unit_resources`.
  - The later entries then shift down one slot (`production.md` 1.6).

### 4.10 Unload (0x29, 0x62) (summary)

The tag names the **passenger**, not the selection.

- It must resolve (`recv_unload`), have a related unit, be in a transport, and be owned
  by `command_user`. The transport's owner is not
  checked.
- `try_unload_unit` fails if:
  - a transport that is not a landed building has an order timer that is not 0;
  - the transport is disabled;
  - there is no unload position (`find_transport_unload_position`, `placement.md` 1.11).
- Otherwise:
  - the transport's order timer becomes 15;
  - the passenger is moved and removed from the transport;
  - the passenger gets its idle order;
  - weapon cooldowns are set (30 frames for unit 0x53).

### 4.11 Merge archon (0x2a) and dark archon (0x5a) (summary)

1. Only the **first** selected unit is checked: tech 0x17 for archon, 0x1c for dark archon. If it
   fails, nothing happens. It is the first unit the walk yields: under ShieldBattery's game logic
   version 9, the first of `command_user`'s (3.7).
2. `L` = every selected high templar (0x43) for the archon, or dark templar (0x3d) for the dark
   archon (`recv_merge_dark_archon`), in selection order. There is no owner check.
3. For `i` in `0..n-1`, skipping empty entries:
   - scan `j > i` with `d = dx² + dy²` (`i32`, unit positions, compared unsigned from
     0x7FFFFFFF; `take_nearest_unit_candidate`);
   - on a strictly smaller `d`, set `L[j] = previous best`, then `best = L[j]` as it was.
   - So the winner leaves the list, and a displaced earlier best moves into the winner's slot.
4. Pair `L[i]` and `best`: immediate order 0x69 (or 0xb7) for each, targeting the other.

This is OpenBW's `morph_archon_impl` exactly.

### 4.12 Alliance, vision and cheats

**Alliance (0x0e)** (`recv_alliance`). Ignored unless `alliances_allowed`:

- the game template allows them (`allies_enabled`, template +0xF, == 1; replay header 0x90);
- not tournament mode (template +0x12; header 0x93);
- no matchmaker session (`matchmaker_session_count <= 0`, no matchmaker string): the viewer's
  session, never present while a replay plays.

Otherwise the `u32` gives twelve 2-bit values: `alliance[command_user][j] = (v >> 2j) & 3`, at
`game + 0xe544 + command_user * 12 + j`. `rebuild_local_player_relation_cache` (local view only)
runs. Then every unit of that player, in player-list order, with an order target unit, whose
order uses weapon targeting and whose target's player is now allied (value nonzero), runs
`unit_clear_order_target_if_not_enemy` (`units_are_enemies` false clears the target
unit).

Witnessed: a 13515 seven-player melee allying at frame 1237 (`ffa7-long`); the Fighting Spirit 2v2
Top vs Bottom replay restating the team setup at frames 308, 457 and 1629 (`fs2v2-long`).

**Shared vision (0x0d)** (summary). A `u8` mask. Witnessed as a real change at frame 10580 of
`pvt-long` (exact through 18400).

- Each set bit is checked with `can_change_shared_vision_between_players`, which always passes in
  a replay. Any failure aborts the command.
- Writes `game + 0xfc + command_user * 4 = mask | 1 << command_user | (old & 0xff00)`.

**Cheat (0x12).** Ignored unless the game template allows cheats
(`are_game_template_cheats_enabled`, template +0x11 = 1; `game-start.md` 2.1), and then in
multiplayer (`apply_cheat_flags_and_grant_resources` returns at once when `is_multiplayer`). Stock
playback is not multiplayer, ShieldBattery playback is (`live-vs-replay.md` 1, 3.2). The word it
sets, what it grants and every reader of it are `cheats.md`.

### 4.13 Leave game (0x57) (summary)

The handler acts only in a replay (`is_replay`). It calls `handle_game_player_departure(-1,
command_user, reason, false)`, whose branch is chosen by `is_replay` too: the
replay side takes the player from its argument, the live side from the network id. A live game
reaches the same function from the network layer, through `apply_pending_player_leaves`
(`live-play.md` 4). For a game without shared control:

1. Clear the player's trigger list.
2. If the player's game result byte (`game + 0xe610 + p`) is 0:
   - set it to 1 for reason 0x40000006 ("was dropped"), else 2;
   - eliminate the player (`eliminate_defeated_player`):
     - the player's slot type becomes 0x0a (human) or 0x0b (computer);
     - outside capture-the-flag and sudden death, every unit goes through
       `cancel_addon_construction_and_make_unit_neutral`: it becomes player 11's
       through `set_unit_player`, and a non-hallucination's secondary order becomes 0x17
       (`death.md` 1.8).
3. Clear the player's selection (`clear_player_selection`: the 12 entries, game state that
   later commands read; hotkeys are untouched).

Alliances, shared vision and resources are untouched. The reason byte of a replay's command is never
0x40000006, so a replayed leave always sets result 2. Witnessed: Pole Star frame 14528, with the
victory at 14542 (`polestar-f14495`).

In a shared control game (`is_team_game`, the binary's name for it: multiplayer with a template team
count) steps 1 and 2 run only when no connected human remains on the team. Stock playback is not
multiplayer and never takes that branch. ShieldBattery playback does, and on the replay side the
player it marks is the command user's force byte, not the player (`live-vs-replay.md` 3.5, witnessed
in `sbteam-full`).

**Live versus replay.** The live path (a network player id, not −1) also sets the trigger
execution timer to 1 (`schedule_trigger_execution_immediate`), which moves the
trigger phase; the replay path does not (`death.md` 4.1), but ShieldBattery's dispatcher sets it
after a replayed Leave Game (`live-vs-replay.md` 3.2).

## 5. Ordering and RNG

- Commands run with the RNG enabled. The draws on command paths found so far:
  - **stim**: one draw, source 0x1f, per stimmed unit;
  - whatever the order issue path, unit creation, death and neutralizing do inside the calls
    named above. Those belong to their own specs.
- Selection, hotkey, right-click resolution, group movement, train, build and cancel validation
  make no draw.
- Per-unit loops follow selection slot order. Group movement is prepared from the whole selection
  before the first unit is given its order, so no unit's new order affects another's destination.
- The selection walk purges dead units as it goes. Preparing group movement walks it once before
  the per-unit walk, so both see the same units.

## 6. Observability

- **Selections** are read by every later command of that player, and by nothing in the object
  step. They have to be kept exactly, including slot order and the unrestricted slot 0.
- **Hotkey groups** are read only by later hotkey commands. They live in the game struct, so a
  full-state dump sees them.
- **History stamps** are read only by snapshots and by the client's recent-group lookup. Only
  their order matters (3.6).
- **Rally points, user action flags, build queues, research and upgrade state, resources and
  energy** written by commands are read by the order bodies and production.
- Pause credits, cheat flags, game speed, latency, turn rate, pings and chat are not simulation
  state for a replay simulator.

## 7. Limits and failure

- Live: a malformed or unknown command drops the rest of that player's turn. Replay: only that
  command.
- Selections hold 12. Select refuses a count above 12; shift select refuses a result above 12.
- The build queue holds 5. Train and morph are refused when it is full, or when
  `check_unit_requirements` finds slot 4 in use.
- Hotkey group index 18 is accepted and addresses the next player's group 0 (3.5).
- `selection_hotkey_last_used_frames` is `u16`. With all eight stamps at 0xffff, the slot search
  picks none *(cannot happen before 65,535 turns)*; the engine then takes slot 7.

## 8. Differences from OpenBW (1.16.1)

- **Selection ownership.** OpenBW's `action_select` and `action_shift_select` admit any
  multi-selectable unit after the first. SC:R also requires `unit.player == command_user` for
  every slot after 0.
- **Hotkeys and selection history.** OpenBW has no hotkey handling at all. SC:R keeps 18 groups
  per player in the game struct, rewrites groups on recall, and snapshots the selection into
  history groups 10 to 17 (3.5, 3.6).
- **Targeted order.**
  - SC:R refuses orders 0x74 and 0x76 at the command.
  - It accepts order 0x9b (CTFCOP2), which OpenBW refuses.
  - The self-target exceptions are explicit (landed building rally, defiler 0x77, transport 0x70).
- **Right click.**
  - SC:R turns a hallucination's harvest action into move/attack.
  - Action 5 resumes an unfinished Terran building with 0x21 only when its builder is not working
    on it.
  - Not compared resolver by resolver against OpenBW's `get_default_order`.
- **Unit tags.** OpenBW knows only 11-bit indices. SC:R switches to 13 bits when the unit capacity
  is above 1700, for legacy and extended commands alike.
- **Extended commands** 0x60 to 0x66 and the network-only 0x5f and 0x66 do not exist in 1.16.1.
- **Group movement** matches OpenBW's `calc_group_move` and `get_group_move_pos` in every detail
  compared:
  - the inclusive inside test;
  - the 192 and 256 spreads;
  - the area square root;
  - the walk step and fallback;
  - the region and neighbor test.

  Not compared: whether SC:R's `find_last_reachable_pathing_region` equals OpenBW's long-path
  search.

## 9. Differences from `broodrep`'s parsing

What a replay reader must do, compared with `broodrep` today, to feed this engine the commands the
game executes:

1. **Read extended tags as `u32`.**
   - `broodrep` reads 0x63 to 0x65 as a `u16` tag plus 2 bytes of padding, and 0x60, 0x61 and
     0x62 as a `u16` tag plus a `u16` "extra". The game reads one `u32` tag (layouts in 2.1).
   - Decode the tag with `s = 13` when the replay's unit limit (`LMTS` units) is above 1700,
     else `s = 11`: index `t & ((1 << s) - 1)`, use counter `t >> s`, compared in full (2.2).
   - The same width rule applies to the zero-extended tags of the legacy commands.
   - Under the extended limit, `broodrep`'s tags are wrong.
2. **Keep the user byte per command and resolve it as the game does.** Match it against the
   storm id of the replay's 12 player and 4 observer slots, and use that slot's player id. A
   command whose user matches no slot is skipped (1.1).
3. **Keep file order, and merge consecutive records with the same frame tag into one batch**
   (1.1). The engine runs at most one batch per step, so the reader must not reorder or
   deduplicate frames.
4. **Lengths come from the game's rule**, not a per-id guess:
   - 0x09 to 0x0b: `2 + 2 * count`;
   - 0x63 to 0x65: `2 + 4 * count`;
   - everything else: the 2.1 table.

   A select command with `count > 12` is still read at that length; the engine ignores it.
5. **Refuse ids the game cannot have written.** `broodrep` accepts 0x38 to 0x48, 0x54, 0x5b and
   others. The game has no replay length for them, so no replay it wrote holds one. Ids with a
   length but no handler (0x24) must still reach the engine as "skip this command"
   (`Command::NoEffect`).
6. **Pass through 0x57 (leave game).** In a replay it eliminates the player (4.13), so it is
   simulation input, not metadata.
7. **0x37, 0x5d, 0x5f and 0x66.**
   - `broodrep` gives 0x37 6 data bytes. The game's replay length table (2.1) gives it 1, but
     the command is 7 bytes in a live turn (`send_sync_command`) and is never
     recorded.
   - `broodrep` does not know 0x5d (5 bytes), 0x5f (2) or 0x66 (4). None can appear in a replay
     this build wrote.
   - A reader may treat all four as errors.

The reader may drop commands the table marks "no" before handing a batch to the engine. Dropping
one changes nothing the simulation sees, as long as per-command skipping is preserved. That
includes 0x0f: the trigger step's frame delay, the one thing a speed reaches, is an input of the
game's setup (`UmsSetup::trigger_frame_ms`, `map-settings.md` 6), not a command.

## 10. Design notes

- Selections as 8 × 12 slot indices, plus hotkey groups as tags and the history stamps, in the
  game state (`crates/broodling-core/src/select.rs`).
- A replay's commands are decoded once by `broodling-load` into an enum (`Command`), each batch
  with its player resolved; the step function takes a frame's batch in order. A live turn's bytes
  are decoded one command at a time as `LiveGame` walks them, the select family without
  allocating (`live-play.md` 6).
- The ruleset carries nothing new from this spec. The tag width is a property of the pool limits.

## 11. Open questions

- **History stamps.**
  - The value of `game_frame_count` when frame 0's commands run, live and in playback. Playback
    reads frame + 1 from frame 15 on (witnessed, 3.6); 1 at frame 0 is inferred.
  - Whether the stamps are reset at game start. They read 0 at `init` on Pole Star.
  - Whether a long game wraps them differently live and in playback.

  A capture of the stamps and groups 10 to 17 after a few selections answers the first two.
