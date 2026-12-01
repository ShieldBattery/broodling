# Live play

How a live game is driven, as opposed to how its state differs (`live-vs-replay.md`): how the
players' commands reach the simulation turn by turn, how the clients check that they agree, and
what a relay that drives the engine from the per-player command streams sees and needs. It ends
with a proposal for the engine's API for that consumer.

Read in the SC:R 13515 binary (64-bit addresses; `step_game_logic` is obfuscated and
its frame loop was read as raw disassembly around (unnamed)) and in ShieldBattery's
source (`shieldbattery/game/src`, `shieldbattery/docs/rollback.md`) and the rally-point2 relay
(`rally-point2`, a git dependency of the game DLL). Nothing here is witnessed by a capture yet:
brooddump plays replays only. *(read)* is the default; *(inferred)* and *(not determined)* are
marked.

## 1. The frame loop

One iteration of the game loop (`step_game_logic`):

1. In a replay, `step_replay_commands` (`commands.md` 1).
2. Unless a replay is seeking, `advance_turn_timer_and_step_network`:
   `turn_timer_accumulator -= 1000`; if it is still above 0 the frame steps with no network
   turn; otherwise `step_network` runs, and if no turn is ready the 1000 is added back and **the
   iteration ends: no pause check, no frame increment, no object step**. On success the
   accumulator gains `turn_duration_by_speed[speed]` (and, in multiplayer, the sync vision and
   minimap values are captured).
3. If paused (`game_is_paused`), only the selection flashes step.
4. Otherwise the frame counter (game +0x14C) is incremented and `step_objects` runs, then the
   trigger step.

`step_network`, in order:

1. `receive_storm_turns(0, 12,...)`: every slot's turn for this step. On success
   `apply_pending_player_leaves` runs with the RNG enabled: the departures of
   section 4, before any command of the turn. Without a turn for 2500 ms the game enters
   `wait_for_network_turns`.
2. `flush_local_turns_to_latency_depth`: sends the local player's next turn.
3. `process_received_game_commands`: each slot's turn through `process_commands`,
   **storm ids 7 down to 0**, skipping observers and slots without flag 0x20000.
4. `game_frame_count += 1`: the turn counter, which also stamps the selection history
   (`live-vs-replay.md` A3).
5. `record_turn_sync_slot`: the sync checksum of section 3.

So a command in the turn dispatched while the frame counter reads F runs before F becomes F + 1
and before that iteration's object step.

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

**ShieldBattery.** Its games run at Fastest, turn rate 24, latency Low (server
`game-loader.ts`), so **one network turn is one frame**. Its netcode replaces Storm's transport
(`netcode_v2`): every step consumes exactly one turn from every slot still in the game, so a
slot's k-th in-game turn runs on step k on every client (`rollback.md`, `input_table.rs`); storm
id equals the relay's slot number; a client's pipe depth (the relay's latency buffer, 1 to 14
turns) changes only how early its turns are sent. While paused, turns keep being consumed and
frames do not advance (section 4).

**Contents of a turn.** After sending its turn each player sends its sync command 0x37, so every
turn holds one 0x37 (or, from an observer or with sync off, a 0x05 no-op); an empty turn is a
single 0x05 (`flush_outgoing_command_turn`). ShieldBattery filters a turn before the
native processor sees it: commands whose unit tag is outside the pool, save and load, hotkey
group 18 or more, and every observer command but 0x05, 0x5F and 0x66 are dropped; 0x55, 0x5F and
0x66 are stripped from outgoing turns (`bw_scr/patching.rs`, `bw/commands.rs`; the relay
validates the same, `relay/src/validation.rs`).

**The replay.** `add_to_replay_data` records each command as it runs, tagged with
the frame counter of that moment, under the **storm id** of its slot (not the game player). A
new batch opens when the counter differs from the batch being written; a batch is split before
it would reach 255 bytes. A command of 256 bytes or more, and the ids on the exclusion list
(0x05, 0x06, 0x07, 0x08, 0x10, 0x11, 0x37, 0x55, 0x5F, 0x66; `commands.md` 1 item 4), are not
written. So the replay batch tagged F is:

1. the departures applied at the step that ran while the counter read F, each a 0x57 under the
   leaver's storm id (section 4);
2. then, for storm id 7 down to 0, that slot's turn for the step, filtered, without the excluded
   ids;
3. and, on each client separately, any chat it injected locally (0x5C, written at its own frame
   and so differing between clients' replays).

While paused the counter does not move, so several steps' commands share one batch. The other
direction is not unique: empty turns, keep-alives, sync commands and pauses leave no trace, so a
replay gives the commands at their frames but not the turn stream. In rollback sessions only
confirmed simulation is recorded (`rollback.md`), so the replay holds exactly the confirmed
commands.

**Open: the first turn.** In lockstep the pre-loop network step (counter 0) consumes a turn from
each slot; in ShieldBattery's rollback mode that step dispatches stand-ins and consumes nothing
(`netcode_v2/mod.rs`). The offset between a slot's turn sequence number and the frame its turn
runs on may therefore differ by one between the two modes. *(not determined: needs a witness,
section 6)*

## 3. Detecting a desync

**The native sync checksum.** `record_turn_sync_slot` writes one slot of a 16-entry ring
(`sync_data`, 0x10C bytes each) per network turn, after that turn's commands and before the
frame step, with the RNG disabled. Its kind cycles over `sync_check_kinds`, `[1, 2]` in
multiplayer:

- kind 1: over the active units in list order, `h = rol(h ^ hash_unit_state_for_sync(u), 3)`;
  the unit hash folds the unit id, shields, energy, position and displayed hit
  points;
- kind 2: `hash_global_state_for_sync`: every player's minerals and gas, then the
  RNG seed and the frame counter.

Mixed into both: one row of the map tile flags (`& 0xBFFFFFFF`; the row advances each turn and
wraps at the map height) and `(minimap_tile_vision_mask ^ local_visions) << (8 -
local_player_id)`; the result is folded to 16 bits, `(h >> 16) ^ h`. The slot also holds a
vision state byte, minimap bytes and 256 per-row vision XORs built while drawing
(`fog_vision_update_and_sync_hash`, whose rows follow the screen).

The checksum travels as command 0x37, seven bytes: kind and ring slot, the 16-bit hash, and three
vision bytes (`send_sync_command`). The receiver (`verify_peer_sync_slot`)
compares it with its own slot of the same index: the hash and kind, the sender's
minimap bit and 16 rows of vision masked to the sender's vision bit. A mismatch, or a block that
does not hold exactly one 0x05 or 0x37, marks the player out of sync; the minority is dropped
with reason 0x40000006 (`resolve_network_timeout_partition`), which reaches the game
as a departure (section 4).

*Open:* the local vision term is mixed into the 16-bit hash, yet ShieldBattery's relay compares
that hash across clients as the shared part (`relay/src/consensus/sync`). Either the term is
equal on every client in the games compared, or it is folded somewhere the reading missed.
*(not determined)*

**ShieldBattery's `StateHash`** (rollback sessions only; `rollback/state_hash.rs`): FxHash64 over
the frame counter and the RNG words, minerals and gas, supplies, upgrade and tech levels, then the
active and hidden units in list order (position and movement, ids, shields, energy, flags,
orders, cooldowns, build queue, targets as `(unique index << 16 | unit id) + 1`) and the bullets.
It is taken at every step that is a multiple of 8, sent once the step is confirmed, and judged by
the relay on majority with a deadline; the native 0x37 is stripped both ways in rollback games.

## 4. Inputs besides the players' commands

- **Pause and resume** (0x10, 0x11; `recv_pause_game`, `recv_resume_game`):
in the turn stream. They set the pause flag, which stops the frame step but not
  the turns, and nothing else synced. ShieldBattery allows three pauses each.
- **Game speed** (0x0F): ignored in multiplayer. ShieldBattery games run at Fastest.
- **Latency, turn rate, dynamic turn rate** (0x55, 0x5F, 0x66): change only which frames turns
  land on, and so the replay's tags; no simulation state. ShieldBattery strips them and changes
  the pipe depth through its relay instead (`BufferDirective`), which moves no command.
- **A player leaving or dropping.** Storm reports it (`handle_network_player_leave_reason`
   sets the reason, 3 by default); `apply_pending_player_leaves`, at the start of the
  next turn's processing, calls `handle_game_player_departure(storm, 0, reason, preserve)` on its
  live side: the player from the storm id (the unique player in a shared control game), the net
  player marked left, the trigger execution timer set to 1, a 0x57 recorded in the replay under
  the leaver's storm id when `preserve` (every non-observer), then the trigger marks of
  `death.md` 1.11 (in a shared control game only with no connected human left on the force), and
  the selection cleared. ShieldBattery carries a leave as a relay `LeaveDirective` with the slot,
  the reason and `final_turn_count`: it applies at the step that would dispatch the departed
  slot's turn number `final_turn_count`, through the same native `apply_pending_player_leaves`,
  before that step's commands.
- **The seed** is the host's lobby record 0x48 (the seed, then eight bytes of 8), sent before the
  game; ShieldBattery's server chooses it and the relay forwards it.
- **Chat** (0x5C) and **minimap pings** (0x58) do not touch the simulation.

## 5. What a relay sees

A ShieldBattery relay receives every slot's turns as `(slot, seq, commands, frame at send)`,
validates them and forwards them in arrival order; clients restore each slot's order by
sequence. Arrival order inside a step carries no meaning: the step takes one turn per slot and
runs them by storm id, 7 down to 0. So from the per-slot streams alone, with:

- the game setup: map, game type, the roster (storm id per slot, observers after the players),
  the seed of the 0x48 record, and ShieldBattery's logic version and disabled fixes;
- the turn rate and speed (fixed at 24 and Fastest), from which the frames per turn follow;
- every leave with its reason and the turn it applies at;
- the client-side filter of section 2, applied the same way;
- and the first-turn offset of section 2,

a relay can step the simulation one turn at a time, and every client would agree with it. Pause
needs no extra input (it is in the stream); latency needs none (it moves nothing). The relay does
not keep command bytes today (its flight recordings hold counters and events).

## 6. Proposal: the engine's API for a relay

The engine already plays a ShieldBattery replay in ShieldBattery mode (`live-vs-replay.md` 5); a
live game is the third mode, `replay` false and `multiplayer` true. The proposal adds a driver
over `Game`, in `broodling-core`, that owns the frame loop of section 1:

```rust
pub struct LiveGame { /* the Game, the turn timer, the pause state */ }

pub struct Turn<'a> {
    /// The storm id (the relay's slot).
    pub slot: u8,
    /// The turn's command bytes as the slot sent them, before the client-side filter.
    pub commands: &'a [u8],
}

pub struct Leave { pub slot: u8, pub reason: u32 }

impl LiveGame {
    /// From the lobby: setup with `replay: false`, `multiplayer: true`, the 0x48 seed, the
    /// roster, and the turn rate and speed.
    pub fn start(setup: &GameSetup, timing: TurnTiming) -> Result<Self, StartError>;

    /// One network step: the leaves, then each slot's turn (filtered, storm id 7 down to 0),
    /// the turn counter and the sync slot, then as many frames as the turn timer gives (one at
    /// turn rate 24, none while paused). `turns` holds one turn per slot still in the game.
    pub fn step_turn(&mut self, leaves: &[Leave], turns: &[Turn<'_>]) -> StepReport;

    /// The 16-bit hash and kind of the native sync command this step recorded, as each
    /// client's 0x37 carries it.
    pub fn sync_check(&self) -> (u8, u16);

    /// ShieldBattery's StateHash of the current state, at the steps it takes one.
    pub fn state_hash(&self) -> u64;

    /// The batches a client's replay holds so far (chat aside): frame-tagged, in order.
    pub fn replay_batches(&self) -> &[FrameCommands];

    pub fn game(&self) -> &Game;
}
```

`StepReport` says how many frames stepped, whether the game is paused, and the first departure
from the exact contract, as `Game::inexact` does now. Nothing allocates while stepping: the
batches are written to a buffer sized at start, as the replay recorder's is.

**What the engine still lacks for it:** the live side of `handle_game_player_departure` (today
"a live departure" is reported inexact), the turn timer and pause, the client-side command
filter, the 0x37 checksum (its vision term needs the open point of section 3), and ShieldBattery's
`StateHash`.

**Witnesses.**

- *The state side* is witnessed already: a ShieldBattery replay played in ShieldBattery mode is
  the live simulation's commands at their frames, matched to its end for the ten complete games.
- *The turn timing* needs the turn stream itself, which no replay holds. A capture would record,
  on each client of a live ShieldBattery game, every turn it dispatched (slot, sequence number,
  bytes), the frame counter at dispatch, each leave as applied, and each 0x37 and `StateHash` it
  produced; the game's own replay then closes the loop. The engine passes when, fed those turns
  and leaves through `step_turn`, it reproduces the replay's batches exactly, the first-turn
  offset of section 2 included, and every recorded 0x37 hash and `StateHash`. A two-instance
  game on one machine is enough (brooddump is gaining the bypass of the game's single-instance
  check), in lockstep and in a rollback session, so that both sides of the first-turn question
  are seen.
