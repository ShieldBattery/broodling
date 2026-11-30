# broodling

A headless engine that executes StarCraft: Brood War / Remastered game logic. Player commands go
in, exact game state comes out. No rendering, no input handling.

Priorities, in order:

1. **Exact.** The same state SC:R reaches for the same inputs. Fast and wrong is worthless.
2. **Efficient.** Faster than the game itself and smaller in memory.
3. **Small and readable.**

Start with `docs/subsystems.md`: the subsystem map, the validation ladder and the open decisions.

## Sources of truth

- The SC:R 13515 binaries in Binary Ninja are the spec. The 64-bit build is better annotated. Treat
  the database as read-only unless asked to annotate it. Version string 1.23.10g and build number
  13515 are the same executable.
- A capture from the real game outranks a reading of the decompilation.
- OpenBW is 1.16.1: a guide for finding things, never proof. It only knows the legacy unit limit.
- neobrood never played a full replay correctly. Its learnings are leads.
- ShieldBattery patches some simulation behaviour (`LogicFix`). Stock SC:R is the baseline.
- brooddump code is never copied into this repo. broodling only consumes its output.

## Design freedom

Match what the game does, not how it does it. Do not adopt a data structure or algorithm because
Blizzard used it. Choose what is right for CPU and memory here, including storing data more
compactly and handling special cases separately. A Blizzard mechanism matters only where it leaks
into observable state, and each such leak is written down in the owning subsystem's spec.

## Code standards

- Rust 2024 edition, formatted with rustfmt.
- Clippy clean. No `#[allow]` without a comment saying why.
- As little `unsafe` as possible, ideally none. Any use is isolated, justified by a measurement,
  and documented with its safety argument.
- Files stay at or under 800 lines. Generated tables are the expected exception.
- Factor for compile times: small crates with narrow dependencies, generated data in a crate of
  its own so it compiles once, and nothing heavy in the crates that change most often.
- The simulation core does no I/O and no allocation while stepping, and its result never depends
  on hash-map iteration order, wall-clock time or threads.

## Commit messages

- First line: about 70 characters, an action statement ending in a period, such as
  "Add a basic pathfinding implementation."
- Add a body only when it is needed. Keep it short and about intent: why the change was made
  this way, and any subtle gotcha a later reader would otherwise miss.
- Do not narrate the diff or pad the message out.

## Testing

- Unit tests live beside the code they test.
- Scenario tests: purpose-built replays that each exercise one behaviour, with the expected state
  captured from real SC:R.
- Soak tests: whole replays over a corpus.
- Fuzzing: `cargo fuzz` targets in a detached `fuzz/` workspace, run under WSL.
