# Fuzzing

A detached cargo-fuzz workspace (`[workspace]` in `fuzz/Cargo.toml`), not a member of the root
workspace. Targets:

- `load_replay`: `game_setup_from_replay`, then `LoadedReplay::commands`.
- `decode_commands`: the command stream decoder on raw bytes, with `UserMap::identity(8)`.
- `read_map`: `read_map` on raw bytes as a CHK.
- `start_game`: replay bytes to `GameSetup` to `Game::start`. The loader bounds the pool limits
  (`PoolLimits::from_replay`) and the map size, so starting from any replay it accepts must not
  panic.
- `chk_in_replay`: arbitrary bytes as the map of a well-formed replay
  (`broodling_scenario::replay_around`), so the fuzzer gets past the container to the `CHK`
  sections; the first byte picks a Use Map Settings header, one with a computer, or a melee one.
  Loaded, started and stepped 36 frames.
- `play_commands`: a replay command section played on a started game (`common`): the first byte
  picks a base, a replay played to a point (frame 0, 60 or 1500) on its own commands.
- `live_turns`: turns, leaves and injected commands fed to `LiveGame::step_turn` from a
  ShieldBattery base started live, and well-formed commands (as `play_orders` builds them) in a
  slot's turn, so they pass through ShieldBattery's filter.
- `play_orders`: well-formed commands built from the bytes against a base's own units (selections
  of a player's units, targeted orders and right clicks on units or points, builds, trains,
  morphs, research, upgrades, hotkeys and the simple commands), which raw bytes rarely reach. The
  builder (`common/orders.rs`) writes a 13515 client's wire bytes from the scenario generator's
  vocabulary (`broodling_scenario::generate`).
- `scenario_text`: the scenario parser, and for what parses, the replay it builds.

The game-playing targets (`play_commands`, `play_orders`, `live_turns`) check, with the counting
allocator (`broodling_cli::count_alloc`), that a step that starts and ends exact allocates
nothing, and log a step slower than 25 ms to `assets/fuzz/slow/<target>.log` with its input in
hex. The slow log is noise unless the input is slow again outside the fuzzer: the fuzz build keeps
debug assertions and the machine is loaded.

With `BROODLING_FUZZ_MARKS=<dir>` they append each inexactness reason an input reaches that its
base had not to `<dir>/<target>.log`, so running a corpus once (`-runs=0 <corpus>`) counts the
marks a command stream alone can reach. `FUZZ_SHOW=1` makes `play_orders` print the commands it
builds.

After round 2 (four hours on the generator's vocabulary) the `play_orders` corpus reached no mark.
The one `docs/spec/live-play.md` section 8 lists for a targeted order, "a Drone or building order
with nothing queued", needs the order's point to be exactly the unit's own position, which the
builder almost never draws; hand-built controls reach it on 16 bases through the same pass.

The builder also draws a point at a unit's exact position, or at the position of a unit of the
commanding player's selection, as well as anywhere on the map. After round 3 (four hours, the
controls among the seeds) the `play_orders` corpus reaches that mark from 23 inputs, and no
other. `live_turns` reaches only "a turn from a storm id no slot has" and "a
turn rate change", both of them section 8 rows.

The game-playing targets' bases are replays read at start-up from the folder
`BROODLING_FUZZ_BASES` names; without it, from `assets/fuzz/bases` when that folder exists, else
from the games checked in under `testdata/games`. An input picks its base by position in the
folder's sorted listing, so a corpus belongs to the folder it was grown on. `live_turns` uses only
the ShieldBattery games among them. The local corpora under `assets/fuzz/corpus/<target>/` come
from the replays under `assets/` (enrolled captures and scenarios), neither of which is in the
repository, or with none there, from the games under `testdata/games`:
`cargo run --manifest-path fuzz/Cargo.toml --bin corpus_gen` from the repository root.

Run under WSL with nightly and `cargo-fuzz` installed. From the repository root:

```bash
cargo +nightly fuzz run load_replay fuzz/seeds/load_replay -- -max_len=65536
cargo +nightly fuzz run play_commands -- -max_len=16384 -fork=4 -ignore_crashes=1
```

A target run without a corpus folder keeps its corpus in `fuzz/corpus/<target>/`. Name
`assets/fuzz/corpus/<target>` after the target to start from a local corpus `corpus_gen` built.

A Windows-side `~/.cargo/config.toml` that names a `rustc-wrapper` WSL lacks applies under
`/mnt/c/Users/...`; clear it with `RUSTC_WRAPPER= CC_KNOWN_WRAPPER_CUSTOM=`. A target directory
on the Linux side (`--target-dir ~/...`) builds much faster than one under `/mnt/c`.

Add `-max_total_time=60` for a smoke run. Seeds are committed in `fuzz/seeds/<target>/` with a
`.seed` extension, derived from the small replays in `testdata/replays`. Only `.seed` files are
tracked. Regenerate with `cargo run --bin seed_gen` from `fuzz/`. `fuzz/corpus/`,
`artifacts/` and `target/` are ignored; reproduce a crash with
`cargo +nightly fuzz run <target> <artifact>` and shrink it with `cargo +nightly fuzz tmin`.
