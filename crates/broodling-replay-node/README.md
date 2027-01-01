# @shieldbattery/broodling-replay

Plays a StarCraft: Brood War or Remastered replay to its end in the
[broodling](https://github.com/ShieldBattery/broodling) engine, and reports how the game had left
each player. A replay file does not say who won, so this is how to find out. It needs no StarCraft
files.

```js
import { readFile } from 'node:fs/promises'
import { playReplay } from '@shieldbattery/broodling-replay'

const { exact, players } = playReplay(await readFile('game.rep'))
// players: [{ slot: 1, result: 'victorious' }, { slot: 3, result: 'defeated' }]
```

- `result` is `undecided`, `dropped`, `defeated`, `victorious` or `draw`.
- **A replay never holds its own recorder's departure.** When the recorder was the one who quit,
  the players still in the game at the last frame are `undecided`.
- Observers on a Use Map Settings observer map are players to the game, and get a result too.
- `exact` is `false` when the engine could not promise it played the game exactly as StarCraft
  did, in which case the results may be wrong.
- It blocks while it plays, up to several seconds for a long game. Run it on a worker thread, which
  can be terminated partway.
- It throws an `Error` for a file it cannot read or play.

The package is a native module for Node and Electron on 64-bit Windows, and loads from CommonJS and
ES modules.

## Build

```
pnpm run build          # cargo build --release  ->  prebuilds/x64.node
pnpm test               # the built package, over games from testdata/games
cargo test -p broodling-replay-node --release
```
