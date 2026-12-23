# Events and snapshots

What happens in a game as the engine plays it, and what the game looks like every few frames,
written out for programs and for analysis: why a build was refused, who killed what, how long a
factory sat idle, how many units one Stasis Field caught, at what supply each player built what
and where.

Events are named for what happened in the game, not for the engine's steps. A building placed is
a `building_started`, not a unit created; a Larva, the Egg it turns into and the Drone that
hatches are one `unit_started` and one `unit_completed`; a Drone turning into a Hatchery is the
Hatchery's `building_started`, at its position. And every event names its units in full, so it
reads on its own.

| Piece | What it is |
|---|---|
| `proto/` | The schema, in protobuf: every event, snapshot and field, with what each means. `proto/README.md` says how to read streams in other languages and how the schema is versioned. |
| `crates/broodling-event-schema` | The schema as Rust types, and reading and writing streams. No engine. |
| `crates/broodling-event-tools` | Turns streams into Parquet tables or JSON lines. No engine. |
| `crates/broodling-events` | Turns the engine's events and state into the schema's messages. |
| `crates/broodling-core/src/events.rs` | Where the engine records its events. |

This document is about what the schema does not say: how events are timed and units counted, what
is never an event, and how Parquet and JSON are laid out.

## 1. Writing and converting

```
cargo run --release -p broodling-cli --bin broodling -- events <replay or dir>... \
    [--out <dir>] [--every <frames>] [--units] [--detail] [--keep <filter>,...|all] [--all] \
    [--build-order]
```

Each replay makes one file, `<out>/<file stem>.events.pb` (`events/` by default), a stream of
`Record` messages: a header, the events, a summary per player every `--every` frames (24, about a
second at Fastest) and at the last one, and the build order at the end. `--units` adds every unit's
state at each summary, `--detail` the events too noisy for most uses. `--build-order` writes only
the header and the build order. A folder stands for every replay under it, played in parallel
(`--threads <n>`).

**Filters** leave out data few uses want. A filter is a name below or a rule: an event kind, then
optionally `:<column>=<value>,...` for each field the event must hold one of the values in, with
the columns named as in Parquet (below). A value is an enum value's name, with or without the part
every value shares, a number, `true`, `false`, or `none` for a field that is not set:

```
order_changed:unit_type=PROTOSS_INTERCEPTOR,PROTOSS_SCARAB
command:kind=SELECT:player=0
seen
```

Every named filter applies unless `--keep <filter>` (or `--keep all`) keeps what it leaves out.
`--drop <filter>` adds a name or a rule, and `--all` writes everything there is: `--units
--detail --keep all`. Each flag takes one filter and may be given again. The header's
`options.filters` lists the filters a stream applied as they were given, and Parquet's `games`
table has them as `options_filters`. The share of the default events each saves is from a sample
of 200 games.

| Filter | Leaves out |
|---|---|
| `neutral-units` | The neutral player's units: mineral fields, geysers, critters, doors, Dark Swarms and Disruption Webs, and a departed player's units, which the game makes neutral. They get no unit state, and their creation is no event; events where a player's unit acts on one stay. They are about 40% of the unit states. |
| `departed-players` | A player's summaries after they leave, when all of their units are neutral. |
| `selections` | `command:kind=SELECT,SELECT_ADD,SELECT_REMOVE,HOTKEY_ASSIGN,HOTKEY_RECALL,HOTKEY_ADD,HOTKEY_OTHER`: about half of all commands, 6 to 7% of the default events. Every other command lists the units it ran with, and the replay holds the selections. |
| `zerg-lifecycle-orders` | `order_changed:order=LARVA,UNIT_MORPH,ZERG_BIRTH`: a Larva's order when it appears, an egg's or cocoon's when its morph begins and a hatched unit's while it emerges (15 frames before its `unit_completed`), each repeating a lifecycle event. About 2%. |
| `interceptor-scarab-orders` | `order_changed:unit_type=PROTOSS_INTERCEPTOR,PROTOSS_SCARAB`: launches, strafes, returns and docking. An Interceptor attacks its Carrier's target 97% of the time, and its attacks, hits and kills name it with its Carrier as `parent`. About 3%. |
| `burning` | `damage:cause=BURNING`: the ticks of a Terran building burning down. About 4%. |

```
cargo run --release -p broodling-event-tools -- parquet <file or dir>... --out <dir>
cargo run --release -p broodling-event-tools -- json <file>
```

**Parquet** puts every game into one set of tables, for DuckDB, Spark, pandas and the like:
`games`, `summaries`, `units`, `build_order`, and one per kind of event under `events/`. Every row
starts with `game`, its file's name. Every table is there, empty if nothing went into it, and the
`options_` columns of `games` tell "none happened" from "not recorded". The columns follow from the
schema:

- A message within a message becomes columns under its name: `unit` is `unit_id`, `unit_type`,
  `unit_player`, `unit_x` and `unit_y`, all null when it is not set.
- A `oneof` becomes two columns: its name, holding which of its fields is set, and the name with
  `_value`. A refused Marine is `action` `train` and `action_value` `TERRAN_MARINE`.
- An enum is its value's name without the part they all share: `ZERG_DRONE`, not
  `UNIT_TYPE_ZERG_DRONE`.
- A repeated field is a list, of structs for repeated messages.
- Whole numbers are signed and 64-bit, so one column subtracts from another.

```sql
-- What killed each player's units, over every game.
select game, unit_player, killer_type, count(*) as lost
from 'tables/events/unit_died.parquet'
where cause = 'KILLED' group by all order by lost desc;

-- How many units each spell caught.
select spell, round(avg(caught), 1) as caught
from (select game, frame, caster_id, spell, count(*) as caught
      from 'tables/events/spell_hit.parquet' group by all)
group by all;

-- Drones over time: a summary's counts are a list of structs.
select game, frame, u.completed
from (select game, frame, unnest(units) as u from 'tables/summaries.parquet')
where u.type = 'ZERG_DRONE';
```

**JSON lines** are for a quick look and for scripts: a record a line, in protobuf's own JSON form
with the schema's field names, so any protobuf library reads a line back. A line leaves out only
what there was none of.

## 2. The contract

- **Output only.** The simulation never reads the log. It is not part of the exported state,
  `Game::digest` or either state hash, and copying, snapshotting or restoring a game leaves it
  alone. `crates/broodling-cli/tests/events.rs` plays every game under `testdata/games` with
  every event on and requires the same digests as a plain play.
- **Off by default.** A game without a log pays one branch at each place an event comes from,
  and allocates nothing. With a log the records grow as the game is played; draining them each
  frame (`Game::drain_events`) keeps that to the first frames.
- **Exact as far as the run is.** Events come from the engine's own decisions, so they are as
  exact as the run. If the engine leaves the exact contract, an `inexact` event says so and why;
  what follows may differ from the real game. The header's `engine_version` is the commit that
  played it: a later one can give other values where the engine got more exact.
- **Restores are not rewound.** A live game restored from a snapshot keeps the log it had. The
  log follows one play from start to end.

## 3. Units and time

**Unit ids.** Every unit is named by an id the log numbers from 1 in the order it first sees
units, never reused. The game's own reference, the unit tag (`kernel.md` 5.3), is the slot and a
5-bit use counter: a freed slot is reused after one other allocation, so a slot that churns
(larvae, eggs, Scarabs, Interceptors) wraps its counter within a game, and a tag names a unit only
among those alive at once. The event that first names a unit carries its tag (`unit_created`,
`unit_started` or `building_started`), which is what commands in a replay hold. A morph keeps the
id: a Larva, its Egg and the Drone it hatches are one unit, as are a Drone and the building it
becomes, and a Hatchery and its Lair. A gas building is a unit of its own: the geyser under it
keeps its id and is a geyser again once the building is gone. Subunits (turrets) have no id;
their attacks and kills are their base unit's.

**Carriers and Reavers.** An Interceptor or Scarab is a unit of its own, and wherever one is
named its Carrier or Reaver is its `parent`, while both live: an Interceptor whose Carrier died
has none. An Interceptor's attacks, hits and kills name the Interceptor. A Scarab's attack names
the Scarab, but its hit and kill name the Reaver, as the game credits them: the explosion is the
Reaver's. `coalesce(attacker_parent, attacker_id)` totals the damage of each Carrier and Reaver.

**Damage.** A `damage` event's `cause` says what it came from: a weapon (an attack, or a spell that
does damage such as Psionic Storm), a tick of Plague, the hit points paid for Stim Packs, or a
Terran building burning down. Only a weapon's hit has a `weapon`.

**Frames.** Every event carries the frame counter when it happened. A replay's commands for frame
N run with the counter at N, before the counter advances and the object step runs as N + 1, so a
command and its immediate effects are at N and what the units then do is at N + 1 and later.
Order, status, owner, sighting, research end, upgrade end and player result events come from a
comparison at the end of each frame with what the log saw at the end of the one before: they
carry the frame's end, and a change made and undone within one frame does not show.

**Supply.** `building_started`, `unit_started`, `research`, `upgrade` and the build order carry
`supply`: the player's used supply of their own race, as the resource bar shows it, when the game
carries the order out (a building once its worker reaches the site and pays, not when the command
was given), just before it takes effect. A unit beginning is not yet in it, and a Drone becoming
its building or its Extractor still is: the count a build order gives ("12 Hatch"). In team melee
the start's workers are split across the teammates' races, so each player's count starts below
four.

**Counting.** A summary's unit counts leave out Larvae, eggs, cocoons, Interceptors, Scarabs,
Nuclear Missiles, turrets and hallucinations; an egg counts as what it hatches, two for Zerglings
and Scourge. `supply_used` includes units in production, which the game takes supply for when they
start.

## 4. What is not an event

**Detail, with `--detail`:** `order_changed` for the workers' gathering loop, `attack` for the
harvest beams, `resources_delivered` for each worker's trip, and `vision_changed` whenever the set
of other players that see a unit changes.

**Never:** positions, hit points, shields and energy as they change, raw status flags, animations
and paths. Those change nearly every frame (a 20-minute 1v1 holds over a million position
changes); the snapshots carry them.

**Shown by other events:** Stim Packs, cloaking, burrowing and sieging have no `spell_cast`; they
are `status_changed` and `unit_morphed` events. A Medic's healing and a Shield Battery's recharge, a
little every frame, show in the snapshots' hit points and shields. An order that ends without
getting anywhere, such as a move or an attack whose target is gone, is an `order_changed`.
