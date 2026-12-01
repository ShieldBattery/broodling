# broodling

A headless engine that runs StarCraft: Brood War / Remastered game logic. Player commands go in,
exact game state comes out. No rendering and no input handling.

It is being built to match StarCraft: Remastered build 13515 exactly, and every piece is checked
against state captured from the real game. `AGENTS.md` has the ground rules and
`docs/subsystems.md` the map of the work.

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
| `xtask` | Generators for the baked data. |
| `tools/capture.ps1` | Captures state dumps by playing a replay in the real game under brooddump. |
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
```

Each prints the classes of state compared and the number of random draws since the seed, for the
game and for the engine. Every folder under `assets/oracle/` holding a replay and dumps is a
capture. `replay_run` plays each replay from the start and compares at every dump; it stops two
dumps after the first difference unless `BROODLING_ALL=1`. `BROODLING_CAPTURE=<folder>` runs one
capture, `BROODLING_UNTIL=<frame>` stops early, and `BROODLING_WATCH=<slot>` prints one unit's
orders in the game and the engine at each dump.

To look at a capture directly:

```
cargo run -p broodling-oracle --bin dump-state -- assets/oracle/<capture> --boundary init
```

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
