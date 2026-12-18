# Events and snapshots

What happens in a game as the engine plays it, and what the game looks like every few frames,
written out as tables for analysis: why a build was refused, who killed what, how long a factory
sat idle, how many units one Stasis Field caught, at what supply each player built what and
where. The engine records the events (`crates/broodling-core/src/events.rs`);
`crates/broodling-events` turns them and snapshots of the state into JSON lines, CSV or Parquet;
`broodling events` plays replays and writes them.

Events are named for what happened in the game, not for the engine's steps. A building placed is
a `building_started`, not a unit created; a Larva, the Egg it turns into and the Drone that
hatches are one `unit_started` and one `unit_completed`; a Drone turning into a Hatchery is the
Hatchery's `building_started`, at its position. And every row names its units in full, so it
reads on its own (section 2).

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
among those alive at once. The event that first names a unit carries its tag (`unit_created`,
`unit_started` or `building_started`), which is what commands in a replay hold. A morph keeps the
id: a Larva, its Egg and the Drone it hatches are one unit, as are a Drone and the building it
becomes, and a Hatchery and its Lair. A gas building is a unit of its own: the geyser under it
keeps its id and is a geyser again once the building is gone. Subunits (turrets) have no id;
their attacks and kills are their base unit's.

**Every row reads on its own.** A row about a unit starts with that unit as it was at the event:
`unit`, `unit_type`, `player` (its owner) and `x`, `y` (its position), written `unit…` below.
Every other unit the row involves follows under its role with its type, and with its owner where
that can differ: `target`, `target_type`, `target_player`, and so for an `attacker`, a `caster` and
a `killer`; a `builder`, `producer` or `source` by id and type. A building's position is its
center.

**Frames.** Every event carries the frame counter when it happened. A replay's commands for frame
N run with the counter at N, before the counter advances and the object step runs as N + 1, so a
command and its immediate effects are at N and what the units then do is at N + 1 and later.
Order, status, owner, sighting, research end, upgrade end and player result events come from a
comparison at the end of each frame with what the log saw at the end of the one before: they
carry the frame's end, and a change made and undone within one frame does not show.

**Units of measure.** Hit points, shields and energy are in the game's displayed units (the
engine's 1/256 divided out), supply is real supply with halves (a Zergling is 0.5), positions are
pixels and `x`, `y` of a Build command are the tile.

**Supply on events.** `building_started`, `unit_started`, `research` and `upgrade` carry
`supply`: the player's used supply of their own race, as the resource bar shows it, when the game
carries the order out (a building once its worker reaches the site and pays, not when the command
was given), just before it takes effect. A unit beginning is not yet in it, and a Drone becoming its
building or its Extractor still is: the count a build order gives ("12 Hatch"). In team melee the
start's workers are split across the teammates' races, so each player's count starts below four.

## 3. Events

Every row has `seq` (its place in the whole stream), `frame` and, in JSON lines, `event`. In JSON
lines the stream is one file, `events.jsonl`, in the order things happened; in CSV and Parquet it
is one file per kind under `events/`, joined back up by `seq`. A field with nothing to say is left
out of a JSON line and empty in CSV and Parquet.

**On by default:**

| Event | Fields | When |
|---|---|---|
| `unit_created` | unit…, source, source_type, tag | A unit came to be that no event below announces, or was there when the log started: the start's and the map's units, Larvae, the second Zergling or Scourge of an egg, Broodlings, hallucinations, Spider Mines, Scanner Sweeps, Dark Swarm and Disruption Web, the Drone a canceled Extractor gives back, a trigger's units. `source` is the unit it came from: the Hatchery for a Larva, the first of the pair, the Queen, the unit copied, the Vulture, the Comsat Station, the caster. It is complete unless a completion follows. |
| `unit_started` | unit…, supply, producer, producer_type, tag | A unit began, paid for: trained (Interceptors and Scarabs included), or a Zerg unit morph. `unit_type` is what it will be. A morph makes the unit in its producer, so a Larva's Drone keeps the Larva's id, and the Egg it is meanwhile is not reported. |
| `unit_completed` | unit… | A unit started finished. A Zergling or Scourge pair completes as its first; the second is a `unit_created` with the first as its source. |
| `unit_canceled` | unit…, reverts_to | A unit that had begun was canceled: removed, or a Cocoon or Lurker Egg back to its Mutalisk or Hydralisk. `unit_type` is what it would have been. |
| `unit_morphed` | unit…, from | A Siege Tank between its modes, a Templar into an Archon: the type changes no other event tells. |
| `unit_died` | unit…, cause, killer, killer_type, killer_player | A unit that is not a building died or was removed. `cause` is `killed` (a hit or a spell, Spawn Broodlings included, or the transport or Carrier it was in died of one), `merged` (a Templar into an Archon), `consumed` (an Extractor's Drone, a Defiler's Consume, whose Defiler is the killer), `expired` (hallucinations, Broodlings, Dark Swarm, Disruption Web, Scanner Sweeps, Interceptors left in flight), `spent` (a Scourge, Infested Terran, Spider Mine, Scarab or Nuclear Missile that went off) or `removed`. `killer` is the unit the killing hit came from, `killer_player` the player the death is recorded against. |
| `building_started` | unit…, supply, builder, builder_type, tag | A building began, paid for: placed by a worker, an add-on, a Zerg building's next tier (Lair, Hive, Greater Spire, Sunken and Spore Colony) or a Nydus Canal's exit. `builder` is the worker, the building with the add-on, the building morphing or the canal. |
| `building_completed` | unit… | A building started finished. |
| `building_canceled` | unit…, reverts_to | A building under construction or a next tier was canceled: removed, or back to its Drone or its old tier. `unit_type` is what it would have been. |
| `building_destroyed` | unit…, cause, killer, killer_type, killer_player | As `unit_died`, for a building; a mineral field mined out is `depleted`. |
| `owner_changed` | unit…, from | Mind Control, a player's units turned neutral when they leave. `player` is the new owner. |
| `command` | player, command, units, x, y, target, target_type, target_player, unit_type, order, order_id, queued, research, value | A command as it ran, before its effects. `units` are the units it acted on: the selection it ran with, or for a select or hotkey command the selection it left. `x`, `y` is the point it gave (a tile for Build). `research` names the tech or upgrade of a Research or Upgrade; `value` holds the rest (a hotkey group, a queue slot, a mask, a reason). |
| `refused` | unit…, action, item, site_x, site_y, target, target_type, target_player, target_x, target_y, phase, reason | The game declined what the unit was to do; "Refusals" below has the fields. |
| `production_queued` | unit…, item | A Train, Unit Morph, Building Morph or Train Fighter command put `item` in the unit's queue. |
| `production_stalled` | unit…, item, reason | The queue's head cannot begin for want of supply, or a Zerg building's next tier for want of its cost; once per stall. It begins by itself with a `unit_started` or `building_started` once it can. |
| `production_canceled` | unit…, item | An item that had not begun left the queue, refunded; one that had begun is a `unit_canceled`. |
| `attack` | unit…, target, target_type, target_player, weapon, weapon_id | A weapon fired or a melee blow landed. Workers' harvest beams are detail. |
| `damage` | unit…, attacker, attacker_type, attacker_player, weapon, weapon_id, hp, shields, hp_left | A hit on the unit: what it took of hit points and shields, and the hit points left. `attacker_player` is the player the hit is credited to. Plague's ticks, the hit points Stim Packs cost and a Terran building burning have no weapon or attacker; a burning building's damage is credited to the last player to attack it. |
| `spell_cast` | unit…, spell, weapon_id, order, order_id, target, target_type, target_player, target_x, target_y | A spell went off, at a unit or a point: every spell of the three races, with Scanner Sweep, Infestation, a Spider Mine going off and a Nuclear Missile landing. `weapon_id` is empty for a spell with no weapon behind it (Recall, Hallucination, Defensive Matrix, Mind Control, Feedback, Scanner Sweep, Infestation). |
| `spell_hit` | unit…, caster, caster_type, caster_player, spell, weapon_id | The spell landed on this unit: one row per unit it caught, all at the frame it hit, with the unit as the spell found it (its old owner for Mind Control and Infestation, where it stood before Recall took it). Stasis Field, Maelstrom, EMP Shockwave, Lockdown, Ensnare, Irradiate, Plague, Parasite, Optical Flare, Restoration, Consume, Spawn Broodlings, Recall, Hallucination, Defensive Matrix, Mind Control, Infestation and the Devourer's acid. The spells that only do damage (Psionic Storm, Yamato Gun, Feedback, a nuke) are `damage` rows from the caster instead; Dark Swarm, Disruption Web and Scanner Sweep put a unit on the map, a `unit_created`. |
| `status_changed` | unit…, status, on | A condition turned on or off: burrowed, cloaked, loaded, lifted, disabled, hallucination, stimmed, stasis, lockdown, irradiated, plagued, ensnared, maelstrom, defensive matrix, acid spores, blinded, parasited. |
| `order_changed` | unit…, order, order_id, target, target_type, target_player, target_x, target_y | A unit's order or its target changed, Die and Reset Collision aside; `target_x`, `target_y` is the order's point. The workers' gathering loop is detail. |
| `research`, `upgrade` | unit…, tech or upgrade (and level), stage, supply | `started`, `finished` or `canceled`. `unit` is the building; it is empty for a research begun before the log. A research whose building dies ends `canceled`. |
| `seen` | unit…, by | Another player saw the unit for the first time. |
| `player_left`, `player_result` | player, result | A player left; a player's result changed (`dropped`, `defeated`, `victorious`). |
| `inexact` | reason | The run left the exact contract, for a reason not given before. |

**Refusals.** `action` is what the unit was to do and `item` what that was for:

| action | item |
|---|---|
| `build` | A building, an add-on or a Nydus Canal's exit. |
| `train` | A unit, Interceptors and Scarabs included. |
| `morph` | A Zerg unit, or a Zerg building's next tier. |
| `land` | The lifted building itself. |
| `research`, `upgrade` | The tech or upgrade. |
| `use` | A tech put to use: a spell, Stim Packs, a siege, burrow or cloak, a Spider Mine, an Archon's merge. Named as the `spell` of a cast is, but for Spawn Broodlings, whose tech is "Spawn Broodling". |
| `order` | Any other order, by its name. |

`site_x`, `site_y` is the center a building was to have. For the rest `target…` and `target_x`,
`target_y` are the unit and the point the order was for, where it had any. `phase` says when:

- `command`: as the command ran.
- `arrival`: at the site, as a worker, an add-on's builder, a Nydus Canal or a landing building was
  to put the building down.
- `order`: as the unit carried its order out: a spell about to be cast, a morph about to begin, a
  unit about to enter a transport or be unloaded.

`reason` is one of:

- the cost: `minerals`, `gas`, `supply`, `energy`, `hit points` (for Stim Packs), `no mines`,
  `no nuke`
- what the player has: `requirements` (a building or unit that is missing), `add-on` (missing, or
  there already), `not researched`, `already researched`, `in progress`, `max level`, `unavailable`
  (ruled out by the map)
- what the unit is doing: `busy`, `incomplete`, `disabled`, `burrowed`, `landed`, `lifted`,
  `hallucination`, `wrong unit`
- room: `queue full` (five units in production, or eight orders queued), `no room` (a transport,
  hangar or silo that is full, or nowhere to unload), `unit limit`
- the way there: `stuck` (it could get no closer), `out of range` (it stopped short), `moved`
- the target: `invalid target` (gone, or not one the spell takes)
- the placement test's (`construction.md` 1.1.1): `blocked`, `invisible unit in the way`,
  `unreachable`, `no creep`, `no power`, `unexplored`, ...

A command to a whole selection passes over the units it is not for (a Medic among Marines told to
use Stim Packs), which is no refusal. Nor are a computer's spells and boardings reported: it tries
them over and over. Orders that end without getting anywhere, such as a move or an attack whose
target is gone, are `order_changed` rows.

**Detail, with `--detail`:** `order_changed` for the gathering loop (Harvest 2 to Return
Minerals), `attack` for the harvest beams, `resources_delivered` (unit…, resource, amount) for
each worker's trip, and `vision_changed` (unit…, seen_by) whenever the set of other players that
see a unit changes.

**Never events:** positions, hit points, shields and energy as they change, raw status flags,
animations and paths. Those change nearly every frame (a 20-minute 1v1 holds over a million
position changes); the snapshots carry them.

**Shown by other events:** Stim Packs, cloaking, burrowing and sieging have no `spell_cast`; they
are `status_changed` and `unit_morphed` rows. A Medic's healing and a Shield Battery's recharge, a
little every frame, show in the snapshots' hit points and shields.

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
| x, y | Where it began: a building's center, the producer for a unit, the building for a research or upgrade. |
| completed | The frame it finished; empty if it never did: canceled, destroyed, or still going when the game ended. |

A unit row is a unit trained or a Zerg unit morph (a Lurker from a Hydralisk included); a
Zergling or Scourge row is the pair one egg makes. A building row is a building started, an
add-on, a Zerg building's next tier (Lair, Hive, Greater Spire, Sunken and Spore Colony) or a
Nydus Canal's exit.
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

Measured on `testdata/games/zvp-longinus-1.16.rep`, a 20-minute 1v1 in which 589 units died or
were removed:

| Output | JSON lines | CSV | Parquet |
|---|---:|---:|---:|
| Default: events, summaries and build order | 11.2 MB | 4.5 MB | 1.1 MB |
| `--units` adds | 54 MB | 22 MB | 1.7 MB |
| `--build-order` alone | 94 KB | 39 KB | 22 KB |

The events are about 46,700 rows: order changes 18,200, damage 8,400, commands 8,000, attacks
7,900. The default JSON lines gzip to 0.7 MB. The build order is 671 rows.
