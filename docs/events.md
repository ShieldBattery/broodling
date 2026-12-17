# Events and snapshots

What happens in a game as the engine plays it, and what the game looks like every few frames,
written out as tables for analysis: why a build was refused, who killed what, how long a factory
sat idle, how many units one Stasis Field caught, at what supply each player built what. The
engine records the events
(`crates/broodling-core/src/events.rs`); `crates/broodling-events` turns them and snapshots of the
state into JSON lines, CSV or Parquet; `broodling events` plays replays and writes them.

```
cargo run --release -p broodling-cli --bin broodling -- events <replay or dir>... \
    [--out <dir>] [--format jsonl|csv|parquet] [--every <frames>] [--units] [--detail] \
    [--build-order]
```

Each replay goes to `<out>/<file stem>/` (`events/` by default): the `game` table, the event
stream, the build order and the summaries, and with `--units` the units. `--build-order` writes
only the `game` table and the build order. A folder stands for every replay under it, played in
parallel (`--threads <n>`).

## 1. The contract

- **Output only.** The simulation never reads the log. It is not part of the exported state,
  `Game::digest` or either state hash, and copying, snapshotting or restoring a game leaves it
  alone. `crates/broodling-cli/tests/events.rs` plays every game under `testdata/games` with
  every event on and requires the same digests as a plain play.
- **Off by default.** A game without a log pays one branch at each place an event comes from,
  and allocates nothing. With a log the records grow as the game is played; draining them each
  frame (`Game::drain_events`) keeps that to the first frames.
- **Exact as far as the run is.** Events come from the engine's own decisions, so they are as
  exact as the run. If the engine leaves the exact contract, an `inexact` event says so and why;
  what follows may differ from the real game.
- **Restores are not rewound.** A live game restored from a snapshot keeps the log it had. The
  log follows one play from start to end.

## 2. Units and time

**Unit ids.** Every unit is named by an id the log numbers from 1 in the order it first sees
units, never reused. The game's own reference, the unit tag (`kernel.md` 5.3), is the slot and a
5-bit use counter: a freed slot is reused after one other allocation, so a slot that churns
(larvae, eggs, Scarabs, Interceptors) wraps its counter within a game, and a tag names a unit only
among those alive at once. `unit_created` carries the tag, which is what commands in a replay
hold. A morph keeps the id: a Larva, its Egg and the Drone it hatches are one unit, as is the
Drone and the building it becomes. Subunits (turrets) have no id; their attacks and kills are their
base unit's.

**Frames.** Every event carries the frame counter when it happened. A replay's commands for frame
N run with the counter at N, before the counter advances and the object step runs as N + 1, so a
command and its immediate effects are at N and what the units then do is at N + 1 and later.
Order, status, owner, sighting, research end, upgrade end and player result events come from a
comparison at the end of each frame with what the log saw at the end of the one before: they
carry the frame's end, and a change made and undone within one frame does not show.

**Units of measure.** Hit points, shields and energy are in the game's displayed units (the
engine's 1/256 divided out), supply is real supply with halves (a Zergling is 0.5), positions are
pixels and `x`, `y` of a Build command are the tile.

**Supply on events.** `construction_started`, `production_started`, `research` and `upgrade` carry
`supply`: the player's used supply of their own race, as the resource bar shows it, just before
the event. A unit beginning is not yet in it, and a Drone becoming a building still is: the
count a build order gives ("9 Pool"). In team melee the start's workers are split across the
teammates' races, so each player's count starts below four.

## 3. Events

Every row has `seq` (its place in the whole stream), `frame` and, in JSON lines, `event`. In JSON
lines the stream is one file, `events.jsonl`, in the order things happened; in CSV and Parquet it
is one file per kind under `events/`, joined back up by `seq`. A field with nothing to say is left
out of a JSON line and empty in CSV and Parquet.

**On by default:**

| Event | Fields | When |
|---|---|---|
| `unit_created` | unit, unit_type, player, x, y, tag | A unit was created, or was there when the log started. |
| `unit_completed` | unit, unit_type, player | A unit finished. A Zerg unit completes once per type it reaches (Larva, Drone, Creep Colony, Sunken Colony). |
| `unit_morphed` | unit, from, to | A unit changed type in place: eggs, cocoons, a Drone into a building, building tiers, Siege Tank modes, a geyser into a refinery. |
| `unit_died` | unit, unit_type, player, x, y, killer, killer_player | A unit died or was removed. `killer` is the unit the killing hit came from, `killer_player` the player the death is recorded against; both are missing for a removal: a cancel, a merge into an Archon, a Drone used up by an Extractor, a hallucination ended. |
| `owner_changed` | unit, from, to | Mind Control, a geyser taken by a refinery, a player's units turned neutral when they leave. |
| `command` | player, command, units, x, y, target, unit_type, order, order_id, queued, research, value | A command as it ran, before its effects. `units` are the units it acted on: the selection it ran with, or for a select or hotkey command the selection it left. `research` names the tech or upgrade of a Research or Upgrade; `value` holds the rest (a hotkey group, a queue slot, a mask, a reason). |
| `refused` | unit, unit_type, phase, reason | The game declined: a Build or Train as the command ran (`phase` `command`), or a building when the worker reached the site (`arrival`). `reason` is `minerals`, `gas`, `supply`, `requirements`, `queue full`, `out of range`, `disabled`, `moved`, or the placement test's (`construction.md` 1.1.1): `blocked`, `invisible unit in the way`, `unreachable`, `no creep`, `no power`, `unexplored`, ... |
| `construction_started` | builder, building, unit_type, player, supply | A worker started a building, or a Terran building an add-on, paid for. A Drone becomes its building: `builder` and `building` are the same unit, and its `unit_morphed` follows. |
| `production_queued` | producer, unit_type | A Train, Unit Morph or Building Morph command put a unit in the queue. |
| `production_started` | producer, unit, unit_type, player, supply | The queue's head began, as the new unit. A Zerg morph (a Larva, Hydralisk or Mutalisk into its egg or cocoon, a building into its next tier) makes the unit in the producer itself, so `unit` is the producer. |
| `production_stalled` | producer, unit_type, reason | The queue's head cannot begin for want of supply; once per stall. It begins by itself with a `production_started` once there is room. |
| `production_canceled` | producer, unit_type | A queued or started unit was canceled. |
| `attack` | unit, target, weapon, weapon_id | A weapon fired or a melee blow landed. Workers' harvest beams are detail. |
| `damage` | unit, attacker, attacker_player, weapon, weapon_id, hp, shields, hp_left | A hit: what it took of hit points and shields, and the hit points left. Plague's ticks, the hit points Stim Packs cost and a Terran building burning have no weapon or attacker; a burning building's damage is recorded against the last player to attack it. |
| `spell_cast` | unit, order, order_id, target, x, y | A spell with a weapon went off. |
| `spell_hit` | unit, caster, spell, weapon_id | The spell landed on this unit: one row per unit it caught, all at the frame it hit. Stasis Field, Maelstrom, EMP Shockwave, Lockdown, Ensnare, Irradiate, Plague, Parasite, Optical Flare, Restoration, Consume, Spawn Broodlings and the Devourer's acid. Psionic Storm hits are `damage` rows from the Templar. |
| `status_changed` | unit, status, on | A condition turned on or off: burrowed, cloaked, loaded, lifted, disabled, hallucination, stimmed, stasis, lockdown, irradiated, plagued, ensnared, maelstrom, defensive matrix, acid spores, blinded, parasited. |
| `order_changed` | unit, order, order_id, target, x, y | A unit's order or its target changed, Die and Reset Collision aside. The workers' gathering loop is detail. |
| `research`, `upgrade` | unit, player, tech or upgrade (and level), stage, supply | `started`, `finished` or `canceled`. `unit` is the building; it is empty for a research begun before the log. A research whose building dies ends `canceled`. |
| `seen` | unit, by | Another player saw the unit for the first time. |
| `player_left`, `player_result` | player, result | A player left; a player's result changed (`dropped`, `defeated`, `victorious`). |
| `inexact` | reason | The run left the exact contract, for a reason not given before. |

**Detail, with `--detail`:** `order_changed` for the gathering loop (Harvest 2 to Return
Minerals), `attack` for the harvest beams, `resources_delivered` (unit, player, resource, amount)
for each worker's trip, and `vision_changed` (unit, seen_by) whenever the set of other players
that see a unit changes.

**Never events:** positions, hit points, shields and energy as they change, raw status flags,
animations and paths. Those change nearly every frame (a 20-minute 1v1 holds over a million
position changes); the snapshots carry them.

**Not covered yet:** refusals other than Build and Train (Research, Upgrade, morphs and orders
the game declines), and spells without a weapon (Recall, Hallucination, Mind Control, Feedback,
Dark Swarm and Disruption Web's placement), which show through their orders, statuses, created
units and owner changes.

## 4. Build order

**Build order** (`build_order`, on by default, and alone with `--build-order`): a row for each
thing a player began to make, in the order they began, once paid for:

| Field | Meaning |
|---|---|
| player | The player's number, as in `game`. |
| frame, time | When it began; `time` is the game clock at Fastest (42 ms a frame) as minutes and seconds. |
| supply | The player's used supply just before it began (section 2): the 9 of "9 Pool". |
| kind | `worker`, `unit`, `building`, `research` or `upgrade`. |
| name, level | What it is; `level` is the level an upgrade goes to. |
| unit | The unit being made, or the building doing the research or upgrade, as the events name it. |
| completed | The frame it finished; empty if it never did: canceled, destroyed, or still going when the game ended. |

A unit row is a unit trained or a Zerg unit morph (a Lurker from a Hydralisk included); a
Zergling or Scourge row is the pair one egg makes. A building row is a building started, an
add-on, or a Zerg building's next tier (Lair, Hive, Greater Spire, Sunken and Spore Colony).
Interceptors and Scarabs, a Carrier's and a Reaver's ammunition, are left out, and so are
Archons, which no one pays for. Workers are rows like any unit, with their own `kind` to leave
them out by, since build orders usually leave them out ("9 Pool" says the Drones to 9).

## 5. Snapshots

**Summaries** (`summaries`, on by default): a row per player every `--every` frames (24, about a
second at Fastest) and at the last frame.

| Field | Meaning |
|---|---|
| minerals, gas | Held now. |
| gathered_minerals, gathered_gas | Everything gathered so far, the starting minerals included. |
| supply_used, supply_provided, supply_max | The player's race's supply. Used includes units in production, which the game takes supply for when they start. |
| workers, workers_in_production | SCVs, Drones and Probes. |
| army_supply | The supply of completed units that are not workers. |
| larvae | Larvae now. |
| production_idle, production_busy, production_waiting | Completed Command Centers, Barracks, Factories, Starports, Nexuses, Gateways, Robotics Facilities and Stargates with an empty queue, training, or with a queue that cannot start (supply). |
| vision, explored | The share of the map's tiles the player sees now, and has ever seen. |
| units, in_production | Counts by unit type, completed and not. Larvae, eggs, cocoons, Interceptors, Scarabs, Nukes, turrets and hallucinations are not counted; an egg counts as what it hatches (two for Zerglings and Scourge). |
| upgrades, techs, researching, upgrading | Levels reached, techs the player has (those every player starts with included), and what is in progress. |
| kills, losses, buildings_razed, buildings_lost | The game's score counts. |

In JSON lines `units`, `in_production` and `upgrades` are objects; in CSV and Parquet the counts
are also a table of their own, `summary_units` (frame, player, unit_type, completed,
in_production), and the lists are `;`-separated text.

**Units** (`units`, with `--units`): a row per unit at each summary: unit, unit_type, player, x,
y, hp, shields and energy (where the type has them), order, order_id, target, completed.

**Game** (`game`): the map, the game's title and frames, and a row per player slot with its
player number, name, race, team and kind, from the replay header.

## 6. Sizes

Measured on `testdata/games/zvp-longinus-1.16.rep`, a 20-minute 1v1 in which 595 units died or
were removed:

| Output | JSON lines | CSV | Parquet |
|---|---:|---:|---:|
| Default: events, summaries and build order | 8.0 MB | 3.1 MB | 0.9 MB |
| `--units` adds | 54 MB | 22 MB | 1.7 MB |
| `--build-order` alone | 82 KB | 33 KB | 17 KB |

The events are about 47,500 rows: order changes 18,200, damage 8,400, commands 8,000, attacks
7,900. The default JSON lines gzip to 0.6 MB. The build order is 671 rows.
