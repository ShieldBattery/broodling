# broodling-wasm

Bindings for [`broodling-survey`](../broodling-survey): how fast each base of a map
mines, measured by playing it in the engine. A page drops a map file in, lists the bases, and
asks for the measurements one small job at a time. Run a pool of Web Workers, each with its own
`MapSurvey` of the same map, and hand them the jobs.

In a browser the package's default export initializes it. In Node, `node-entry.js` is what an
import of the package gives: the same build, already initialized. Run it in worker threads.

Every measurement of the report returns the JSON that `broodling-survey --json` writes for the
same thing.

## Build

```
pnpm run build          # scripts/build.mjs, which runs wasm-pack  ->  pkg/, ready for npm
pnpm test               # builds the package and the native command line, then node --test
cargo test -j 8 -p broodling-wasm
```

`pkg/` is git-ignored. The package is published to npm as `@shieldbattery/broodling` with
`pnpm publish`, which builds and tests it first.

`tests/native-parity.test.mjs` checks the wasm build against the native command line
(`target/release/broodling-survey`); it needs the Maps folder (`BROODLING_MAPS`, else the
standard install) and skips with a notice when the map is missing, unless
`BROODLING_REQUIRE_MAPS=1`.

## API

All indices count from 0. `race` is `"terran" | "protoss" | "zerg"`; `boost` is
`"none" | "return" | "both"`. A bad argument throws an `Error` with a message.

| Member | Returns |
| --- | --- |
| `new MapSurvey(mapBytes)` | Throws if the file is not a readable `.scm` or `.scx`. |
| `asItStands(gone, added, townHalls)` | Another `MapSurvey`: the same map in a running game, without the mineral fields, geysers and buildings in `gone`, with those in `added`, and with these town halls. Each is a `Uint16Array` of a unit's type, x and y by turns; a geyser with a gas building on it is a geyser. Its `basesJson()` lists the bases there are then. One that nothing changed for keeps its `baseIdentity`. |
| `widthTiles`, `heightTiles` | The map's size in tiles. |
| `basesJson()` | JSON array, a base each: `number`, `name`, `start`, `depot`, `minerals`, `geysers`, an empty `races`, `workers` (the income curve's worker counts) and `gas_workers` (`[2,3,4]`). |
| `minimap(scale)` | A `Minimap` (`width`, `height`, `rgba`) at scale 1 to 16; needs no game assets. |
| `terrain(scale)` | The same image without the dots of units, resources and start locations. |
| `patchJson(base, race, patch, boost, setup?)` | `{"plain":…,"return_cargo":…,"both":…,"setup":…}`, or `null` if the worker made no two deposits. The setup is measured unless `setup` is `false` (then `"setup":null`, as with `--setup off`); it holds `trips`, `frames_per_trip`, `per_minute`, `move_to` (`[x,y]` or `null`), `cost` (`{"late":…,"ahead_from":…}`, or `null` with no move) and `paths`, the patch's speeds fastest first, each `{"frames_per_trip":…,"points":…}`. |
| `incomeJson(base, race, workers)` | `{"workers":…,"per_minute":…}`, averaged over the default seeds. |
| `gasJson(base, race, geyser, workers, alone?)` | `{"workers":…,"per_minute":…}`. With `alone` it is measured the way `bestJson` measures. |
| `gasSpotsJson(base, race, geyser)` | `{"building":…,"spots":[{"pos":[x,y],"per_minute":…},…]}`: every place where a Supply Depot, a Pylon or a Creep Colony (`building`, its unit type) has three workers at the geyser bring in over 4 a minute more without taking from the base's minerals, the best first (`docs/survey.md` 4). `pos` is the building's center. What the game itself wouldn't allow there, like a spot without creep, is left to the caller. Takes a few seconds. |
| `bestJson(base, race, patch)` | `{"straight":…,"best":…,"spots":[[x,y],…]}`, minerals a minute, or `null` if the worker made no two deposits: one worker left alone, sent straight from below the town hall and from the best spot, with every spot that gives the best rate (none where the spot makes no difference). The base is measured alone (`docs/survey.md` 4). |
| `bestFromJson(base, race, patch, spots)` | The same, trying only `spots`, a `Uint16Array` of x and y by turns. A result's own spots give that result again, far sooner than the search. |
| `timedReturnJson(base, race, patch, best, spots)` | `{"per_minute":…,"from":[x,y],"acts":…,"window":[first,last],"walk":[[x,y],…],"walk_alone":[[x,y],…]}` where pressing Return Cargo on every trip, each press up to 3 frames early or late, gains 4 a minute or more over `best`, else `null`. `best` and `spots` (a `Uint16Array` of x and y by turns) are `bestJson`'s. `acts` is when the command best acts, in frames after the pickup, and `window` the moments that keep half the gain; the key is pressed sooner, by as long as a command takes to act. The walks are where the worker is on each frame from the pickup to the hand-in. `from` is `null` for a worker sent straight (`docs/survey.md` 4). |
| `timedReturnFromJson(base, race, patch, best, from, acts)` | The same, trying only the `from` (an empty `Uint16Array` for `null`) and `acts` of a result, which give that result again. |
| `baseIdentity(base)` | Bytes (`Uint8Array`, tens of kilobytes) that are the same for two bases, of one map or two, that measure the same with `bestJson`, `timedReturnJson` and `gasJson(…, true)`. Keep a digest of them. |
| `resultsVersion()` | A function of the module: the version of what those two measure. Raised when a change can alter a result. |
| `patchReplay(base, race, patch, boost)` | A replay file (`Uint8Array`) of that patch's run. |
| `setupReplay(base, race, patch)` | A replay file of that patch's setup: the worker moved to the setup's point first, where it has one. |
| `workersReplay(base, race, workers, frames)` | A replay file of `workers` workers left alone for `frames` frames. |

Calls for the same base and race are best sent to the same worker in a run: `patchJson` keeps
the last one-worker field it built.

## The `unsafe_code` lint

The workspace forbids `unsafe_code`; `#[wasm_bindgen]` expands to code that needs it. This
crate sets `unsafe_code = "deny"` instead, which still rejects any `unsafe` written by hand.
