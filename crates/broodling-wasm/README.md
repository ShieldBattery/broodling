# broodling-wasm

Browser bindings for [`broodling-survey`](../broodling-survey): how fast each base of a map
mines, measured by playing it in the engine. A page drops a map file in, lists the bases, and
asks for the measurements one small job at a time. Run a pool of Web Workers, each with its own
`MapSurvey` of the same map, and hand them the jobs.

Every measurement returns the JSON that `broodling-survey --json` writes for the same thing.

## Build

```
pnpm run build          # wasm-pack build --target web --no-pack  ->  pkg/
pnpm test               # builds the package and the native command line, then node --test
cargo test -j 8 -p broodling-wasm
```

`pkg/` is git-ignored. `tests/native-parity.test.mjs` checks the wasm build against the native
command line (`target/release/broodling-survey`); it needs the Maps folder (`BROODLING_MAPS`,
else the standard install) and skips with a notice when the map is missing, unless
`BROODLING_REQUIRE_MAPS=1`.

## API

All indices count from 0. `race` is `"terran" | "protoss" | "zerg"`; `boost` is
`"none" | "return" | "both"`. A bad argument throws an `Error` with a message.

| Member | Returns |
| --- | --- |
| `new MapSurvey(mapBytes)` | Throws if the file is not a readable `.scm` or `.scx`. |
| `widthTiles`, `heightTiles` | The map's size in tiles. |
| `basesJson()` | JSON array, a base each: `number`, `name`, `start`, `depot`, `minerals`, `geysers`, an empty `races`, `workers` (the income curve's worker counts) and `gas_workers` (`[2,3,4]`). |
| `minimap(scale)` | A `Minimap` (`width`, `height`, `rgba`) at scale 1 to 16; needs no game assets. |
| `terrain(scale)` | The same image without the dots of units, resources and start locations. |
| `patchJson(base, race, patch, boost, setup?)` | `{"plain":…,"return_cargo":…,"both":…,"setup":…}`, or `null` if the worker made no two deposits. The setup is measured unless `setup` is `false` (then `"setup":null`, as with `--setup off`); it holds `trips`, `frames_per_trip`, `per_minute`, `move_to` (`[x,y]` or `null`), `cost` (`{"late":…,"ahead_from":…}`, or `null` with no move) and `paths`, the patch's speeds fastest first, each `{"frames_per_trip":…,"points":…}`. |
| `incomeJson(base, race, workers)` | `{"workers":…,"per_minute":…}`, averaged over the default seeds. |
| `gasJson(base, race, geyser, workers)` | `{"workers":…,"per_minute":…}`. |
| `patchReplay(base, race, patch, boost)` | A replay file (`Uint8Array`) of that patch's run. |
| `setupReplay(base, race, patch)` | A replay file of that patch's setup: the worker moved to the setup's point first, where it has one. |
| `workersReplay(base, race, workers, frames)` | A replay file of `workers` workers left alone for `frames` frames. |

Calls for the same base and race are best sent to the same worker in a run: `patchJson` keeps
the last one-worker field it built.

## The `unsafe_code` lint

The workspace forbids `unsafe_code`; `#[wasm_bindgen]` expands to code that needs it. This
crate sets `unsafe_code = "deny"` instead, which still rejects any `unsafe` written by hand.
