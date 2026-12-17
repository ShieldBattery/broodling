# The corpus soak

Written by `broodling soak <dir>` (`crates/broodling-cli/src/soak.rs`): every replay in a folder
loaded, started and played to its end with no oracle, in parallel, each guarded so that a panic
stops only its own replay. It ranks what stops a whole replay from staying exact. Regenerate with

```
cargo run --profile soak -p broodling-cli --bin broodling -- soak <dir> > docs/soak.md
```

`BROODLING_SOAK_WHERE=<text>` also prints to stderr, for each replay whose first departure
contains the text, its position and frame. The `soak` profile is release with overflow checks,
so an overflow is caught as a panic. The corpus below is a private folder of 5140 replays.

| outcome | stock playback | ShieldBattery playback |
|---|---:|---:|
| exact to the end | 1459 | 3637 |
| left the contract | 7 | 0 |
| refused | 31 | 0 |
| refused as malformed | 6 | 0 |

First departure, by replays it stops first (5103 started):

| reason | replays stopped | median frame | frames after it |
|---|---:|---:|---:|
| a held command batch past 512 bytes under stock playback | 7 | 485 | 164073 |

Every reason, by replays that reach it at all (a game keeps its first 16):

| reason | replays |
|---|---:|
| a held command batch past 512 bytes under stock playback | 7 |

Refusals:

| stage: reason | replays |
|---|---:|
| start: refused: Transmission or Center View of the local player under stock playback | 23 |
| malformed: the header's game template is empty (game type 0), so the replay does not hold the game that was played; a ShieldBattery bug wrote such files | 6 |
| load: replay: failed to fill whole buffer | 5 |
| load: the replay has no embedded map | 2 |
| load: refused: a UNIS unit whose weapon is past the section's | 1 |

Panics:

none

26195808 frames in 77.2 s on 12 threads: 339151 frames/s in all, 28263 per thread
