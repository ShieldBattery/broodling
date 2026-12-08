# Map report

A web page for mapmakers: drop a StarCraft map (`.scx` or `.scm`) in and see how fast each base
mines and how far apart the start locations are.

For every base and race it shows each patch with one worker alone three ways: plain (sent from
beside the town hall and left alone), from its setup (the worker first moved to the spot that
puts it on the patch's fastest path, then sent, with no command after) and, with boosting on,
with Return Cargo given on nearly every trip, each timed to the frame: a ceiling on what commands
can gain, not a rate a player holds. The start locations card and the table of all bases sum
each of the three over a base's patches. The selected base's drawing marks each spot a setup
moves the worker to, tied to its patch; its table sets the setup's numbers in bold where a move
helps and lists a patch's speeds when it has more than one, with the share of spots tried that
lead to each. Replays come down for a patch's plain or boosted run, for its setup, and for a
worker count. It measures the way
[`broodling-survey`](../crates/broodling-survey) does (`docs/survey.md`), by playing the map in
the engine, compiled to WebAssembly ([`broodling-wasm`](../crates/broodling-wasm)). Everything
runs in the browser, on a pool of Web Workers; nothing is uploaded and the page makes no request
off its own site.

Plain JavaScript modules, no framework and no runtime dependencies; Vite for development and the
build.

## Run it

```
pnpm install
pnpm run wasm           # builds ../crates/broodling-wasm/pkg (wasm-pack); needed once and after Rust changes
pnpm run dev            # http://localhost:3100
```

`?recorded=<url>` answers the measuring from a `broodling-survey --json` file instead of the
wasm, a few jobs at a time, to work on the page without waiting for real measurements. The map
file is still read for its bases and minimap. With the dev server, put the file in
`web/recordings/` (git-ignored) and open `http://localhost:3100/?recorded=/recordings/fs.json`:

```
cargo run -j 8 --release -p broodling-survey -- "<map.scx>" --boost both --json web/recordings/fs.json
```

## Test it

```
pnpm test               # unit tests of the modules that hold no DOM code (node --test)
pnpm run e2e            # builds, then drives the installed Chrome headless against vite preview
node e2e/run.mjs --real # the same, then the real worker pool on Fighting Spirit, held to the command line
```

The end-to-end run measures Fighting Spirit, Ashrigo and Circuit Breaker with the native command
line into a temporary folder (`BROODLING_WEB_RECORDINGS` keeps them in a folder of your choosing
between runs; delete them after the survey's output changes), loads them through `?recorded=`,
checks the report against them and saves screenshots to `BROODLING_WEB_SHOTS` (default:
`broodling-web-shots` in the system temp folder; Circuit Breaker's setups in its `setup`
folder). `--real` also downloads a setup's replay from Circuit Breaker. It needs the Maps folder
(`BROODLING_MAPS`, else the standard install) and skips with a notice without it.

A recording must hold the setups (it is not made with `--setup off`): the page asks for them
with every patch, and a recording without them answers each patch with a failure.

## Build and host it

```
pnpm run build          # dist/
```

`dist/` is a static site with relative paths: copy it to any folder of any web server. The
server should send `.wasm` as `application/wasm` (most do); the page still works if it does not,
compiling a little slower. No headers beyond that are needed.

## Layout

| Path | What it is |
| --- | --- |
| `src/main.js` | Opening a map, the header and options, handing state to the views. |
| `src/session.js` | One map's measuring: the report, its measurer, focus and boost changes. |
| `src/report.js` | The measurements known so far, the jobs still to do, problems. |
| `src/aggregate.js` | Sums, the start locations' spread, gain, the setup's spot, and the slow and last-worker rules. |
| `src/export-json.js` | The report as the command line's JSON. |
| `src/format.js` | Words and number formats. |
| `src/color.js`, `src/geometry.js` | The patch color scale; boxes, the drawing's region, chart scales. |
| `src/measure/` | The measurers: the worker pool (`pool.js`, `worker.js`), the recorded one, the job queue. |
| `src/ui/` | The views: map, start locations and summary, the selected base, its drawing and chart. |
| `e2e/run.mjs` | The end-to-end run. |
