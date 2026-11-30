# Fuzzing

A detached cargo-fuzz workspace (`[workspace]` in `fuzz/Cargo.toml`, same as `../broodrep/fuzz`),
not a member of the root workspace. Targets:

- `load_replay`: `game_setup_from_replay`, then `LoadedReplay::commands`.
- `decode_commands`: the command stream decoder on raw bytes, with `UserMap::identity(8)`.
- `read_map`: `read_map` on raw bytes as a CHK.
- `start_game`: replay bytes to `GameSetup` to `Game::start`. A replay whose `LMTS` limits are
  above `PoolLimits::EXTENDED` is skipped, because neither the loader nor `Game::start` bounds
  them and the pools are sized from them.

Run under WSL with nightly and `cargo-fuzz` installed, from the repo root:

```bash
cargo +nightly fuzz run load_replay fuzz/seeds/load_replay -- -max_len=65536
cargo +nightly fuzz run decode_commands fuzz/seeds/decode_commands -- -max_len=65536
cargo +nightly fuzz run read_map fuzz/seeds/read_map -- -max_len=65536
cargo +nightly fuzz run start_game fuzz/seeds/start_game -- -max_len=65536 -rss_limit_mb=2048
```

Add `-max_total_time=60` for a smoke run. From Windows:
`wsl -d Ubuntu -- bash -lc 'cd /mnt/c/Users/<you>/Documents/Projects/broodling && cargo +nightly fuzz run ...'`.

Seeds are committed in `fuzz/seeds/<target>/` with a `.seed` extension, derived from small
replays in `../broodrep/broodrep/testdata`. The fuzzer adds what it finds to the same folders;
only `.seed` files are tracked. Regenerate with
`cargo run --bin seed_gen` from `fuzz/`. `fuzz/corpus/`, `artifacts/` and `target/` are ignored;
reproduce a crash with `cargo +nightly fuzz run <target> fuzz/artifacts/<target>/crash-...` and
shrink it with `cargo +nightly fuzz tmin`.
