# broodling

A headless engine that executes StarCraft: Brood War / Remastered game logic. Player commands go
in, exact game state comes out. No rendering, no input handling.

Priorities, in order:

1. **Exact.** The same state SC:R reaches for the same inputs. Fast and wrong is worthless.
2. **Efficient.** Faster than the game itself and smaller in memory.
3. **Small and readable.**

Start with `docs/subsystems.md`: the subsystem map, the validation ladder, the decisions made and
the open questions. `README.md` has the layout and how to run each check.

## Sources of truth

- The StarCraft: Remastered build 13515 executables are the spec. That build's version string is
  1.23.10g.
- The specs under `docs/spec/` describe behavior: the algorithm, the data it reads and writes, and
  what of it is observable. They are not a transcription of the decompilation. A spec names the
  game's function where that helps a reader find it, and neither specs nor comments give
  addresses in the executable, which belong to one build.
- Where the game itself has no defined result at some point (it would stop, never return, or
  read or write outside the state the engine models), specs and comments say only what the engine
  does there: it marks the run, refuses the input or cannot know the outcome. What the game does
  at such a point stays out of the repository.
- A capture from the real game outranks a reading of the decompilation.
- OpenBW is 1.16.1: a guide for finding things, never proof. It only knows the legacy unit limit.
- neobrood, an earlier attempt at this engine, never played a full replay correctly. Its
  learnings are leads.
- ShieldBattery patches some simulation behavior (`LogicFix`). Stock SC:R is the baseline.
- Captures of the real game are made with brooddump, a separate tool that is not published.
  broodling only consumes its output, and brooddump code is never copied into this repo.

## Game data

- No game file is committed as it is. What the engine needs is baked by `cargo xtask gen-rules`
  and `cargo xtask gen-tiles` into decoded, typed tables (`crates/broodling-rules`,
  `crates/broodling-tiles`), from files extracted from an install.
- Generated files are never edited by hand. Change the generator and run it.
- The event schema (`proto/`) is a contract with programs outside the repository. Read
  `proto/README.md` before changing it.
- The replays the tests read are checked in under `testdata`; a test over them fails if
  one is missing. Captures and extracted game files live under `assets/`, which is not in the
  repository. The oracle's tests against captures are built only with its `captures` feature,
  and fail without the captures; a test that needs extracted game files skips without them.

## Design freedom

Match what the game does, not how it does it. Do not adopt a data structure or algorithm because
Blizzard used it. Choose what is right for CPU and memory here, including storing data more
compactly and handling special cases separately. A Blizzard mechanism matters only where it leaks
into observable state, and each such leak is written down in the owning subsystem's spec.

## Code standards

- Rust 2024 edition, formatted with rustfmt.
- Clippy clean. No `#[allow]` without a comment saying why.
- The workspace forbids `unsafe`, and the simulation has none. A crate that needs it says why in
  its manifest, keeps the use isolated and documents its safety argument: today the counting
  allocator in `broodling-cli`, the OS IPC transport (Win32/POSIX) and `GameData` heap allocator in
  `broodling-bwapi`, and the code `wasm-bindgen` generates in `broodling-wasm`. Unsafe for speed
  also needs a measurement that justifies it.
- Source files stay at or under 800 lines. Generated tables are the expected exception.
- Factor for compile times: small crates with narrow dependencies, generated data in a crate of
  its own so it compiles once, and nothing heavy in the crates that change most often.
- The simulation core does no I/O and no allocation while stepping, and its result never depends
  on hash-map iteration order, wall-clock time or threads.
- Comments say what the code does and why, and stand on their own: no notes about a particular
  run, capture or working session.
- American spellings.

## Commit messages

- First line: about 70 characters, an action statement ending in a period, such as
  "Add a basic pathfinding implementation."
- Add a body only when it is needed. Keep it short and about intent: why the change was made
  this way, and any subtle gotcha a later reader would otherwise miss.
- Do not narrate the diff or pad the message out.

## Testing

- Unit tests live beside the code they test.
- Scenario tests: each text file under `scenarios/` describes a replay that exercises one
  behavior. `scenarios/digests.tsv` holds the state digests the engine reaches for each and
  marks the ones a capture of the real game confirmed (`docs/scenarios.md`).
- Oracle tests (`crates/broodling-oracle`): the engine compared with state captured from real
  SC:R. They need captures under `assets/oracle/` and are built only with the `captures` feature:
  `cargo test --release -p broodling-oracle --features captures`. A plain `cargo test` runs only
  the oracle's tests over checked-in data.
- Game tests: whole games under `testdata/games`. `digests.tsv` there holds the state digests
  the engine reaches for each, and `verified.tsv` how far captures of the real game confirmed
  them (`testdata/README.md`). A debug build plays the first 2000 frames of each game and
  `--release` plays each to its end.
- Standing rules: `no_alloc`, `determinism` and `live` in `crates/broodling-cli/tests`, over the
  same games.
- Soak and audit: whole replays over a corpus (`docs/soak.md`, `docs/audit.md`).
- Fuzzing: `cargo fuzz` targets in a detached `fuzz/` workspace, run under Linux, or WSL on
  Windows (`fuzz/README.md`).
