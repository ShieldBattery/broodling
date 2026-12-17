# Subsystem map

What the BW / SC:R simulation is made of: the subsystems, the synced state each one owns, the
behaviors that leak across them, and how far each is built. It is the index the per-subsystem
specs under `docs/spec/` hang off; those are read from the 13515 binary and say, claim by claim,
what a capture has witnessed. The tags below mark where a line first came from, before the binary
was read, and a spec that disagrees with a tagged line supersedes it:

- `[sb]` — ShieldBattery's rollback snapshot inventory (`shieldbattery/game/src/rollback/ranges.rs`),
  which lists the memory SC:R's simulation reads and writes.
- `[nb]` — a note from neobrood, an earlier attempt at this engine that is not published, with
  the note's slug.
- `[obw]` — OpenBW (`openbw/bwgame.h`), which is 1.16.1.

## Ground rules

1. **The SC:R 13515 binaries are the spec.** A capture from the real game outranks our reading of
   the decompilation; when they disagree, we misread.
   - 1.23.10g names the same executables: it is the version string, 13515 the build number.
   - OpenBW is a map for finding things, not a spec. It is 1.16.1, knows only the legacy unit
     limit, and Blizzard fixed and broke things since.
   - neobrood's learnings are leads with evidence attached. neobrood never played a full replay
     correctly and its own reviews call parts of it scene-fitted.
   - ShieldBattery patches some simulation behavior (`LogicFix`, versioned per replay in the
     `Sbat` section). Stock SC:R is the baseline; the fixes are versioned rules on top.
2. **Specs state contracts, not mechanisms.** We choose our own data structures and algorithms for
   CPU and memory efficiency. A Blizzard mechanism enters a contract only where it leaks into
   state another subsystem can observe. Examples of leaks: the order units come back from a
   spatial query, which slot a new unit gets, how many RNG draws an action costs, what happens
   when a pool is full.
3. **Every contract ends with three things:** the name of the 13515 function it lives in, a witness
   from the real game (a purpose-built replay or a capture), and a conformance test.
4. **brooddump stays in its own repo.** broodling consumes its output and never copies its code.

## Consumers

The core is designed for the first two. The third is rarer and less important, so it is an
optional layer on top that may cost more, and it never shapes the core.

| Consumer | Priority | What it needs |
|---|---|---|
| Replay analysis | Core | Replay in, state out, as fast as possible. Batch use, possibly WASM. |
| Relay validation (rally-point2) | Core | Step one turn at a time as commands arrive. Many concurrent games per process, so small state and shared immutable data. |
| Live bot client (BWAPI bots in networked games) | Optional layer | Real-time stepping, rollback, a per-player fog-filtered view, command encoding, and state hashes identical to the ones real clients report. |

What follows for the core:

- A `step(commands)` API with no I/O and no allocation while stepping.
- State is one flat, index-linked block. Snapshot, restore and fork are copies, which is what
  relay-side forking needs and what makes rollback free for the bot layer later.
- Rules data and map-derived data are immutable and shared between games.
- Player selections and hotkey groups are simulation state `[sb]`, not UI.
- Queries read state at any frame without disturbing it. Per-player vision is a first-class
  query: which tiles and which units a given player can see at a given frame.

What the bot layer adds, outside the core:

- A BWAPI-shaped view computed from core state, including fog filtering and unit events.
- Command encoding into the native command stream.
- Desync hashes that match real clients: ShieldBattery's `StateHash` in rollback sessions, SC:R's
  native vision-based checksum in lockstep sessions.

ShieldBattery's `feature/bwapi-compat` branch (a BWAPI 4.4 shared-memory server inside the SC:R
DLL) shows what such a layer reads. Almost all of it is state the core carries anyway: unit
orders, targets, cooldowns, timers, queues, per-player visibility and detection, tile flags,
regions and walkability. The exception is attack-frame detection, which reads the main image's
current animation and frame.

The one constraint the bot layer puts on the core: it can only derive its view from state the
core kept. Where the core drops state as unobservable, the layer needs either a way to rebuild it
or an opt-in mode that keeps it. Each such drop is recorded in the owning subsystem's spec.

## North star: how fast can an SC:R replay be simulated?

The measure is exact frames per second per core, with memory per game second. The design
principle: **the cost of a frame should track what changes in it, not what exists.** SC:R steps
every unit, image and timer every frame. Most of them are counting down or doing nothing.

The baseline to beat is the game itself. ShieldBattery's rollback notes (in the ShieldBattery
repository, `docs/rollback.md`) put one SC:R logic step at about 0.25 to 0.45 ms, measured
inside the live game; the game sizes behind that figure are not recorded there. At that rate a
20-minute game, about 28,600 frames, takes 7 to 13 seconds.

**Measured** (`broodling bench`, release, each step's least time over three plays): the 1v1s
that stay exact to their end average 4 to 27 µs per step, a 2v2 31, a seven-player FFA 51 and
an eight-player one 99: 2.5 to 100 times under the game's own step. The worst 1% of steps run
18 to 370 µs and the worst single step about 0.9 ms. A started game holds 2.8 MiB of heap at
the extended limits (1.7 at the legacy ones) plus its map's terrain (0.40 MiB for 128x128,
which games on one map can share: `Game::start_on`), and stepping allocates nothing
(`crates/broodling-cli/tests/no_alloc.rs`). Over a corpus the soak plays about 860,000 frames a
second on 28 threads. A profile-guided build (`tools/pgo.ps1`) takes about a further 1% off the
mean step.

Where the time goes, by sampled profile over 1v1, 2v2 and FFA games: the short path search
nearly three tenths, sprites and scripts a tenth, the finder's upkeep and queries 8%, the
vision refresh 5% and the unit timers 2%.

The levers, with what is built of each:

1. **Deadlines instead of countdowns.** Built for sprites as a lazy count: a sprite whose coming
   walks only count waits down or play frames is not walked, and its images are brought up to
   date when something reads or writes them (`sprites.md` 11). A unit's timer step and status
   tick are skipped by class and when nothing runs (`timers.rs`), and a unit at rest takes a
   short body step of countdowns and the order gate (`unit-timers.md` 7, body-dormant units);
   the countdowns themselves are still eager.
2. **Closed-form accumulation.** Not built. Energy, shield and HP regeneration and construction
   HP ramps are linear with a cap, so they could be computed on read.
3. **Inert images reduced to accounting.** Covered in time by the sleeping sprites above, whose
   skipped frame animations are replayed only when read; the image records themselves are
   still kept.
4. **Per-map memoization shared across games.** Built per game for sight: a reveal's reach set
   is kept by origin tile, height class and range, and a repeated reveal or tile sample is
   skipped while no vision bit changed under it (`vision.md` 7). Terrain, with an index of its
   contours for the short search, is shared between games. Region routes and reach sets shared
   across games are not built.
5. **Broad-phase rejection.** Built for target acquisition: the finder counts its units by owner
   in 256-pixel cells, and a scan that no enemy owner's unit can be in is not run
   (`unit-finder.md` 8), and hands acquisition only the enemy-keyed units of a query. The depot,
   mineral patch and spider mine searches replay the nearest-unit walk over their few
   candidates. A table of 16-pixel coordinate bands turns the finder's lower bounds (queries,
   the short search's unit pass) into lookups. A two-dimensional grid was weighed for the unit
   pass and the border and area queries and not built: their walks are sequential and cheap
   per entry, while a grid's candidates are scattered and must still be ordered by array index.
6. **Storage by kind.** Not built. Slots of depot and larva type are indexed for the searches
   that want only those.
7. **Layout.** Finder entries carry their unit's other-axis range, so walks along one array
   need no second lookup. The unit record is not split.

Movement, collision and pathing are per-frame by nature and are the likely floor.

Every lever needs to know exactly who reads a piece of state and when. That is what the specs are
for: a spec that records observability is what licenses skipping work.

To keep cleverness from making correctness undebuggable:

- **The plain exact engine comes first**, eager and per-frame, on the flat state. It is the one
  built, validated against the real game, which is slow and limited by captures.
- **Each optimization is then a refinement of that engine**, validated against it by differential
  testing over the corpus and random command streams, which is fast and unlimited.
  An optimization that keeps derived state or skips work carries a debug-build check against
  the plain computation. `CARGO_PROFILE_SOAK_DEBUG_ASSERTIONS=true cargo build --profile soak
  -p broodling-cli --target-dir <dir>` then `broodling digests <corpus>` plays a corpus with
  those checks on, and its listing must equal a plain build's (`docs/audit.md`).
- **Measure before designing.** A profile of OpenBW on a replay, and ShieldBattery's rollback
  benchmark for the real game's step cost, show where a faithful implementation spends its time.

## Frame pipeline

The top level is read from the 13515 binary (`step_game_logic` in the 64-bit
build), and so is the object step (`docs/spec/kernel.md`). Whole games played through it match
the real game to their end (see the validation ladder).

The simulation frame counter is the `u32` at offset 0x14c of the game struct. The global the
database names `game_frame_count` is a network turn counter, advanced only by `step_network`,
and is not simulation state.

1. **Commands** tagged with the current frame execute, in stream order, with the RNG enabled.
   - **Rule:** a replay record tagged F executes in the step where the frame counter goes from F
     to F+1, before the object step. It depends only on the tag. Latency, turn rate and replay
     speed do not enter into it.
   - **Why it is exact:** recording writes the frame counter at the moment a command executes,
     not when it was issued (`add_to_replay_data`), and playback executes the whole
     batch for a tag directly, bypassing the turn buffer (`step_replay_commands`).
   - The `+2` neobrood recorded and the `+1` seen under rollback netcode are the live game's
     delay between issuing and executing. A replay already contains the result.
   - **Witnessed** in a brooddump capture of a real replay (six commands from two players): each
     command tagged F first shows its order change in the row where the frame counter reads F+1.
   - neobrood's `+2` was a labeling offset. brooddump numbers rows by counting object steps,
     and that count runs 2 ahead of the game's frame counter, because two object steps happen
     while the counter still reads 0 (see `docs/spec/kernel.md`). A unit's position then starts
     changing one row after its order does, since order bodies run after movement.
   - Replay commands run before the network turn. At most one batch is read per step.
   - Commands keep executing while a live game is paused, and are recorded with the frozen frame
     tag. Pause and resume themselves are never recorded. See `docs/spec/commands.md` 1.1 to 1.3.
2. **Frame counter** increments, unless the game is paused. A paused game skips the object step.
3. **Object step** (`step_objects`), with the RNG enabled. Read from the binary;
   `docs/spec/kernel.md` has the full pass list and the rules for each walk.
   1. Disappearing creep, then the computer AI step, then the vision refresh countdown.
   2. Order timer walks, when due.
   3. Disruption web flags.
   4. Dying units.
   5. Movement for every active unit, in active-list order.
   6. Revealers, on a vision refresh frame.
   7. Each active unit's visibility and cloak wait.
   8. Body for every active unit: timers, main order behind its gate, secondary order.
   9. Hidden units, then cloak refresh, pylon power and the lurker hit ring.
   10. Revealers' bodies.
   11. Bullets, then non-unit flingies, then lone and fog sprites.
4. **Triggers** (`step_triggers`), with the RNG enabled: countdown timers, trigger
   pass, melee victory check `[obw]` `[sb]`. It runs even when paused, returning early unless a
   trigger did the pausing.
   - It is passed the game speed's frame delay in milliseconds, so trigger timers depend on the
     game speed. In playback that is the viewer's speed setting's frame time divided by the
     replay speed multiplier (`spec/live-vs-replay.md` C4; witnessed at 16x, 2 ms), so a trigger
     wait in playback depends on the viewer, and player 0's Transmission and Center View are
     refused under stock playback for it (`spec/map-settings.md` 5).

Network turns are separate from frames. In a live game `step_network` runs once per turn, which
may span several frames, executes the turn's commands and records the native sync checksum slot.
None of it is simulation; only the bot layer would reproduce it.

Order bodies therefore see post-movement positions, and a move target set by a body steers on the
next frame `[nb AGENTS.md]`.

## Cross-cutting contracts

These constrain the architecture of every subsystem.

- **One RNG.** Gameplay and iscript share a single LCG (`x*22695477 + 1`), with about 75 call
  sites in OpenBW, each with a source id `[obw]`. Draw order is the contract. "Visual" iscript
  draws cannot be skipped.
- **List order.** Units are walked in active-list order, not slot order; reveal inserts at the
  second position `[nb unit-iteration-follows-visible-list-insert-at-second]`. Bullets insert
  after the head. Later units see earlier units' same-frame results.
- **Slot allocation.** Free-list order decides which slot a new object gets, and slot ids are
  visible in commands and targets `[nb scr-death-and-slot-lifecycle]`.
- **Pool limits.** Behavior changes when a pool is full, so capacities are game parameters, not
  constants. A replay carries them in its `LMTS` section as seven counts: images, sprites, lone
  sprites, units, bullets, orders and fog sprites. `broodrep` reads it as `GameLimits`, falling
  back to the 1.16 values (5000, 2500, 256, 1700, 100, 2000, 512) when the section is absent.
  The unit count also sets the unit tag width in commands: 11-bit indices up to 1700 units,
  13-bit above. SC:R's "legacy unit limit" option picks between two tables, read from the
  13515 binary (`apply_saved_game_pool_limits`):

  | Pool | Legacy | Extended |
  |---|---|---|
  | Images | 5000 | 10000 |
  | Sprites | 2500 | 5000 |
  | Lone sprites | 500 | 1000 |
  | Units | 1700 | 3400 |
  | Bullets | 100 | 400 |
  | Orders | 2000 | 4000 |
  | Fog sprites | 500 | 1000 |

  - A game uses the legacy table when its creation flags ask for old limits or it uses EUD.
  - A recorded count is in range if it lies between its legacy and its extended value, inclusive
    (signed comparisons). If any of the seven is out of range, the whole table falls back to
    the extended values. `PoolLimits::from_replay` does this.
  - The position search arrays hold two entries per unit; the query arrays hold units + 1.
  - Every SC:R replay should carry `LMTS`, so the table above is what the engine sees in
    practice. `broodrep`'s fallback for a missing section uses 256 lone sprites and 512 fog
    sprites where the legacy table has 500 and 500. Those are probably the 1.16 values, which
    SC:R's legacy mode changed. Only pre-SC:R replays would care which applies.
  - Paths come from a fixed pool of 1024 (0x400) with a last-in first-out free list. Whether the
    legacy and extended tables change its size was not read. Freed records keep most of their
    bytes, and some are read by the next owner (`docs/spec/pathfinding.md` 1.2).
- **Arithmetic.** 24.8 fixed point, the integer `xy_length` approximation and the direction table
  are shared helpers. Tie-breaks depend on their exact rounding `[nb AGENTS.md]`. They are pure
  functions, so they can be tested exhaustively against the real game.
- **Creation is a transaction.** One compatibility draw before allocation, then Init iscript,
  wireframe and heading draws interleaved per unit `[nb scr-transactional-unit-creation]`
  `[nb pre-frame-1-rng-drift-tvp]`. Read from the binary in `docs/spec/unit-creation.md`.

## Subsystems

Each entry lists the synced state it owns, the known leaks, the best existing leads, and what is
built. What stops a run is kept current in two places this map does not repeat: the report
`step_conformance` prints (by step, over the captures) and `docs/soak.md` (by whole replay, over
a corpus).

### 1. Kernel: frame loop, RNG, pools, lists

- **Owns** `[sb]`: frame count; the RNG block (six words); pools for units, sprites, images, lone
  sprites, fog sprites, bullets, orders and paths (0x400), each with free-list head and tail;
  the active, hidden, dying, revealer, invisible and pylon unit lists; per-player unit list heads;
  unit count; the two order-timer restagger counters; pause flag.
- **Leaks**: everything under cross-cutting contracts. Also the order-process gate: a 9-frame
  cadence, phases assigned by active-list position at frame 10 and every 150 after
  `[nb scr-order-process-gate-and-restagger]`.
- **Spec**: `docs/spec/kernel.md`, read from the binary. It confirms the neobrood claims above
  (second-position insertion, the gate cadence, the draw before unit allocation).
- **Built**: all of it. Pausing, which a replay never records, is built in the live driver
  (`spec/live-play.md` 6).

### 2. Rules data and map load

- **Owns**: nothing mutable. Produces the immutable rules (dat tables, iscript, tilesets, overlay
  offsets, GRP dimensions) and the frame-0 state.
- **Leaks**: map units are placed in file order with per-unit creation draws; placed-unit
  properties apply after create/place/finish; illegal placements are destroyed after their draws
  `[nb map-placed-unit-properties-and-placement-legality]`. Starting units, including the third
  larva and the hatchery's 162 creep draws `[nb starting-hatchery-causal-creep-lifecycle]`.
- **Spec**: `docs/spec/game-start.md`, read from the binary: the order of work from a new game
  to the first counted frame, including two object steps that run before it.
  `docs/spec/map-init.md` has what each step of map initialization does: terrain flags, which
  map entries a melee game creates, unit properties, per-player tables and melee victory.
- **Leads**: `broodmap`, `broodcasc`. The rules tables are baked into `broodling-rules` by
  `cargo xtask gen-rules`.
- **Built**: every game type the soak's corpus holds, from current and legacy (pre-1.18) replays:
  melee, free for all, one on one, Top vs Bottom, the shared control types, and Use Map Settings
  (`docs/spec/map-settings.md`), with computer players. A few of the corpus's replays do not start
  (`docs/soak.md` has the counts): Use Map Settings games under stock playback whose triggers give
  the replay's local player a Transmission or Center View (it ends on the viewer's clock,
  `map-settings.md` 5), malformed files, and files refused at load (truncated, with no map, with a
  `UNIS` weapon past the section's, or whose held command batch outgrows the buffers under stock
  playback). Beyond the
  corpus, Greed, Slaughter, Sudden Death and Capture the Flag games start (`docs/spec/game-start.md`
  2.2). Every refusal, with its reason and whether stock data can reach it, is in
  `docs/spec/refusals.md`.

### 3. Terrain and pathing data

- **Owns** `[sb]`: tile flags, tileset tile indices, the region graph and the contour (collision
  edge) arrays, both built at map load and read-only afterwards.
- **Leaks**: region decomposition seeds from tile rectangles `[nb region-decomposition-tile-seeds]`.
  Point walkability checks creep first
  `[nb point-walkability-resolves-creep-then-partial-then-walkable]`.
- **Read from the binary**: nothing writes the contours or the region tables after map load, so
  grounded buildings are **not** in the contours, contrary to
  `[nb scr-grounded-buildings-live-in-terrain-contours]`; units enter only the pathfinder's
  per-search scratch edges (`docs/spec/pathfinding.md` 1.1).
- **Built**: all of it.

### 4. Commands and selection

- **Owns** `[sb]`: per-player selections (8 players by 12 units), hotkey groups and their
  last-used frames.
  - Read from the binary: each player has 18 hotkey groups of 12 tags each. Groups 0 to 9 are
    the number keys; groups 10 to 17 are a selection history.
  - The history groups' `u16` last-used stamps are state, since they choose which history group
    a new snapshot overwrites.
- **Leaks**: command player id is a network id, not a slot; per-unit admission through order
  requirements, with refused units skipped silently
  `[nb order-admission-check-order-requirements]`; group-click destination and formation rules
  `[nb group-click-region-chain-destination-resolution]`; command bodies run after that frame's
  movement `[nb command-publication-after-movement]`.
- **Spec**: `docs/spec/commands.md`, read from the binary.
- **Leads**: `broodrep` exposes per-frame commands for all replay formats.
- **Built**: every command the soak's corpus uses; no corpus replay stops on one
  (`docs/soak.md`). Encoding commands, the reverse direction, belongs to the bot layer.

### 5. Iscript, images and sprites

- **Owns** `[sb]`: image and sprite pools, sprite lists bucketed by tile row, lone sprites, fog
  sprites.
- **Leaks**: iscript drives attack timing, walk speed for iscript movers, heading, signals to
  orders, and the no-break window that defers orders `[obw]` `[nb iscript-nobreak-order-window]`
  `[nb iscript-walk-speed-from-move-opcodes]`. It consumes RNG (random wait, random jump, overlay
  choice). Image and sprite creation can fail on a full pool.
- **Read from the binary**: overlay and sprite offsets in iscript are signed. An image overlay's
  offset is added to its parent's with 8-bit wraparound. Pool slots for images and sprites do
  not matter, only how many are free (`docs/spec/kernel.md`).
- **Not synced in the game itself**: fog sprites take sprite and image slots according to the
  local player's vision, so two clients near a pool limit can disagree on whether a creation
  succeeds. The engine counts synced users only and flags a run where such an allocation fails.
- **Spec**: `docs/spec/iscript.md` for the interpreter, `docs/spec/sprites.md` for the containers,
  which fields the simulation reads, and the draw-function transitions that are simulation.
- **Built**: the whole interpreter, images, sprites and lone sprites; fog sprites are
  counted against the pools, not simulated.

### 6. Movement and collision

- **Owns** `[sb]`: per-unit flingy and movement-state fields, the repulse field (0xab by 0xab),
  the pathing-ignored-unit global.
- **Leaks**: the largest body of intricate behavior. neobrood has three consolidated specs
  (collision recovery, return-cargo movement, gather approach) and about fifty further learnings.
  Its implementation was the part its review called structurally decorative, so the state machine
  was read from the binary as a whole.
- **Spec**: `docs/spec/movement.md`.
- **Built**: all of it, including collision recovery and the repulse field.

### 7. Pathfinding

- **Owns** `[sb]`: the path pool.
- **Leaks**: two levels, region A* then contour-edge A* `[nb pathfinding-astar-search]`; node
  limits that truncate searches and change the result: 125 open and 350 nodes for regions, 150
  open and 250 nodes for the short search, both read from the binary; fallback outcomes that
  rewrite the move target `[nb drained-short-path-fallback-...]`.
- **Spec**: `docs/spec/pathfinding.md`.
- **Built**: all of it.

### 8. Spatial queries

- **Owns** `[sb]`: two coordinate-sorted position arrays with a shared entry count, query scratch
  marks and results, air-splash candidates.
- **Leaks**: result order. The arrays are updated in place as units move, so the order of entries
  with equal coordinates is persistent state `[nb scr-unit-spatial-index]`.
- **Note**: this is the clearest case of rule 2. We are free to use any index, as long as queries
  return candidates in the same order, which means carrying the equal-edge order as state.
- **Spec**: `docs/spec/unit-finder.md`, and `docs/spec/placement.md` for the searches built on
  it.
- **Built**: all of it.

### 9. Orders

- **Owns** `[sb]`: the order pool and each unit's queue and order state.
- **Families**: idle, guard and acquisition; move, follow, patrol; attack (per-type bodies);
  gathering; construction for each race; training, morphing and larva; research and upgrades;
  spell casts; transports and bunkers; addons, lift-off and landing; burrow, cloak, siege;
  carrier and reaver hangars; nukes; critters; death.
- **Leads**: neobrood has learnings for most families, strongest for gathering and construction,
  with dated coverage audits for combat, spellcasting and Zerg production.
- **Spec**: `docs/spec/orders.md`, `gathering.md`, `construction.md`, `combat-orders.md`,
  `unit-modes.md` (transports, bunkers, Nydus, burrow, siege, cloak), `death.md`,
  `special-units.md`, `spells.md` and `spells-protoss.md`.
- **Built**: every family. An order with no body is marked inexact by its id when a run steps
  it; the only ones left are Warp In (0xAE) and the two reset-collision orders (0x96, 0x97) on
  a hidden unit, and no corpus replay reaches them (`docs/soak.md`).

### 10. Weapons, bullets and damage

- **Owns** `[sb]`: bullet pool and active count, last bullet spawner and spin direction, the
  lurker hit ring (0x20 frames by 0x10 hits).
- **Leaks**: bullet creation for some weapons is refused at a count limit; spin side alternates
  without a draw for consecutive bullets from one source
  `[nb launch-spin-source-alternation-and-rng-order]`; uphill miss rolls draw unconditionally
  `[nb terrain-elevation-combat-and-vision]`.
- **Read from the binary**: the 0x67 cap is 80% of the bullet capacity (80 legacy, 320
  extended). The spin alternation holds only within one attack: `do_attack` resets the last
  spawner on every call, the stationary attack when it fires. Every miss roll draws, not only
  uphill ones: behaviors 0, 1, 2, 4 and 7 draw whenever there is a target unit and a parent.
  Unit identity leaks through stored references: a bullet's previous bounce target is never
  cleared, and the lurker ring and last spawner compare units by identity.
- **Leads**: the single-hit damage pipeline is captured bit-exactly
  `[nb scr-single-hit-damage-pipeline]`.
- **Spec**: `docs/spec/weapons.md`.
- **Built**: attacks, bullets, splash, bounces, the lurker ring and every spell explosion.

### 11. Status effects, energy and timers

- **Owns**: per-unit timers and counters.
- **Leaks**: 8-frame tick cadence and effect order `[nb status-effect-timer-constants]`. The
  cadence is a per-unit phase counter (unit +0x1B2) that is never restaggered, not a global
  tick. A medic's being-healed flag is cleared in the target's own step, so it depends on list
  order `[nb medic-heal-order-and-acquisition]`.
- **Spec**: `docs/spec/unit-timers.md` and `docs/spec/spells.md`.
- **Built**: the timers, energy, regeneration, every status tick and expiry, and the effects of
  the built spells, irradiate inside a transport and a two-unit egg's twin included.

### 12. Vision, detection and cloak

- **Owns** `[sb]`: visibility bits in the tile flags, the vision update counter, the invisible
  list, revealers, pylon list and refresh flags.
- **Leaks**: target acquisition filters on sprite visibility `[nb target-acquisition-scan]`;
  elevation blocks sight `[nb engine-vision-and-sprite-visibility]`.
- **Bot layer**: this is also the source of its per-player view.
- **Spec**: `docs/spec/vision.md`.
- **Built**: all of it.

### 13. Creep

- **Owns** `[sb]`: original tiles under creep, creep border tiles, the disappearing-creep table,
  lists, pool and timers.
- **Leaks**: recession draws from the RNG `[nb scr-global-creep-recession]`; creep changes
  walkability.
- **Spec**: `docs/spec/creep.md`.
- **Built**: all of it, recession included.

### 14. Players and economy

- **Owns** `[sb]`: the game struct (resources, supply, upgrades, tech, alliances, scores) and the
  player array.
- **Spec**: `docs/spec/production.md`: resources, supply and unit counters, the requirement
  programs, training, Zerg morphs, research, upgrades, cancels and refunds.
- **Built**: all of it, scores included; a few requirement ops are reported by name.

### 15. Triggers

- **Owns** `[sb]`: per-player trigger lists, wait flags and timers, victory states, unit-count
  caches, the execution, elapsed-time and leaderboard timers.
- **Spec**: `docs/spec/death.md` (1.9 to 1.11), `docs/spec/map-init.md` 3.10, and for Use Map
  Settings `docs/spec/map-settings.md` 6 (the trigger engine) and `docs/spec/cheats.md`.
- **Built**: melee victory and defeat, with each trigger's run state and a player leaving; Use
  Map Settings triggers: their distribution to the players, the conditions, every action of the
  table (actions 1 to 59), waits, Preserve, switches, countdowns, locations and Run AI Script;
  and the cheat codes of the Cheat command. Refused at start (`map-settings.md` 5): EUD maps
  (by intent: the stock game never saves an EUD replay, and the few that exist came from a
  ShieldBattery bug; a live EUD game is a possible later feature, not planned), and under stock
  playback a Transmission or Center View of the replay's local player, whose wait ends on the
  viewer's clock. Another player's waits forever, as in the game. Marked inexact by name: Pause
  Game outside multiplayer, and an AI script reaching what the AI does not build yet.

### 16. Computer AI

- **Owns** `[sb]`: per-player AI data, regions, towns, scripts, guard / worker / building /
  military pools, the reachability memo and several cursors.
- **Spec**: `docs/spec/computer-ai.md` (the data, the start, the frame step, regions),
  `computer-ai-scripts.md` (the script interpreter), `computer-ai-towns.md` (towns, spending,
  computer units' orders), `computer-ai-placement.md` (building placement),
  `computer-ai-military.md` (the army), `computer-ai-attacks.md` (attack waves),
  `computer-ai-guards.md` (guard AI), `computer-ai-abilities.md` (a unit's own abilities),
  `computer-ai-spells.md` (spell casts) and `computer-ai-status.md` (what is built and
  witnessed, and what is still marked).
- **In a game with only human players**: the resource-area table and each resource's area byte
  are built at map init and recounted every 451 frames, and every cargo deposit adds to the
  player's AI available-resource counters (`gathering.md` 2.5, 1.5); a trigger may run an AI
  script for any player (`map-settings.md` 6). Nothing else of the AI exists in such a game,
  unless it has a neutral slot among players 0 to 7, which becomes a computer when one of its
  units is attacked (`spec/death.md` 1.2), so its AI state is kept from the start.
- **Built**: the data model and the start, with the computers' alliance where the game allows
  alliances, and the whole course of a computer's game as the Brood War melee scripts run it:
  openings, towns, worker AI and mining, spending and requests, region activation and the region
  step, building placement, defense training, the military AI and its orders, the AI attack and
  harass moves, attack waves, expansions and the panic expansion,
  transports, the reactions to damage, guard AI, upgrade, tech, add-on and Observer requests,
  spell casts, cloak and burrow, bunkers and turrets, and the 360-second strength update. Also
  every script opcode held by a stock script that a melee start or a map's Run AI Script can
  reach, and the scripts the game runs for a human's trigger (`map-settings.md` 6).
- **Still marked**: one table at the top of `computer-ai-status.md` lists every mark that remains
  and why: opcodes no stock script holds, the original game's melee scripts (SC:R always plays
  as Brood War), one sieged-tank path not worth staging, and assertions for states stock play
  cannot reach.
- **Evidence**: no mark stops any corpus replay, and every corpus replay with a computer player,
  1816 of 1816, matches the real game to its last frame on the 64-bit client (`docs/audit.md`).
  The corpus could not show everything: generated scenarios with computer owners and 240 long
  melee games on bundled maps (`docs/scenarios.md` 4) found a guard tank's siege, a computer's
  worker advancing an order after a refused move, and a Lurker budgeted at its full supply, each
  fixed and witnessed. Two earlier causes were outside the AI: the region build's seed
  (`spec/pathfinding.md` 6) and ShieldBattery's harvest collision restore
  (`spec/live-vs-replay.md` 3.4).

### Not simulation

Camera position, saved screen positions, chat recipient, foliage state and the sprite draw heap
are written by the simulation or the viewer but read only by the UI `[sb]`.

## Spec template

One file per subsystem under `docs/spec/`:

1. **Contract** — what the subsystem guarantees to the others, in our terms.
2. **State** — what must be carried between frames, and what is derived.
3. **Ordering and RNG** — every draw site with its source id, and every order dependency.
4. **Observability** — for each piece of state: who reads it, when, and under what conditions
   each timer advances. This is what decides which work can be skipped or deferred.
5. **Limits and failure** — pool exhaustion, truncated searches, overflow.
6. **Differences** — SC:R against 1.16.1, and each ShieldBattery `LogicFix` that touches it.
7. **Evidence** — per claim: the 13515 function, witness, and status (`claimed`, `read`,
   `witnessed`).
8. **Design** — the structure we chose and why, kept apart from the contract.

## Validation ladder

Each rung is cheaper to debug than the one after it.

1. **Pure functions.** Arithmetic helpers and tables, tested exhaustively against the real game.
2. **Load.** Frame-0 state from map and replay header, and the two object steps before frame 1.
3. **Purpose-built replays.** One short scene per contract, written by `broodling-scenario`
   from a description in `scenarios/`, run in real SC:R for the expected result
   (`docs/scenarios.md`). Their digests, checked in, carry that result to machines without the
   captures (`docs/scenarios.md` 5).
4. **Single-step conformance.** Import a full-state dump of one frame (`Game::import`, filled
   from the dump by `broodling-oracle` `import`), step once, compare with the next dump.
5. **Windows, then full replays**, against captures; then a corpus with no oracle.
6. **Hash agreement** with real clients, for the bot layer only.

**Where the project stands.** Every comparison covers every decoded class of state
(`broodling-oracle` `compare`) and the draw count since the seed, and a run flagged inexact does
not count as a match. The tests print the current numbers; these are from 3 December 2026, over
the captures enrolled in each test's table. The oracle tests against captures are built only with
`broodling-oracle`'s `captures` feature and fail without the captures (`README.md` has the
commands).

- **Rung 1:** unit tests beside the code, against values read from the binary.
- **Rung 2:** `tests/frame0.rs` and `tests/early_steps.rs` over the captures enrolled for them
  (367 and 198), legacy pre-1.18 games, Use Map Settings and computer games among them.
- **Rung 3:** 127 scenarios (`docs/scenarios.md`), each matching its capture to the end. Dense
  windows of real games around one behavior (the `-fNNNN` captures) serve the same purpose where
  a corpus replay shows the behavior. About 3,300 generated scenarios (`docs/scenarios.md` 4)
  were played against the real game besides; each finding became a named scenario, and the last
  800 found none on the human side.
- **Rung 3, without the captures:** `scenarios/digests.tsv` holds the engine's state digest of
  every scenario every 25 frames and at its end, and `tests/scenario_digests.rs` in
  `broodling-cli` rebuilds each replay from its text and the maps of a StarCraft install, plays
  it and compares (`docs/scenarios.md` 5). Where a scenario's capture is enrolled and matches,
  equal digests mean the engine still reaches the states the real game verified; the file marks
  the scenarios without such a capture `unverified`. **A changed digest is verified before the
  file is regenerated:** the oracle tests pass over that scenario's capture first. Regenerating to
  make the test pass, without that, defeats the file.
- **Rung 4:** `tests/round_trip.rs` imports every dump of every enrolled capture (356) and
  compares it with itself: zero differences, so the import and the comparison cover the same
  state. `tests/step_conformance.rs` steps each pair of consecutive dumps from the imported
  first, over 318 captures: every pair is equal, `KNOWN_DIFFERENCES` is empty, and
  `IMPORT_LIMITS` holds the two pairs an import cannot reproduce because the dump lacks the
  state. A capture is held to it once enrolled (`README.md`). Its by-product, **the map of the
  unbuilt**, is printed when the run ends, and `BROODLING_STEP_REPORT=<file>` writes it to a
  file.
- **Rung 5:** `tests/replay_run.rs` plays each capture's replay from the start and compares it at
  every dump up to its `FRONTIERS` frame, which only moves forward: 553 captures, 109 of them
  taken on the 64-bit client. They hold the long captures of real games (Pole Star TvP, Anthem
  ZvP, Dragon's Lair ZvP, a Fighting Spirit 2v2 Top vs Bottom, free for alls of seven and eight
  players, a six-player Top vs Bottom, the `tvz`, `tvz2`, `tvt`, `pvz`, `pvt`, `ptz`, `pvp`,
  `mix` and `tvp` games, and `cv-long`, whose Carriers fight, launch, dock and die), Use Map
  Settings and computer games, and every scenario.
- **Rung 5, the corpus:** `broodling soak` (`docs/soak.md`) plays a private folder of replays
  with no oracle, with overflow checks on; none panics, and every replay that starts stays exact
  to its end. Without an oracle, reaching the end is not proof a replay matched the
  real game. The audit (`docs/audit.md`) is that proof: every replay was played in the real
  game and captured at `init`, every 500 frames (every 1000 after frame 30000) and its last
  frame. **On the 64-bit client, every corpus replay that starts matches the real game at
  every such dump to its last frame: 3279 of 3279 with human players only (six of them
  malformed, matching as the game plays them) and 1816 of 1816 with a computer player**, 26.2
  million frames, with the viewer's vision and a cloaked image's draw function compared exactly.
  The human-only corpus matches on the 32-bit client as well. Being sparse, an audit shows that
  no difference survives to a dump, not that none ever existed between two: one computer game
  held such a difference inside two windows no dump fell in, found only when the engine changed
  and a dense capture was taken. Dense windows and the generated scenarios cover that side.
- **Fuzzing:** three rounds over command streams, live turns, replay and map loading; no crash
  since the first round's fixes, and every mark a fuzzed command reaches is a row of
  `spec/live-play.md` 8.
- **Rung 6:** the live driver's ShieldBattery `StateHash` and native sync hash equal the ones
  brooddump computes inside the real game, at every dump of the captures that record them
  (`tests/live_hashes.rs`, `spec/live-play.md` 6). Agreement with clients in a live session is
  not tested.

Tests that need no real game run alongside the ladder:

- **Unit tests** beside the code.
- **Game digests** (`crates/broodling-cli/tests/game_digests.rs`): the whole games checked in
  under `testdata/games` reach the state digests checked in beside them, which the captures
  verified as far as `verified.tsv` there records (`testdata/README.md`).
- **Engine-wide checks** (`crates/broodling-cli/tests`), over the same games: no allocation,
  reallocation or free inside a step while the game is exact, and determinism: three plays, one
  through an export and import halfway, give identical state digests (`Game::digest`). The
  core's `clippy.toml` rejects hash maps, clocks and threads.
- **Fuzzing**: `cargo fuzz` targets in `fuzz/`, run under WSL as in `broodrep/fuzz`. Random and
  mutated command streams must never panic.
- **Soak**: whole replays over a corpus (rung 5 above), with throughput.

Game struct offsets the oracle reads, each validated against the Pole Star dumps
(`crates/broodling-oracle/src/snapshot/globals.rs`): minerals +0x00, gas +0x30, cumulative gas
+0x60, cumulative minerals +0x90, hotkey groups +0xD70 (`commands.md` 3.1), supply +0x3054 to
+0x31D4 (`production.md` 1.1), unit counters by type +0x3234 (all) and +0x5CF4 (completed), elapsed
seconds +0xE608 (`map-init.md` 3.10), game result bytes +0xE610; and outside the struct the
`selections` range (unit pointers), `selection_hotkey_last_used_frames`, and the three trigger
countdowns.

## Decisions

- **Scope:** melee games with human players came first and are done: the audit matches every one
  of the corpus (`docs/audit.md`). Computer games followed and are built for everything stock
  play reaches (subsystem 16). Use Map Settings games and their triggers are built
  (`spec/map-settings.md`) but are the least proven ground and the lowest priority: such replays
  are rarely watched and the corpus has few, so fixes there are made as cases turn up. The bar
  is that the engine is right for the vast majority of games and says so where it cannot be,
  with further fixes piecemeal.
- **Client build:** the 64-bit client is the baseline, since it is what players run. The oracle
  captures from both builds; across about 7,000 dump pairs and the whole corpus the builds
  differ in one place, a cost the AI counts for an empty build slot, which follows
  `ruleset::ClientBuild` and ShieldBattery's fix (`computer-ai-towns.md` 2.2).
- **Rules data:** baked into Rust at build time. Mod support is not a goal; a mod author can
  generate their own tables the same way. If it is ever wanted, the generated crate could become
  a swappable library.
- **Game version:** the latest SC:R (13515). That covers SC:R replays in general, apart from
  rare uses of game-breaking bugs fixed along the way.
- **ShieldBattery playback:** a replay with an `Sbat` section plays as ShieldBattery plays it
  (`is_multiplayer` set, its main-player table, its command dispatch and its logic fixes), since
  that is how the game was played; any other replay plays as stock playback. The mode is the two
  flags the binary tests plus the two ShieldBattery-only fields (`spec/live-vs-replay.md` 5). Every
  logic fix is built as a named rule (`ruleset.rs` `LogicFix`). Two are witnessed acting, both
  in computer games: the order queue limits (`fix3404-f1470`) and the harvest collision restore
  (`aud-4172-f1905`); a third, the unstarted morph's refusal of orders, by a scenario
  (`unstarted-morph`). In human games `broodling fixes`, which plays each replay with and without
  its fixes, finds none acting (`spec/live-vs-replay.md` 3.4).
- **Live play** (the relay's mode, `replay` clear and `multiplayer` set): built as
  `broodling_core::live::LiveGame` (`spec/live-play.md` 6): one network step per call (leaves,
  turns through ShieldBattery's filter, the turn counter, the native sync record), the turn timer,
  pause, the live departure, the replay recorder, ShieldBattery's `StateHash`, and snapshots that
  are copies. Witnessed through twelve ShieldBattery replays fed as turn streams (their command
  sections and every dump of their ShieldBattery-mode captures) and through captures holding the
  real game's own state hash and sync hash; which step a turn runs on needs a live capture
  (`spec/live-play.md` 7).
- **Lobby resolution:** built in `broodling-lobby` for the melee family, and it must give the
  game's own results; ShieldBattery replays witness it (`spec/lobby.md`). ShieldBattery
  today creates a normal game lobby in the background and lets the game randomize races,
  colors and start positions, so a replay or a relay could take the resolved players from the
  game. Live observing changes that: it needs the replay header while the game is still being
  played, before the game has written one, so the header's players have to be computed outside
  the game (`spec/lobby.md`).
- **Fog sprites** are not simulated: they are each viewer's, and the official client cannot play a
  game near a sprite or image limit the same for every viewer either. Below logic version 7, near
  a limit, the engine marks (`spec/sprites.md` 8.2). It also marks wherever a Scout placeholder's
  fog sprite would draw from the synced generator. ShieldBattery's `ClientOnlySpritePool` (logic
  version 7) keeps fog sprites out of the shared pools and the synced generator, so under it the
  margin is gone and fog sprites are nothing to the engine.
- **The seed:** ShieldBattery's server chooses it (from the current Unix time) and hands it to
  the relay, so the relay has it before the game starts.
- **License:** MIT or Apache-2.0 at the user's option, as broodrep and broodmap.

## Open questions

- ShieldBattery's reproduction of the order-queue check gates a second floating-worker fix on
  build 9713 or later (`shieldbattery/game/src/bw_scr/game.rs`). No comparison against 9713 was
  found in the 13515 binary. Either it is somewhere the scan missed or the fix takes another
  form.

## Version gates

The 13515 binary plays old replays by their own rules, so "support 13515" means running its
logic including these gates. Two replay sections are engine inputs alongside `LMTS`:

- `BFIX`: a `u32` of flags and a second `u32`. A current game writes flags `0x4` and zero. Only
  bit `0x4` is read anywhere.
- `GCFG`: the build the game was recorded on at offset 4, and a byte at offset 0x10 that a
  current game writes as 5. No other field is read by the simulation.

A missing section reads as zeros. `broodrep` hands both sections over raw; `broodling-load`
reads their fields.

A scan of the whole binary found three simulation readers:

1. `check_order_supply_available` and `active_order_can_bypass_queue_limits`, which decide whether
   an order may be queued. They share one gate:
   - **Newer rules** apply to a live game, or a replay with `BFIX` bit `0x4` set, or `GCFG` byte
     0x10 other than 5, or build above 8153. Only `Die` and order 0x97
     (`RESET_COLLISION_HARVESTER`) are exempt from the queue limits. This is the fix for workers
     left permanently without collision.
   - **Build 8153 exactly:** only `Die` is exempt.
   - **Before 8153:** every order is exempt.
   - A replay with no `GCFG` reads byte 0x10 as 0, so it gets the newer rules.
2. `check_unit_requirements`: for the "current unit is X" requirement, a mismatch
   takes newer handling only for a live game or build 6342 and later. For every stock
   requirement program this changes only the error code (8 before 6342, 0x19 after), never
   whether the check passes (`docs/spec/production.md` 1.2).

Command handling (`docs/spec/commands.md`) adds no reader of `BFIX`, `GCFG` or build numbers:

- Train, build, unit morph and building morph reach gate 2 through `check_unit_requirements`.
- Every queued order reaches gate 1.
- The only other version-like input is the unit limit. Unit tags use 13-bit indices when the
  unit capacity is above 1700, and 11-bit otherwise (`unit_from_unique_id`). This
  applies to legacy commands as well.

**A legacy (pre-1.18) replay** in the 13515 game, as `load_replay_file_contents`
reads it:

- The first block is `reRS` (0x53526572) rather than `seRS`; neither stops the load. Only `seRS`
  has the modern section table, so a legacy replay has no `LMTS`, `BFIX` or `GCFG`.
- **Pool limits:** the loader starts from the legacy table (5000 images, 2500
  sprites, 500 lone sprites, 1700 units, then 100 bullets, 2000 orders, 500 fog sprites), replaces
  it only from an `LMTS` section, and applies it with `apply_saved_game_pool_limits`, which keeps
  it because every value is in range. So a legacy replay runs on the legacy limits, and its unit
  tags are 11-bit. The game keeps the unit pool's storage at its largest size; the limit is the
  pool vector's length, which is what the oracle compares.
- **Gates:** with no `GCFG` and no `BFIX`, gate 1 takes the newer rules (byte 0x10 reads 0, not 5)
  and gate 2 the old handling (build 0, below 6342), which changes only an error code.
- Witnessed: a legacy 8-player melee (`ffa8-zero` at frame 0 and both early steps, `ffa8-long`
  from frame 105).
- **The Brood War flag** (game +0x10350) is not taken from a replay. `load_replay_file_contents`
  reads the header's engine byte (header +0) only to fail an expansion replay when the flag is 0;
  an engine-0 replay changes nothing, and `save_replay` writes the
  flag into that byte. The flag is the playing client's, set by the menus and the
  launch path (`run_title_screen` sets it for a launched map), so a replay of original
  StarCraft played in SC:R runs on Brood War rules, as `Game::start` assumes (`brood_war: true`).
  Its simulation readers, for the record: `create_chk_unit` (Brood War-only units),
  `check_dat_requirements` / `check_unit_requirements` (opcode 0xFF24), `unit_armor_bonus`
  (the Ultralisk family's +2), `unit_apply_speed_upgrades` (unit 0x30), `get_attack_range` and
  `get_target_acquisition_range` (0x11/0x12 with weapon 0xA, and 0x4E), the Goliath-family sprite
  overlay, `player_set_tech_researched` (ids >= 0x18) and `player_set_upgrade_level` (ids >= 0x2E),
  the AI's melee scripts, and the map's era and CHK version checks. No other rules data depends on
  the replay. Not yet witnessed with an engine-0 replay.

**ShieldBattery's game logic version** (its `Sbat` section) is the other gate, on its fixes
(`ruleset.rs` `LogicFix`, `spec/live-vs-replay.md` 3.4):
- 1: order queue limits.
- 3: the gas worker's unwalkable exit.
- 4: the None unit's cost.
- 5: the harvest collision restore.
- 6: the stalled walk restart, the only fix with a bit that turns it off.
- 7: `ClientOnlySpritePool` (`spec/sprites.md` 8.2). With it, fog sprites and UI-made pylon fields
  take no simulation pool record and make no synced draw, so the engine holds no fog reserve and
  forgets no dangling-image record for them. A replay at version 6 or below keeps stock behavior.
- 8: `UnstartedMorphRefusesOrders` (`spec/production.md` 1.4). A Larva, Hydralisk or Mutalisk
  charged for a morph that has not started fails the order and tech use requirement checks, so
  no order takes the morph's place.
- 9: `CommandsReachOnlyOwnedUnits` (`spec/commands.md` 3.7). A command's walk of its selection
  yields only the units of the player the command acts as; the selection itself is unchanged.

## Later goals

Not built, but they shape one decision already taken.

- **1.16 replays.** Open and simulate them.
- **Older BW versions**, long term: implement the logic changes each needs, as far as is
  reasonable. Reproducing fixed crash bugs is not a goal.

For an old replay there are two possible targets: what the version it was recorded on did, and
what SC:R does when it plays that replay today. They can differ, and the first is the one that
recovers the original game. The spec for an old version is that version's own binary and data
files; OpenBW is a much better guide for 1.16.1 than it is for SC:R.

The decision: **every version-dependent behavior goes through one ruleset value**
(`crates/broodling-core/src/ruleset.rs`), resolved once when a game starts from the replay's
version, `BFIX`, `GCFG` and ShieldBattery logic version. Simulation code tests a named rule
("harvester may bypass queue limit"), never a build number. SC:R's own gates and ShieldBattery's
fixes need this anyway, so older versions become more entries in the same table, plus a
rules-data set per version.
