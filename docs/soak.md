# The corpus soak

Written by `broodling soak <dir>` (`crates/broodling-cli/src/soak.rs`): every replay in a folder
loaded, started and played to its end with no oracle, in parallel, each guarded so that a panic
stops only its own replay. It ranks what stops a whole replay from staying exact, which is how
the remaining build work is ordered. Regenerate with

```
cargo run --profile soak -p broodling-cli --bin broodling -- soak <dir> > docs/soak.md
```

(then put this header back). `BROODLING_SOAK_WHERE=<text>` also prints to stderr, for each
replay whose first departure contains the text, its position and frame. Replays with an `Sbat`
section play as ShieldBattery playback, the rest as stock playback, and the outcome table counts
the two separately. The `soak` profile is release with overflow checks, so an overflow is
caught as a panic. The corpus below is a private folder of 5124 replays of every kind; the
report is aggregates only, and names a replay, when it must, by its position in the sorted
listing.

"Exact to the end" means no step reached a subsystem that is not built; with no oracle it is
not proof the game matched (the captures are that proof). A run that leaves the contract keeps
playing to its end, so the second table counts every reason a replay reaches (a game remembers
its first 16), not only the first.

5124 replays

| outcome | replays |
|---|---:|
| exact to the end | 3114 |
| left the contract | 23 |
| refused | 1987 |

First departure, by replays it stops first (3137 started):

| reason | replays stopped | median frame | frames after it |
|---|---:|---:|---:|
| a build other than a worker's | 11 | 22810 | 95062 |
| explosion 18 (Corrosive Acid) | 4 | 24519 | 34817 |
| cancelling a cocoon or lurker egg | 3 | 18258 | 12865 |
| burrowing under a status effect | 2 | 20648 | 20379 |
| unburrowing under a status effect | 2 | 19361 | 15303 |
| a burrowed Hydralisk morphing | 1 | 48700 | 1395 |

Every reason, by replays that reach it at all (a game keeps its first 16):

| reason | replays |
|---|---:|
| a build other than a worker's | 12 |
| burrowing under a status effect | 4 |
| explosion 18 (Corrosive Acid) | 4 |
| cancelling a cocoon or lurker egg | 3 |
| unburrowing under a status effect | 3 |
| a burrowed Hydralisk morphing | 1 |
| order 0x71 Fire Yamato Gun (gated) | 1 |
| order 0xb4 Restoration (gated) | 1 |

Refusals:

| stage: reason | replays |
|---|---:|
| start: player N is a computer player | 1795 |
| start: game type 10 is not a melee game | 183 |
| load: replay: failed to fill whole buffer | 5 |
| load: the replay has no embedded map | 2 |
| start: game type 16 is not a melee game | 1 |
| start: game type 20 is not a melee game | 1 |

Panics:

none

20419548 frames in 47.3 s on 28 threads: 431910 frames/s in all, 15425 per thread
