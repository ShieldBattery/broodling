# The corpus soak

Written by `broodling soak <dir>` (`crates/broodling-cli/src/soak.rs`): every replay in a folder
loaded, started and played to its end with no oracle, in parallel, each guarded so that a panic
stops only its own replay. It ranks what stops a whole replay from staying exact, which is how
the remaining build work is ordered. Regenerate with

```
cargo run --profile soak -p broodling-cli --bin broodling -- soak <dir> > docs/soak.md
```

`BROODLING_SOAK_WHERE=<text>` also prints to stderr, for each replay whose first departure
contains the text, its position and frame. The `soak` profile is release with overflow checks,
so an overflow is caught as a panic. The corpus below is a private folder of 5124 replays

| outcome | stock playback | ShieldBattery playback |
|---|---:|---:|
| exact to the end | 1465 | 3620 |
| left the contract | 0 | 1 |
| refused | 32 | 0 |
| refused as malformed | 6 | 0 |

First departure, by replays it stops first (5086 started):

| reason | replays stopped | median frame | frames after it |
|---|---:|---:|---:|
| an AI attack prepared by air | 1 | 44322 | 33090 |

Every reason, by replays that reach it at all (a game keeps its first 16):

| reason | replays |
|---|---:|
| a computer Arbiter's assist | 1 |
| a computer transport's failed unload | 1 |
| an AI attack prepared by air | 1 |
| non-stock data: a worker with other AI removed | 1 |

Refusals:

| stage: reason | replays |
|---|---:|
| start: refused: Transmission or Center View of player 0 under stock playback | 23 |
| malformed: the header's game template is empty (game type 0), so the replay does not hold the game that was played; a ShieldBattery bug wrote such files | 6 |
| load: replay: failed to fill whole buffer | 5 |
| load: the replay has no embedded map | 2 |
| commands: commands: the held batch of frame 6624 outgrew the batch buffers | 1 |
| load: refused: a UNIS unit whose weapon is past the section's | 1 |

Panics:

none

26093341 frames in 335.6 s on 4 threads: 77741 frames/s in all, 19435 per thread
