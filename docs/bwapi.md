# Running BWAPI bots

`broodling-bwapi` (`crates/broodling-bwapi`) is a BWAPI 4.4.0 (protocol version 10003)
external-client server and multi-bot match runner built on top of `broodling-core`. One headless
`broodling-bwapi` process can host up to 8 concurrent BWAPI bots in a single match (or mix bots
with the built-in Brood War computer AI), stepping at engine speed with no StarCraft install
required and optionally writing a playable `.rep` replay.

## Usage

Each `--bot` or `--computer` starts a player slot; following per-player flags (`--name`, `--force`,
`--cmd`, `--arg`, `--cwd`, `--env`, `--instance`) apply to that slot. `--map` accepts either a
`.scm`/`.scx` map file or a `.rep` replay (extracting its embedded map).

```powershell
# Two native C++ BWAPI 4.4 bots (e.g. from robotics-facility) playing a 1v1 on Fighting Spirit:
cargo run --release -p broodling-bwapi -- `
  --map map.scx `
  --bot zerg --name ZZZKBot --cmd C:\bots\zzzk\ZZZKBotClient.exe --cwd C:\bots\zzzk\work `
  --bot terran --name UAlbertaBot --cmd C:\bots\ualberta\UAlbertaBot.exe --cwd C:\bots\ualberta\work `
  --seed 42 --replay match.rep

# Mixing a Java (JBWAPI) bot and a native C++ bot:
cargo run --release -p broodling-bwapi -- `
  --map map.scx `
  --bot protoss --name PurpleWave --cmd java --arg -Xms128m --arg -Xmx1024m --arg -jar --arg C:\bots\pw\PurpleWave.jar --cwd C:\bots\pw\work `
  --bot zerg --name Steamhammer --cmd C:\bots\sh\Steamhammer.exe --cwd C:\bots\sh\work `
  --replay pw-vs-sh.rep

# One BWAPI bot against the built-in Brood War computer AI:
cargo run --release -p broodling-bwapi -- `
  --map map.scx `
  --bot zerg --name ZZZKBot --cmd C:\bots\zzzk\ZZZKBotClient.exe --cwd C:\bots\zzzk\work `
  --computer terran

# Manual attach mode (launch unmodified stock BWAPI 4.4 client processes yourself):
cargo run --release -p broodling-bwapi -- --map map.scx --bot zerg --bot protoss

# Spawn unmodified stock BWAPI 4.4 bots on the default shared table:
cargo run --release -p broodling-bwapi -- `
  --map map.scx `
  --bot zerg --cmd C:\bots\stock-bot\Bot.exe --shared-table `
  --bot terran --cmd C:\bots\other-bot\Bot.exe --shared-table
```

Run `broodling-bwapi --help` for the full option list (`--game-type`, `--latency`, `--max-frames`,
`--fixed-positions`, `--complete-map-info`, `--shared-table`, `--bot-logs`, timeouts, and
`--progress`).

## How it works

1. **Multi-bot IPC (`src/transport/windows.rs`, `src/transport/unix.rs`, `src/transport/shm.rs`).**
   Each bot player gets its own 33 MiB `GameData` shared-memory region and lockstep pipe/socket,
   identified by a unique synthetic `server_id` in `1..=i32::MAX`, so a single `broodling-bwapi`
   process can host up to 8 bots concurrently. Client-owned inbound fields are copied out via
   volatile reads before validation.
   - **Windows:** creates `Local\bwapi_shared_memory_<id>` + an overlapped message-mode named pipe
     (`\\.\pipe\bwapi_pipe_<id>`). Accepts both 4-byte native `BWAPIClient` and 1-byte `JBWAPI`
     requests. Spawned bots receive an isolated `SB_BWAPI_INSTANCE` environment variable by default
     (matching ShieldBattery's `robotics-facility` discovery patch), or `--shared-table` / manual
     attach without `--instance` to share the default `Local\bwapi_shared_memory_game_list` table
     with unmodified stock BWAPI 4.4 clients.
   - **Unix (Linux, macOS):** requires a bot client built for this POSIX transport (unmodified
     stock Windows `BWAPIClient`/`JBWAPI` clients only speak Win32 shared memory and named pipes).
     The server opens or creates a private `0700` directory owned by the effective UID
     (`BROODLING_BWAPI_DIR`, else `$XDG_RUNTIME_DIR/broodling-bwapi`, else
     `/dev/shm/broodling-bwapi-<uid>` on Linux or `$TMPDIR/broodling-bwapi-<uid>` on macOS),
     refusing symlinks or group/world-accessible directories, and creates two `0600` files per bot:
     - `bwapi_shm_<id>`: `MAP_SHARED` file mapping of the exact 33,017,048-byte `GameData` struct,
       pre-allocated up front via `posix_fallocate` on Linux and held under an exclusive `flock`
       for crash-safe liveness detection.
     - `bwapi_sock_<id>`: `AF_UNIX` `SOCK_STREAM` socket using a 1-byte lockstep handshake:
       1. Client connects to `bwapi_sock_<id>` and waits for byte `0x02` (`MenuFrame` ready).
       2. Client maps `bwapi_shm_<id>` (`MAP_SHARED`, read/write), verifies `client_version == 10003`.
       3. Each frame: client reads `GameData`, writes inbound commands, sends byte `0x01`, and
          blocks reading byte `0x02` for the next snapshot until `MatchEnd` -> `MenuFrame` or EOF.
     - Spawned bots receive `BROODLING_BWAPI_SHM`, `BROODLING_BWAPI_SOCK`, and `BROODLING_BWAPI_DIR`
       (plus `SB_BWAPI_INSTANCE` when isolated), so sandboxed bots only need filesystem access to
       those two files and their own working directory.
     - Discovery-based clients can also map the 96-byte `bwapi_game_table` (or
       `bwapi_game_table_<instance>`) file containing `GameTable` (`[GameInstance; 8]`), pick an
       unconnected `server_process_id`, and open `bwapi_shm_<id>` + `bwapi_sock_<id>`.
     - **Shared-file trust note:** POSIX file-backed mappings allow a read/write client to call
       `ftruncate` on the shared-memory file; bots are trusted not to resize `bwapi_shm_<id>`. On
       Linux, `posix_fallocate` pre-allocates backing storage at startup; macOS does not support
       `posix_fallocate`, so an out-of-space disk there can surface as `SIGBUS` when pages fault.

2. **Parallel per-frame stepping (`src/runner.rs`).** Every frame, snapshots for all connected bots
   are written and published before waiting on responses, so all bots execute `onFrame` in parallel
   across OS processes and CPU cores. Collected commands (up to the full protocol limit of 20,000
   per frame) are translated into SC:R wire commands (`src/commands.rs`), delayed through a per-bot
   latency queue (default 2 frames, matching LAN Low Latency) that caps each turn at 512 bytes and
   carries overflow to subsequent turns, and stepped through `broodling_core::live::LiveGame` (or
   `Game` when built-in computer AI players are present).

3. **Fog-filtered state (`src/snapshot.rs`, `src/snapshot/units.rs`).** Each bot receives its own
   BWAPI 4.4 view derived strictly from `broodling_core::Game`: per-player tile visibility and
   exploration, creep, buildability, region graph, minitile walkability, fog/detection redaction
   (including cloak shimmer, active burrowed units, and scanner sweep visibility), reciprocal SCV /
   add-on / training build links, Zerg morph completion normalization, mineral graphics variant
   normalization, subunit/Reaver weapon cooldowns, attack-frame detection from materialized main
   images, bullets, nuke dots, and BWAPI events (`MatchStart`, `MatchFrame`, `MatchEnd`,
   `UnitDiscover`/`Evade`/`Show`/`Hide`/`Create`/`Destroy`/`Morph`/`Renegade`/`Complete`,
   `PlayerLeft`, `NukeDetect`).

4. **Legacy pool limits, unit-ID budget, and replay output (`src/replay.rs`).** BWAPI 4.4's
   shared-memory layout fixes `unit_array` at 1700 live entries, `bullets` at 100, and `units` at
   10,000 lifetime IDs (BWAPI IDs are never reused once a unit dies). BWAPI matches therefore run
   with `PoolLimits::LEGACY`; if a single bot view ever sees more than 10,000 distinct units, that
   view is marked exhausted, receives `MatchEnd`, and is dropped cleanly. Bot-only matches driven
   through `LiveGame` can write a `.rep` file via `broodling-scenario`'s container writer,
   containing the recorded command stream and embedded `CHK`.

## Scope and boundaries

- **Protocol:** external-client BWAPI 4.4.0 (`CLIENT_VERSION == 10003`) over Win32 shared memory
  and named pipes on Windows (compatible with stock C++ `BWAPIClient` and Java `JBWAPI`), or over
  POSIX `mmap` and 1-byte `AF_UNIX` sockets on Linux/macOS (requires a client built for this
  transport). In-process 32-bit BWAPI DLL bots need an external-client host (such as the MIT host
  in `robotics-facility`).
- **Bot + computer AI mode:** mixing BWAPI bots with built-in Brood War computer AI runs
  `broodling_core::Game` directly with `multiplayer: false` and no replay recording; unlike
  bot-only `LiveGame` matches, this mode is not an exactness-backed multiplayer configuration.
- **Platforms:** Windows, Linux, and macOS all support both external-process IPC and the
  in-process runner (`run_in_process_match`).
- **Core isolation:** the simulation core contains no `unsafe` code and allocates nothing while
  stepping. All `unsafe` OS FFI, volatile shared-memory access, and `GameData` heap allocation are
  isolated inside `crates/broodling-bwapi/src/transport/`.
