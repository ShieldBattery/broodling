# broodling

A headless engine that runs StarCraft: Brood War / Remastered game logic. Player commands go in,
exact game state comes out. No rendering and no input handling.

It is built to match StarCraft: Remastered build 13515 exactly, and every piece is checked against
state captured from the real game. Over a private corpus of several thousand replays, every one
the engine starts (melee or Use Map Settings, with human or computer players) matches the real game
at every sampled dump to its last frame (`docs/audit.md`). `AGENTS.md` has the ground rules,
`docs/subsystems.md` the map of the engine and where it stands, `docs/unbuilt.md` and
`docs/soak.md` where a run leaves the exact contract, and `docs/unwitnessed.md` what is built but
shown by no capture.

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
| `crates/broodling-cli` | Plays replays headless: the `broodling` tool (timing, the corpus soak, state digests, ShieldBattery's fixes) and the no-allocation, determinism and live-driver checks. |
| `crates/broodling-scenario` | Writes scenario replays from the descriptions in `scenarios/`, and generates random ones (`docs/scenarios.md`). |
| `xtask` | Generators for the baked data. |
| `tools/capture.ps1` | Captures state dumps by playing a replay in the real game under brooddump. |
| `tools/audit.ps1`, `tools/digests.ps1`, `tools/scenario-pilot.ps1` | Audit a corpus against the real game, compare two commits' digests over it, and capture and compare generated scenarios. |
| `fuzz/` | `cargo fuzz` targets, in a workspace of their own. |

## Running things

```
cargo test --workspace
cargo clippy --workspace --all-targets
```

The comparisons with the real game need captures under `assets/oracle/` (not in the repository);
without them those tests skip. With them:

```
cargo test -p broodling-oracle --test frame0 -- --nocapture       # state before the first step
cargo test -p broodling-oracle --test early_steps -- --nocapture  # after each early object step
cargo test --release -p broodling-oracle --test replay_run -- --nocapture  # whole replays
cargo test --release -p broodling-oracle --test round_trip -- --nocapture  # import every dump
cargo test --release -p broodling-oracle --test step_conformance -- --nocapture  # one step each
cargo test --release -p broodling-oracle --test live_round_trip -- --nocapture  # live driver
cargo test --release -p broodling-oracle --test live_hashes -- --nocapture  # its hashes
```

The last two drive `broodling_core::live::LiveGame` (`docs/spec/live-play.md`) from each
ShieldBattery replay's turn stream: it must record the replay's command section byte for byte and
reach every dump of the replay's ShieldBattery-mode captures, and its `StateHash` and native sync
hash must equal the ones brooddump computed in the real game where a capture has them.
`crates/broodling-cli/tests/live.rs` holds the driver to no allocation and exact restores.

Each prints the classes of state compared and the number of random draws since the seed, for the
game and for the engine. Every folder under `assets/oracle/` holding a replay and dumps is a
capture. `replay_run` plays each replay from the start and compares at every dump; it stops two
dumps after the first difference unless `BROODLING_ALL=1`. `BROODLING_CAPTURE=<folder>` runs one
capture, `BROODLING_UNTIL=<frame>` stops early, and `BROODLING_WATCH=<slot>` prints one unit's
orders in the game and the engine at each dump.

`round_trip` imports every dump of every capture into the engine (`Game::import`) and compares the
result with the same dump: there must be no difference at all, and a capture with fewer dumps than
its floor fails. `BROODLING_ROUND_TRIP_STRIDE=<n>` checks every nth dump. `step_conformance`
imports each dump, runs the work to the next one (the trigger step, that frame's commands, the
object step) and compares: a step the engine does not mark inexact must give the real state
exactly, and each capture keeps a floor of equal steps that only rises. It prints the map of the
unbuilt (see `docs/unbuilt.md`); `BROODLING_STEP_CAPTURE=<folder>` runs one capture,
`BROODLING_STEP_REPORT=<file>` writes the map, `BROODLING_STEP_TRACE=1` names each step as it runs
and `BROODLING_STEP_DETAIL=1` prints the differences of each differing exact step.

`replay_run`, `round_trip` and `step_conformance` want `--release`. Each runs its captures in
parallel, one worker per hardware thread (`BROODLING_TEST_THREADS=<n>` sets the count; about
450 MB at most with 28), and prints each capture whole, in name order. On 28 threads the whole
release suite takes about three and a half minutes. In a debug build (plain
`cargo test --workspace`, about three minutes) the last two check every tenth dump or step and
skip the floors; `BROODLING_STEP_ALL=1` makes the step test check every step anyway.

A capture is held to a test only once this tree has **enrolled** it there: a row in
`ENROLLED` (`frame0`, `early_steps`), `DUMP_FLOOR` (`round_trip`), `CHAIN_FLOOR` (`step_chain`),
`EQUAL_FLOOR` (`step_conformance`) or `FRONTIERS` (`replay_run`). Any other capture on disk, such
as one another branch recorded for a kind of game this tree does not load yet, is still run and
its result printed, marked as not enrolled, but it cannot fail a test; each test ends by listing
the ones that pass, and the floors below what the run measured. Enrolling names the captures,
comma-separated (`x64/<name>` for a 64-bit capture):

```
BROODLING_ENROLL=scn-lockdown cargo test --release -p broodling-oracle --test frame0 --test early_steps --test round_trip --test step_chain --test step_conformance -- --nocapture
```

Each test adds a row for each named capture that passes it, at its place by name, and raises a
named capture's floor to what the run measured, never lowering one. It changes no other line, so
the diff is the named captures' rows, and it prints, with its errors, each named capture that
does not pass. A name that is not a capture on disk stops the run. For `step_conformance` it also
prints, ready to paste, each differing exact pair of a capture not yet enrolled: each is fixed or
added to `KNOWN_DIFFERENCES` with what is known, after which the capture enrolls. Add the
capture's `FRONTIERS` row in `tests/replay_run.rs` by hand in the same commit. A test whose
enrolled captures fail writes nothing.

Two checks hold the whole engine to its standing rules, over every distinct replay under
`assets/oracle` (to its end in release, the first 2000 frames in debug):
`crates/broodling-cli/tests/no_alloc.rs` fails on any allocation, reallocation or free inside a
step while the game is exact, and `tests/determinism.rs` plays each replay three times (once
through an export and import halfway) and requires identical state digests (`Game::digest`).
`BROODLING_REPLAY=<capture>` checks one replay and `BROODLING_CHECK_ALL=1` plays whole replays in
debug too. The core's `clippy.toml` rejects hash maps, clocks and threads.

To time the engine (each step's least time over three plays, since other work on the machine
adds noise):

```
cargo run --release -p broodling-cli --bin broodling -- bench [<replay>...]  # every replay by default
cargo run --release -p broodling-cli --bin broodling -- sizes <replay>       # record and game sizes
cargo run --release -p broodling-cli --bin broodling -- profile <replay>     # where one game's time goes
cargo run --profile soak -p broodling-cli --bin broodling -- soak <dir>      # a corpus, ranked (docs/soak.md)
cargo run --profile soak -p broodling-cli --bin broodling -- fixes <dir>     # where ShieldBattery's logic fixes act
cargo run --profile soak -p broodling-cli --bin broodling -- digests <dir>   # digests to compare commits (docs/audit.md)
```

To look at a capture directly, or compare one capture with the engine from its start (`init`
and the early steps included) and print where they part:

```
cargo run -p broodling-oracle --bin dump-state -- assets/oracle/<capture> --boundary init
cargo run --release -p broodling-oracle --bin audit -- <capture folder>
```

`tools/audit.ps1` runs that audit over a whole replay corpus: it captures each replay the soak
starts sparsely in the real game and compares it (`docs/audit.md`).

## Regenerating baked data

The generators read files extracted from a StarCraft: Remastered install into
`assets/casc-extracted/` (not in the repository), and the requirement programs from the game
executable:

```
cargo xtask gen-rules
cargo xtask gen-tiles
```

Their output is committed, so this is only needed when a generator changes.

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
