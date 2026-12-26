# broodling

A headless engine that runs StarCraft: Brood War / Remastered game logic, very quickly. Player
commands go in, exact game state comes out, without rendering or input handling.

It is built to match StarCraft: Remastered exactly. Over a private corpus of several thousand
replays, every one the engine starts (melee or Use Map Settings, with human or computer players)
matches the real game at every sampled dump to its last frame (`docs/audit.md`).

Where to read next:

- `AGENTS.md`: the ground rules.
- `docs/subsystems.md`: the map of the engine and where it stands.
- `docs/soak.md`: where a run leaves the exact contract.
- `docs/unwitnessed.md`: what is built but shown by no capture.
- `docs/events.md`: the event stream, build order and snapshots the engine can write for
  analysis.

## Layout

| Path | What it is |
|---|---|
| `docs/spec/` | One spec per subsystem, read from the game binary. Each says what is witnessed by a capture and what is not. |
| `crates/broodling-core` | The simulation: state and the step function. No I/O. |
| `crates/broodling-rules` | The game's rules tables, baked into Rust source. |
| `crates/broodling-tiles` | Terrain tileset data, baked the same way. |
| `crates/broodling-load` | Builds the engine's input from a replay: the game setup and the commands. |
| `crates/broodling-lobby` | Resolves a lobby and its seed into the players a game starts with, as the game does. |
| `crates/broodling-oracle` | Reads full-state dumps of the real game and compares the engine against them. |
| `crates/broodling-cli` | Plays replays headless: the `broodling` tool (timing, the corpus soak, state digests of a corpus, of the scenarios and of the checked-in games, ShieldBattery's fixes, anonymizing a replay, event streams) and the checks over those games: their digests, no allocation, determinism, the live driver and the event log. |
| `proto/` | The schema of the event streams: what happens in a game, in protobuf, for programs in any language (`proto/README.md`). |
| `crates/broodling-event-schema` | That schema as Rust types, and reading and writing streams of it. No engine. |
| `crates/broodling-event-tools` | Turns event streams into Parquet tables or JSON lines: the `broodling-event-tools` tool. No engine. |
| `crates/broodling-events` | Writes a game's events, build order and state snapshots as a stream of the schema's records (`docs/events.md`). |
| `crates/broodling-scenario` | Writes scenario replays from the descriptions in `scenarios/`, and generates random ones (`docs/scenarios.md`). Also writes a replay again without its players' names, chat and ids (`testdata/README.md`). |
| `crates/broodling-survey` | Measures how a map's bases mine by playing them: the `broodling-survey` tool (`docs/survey.md`). |
| `crates/broodling-bwapi` | BWAPI 4.4 external-client server and multi-bot match runner (`docs/bwapi.md`). |
| `crates/broodling-wasm` | The survey's measurements as WebAssembly, for a browser. |
| `web/` | The map report page: a map dropped into a browser is measured there, through `broodling-wasm` (`web/README.md`). |
| `xtask` | Generators for the baked data and for the event schema's types, and the check of the schema against its released versions. |
| `tools/capture.ps1` | Captures state dumps by playing a replay in the real game under brooddump. |
| `tools/audit.ps1`, `tools/digests.ps1`, `tools/scenario-pilot.ps1` | Audit a corpus against the real game, compare two commits' digests over it, and capture and compare generated scenarios. |
| `fuzz/` | `cargo fuzz` targets, in a workspace of their own. |
| `testdata/` | The replays the tests read: fixtures for the loader, and whole games with the state digests the engine must reach (`testdata/README.md`). |

## What you can check

The replay and map readers, `broodrep` and `broodmap`, are git dependencies pinned to a commit in
the workspace `Cargo.toml`; `fuzz/Cargo.toml` pins `broodrep` again. To build against a local
checkout of either, add a `[patch]` for its git URL to a Cargo config outside the repository.

How much of the engine a checkout can check depends on what else is on the machine:

- **With the repository alone**, `cargo test --workspace` runs the unit tests beside the code and
  the checks over the games under `testdata/games`. Each is a whole game, and the engine must
  reach the state digests in `testdata/games/digests.tsv`, play it the same way every time and
  allocate nothing while stepping. Captures of the real game checked most of these games, as far
  as `testdata/games/verified.tsv` records. A debug build plays the first 2000 frames of each
  game, and `cargo test --workspace --release` plays every game to its end.
- **With a StarCraft: Remastered install**, the same run also checks the scenario digests. Each
  scenario under `scenarios/` is built into a replay from its text and a bundled map, then
  played, and its state digests are compared with `scenarios/digests.tsv`. Only the maps the
  install bundles are read, from a standard install's `Maps` folder or wherever `BROODLING_MAPS`
  says. Without them the test prints a notice and passes, unless `BROODLING_REQUIRE_MAPS=1` makes
  it fail instead:

  ```
  BROODLING_MAPS="/path/to/StarCraft/Maps" BROODLING_REQUIRE_MAPS=1 cargo test -p broodling-cli --test scenario_digests
  ```

  It takes about 15 seconds in a debug build on many cores, and under two minutes on one.
  `broodling scenario-digests` regenerates the digests file (`docs/scenarios.md`, section 5).
- **Only with the owner's captures**, the oracle tests below compare the engine with memory dumps
  of the real game playing each replay. The dumps are large, made with a tool that is not
  published, and kept on the machine that made them, so those tests are built only with the
  oracle's `captures` feature and fail without the captures. The two digest files stand in for
  them. A game marked `verified=<frame>` and a scenario marked `verified` each had captures that
  matched the engine at every dump, up to that frame for a game, when the digests were recorded.
  An engine that reaches the same digests therefore reaches the states the real game showed, and a
  difference means it no longer does (`testdata/README.md`; `docs/scenarios.md`, section 5).

## Running things

```
cargo test --workspace
cargo test --workspace --release   # whole games, not their first 2000 frames
cargo clippy --workspace --all-targets --features broodling-oracle/captures
```

The feature in the last line makes clippy build the comparisons with the real game too; it reads
no capture.

### Continuous integration

GitHub Actions runs what the repository alone can check, on every push to `main` and every pull
request (`.github/workflows`):

- `ci.yml`: rustfmt and clippy with warnings as errors, over the fuzz workspace too; the debug
  and release tests on x86-64 Linux, x86-64 Windows and ARM Linux, so the engine is held to the
  same digests on each; and the WebAssembly build with the map report's unit tests and build.
- `fuzz.yml`: each fuzz target for twenty seconds, from the committed seeds and the corpora
  `corpus_gen` builds out of `testdata/games`, and for five minutes each on a weekly schedule.

A runner has no StarCraft install and no captures, so the scenario digests, the survey's tests
over real maps and the comparisons with the real game are checked only on a machine that has
them.

### Against the real game

The comparisons with the real game need captures under `assets/oracle/`, which is not in the
repository. They are built only with the `captures` feature of `broodling-oracle`, and fail
without the captures. Every folder there that holds a replay and dumps is a capture. With
captures in place:

```
cargo test -p broodling-oracle --features captures --test frame0 -- --nocapture       # state before the first step
cargo test -p broodling-oracle --features captures --test early_steps -- --nocapture  # after each early object step
cargo test --release -p broodling-oracle --features captures --test replay_run -- --nocapture  # whole replays
cargo test --release -p broodling-oracle --features captures --test round_trip -- --nocapture  # import every dump
cargo test --release -p broodling-oracle --features captures --test step_conformance -- --nocapture  # one step each
cargo test --release -p broodling-oracle --features captures --test step_chain -- --nocapture  # runs of steps
cargo test --release -p broodling-oracle --features captures --test live_round_trip -- --nocapture  # live driver
cargo test --release -p broodling-oracle --features captures --test live_hashes -- --nocapture  # its hashes
cargo test --release -p broodling-oracle --features captures --test games -- --nocapture  # testdata/games
cargo test --release -p broodling-oracle --features captures -- --nocapture  # all of them
```

`frame0`, `early_steps` and `replay_run` print the classes of state compared and the number of
random draws since the seed, for the game and for the engine.

`replay_run` plays each replay from the start and compares at every dump, stopping two dumps after
the first difference. Its switches:

- `BROODLING_ALL=1` keeps comparing past the first difference.
- `BROODLING_CAPTURE=<folder>` runs one capture.
- `BROODLING_UNTIL=<frame>` stops early.
- `BROODLING_WATCH=<slot>` prints one unit's orders in the game and the engine at each dump.

`round_trip` imports every dump of every capture into the engine (`Game::import`) and compares the
result with the same dump. There must be no difference at all, and a capture with fewer dumps than
its floor fails. `BROODLING_ROUND_TRIP_STRIDE=<n>` checks every nth dump.

`step_conformance` imports each dump, runs the work to the next one (the trigger step, that
frame's commands, the object step) and compares. A step the engine does not mark inexact must give
the real state exactly, and each capture keeps a floor of equal steps that only rises. The test
also prints the map of the unbuilt: the reasons the engine left the exact contract and the classes
of state that differ, by frequency. Its switches:

- `BROODLING_STEP_CAPTURE=<folder>` runs one capture.
- `BROODLING_STEP_REPORT=<file>` writes the map to a file.
- `BROODLING_STEP_TRACE=1` names each step as it runs.
- `BROODLING_STEP_DETAIL=1` prints the differences of each differing exact step.

`step_chain` imports only the first dump of each run of consecutive dumps and steps through to the
last, comparing at every dump on the way. Where `step_conformance` restores the real state before
every step, this test keeps the engine's own state across the run, and each capture keeps a floor
of dumps matched that only rises. `BROODLING_STEP_CAPTURE=<folder>` runs one capture here too.

`live_round_trip` and `live_hashes` drive `broodling_core::live::LiveGame`
(`docs/spec/live-play.md`) from each ShieldBattery replay's turn stream. In the first, the driver
must record the replay's command section byte for byte and reach every dump of the replay's
ShieldBattery-mode captures. In the second, its `StateHash` and native sync hash must equal the
ones brooddump computed in the real game, wherever a capture has them. A further check,
`crates/broodling-cli/tests/live.rs`, holds the driver to no allocation and exact restores.

`replay_run`, `round_trip` and `step_conformance` want `--release`. Each runs its captures in
parallel, one worker per hardware thread, and prints each capture whole, in name order.
`BROODLING_TEST_THREADS=<n>` sets the worker count; 28 workers use about 450 MB at most, and on 28
threads the whole release suite takes about three and a half minutes. A debug build takes about
three minutes: there `round_trip` and `step_conformance` check every tenth dump or step and skip
the floors. `BROODLING_STEP_ALL=1` makes the step test check every step anyway.

### Enrolling a capture

A capture is held to a test only once this tree has **enrolled** it there, with a row in that
test's table:

| Table | Tests |
|---|---|
| `ENROLLED` | `frame0`, `early_steps` |
| `DUMP_FLOOR` | `round_trip` |
| `CHAIN_FLOOR` | `step_chain` |
| `EQUAL_FLOOR` | `step_conformance` |
| `FRONTIERS` | `replay_run` |

Any other capture on disk is still run and its result printed, marked as not enrolled, but it
cannot fail a test. A capture that another branch recorded, for a kind of game this tree does not
load yet, is one example. Each test ends by listing the unenrolled captures that pass and the
floors below what the run measured.

To enroll captures, name them in `BROODLING_ENROLL`, comma-separated, writing a 64-bit capture as
`x64/<name>`:

```
BROODLING_ENROLL=scn-lockdown cargo test --release -p broodling-oracle --features captures --test frame0 --test early_steps --test round_trip --test step_chain --test step_conformance -- --nocapture
```

Each test adds a row for each named capture that passes it, at its place by name, and raises a
named capture's floor to what the run measured, never lowering one. No other line changes, so the
diff is the named captures' rows. Each named capture that does not pass is printed with its
errors, a name that is not a capture on disk stops the run, and a test whose enrolled captures
fail writes nothing.

Two parts of enrolling are done by hand. For a capture not yet enrolled, `step_conformance` prints
each differing exact pair, ready to paste; each is fixed or added to `KNOWN_DIFFERENCES` with what
is known, after which the capture enrolls. The capture's `FRONTIERS` row in
`tests/common/frontiers.rs` is added in the same commit.

### The games and the standing rules

Five checks in `crates/broodling-cli/tests` play the games under `testdata/games`. A release build
plays each game to its end, and a debug build plays its first 2000 frames.

- `game_digests.rs` requires the state digests (`Game::digest`) checked in as
  `testdata/games/digests.tsv`, and places a difference between two digests 500 frames apart.
  `broodling game-digests` regenerates the file (`testdata/README.md` says when it may be).
- `no_alloc.rs` fails on any allocation, reallocation or free inside a step while the game is
  exact.
- `determinism.rs` plays each game three times, once through an export and import halfway, and
  requires identical state digests.
- `live.rs` feeds each ShieldBattery game without a computer player to the live driver as its
  turn stream, and requires that stepping, snapshots and restores allocate nothing and that a
  restored game steps exactly as it did the first time.
- `event_streams.rs` writes each game as an event stream with everything in it, which must read
  back whole with nothing in it unnamed.
- `events.rs` plays each game with the event log recording everything (`docs/events.md`), and
  requires the same state digests as a plain play and a stream that holds together.

`BROODLING_REPLAY=<file stem>` checks one game in the last five, and `BROODLING_CHECK_ALL=1`
plays whole games in debug too. Alongside these checks, the core's `clippy.toml` rejects hash
maps, clocks and threads.

### Timing and inspection

The `broodling` tool times the engine and reports on replays. Because other work on the machine
adds noise, `bench` takes each step's least time over three plays:

```
cargo run --release -p broodling-cli --bin broodling -- bench [<replay>...]  # the games under testdata by default
cargo run --release -p broodling-cli --bin broodling -- sizes <replay>       # record and game sizes
cargo run --release -p broodling-cli --bin broodling -- profile <replay>     # where one game's time goes
cargo run --profile soak -p broodling-cli --bin broodling -- soak <dir>      # a corpus, ranked (docs/soak.md)
cargo run --profile soak -p broodling-cli --bin broodling -- fixes <dir>     # where ShieldBattery's logic fixes act
cargo run --profile soak -p broodling-cli --bin broodling -- digests <dir>   # digests to compare commits (docs/audit.md)
cargo run --release -p broodling-cli --bin broodling -- scenario-digests --out scenarios/digests.tsv  # docs/scenarios.md 5
cargo run --release -p broodling-cli --bin broodling -- game-digests --out testdata/games/digests.tsv  # testdata/README.md
cargo run --release -p broodling-cli --bin broodling -- events <replay or dir> [--units] [--all] [--build-order]  # docs/events.md
cargo run --release -p broodling-event-tools -- parquet events --out tables  # docs/events.md 1
```

Two binaries in `broodling-oracle` work on a single capture. `dump-state` shows the capture
directly, and `audit` compares it with the engine from its start, `init` and the early steps
included, printing where they part:

```
cargo run -p broodling-oracle --bin dump-state -- assets/oracle/<capture> --boundary init
cargo run --release -p broodling-oracle --bin audit -- <capture folder>
```

`tools/audit.ps1` runs that audit over a whole replay corpus. For each replay the soak starts, it
takes a sparse capture in the real game and compares the engine with it (`docs/audit.md`).

## A profile-guided build

`tools/pgo.ps1` builds `broodling` with profile-guided optimization in three stages: an
instrumented build plays a training set, the counts are merged, and the release build is made
again with them. Merging needs `llvm-profdata`, which `rustup component add llvm-tools` provides.
The result plays the same states, faster, but the script takes a few minutes, so it is not the
default `cargo build`.

```
tools\pgo.ps1                                          # trains on the checked-in scenarios
tools\pgo.ps1 -Train replays -Replays a.rep,b.rep,c.rep  # trains on replays of your own
```

The result is `target\pgo\release\broodling.exe`. Training on the scenarios needs only the game's
bundled maps, found through `BROODLING_MAPS` or in a standard install by default. Because the
profile is tied to the source it was measured on, it is not committed; run the script again after
the code changes.

## Regenerating baked data

The generators read two inputs: files extracted from a StarCraft: Remastered install into
`assets/casc-extracted/`, which is not in the repository, and the requirement programs from the
game executable.

```
cargo xtask gen-rules
cargo xtask gen-tiles
```

Their output is committed, so this is only needed when a generator changes. The event schema's
types are made from `proto/` alone, with `cargo xtask gen-event-schema` (`proto/README.md`).

## License

Licensed under either of

* Apache License, Version 2.0
  ([LICENSE-APACHE](LICENSE-APACHE) or http://www.apache.org/licenses/LICENSE-2.0)
* MIT license
  ([LICENSE-MIT](LICENSE-MIT) or http://opensource.org/licenses/MIT)

at your option.

## Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.
