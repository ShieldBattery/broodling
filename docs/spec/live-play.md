# Live play

How a live game is driven, as opposed to how its state differs (`live-vs-replay.md`): how the
players' commands reach the simulation turn by turn, how the clients check that they agree, and
what a relay that drives the engine from the per-player command streams sees and needs. Section 6
is the engine's API for that consumer, `broodling_core::live::LiveGame`, section 7 what each
witness shows, and section 8 every way a player's commands can make the engine give up.

Read in the SC:R 13515 binary (64-bit addresses unless marked; `step_game_logic` is
obfuscated and its frame loop was read as raw disassembly around (unnamed); the
32-bit build, which reads cleanly there, is marked "32-bit"), in ShieldBattery's source
(`shieldbattery/game/src`, `shieldbattery/docs/rollback.md`; "SB") and in the rally-point2 relay
(`rally-point2`; "RP2"). *(read)* is the default; *(inferred)*, *(not determined)* and
**witnessed** are marked.

## 1. The frame loop

One iteration of the game loop (`step_game_logic`):

1. In a replay, `step_replay_commands` (`commands.md` 1).
2. Unless a replay is seeking, `advance_turn_timer_and_step_network`:
   `turn_timer_accumulator -= 1000`; if it is still above 0 the frame steps with no network
   turn; otherwise `step_network` runs, and if no turn is ready the 1000 is added back and **the
   iteration ends: no pause check, no frame increment, no object step**. On success the
   accumulator gains `turn_duration_by_speed[speed]` (and, in multiplayer, the sync vision and
   minimap values are captured). `run_game_step_loop` starts the accumulator at
   1000, so the loop's first iteration runs a network step.
3. If paused (`game_is_paused`: the low byte of `is_paused`), only the selection
   flashes step.
4. Otherwise the frame counter (game +0x14C) is incremented and `step_objects` runs, then the
   trigger step.

`step_network`, in order:

1. `receive_storm_turns(0, 12,...)`: every slot's turn for this step. On success
   `apply_pending_player_leaves` runs with the RNG enabled: the departures of
   section 4, before any command of the turn. Without a turn for 2500 ms the game enters
   `wait_for_network_turns`.
2. `flush_local_turns_to_latency_depth`: sends the local player's next turn.
3. `process_received_game_commands`: for storm ids **7 down to 0**, a slot whose
   `net_player_flags` lacks 0x20000 (no turn this step) is skipped; otherwise `command_user` =
   `net_player_to_game[s]` (the team's main player in a shared control game), `unique_command_user`
   = `net_player_to_unique[s]` (the slot itself), and its turn goes through `process_commands`.
   Observers' turns (storm ids 0x80 to 0x83) are never run. The RNG is enabled throughout.
4. `game_frame_count += 1`: the turn counter, which stamps the selection history
   (`live-vs-replay.md` A3).
5. `record_turn_sync_slot`: the sync checksum of section 3.

So a command in the turn dispatched while the frame counter reads F runs before F becomes F + 1
and before that iteration's object step.

**`process_commands`, live side**. The turn is walked command by command, each
length from the game's table (select commands `2 + 2n` and `2 + 4n`, sync 0x37 seven bytes). An id
below 5 or above 0x69, an id with no handler (0x16, 0x17, 0x24, 0x38 to 0x54, 0x59, 0x5B, 0x5E,
0x67 to 0x69) or a command longer than what is left **ends the turn: the rest is dropped**. After
each handler, whatever it did, the command goes to the replay (`add_to_replay_data`, section 2).
Live-only behavior:

- 0x57 Leave Game does nothing (`cmp is_replay, 0; je ret`) but **is recorded**: a departure
  comes only from Storm (section 4).
- 0x10 pause is refused while paused or unless `player_can_pause_game(unique_command_user)`
  (a human slot with `pauses_remaining` (game +0xE628) above 0); then the game pauses
  and the slot's count drops by one. 0x11 resume needs only the game paused: anyone may resume.
  Pause and resume write nothing else synced (the elapsed-seconds bookkeeping they touch is read
  only by the results screen).
- 0x0F speed and 0x08 restart are ignored in multiplayer; 0x12 cheats act only with the
  template's cheats on; 0x55 latency, 0x56 replay speed, 0x5D seek, 0x58 ping and 0x5C chat
  touch no simulation state.
- 0x5F turn rate and 0x66 dynamic turn rate change `game_data.turn_rate` and recompute the turn
  durations: they move which frames later turns land on.
- 0x0D shared vision: for each requested player t, 7 down to 0, `can_change_shared_vision_between_
  players(command_user, t)` must allow it or the whole command is refused: never
  from a slot of type 9, always to one, otherwise only where the template allows alliances, is not
  in tournament mode and the game is not matchmade (Battle.net's matchmaker; ShieldBattery has
  none). 0x0E alliance needs `alliances_allowed` (the same four tests).
- 0x37 sync: the receiver's check of section 3, and every turn must hold exactly one 0x37 or
  0x05, else the slot is marked out of sync.

## 2. Turns, frames and the replay

**Turn duration.** `recompute_turn_durations` divides the frame time of each speed
by the turn rate (`game_data.turn_rate` if 1 to 24, else the network provider's default, 24 at
most), with 1000 the least. At Fastest (42 ms a frame) a turn covers 1 frame at turn rate 24
(992, raised to 1000), 1.19 at 20, 1.49 at 16, 1.98 at 12 and 2.98 at 8; the fraction is carried
in the accumulator, and the frames between turns step with no commands.

**Latency.** A client keeps `builtin_turn_latency + net_user_latency` of its own turns in flight:
the first is `clamp(provider default_turns_in_transit, 2, 8)` (set in `choose_snp`;
the Battle.net provider's value comes from Storm at run time, *not determined*), the
second 0, 1 or 2 for Low, High and Extra High (command 0x55). A command issued
locally therefore runs that many turns later. Latency moves only when a command runs, never which
turn it is part of.

**ShieldBattery.** Its games run at Fastest (`game_speed: 6`, SB `game_state.rs` 1455), turn rate
24, latency Low (server `game-loader.ts` 1353-1358), so **one network turn is one frame**. Its
netcode replaces Storm's transport (`netcode_v2`): every step consumes exactly one turn from every
slot still in the game, so a slot's k-th in-game turn runs on step k on every client
(SB `rollback.md`, `input_table.rs`); storm id equals the relay's slot number; a client's pipe
depth (the relay's latency buffer) changes only how early its turns are sent. While paused, turns
keep being consumed and frames do not advance.

**The first turn.** *The owner's statement: turns land on frame + 1, one frame (42 ms) later.*
What the sources say:

- `game_frame_count` is zeroed at the top of the game loop's prelude (SB `netcode_v2/mod.rs`
  1088-1092; the binary's static xrefs show only the lobby-time resets, `reset_turn_network_state`,
so the prelude's write is in obfuscated code *(not determined in the binary)*).
- Before the loop, one network step runs at frame counter 0 (SB `mod.rs` 572-588). In a
  **rollback** session it consumes no turn: it dispatches an empty stand-in for every slot
  (`mod.rs` 1429-1436). In a **lockstep** session it consumes every slot's turn 0 (`mod.rs`
  1439-1451). The binary shows the loop's own first network step at counter 0 (step 2 of
  section 1); the prelude step is SB's reading of the obfuscated tail of
  `run_initialized_game_loop` *(not seen in the binary)*.
- So in rollback **turn n runs while the frame counter reads n** (SB `input_table.rs` 4-6: "a
  slot's k-th in-game turn is dispatched by step k"), its commands act in the object step that
  makes frame n + 1, and the turn counter reads n + 1 while they run (the stamp ShieldBattery's
  replay playback also gives, SB `bw_scr.rs` 5504-5517). In lockstep turn 0 runs in the prelude
  and turn n ≥ 1 while the counter reads n - 1, so turns 0 and 1 both run at frame 0.

The owner's statement agrees with the rollback reading (a turn's commands first act in the frame
after the one its step starts from); neither the binary nor ShieldBattery's source contradicts it.
SB's own comments describe a further frame of input delay: a turn flushed while step s runs is
dispatched at step s + pipe depth (`mod.rs` 3888-3898). Which step a turn runs on is **not
witnessed**: a replay records the frame a command ran on, never the turn it came in (section 7).

**Contents of a turn.** After sending its turn each player sends its sync command 0x37, so every
turn holds one 0x37 (or, from an observer or with sync off, a 0x05 no-op); an empty turn is a
single 0x05 (`flush_outgoing_command_turn`). ShieldBattery filters every turn before
the native processor sees it, the local player's echo included (SB `bw_scr/patching.rs` 113-293,
`bw/commands.rs` 231-350), walking it with the game's lengths (save and load end at the first
zero byte from offset 5) and stopping at the first unknown or overrunning command:

- a command naming a unit tag outside the pool is dropped: with `units` the pool's slots and an
  index mask of 0x1FFF above 1700 slots, else 0x7FF, a tag is bad when it is not 0 and its index
  is 0 or above `units`; the tags checked are every select tag, the target of 0x14, 0x15, 0x60,
  0x61 (offset 5) and the passenger of 0x29, 0x62 (offset 1);
- save and load (0x06, 0x07) are dropped; hotkey 0x13 is kept only for a group below 18; replay
  speed 0x56 only if 10 bytes long with pause below 2, speed below 7 and multiplier 1, 2, 4, 8
  or 16; replay seek 0x5D is kept;
- an observer's commands other than 0x05, 0x5F and 0x66 are dropped (moot: observers' turns
  never run);
- if nothing was dropped the turn passes whole, unparsed tail included; otherwise it is the kept
  commands up to the last one parsed.

In rollback sessions 0x37 is stripped both ways. The relay rejects a turn with an unknown id,
save or load, or a truncated command, and strips 0x55, 0x56, 0x57, 0x5D, 0x5F, 0x66 and 0x13 with
a group of 18 or more from what peers receive (RP2 `relay/src/validation.rs` 60-101, 163-220);
the local echo keeps them.

**The replay.** `add_to_replay_data` records each command after its handler, tagged
with the **frame counter** (game +0x14C, not the turn counter) of that moment, under the storm id
of its slot. Commands of 256 bytes or more, and the ids 0x05, 0x06, 0x07, 0x08, 0x10, 0x11, 0x37,
0x55, 0x5F and 0x66, are not written. A record opens (`begin_record`) when the frame
differs from the open one's or when the storm id and command would take its content to 255 bytes
or more; a record closing empty leaves no trace. So the replay batch tagged F is:

1. chat the recording client injected before the step's turns (lockstep; ShieldBattery runs chat
   from its relay's control stream through `process_game_commands` at its own frame, so each
   client's replay has it elsewhere);
2. the departures applied at the step that ran while the counter read F, each a 0x57 under the
   leaver's storm id (section 4);
3. then, for storm id 7 down to 0, that slot's turn for the step, filtered, without the excluded
   ids.

While paused the counter does not move, so several steps' commands share one batch. The other
direction is not unique: empty turns, keep-alives, sync commands and pauses leave no trace, so a
replay gives the commands at their frames but not the turn stream. In ShieldBattery's rollback
sessions only confirmed simulation is recorded (SB `rollback.md`). **Witnessed**: inverting this
rule reproduces twelve ShieldBattery replays' command sections byte for byte (section 7).

## 3. Detecting a desync

**The native sync checksum** (`record_turn_sync_slot`). One slot of a 16-entry
ring (`sync_data`, 0x10C bytes each) is recorded per network step, after the step's commands and
the turn counter, with the RNG disabled around the hash and nothing drawn; one record is made at
start by `initialize_turn_sync_checks`. Each record:

```text
slot  = slot + 1, 0 at 16                 (advanced first)
k     = k + 1, 0 at kind_count            kind = kinds[k]; multiplayer kinds = [1, 2]
H     = kind 1: over the active units in list order, H = rol3(H ^ U(unit))
        kind 2: G = 0; for p = 11 down to 0: G = rol3(rol3(G ^ minerals[p]) ^ gas[p])
                H = rol3(rol3(seed ^ rol3(G)) ^ frame counter)
U     = rol3(hp' ^ rol3(y ^ rol3(x ^ rol3(energy ^ rol3(shields ^ rol3(unit id))))))
        hp' = (hp + 0xFF) >> 8 (arithmetic); x, y the sprite's position, sign-extended
M     = over row `row` of the map's tile flags, M = rol3(M ^ (flags & 0xBFFFFFFF));
        row = row + 1, 0 at the map height
V     = (minimap_tile_vision_mask ^ local_visions) << (8 - local_player_id)
hash  = X ^ (X >> 16) truncated to 16 bits, X = V ^ M ^ H
```

`rol3` rotates 32 bits left by 3 (`hash_unit_state_for_sync`, `hash_global_state_for_
sync` (unnamed), inlined in the 32-bit build; the vision term..
(unnamed), folded). **The vision term is the same on every playing
client**: `init_game` writes `local_visions = 1 << p` and `minimap_tile_vision_mask =
local_visions << 8` and only replay and observer paths change them, so
for any player p, `V = ((1 << (p + 8)) | (1 << p)) << (8 - p) = 0x00010100`. The previous reading
that this term made the 16-bit hash client-dependent was wrong: it is mixed in, but constant.

**Witnessed**: the game's own `record_turn_sync_slot`, called at 496 dumps, gives the hash this
formula gives from the engine's state for both kinds (section 7, witness 3); the vision term there
is the playback client's.

The slot also holds a vision state byte, two minimap bytes and 256 per-row vision XORs, built
while drawing (`fog_vision_update_and_sync_hash`, from the camera's first and last
sprite rows; the minimap bytes from the minimap draw).

The checksum travels as command 0x37 (`send_sync_command`), seven bytes:

| Byte | Value | Same on every client |
|---|---|---|
| 0 | 0x37 | yes |
| 1 | `kind | slot << 4` | yes |
| 2-3 | the 16-bit hash, little-endian | yes |
| 4 | the vision state byte: a fold of the local player's vision bits over the camera's rows | no |
| 5 | the camera's first row | no |
| 6 | the local minimap marker count | no |

The receiver (`verify_peer_sync_slot`) compares the sender's minimap bit, a fold of
16 rows of its own per-row vision masked to the sender's vision bit starting at the sender's row,
and the hash and kind; a mismatch sets `net_player_flags[sender] = 0x10000` and the partition
logic drops the minority with reason 0x40000006 (`resolve_network_timeout_partition`),
which reaches the game as a departure (section 4). So the vision bytes are checked
pairwise by the clients themselves; the relay compares bytes 2 and 3 only, of the first 0x37 of
each turn, in lockstep sessions only (RP2 `consensus/maker/sync.rs` 31-35, 161-208,
`consensus/sync/mod.rs` 37-55). That agrees with the owner's account: ShieldBattery uses its own
`StateHash`, not the native checksum, with rollback on (0x37 is stripped both ways, SB
`bw_scr/network.rs` 279-285, `patching.rs` 129-136), and the relay ignored the vision part. Whether
the vision data is sent "rolling" is not shown by either source beyond byte 5 naming the first of
the 16 rows checked.

**ShieldBattery's `StateHash`** (rollback sessions only; SB `rollback/state_hash.rs`): FxHash64
(fxhash 0.2.1) components over: the frame counter and the **six words from the RNG seed**, then
the minerals and gas, the supplies, the upgrade and tech levels (the game's four arrays as bytes),
the active and hidden units in list order (position and movement, ids, shields, energy, flags,
orders, cooldowns, build queue, targets as `(use counter << 16 | unit id) + 1`) with each list's
count, and the bullets with their count; the combined hash is FxHash64 of the six components. The
six RNG words (same layout in both builds, seed) are: the seed;
the game's random seed (+0x4: the lobby's seed in a live multiplayer game, `recv_lobby_game_init`,
but `time(0)` on the single-player path brooddump plays replays on); the draw total
since `reset_synced_rng` in `init_game`; the enable flag (0 between steps); and the draw counters
of sources 0 and 1 (`rand_synced` counts `counts[source]` and the total with every enabled draw).
Source 0 is `initialize_bullet`'s launch-spin side roll,
source 1 its miss roll; no other site passes either. The draw total and
both counters are **witnessed** against every dump (`rng draws` in the oracle's comparison).
ShieldBattery takes the hash after every step whose position (turns dispatched) is a multiple of 8
from 8, sends it once the step is confirmed, and the relay judges it on exact equality by majority
with a deadline (RP2 `consensus/sync/hashes.rs`). **Witnessed**: the engine's hash equals one computed over the
real game's memory by ShieldBattery's own code at 496 dumps (section 7, witness 3).

## 4. Inputs besides the players' commands

- **Pause and resume** (0x10, 0x11): in the turn stream (section 1). They set the pause flag,
  which stops the frame step but not the turns. ShieldBattery offers a pause only while the
  player has one left (three each) and debounces presses; the relay forwards both untouched.
- **Game speed** (0x0F): ignored in multiplayer. ShieldBattery games run at Fastest.
- **Latency, turn rate, dynamic turn rate** (0x55, 0x5F, 0x66): latency changes only which turn
  a local command is sent in; the other two change the turn duration. ShieldBattery strips all
  three and changes the pipe depth through its relay instead (`BufferDirective`), which moves no
  command.
- **A player leaving or dropping.** `handle_network_player_leave_reason` stores
  Storm's reason in `pending_leave_reason[slot]` (3 when Storm gives none). At the next step that
  receives turns, `apply_pending_player_leaves` (its loops
   read by emulation) walks storm ids 0 to 7 then 0x80 to 0x83, and for each pending
  reason in game calls `handle_game_player_departure(storm, 0, reason, preserve)` with `preserve`
  set for every non-observer, each departure finishing before the next. Its live side:
  1. `Pu` = `net_player_to_unique` in a shared control game, else `net_player_to_game`; `Pg` =
     `net_player_to_game` (the team's main player in a shared control game).
  2. The net player is marked left (`net_players[i]` state 2).
  3. The trigger execution timer is set to 1 (`schedule_trigger_execution_immediate`), for an
     observer too.
  4. With `preserve`, `[0x57, reason & 0xFF]` is recorded under the leaver's storm id.
  5. An observer's departure ends here.
  6. The trigger marks: outside shared control on `Pu`; in a shared control game on `Pg`, and only
     when `count_connected_human_players_on_team(force of Pu)` (human slots of the force whose
     storm id is a net player still in the game) is 0. **Reason 0x40000006 (a drop) writes result
     1, any other result 2** (their annotated names are swapped).
     Either clears the player's trigger list; if its result was 0 the player is eliminated
     (`death.md` 1.11).
  7. On a drop with no connected human left on the force, game +0x2C72 + storm id is set to 1
     (`player_was_dropped`; read by nothing synced found).
  8. `Pu`'s selection is cleared, and game +0xF1 becomes Storm's player count.

  ShieldBattery carries a leave as a relay `LeaveDirective` (slot, reason, final turn count):
  reason 0x40000006 for a drop (a lost link, a desync eviction), 3 for a player who quit. It
  applies at the step that would dispatch the departed slot's turn numbered `final_turn_count`,
  with no turn from that slot in it, through the native `apply_pending_player_leaves`, before that
  step's commands (SB `bw_scr/network.rs` 893-914, 1021-1053; RP2 `client/src/leave/mod.rs`).
- **The seed** is the host's lobby record 0x48 (the seed, then eight bytes of 8), sent before the
  game; ShieldBattery's server chooses it and the relay forwards it.
- **Chat** (0x5C) and **minimap pings** (0x58) do not touch the simulation; they are recorded.

## 5. What a relay sees

A ShieldBattery relay receives every slot's turns as `(slot, seq, commands, frame at send)`,
validates them and forwards them in arrival order; clients restore each slot's order by
sequence. Arrival order inside a step carries no meaning: the step takes one turn per slot and
runs them by storm id, 7 down to 0. So from the per-slot streams alone, with:

- the game setup: map, game type, the roster (storm id per slot), the seed of the 0x48 record,
  and ShieldBattery's logic version and disabled fixes;
- the turn rate and speed (fixed at 24 and Fastest), from which the frames per turn follow;
- every leave with its reason and the step it applies at;
- the netcode mode (lockstep or rollback), which decides the first turn's step (section 2),

a relay can step the simulation one turn at a time, and every client would agree with it. Pause
needs no extra input (it is in the stream); latency needs none. The relay does not keep command
bytes today (its flight recordings hold counters and events).

The relay's input contract has one rule the engine checks: a relay forwards turns only from slots
in the game. A turn from a storm id no slot has is not a player's doing, and the engine marks it
(`Unsupported("a turn from a storm id no slot has")`, `live/turn.rs`); the `live_turns` fuzz target
reaches it with any turn record for an empty slot.

## 6. The engine's API for a relay

`broodling_core::live` (`crates/broodling-core/src/live/`), over `Game`:

```rust
pub struct Turn<'a> { pub slot: u8, pub commands: &'a [u8] }   // storm id, raw bytes
pub struct Leave { pub slot: u8, pub reason: u32 }             // DROPPED or 3 (or any reason)
pub struct TurnTiming { pub turn_duration: u32 }               // SHIELDBATTERY = 1000
pub enum Netcode { Lockstep, Rollback }                        // the pre-loop step's turn

impl LiveGame {
    pub fn start(setup: &GameSetup, timing: TurnTiming, netcode: Netcode)
        -> Result<Self, LiveStartError>;          // source Live, multiplayer set
    pub fn step_turn(&mut self, leaves: &[Leave], turns: &[Turn<'_>]) -> StepReport;
    pub fn step_turn_with(&mut self, leaves, turns, after_objects: impl FnMut(&Game)) -> StepReport;
    pub fn inject(&mut self, slot: u8, commands: &[u8]);   // chat from a control stream
    pub fn sync_check(&self) -> SyncCheck;                 // slot, kind, 16-bit hash
    pub fn state_hash(&self) -> StateHash;                 // components and combined()
    pub fn replay_records(&self) -> &[u8];                 // records the last call closed
    pub fn replay_open_record(&self) -> Option<(u32, &[u8])>;
    pub fn snapshot_buffer(&self) -> LiveSnapshot;         // allocates: set-up only
    pub fn snapshot(&self, snap: &mut LiveSnapshot);       // allocates nothing
    pub fn restore(&mut self, snap: &LiveSnapshot);        // allocates nothing
    pub fn game(&self) -> &Game;
    pub fn turn_count(&self) -> u32;
    pub fn paused(&self) -> bool;
    pub fn has_left(&self, storm: u8) -> bool;
}
```

`step_turn` is one network step (the leaves by storm id ascending, each slot's turn through
ShieldBattery's filter and the game's walk, storm ids 7 down to 0, the turn counter, the sync
record), then the frames the turn timer gives: one at ShieldBattery's timing, none while paused.
A slot with no turn in `turns` has nothing run, as a slot Storm gave no turn. With
`Netcode::Lockstep` the first `step_turn` is the pre-loop step and runs no frame; with
`Netcode::Rollback` `start` runs that step with empty stand-ins. `StepReport` gives the frames
stepped, whether the game is paused and the first departure from the exact contract
(`Game::inexact`).

Notes on the API:

- `replay_records()` and `replay_open_record()` hand out raw bytes in the replay's own record
  format, each record as it closes, rather than frame-tagged `FrameCommands` batches, which own
  vectors: a step writes only into memory reserved at start, and the consumer owns the replay.
  Appended in order with the open record at the end they are a client's command section.
- `sync_check()` returns the ring slot too: bytes 1 to 3 of the 0x37 (`SyncCheck::command_bytes`).
- `inject` runs chat, which ShieldBattery runs outside the turns. The witness needs it to
  reproduce a client's replay; a relay can ignore it (nothing it injects touches the simulation).
- `step_turn_with` exists for the witnesses, which compare state between a frame's object step
  and its trigger step.
- A turn-rate change (0x5F, 0x66) is reported inexact: the turn-duration rounding is not read, and
  ShieldBattery strips both.

**Snapshots.** `Game::copy_buffer` and `Game::copy_from` (`recopy.rs`) copy every pool into
buffers made once; each copy destructures its type without `..`, so a field added later fails to
compile until it is copied. A snapshot also holds the driver's own state (turn timer and counter,
net player table, sync ring, the open replay record).

**What a speculative, rolling-back relay needs beyond the snapshot.** The engine has no rollback
of its own: it gives snapshot and restore, and witness 2 shows a restored game steps as it did
the first time. A relay that limits what each player sees would step turns it has not received
from everyone, then roll back, and would have to build the rest itself:

- a prediction for each missing turn (an empty turn, or the slot's last), and a record of which
  steps used predictions, to find the first step a late turn contradicts;
- a ring of snapshots, or one confirmed snapshot plus the confirmed turn stream to replay from:
  restore costs one copy of the state (about the size of a dump, 3 MB), so a ring of a few
  snapshots is cheap, and stepping forward again is the cost to budget;
- the replay records and any hashes produced by speculative steps held back until confirmed
  (`replay_records` after a restore must be dropped by the consumer: the engine forgets them),
  as ShieldBattery records only confirmed simulation;
- leaves treated as confirmed inputs at a fixed step (`final_turn_count`), since a departure is
  not reversible in ShieldBattery either (it snapshots a barrier there);
- for per-player vision limits, the engine's vision state per player is already synced state; what
  a player may be sent would be computed from it after each confirmed step.

## 7. Witnesses

1. **The replay round trip** (`crates/broodling-oracle/tests/live_round_trip.rs`). Every
   ShieldBattery replay with an enrolled ShieldBattery-mode capture (Pole Star, Anthem, Dragon's
   Lair, the Fighting Spirit 2v2, the seven-player free for all, the `tvz`, `pvt`, `pvz`, `ptz`
   and `pvp` games, and two shared control Team Melee games, `sbteam` and `sbteam2`; with the
   `hash-*` captures of witness 3) is turned
   into a turn stream by inverting the batch rule (`broodling_load::turns`), fed through
   `LiveGame` from the rollback prelude, one step per frame, to the replay's end, and must
   (a) record the replay's command section byte for byte, and (b) equal every dump of its
   captures (2,053 dumps, at `objects` and `frame_end`). Both hold for all twelve replays. The
   inversion itself found the order the rule states in every batch (chat injected by the
   recording client first, then the departures, then storm ids descending). Where a departure is
   resolved differently live and in playback the test names the classes it leaves out
   (`LIVE_DIFFERS`): the seven-player game's three drops at 14547 (live result 1, playback 2), and
   the two shared control games from their departures (1350, 50: section 4 step 6 against
   `live-vs-replay.md` 3.5).

   What it proves: the driver's command walk, its filter, its command users (individual slot and
   team main player), its stamps (the turn counter as frame + 1), its pause-free stepping and its
   ordinary departures, against real state at every frame a capture covers; and the recorder
   against real replays. What it cannot prove: which step a turn runs on (a replay records the
   frame, not the turn; the first-turn offset of section 2), pauses (never recorded), a live
   shared control departure, a drop's result byte, and the live game's sync and seed words.
2. **No allocation and rollback** (`crates/broodling-cli/tests/live.rs`): every ShieldBattery
   replay under `assets/oracle` is stepped through `LiveGame` with a counting allocator armed
   around each step, snapshot and restore; at half its length a snapshot is taken, 120 turns are
   stepped recording `Game::digest` and the state hash after each, the snapshot restored and the
   same turns stepped again: every digest and hash repeats, and nothing allocates.
3. **ShieldBattery's `StateHash` and the native sync hash against the real game**
   (`crates/broodling-oracle/tests/live_hashes.rs`). brooddump (commit `cc8ddaf`) writes into each
   dump: the `StateHash` computed over the game's memory by a port of ShieldBattery's own
   `state_hash.rs` (`sb_state_hash*` keys), and the native sync hash as the game's own
   `record_turn_sync_slot` computes it, called twice at the dump and undone
   byte for byte (`sync_call1_*`, `sync_call2_*`: the row, the ring slot, the kind and the hash),
   with the local vision globals. Three captures in ShieldBattery playback hold them:
   `hash-pvz` (a 1v1, frames 1 to 19200, 148 dumps), `hash-ffa7` (seven players, to 15300, three
   drops and a leave among them, 122 dumps) and `hash-sbteam` (a shared control Team Melee to its
   first departure, `objects` and `frame_end` every 12 frames, 226 dumps). At all 496 dumps, the
   engine's `StateHash` (every component, both counts and the combined hash) and its sync hash for
   the same row and kind, both kinds, equal the game's. Two RNG words of the state hash are taken
   from the dump, being no simulation state: the game's random seed (the time of day on the
   single-player path, the lobby's seed live) and the enable flag, which reads 1 inside the
   trigger step where a `frame_end` dump is taken; the vision term is computed from the playback
   client's own globals (0xFF, 0xFF00, player 0).

   What it proves: the port of `StateHash` field for field, the draw counters, and the native
   kind 1, kind 2 and row terms with the fold, against the real game. What it does not: when
   ShieldBattery samples the hash (after the step, position a multiple of 8), the enable word
   there (read as 0), the live vision term (0x00010100, read), and the ring's phase in a live game
   (one record at start, one per network step, the prelude's included: read, with the prelude
   inferred from ShieldBattery's source).
4. **Turn timing** needs a real live game. A capture of a two-client ShieldBattery game would
   record, on each client: every turn dispatched (slot, sequence number, bytes), the frame counter
   and `game_frame_count` at each dispatch, each leave as applied (slot, reason, step), each 0x37
   sent and received (all seven bytes) and each `StateHash` with its position; the game's own
   replay of each client closes the loop. The engine passes when, fed those turns and leaves
   through `step_turn` with the session's netcode, it reproduces both replays' command sections
   (chat aside), every 0x37's bytes 1 to 3 and every `StateHash`. That settles the first turn's
   step in lockstep and rollback, the ring's phase, pauses (two players pausing and resuming), a
   drop's result and a live shared control departure. The smallest way: ShieldBattery's own
   client already has the hooks (its rollback probe and desync evidence log turns, positions and
   hashes; `rollback/desync_evidence.rs`, `rollback_probe.rs`), so a debug build that also logs
   each dispatched turn's bytes, run as two clients on one machine against a local relay, needs no
   new reverse engineering; brooddump, which can run several game instances, could do the
   same by hooking `process_received_game_commands` and `step_network`, but would
   also need a lobby and Storm transport between its instances.

## 8. What a player's commands can make the engine give up

A relay that referees a game by stepping this engine stops vouching for it at the first
`mark_inexact`. This section is that attack surface: every mark a player can reach by sending
commands alone in a human-only melee game on a stock map, played live (`step_turn`) under
ShieldBattery's dispatch and command filter (`live/turn.rs`). Marks that need a crafted map, a
modified data file, a computer player, Use Map Settings triggers or replay playback are out of it;
so is a turn from a storm id with no slot, which only the relay can send (section 5).

Found two ways: the `play_commands`, `play_orders` and `live_turns` fuzz targets log each mark an
input reaches (`BROODLING_FUZZ_MARKS`, `fuzz/README.md`), and every `mark_inexact` site was read
for what reaches it. Every row passes ShieldBattery's filter, which checks only tags, hotkey groups,
save and load, and 0x56. The section is done when every row is built and witnessed or carries a
reason it stays.

**Reached by normal play** (a client's own UI sends the command):

| Mark | Reached by | Status |
|---|---|---|
| Infestation (order 0x1B) | a Queen right-clicking a Command Center it can infest | built: Infest, the Queen inside, the Command Center's change and the Infested Terran's sap orders (`spells.md` 3.7); scenarios `infest`, `infested-terran`. Every id the gated dispatch runs has a body, so it marks nothing (`orders/step.rs`) |
| "irradiate inside a transport" | Irradiate on a unit that is then loaded | built (`unit-timers.md` 6); scenario `irradiate-loaded` |
| "a waiting worker leaving a disable" | Stasis, Lockdown or Maelstrom on a worker waiting at a resource | built (`gathering.md` 1.4); scenario `waiting-worker-disabled` |
| "status effects on a two-unit egg" | a spell on a Zergling or Scourge egg | built (`production.md` 1.4); scenario `egg-twin-effects` |
| "canceling a unit other than a building" | Cancel Train on a Nuclear Silo building a missile | built (`production.md` 1.6); scenario `cancel-nuke-train` |
| "a hallucinated Reaver" | Hallucination on a Reaver | built (`spells-protoss.md`); scenario `hallucination-reaver` |
| "destroying a unit whose subunit failed" | a Goliath or Siege Tank trained with one unit slot left | built (`kernel.md`); scenario `turret-no-slot` |
| PoolExhausted (sprites, images) | units, buildings and Pylons enough to fill a pool, or to come within what a client's fog sprites could hold | stays: viewer-dependent; each client's fog sprites (its vision, and ShieldBattery's `startingFog` setting) take slots from the same pools, so the engine marks a creation that leaves fewer free slots than they could hold (`sprites.md` 8.2, 8.4). Under ShieldBattery's `ClientOnlySpritePool` (logic version 7) fog sprites keep to a pool of their own: the reserve is zero, and only a truly full pool is marked |
| "a viewer's fog sprite drawing from the synced generator" | a Scout placeholder unit type (sprite 195: 17 unused or marker types) losing a player's vision, or neutral in a game without map settings | stays below logic version 7: that fog sprite's Init draws from the synced generator on the client that lost sight of it (`sprites.md` 7.2, 8.2); none under `ClientOnlySpritePool` |
| "stale weapon targets on an owner change" | a Command Center lifting off its add-on, a unit attacking the neutral add-on, the center landing back | built (`death.md` 1.8 step 6); scenario `stale-target-addon` |
| "a scarab with no target" | a Scarab whose target goes invisible out of range | stays: the engine cannot know the game's outcome here (`special-units.md` 1.11) |
| DanglingMainImage | a zerg air unit (Overlord, Mutalisk, Guardian, Scourge) cloaked by an Arbiter of its own player dying: its death overlay's next image reads the ended main image through cloak inheritance. An ally's Arbiter never cloaks it, so this takes a Protoss + Zerg team in a shared control game, or a Protoss player who mind-controlled the unit or a Drone | built while the record is followed (`sprites.md` 3.4); scenario `cloaked-scourge-death`. Stays when a fog sprite may have moved the record between the main image's end and the read: viewer-dependent, like PoolExhausted. The engine does not know its viewer, so it gives up from the first time a landed building leaves any player's vision, and from frame 0 in a game without the map's settings whose map holds a neutral landed building, where ShieldBattery's `startingFog` setting frees one as it is first seen (`sprites.md` 8.2). Under `ClientOnlySpritePool` (logic version 7) no fog sprite touches the image free list, so this case does not arise and the read is exact while the record is followed |

**Reached only by a command a client's UI never sends:**

| Mark | Reached by | Status |
|---|---|---|
| Command 0x1D | Order Nothing (one byte, no selection needed) | built (`commands.md` 4.6, `recv_order_nothing`); scenario `order-nothing` |
| "a turn rate change" | 0x5F, 0x66 | stays: ShieldBattery's relay strips both before the clients see them, so a referee fed what the clients run never sees one |
| Spread Creep Stop (order 0x67) | a targeted order 0x67 to a Spore or Sunken Colony | built (`orders.md` 1.9, `order_spread_creep_stop`); scenario `creep-stop` |
| "requirement op 0xFF10 (no nuke), units interpreter" | training a Nuclear Missile (0x0E) from a unit other than a Silo, or a Build naming it | built (`production.md` 1.2, 0xFF0D and 0xFF10); scenario `nuke-nonsilo` |
| "requirement op 0xFF19 (single entity), generic interpreter" | a targeted order 0x61 (Powerup) to a unit of one's own | built (`production.md` 1.2, 0xFF19); scenario `powerup-own` |
| "a build other than a worker's" | a Build with order 0x20 from a Probe, or 0x24 with a type that is no add-on | built (`commands.md` 4.5, `construction.md` 1.6.1); scenarios `build-0x20`, `build-0x24`. Place Add-On still reports a type the engine cannot know (a hangar unit with a child in flight, a worker's harvest target x of 285 or more), or one that passes on a unit that is no building |
| "adding to a full last hotkey group" | Hotkey add to group 17 from slot 7 with the group full | built (`commands.md` 3.5): the last group has no next group to take the tag, and the engine leaves the groups as they are; scenario `hotkey-full-last` |
| NonStock "a Drone or building order with nothing queued" | a targeted Drone Land or Drone Build to a Drone with nothing queued | Drone Land built (`construction.md` 1.5.2); Drone Build stays marked; the real game's behavior is recorded privately |
| "issuing Cloak" | a targeted order 0x6D (Cloak) to a unit with its cloaking tech, with `LogicFix::OrderQueueLimits` off (every stock game) | built (`orders.md` 1.3 step 5); scenario `cloak-targeted` |
| None: weapon target flag 0x20, a silent difference rather than a mark | a targeted order 0x79 (Spawn Broodlings, the one weapon with the flag) at a Probe, Reaver or Warbringer | built: the robotic test reads units.dat 0x4000, not 0x20000 (requires creep), so the engine refuses those targets as the game does (`spells.md` 1.4, `unit_is_robotic`); scenario `robotic-target` |

**Unsettled** (reachability unknown): the legal-position search off a walled region
(`movement/pathing.rs`). An SCV or Probe at its site with nothing queued (NonStock,
`construction.rs` `can_afford_queued`): no command path is known, since the targeted order
refuses both build orders and a Build command cannot name no type; the mark stands as an
assertion. An animation a script lacks (`iscript/anim.rs`) is reachable in normal
play (an Infested Terran given a plain Attack) and built for every entry of 0 and for
SpecialState1 past a count (`iscript.md` 6.1); any other slot past a count is still reported.

**What a live game drops from a player's turn**, for comparison: ShieldBattery's walk stops at the
first unknown id, zero length or truncated command; its filter drops a command naming a tag outside
the unit pool, save and load (0x06, 0x07), a hotkey group of 18 or more and a malformed 0x56; the
game's own walk stops at the first id without a handler. Cheats (0x12), Leave Game (0x57, which
comes only as a leave) and the viewer's commands are recorded and do nothing. Pause is refused when
already paused, from a slot that is not human, or with no pauses left; Shared Vision is refused
whole if any bit fails.
