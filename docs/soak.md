# The corpus soak

Written by `broodling soak <dir>` (`crates/broodling-cli/src/soak.rs`): every replay in a folder
loaded, started and played to its end with no oracle, in parallel, each guarded so that a panic
stops only its own replay. It ranks what stops a whole replay from staying exact. Regenerate with

```
cargo run --profile soak -p broodling-cli --bin broodling -- soak <dir> > docs/soak.md
```

`BROODLING_SOAK_WHERE=<text>` also prints to stderr, for each replay whose first departure
contains the text, its position and frame. The `soak` profile is release with overflow checks,
so an overflow is caught as a panic. The corpus below is a private folder of 5129 replays.

| outcome | stock playback | ShieldBattery playback |
|---|---:|---:|
| exact to the end | 1465 | 3626 |
| refused | 32 | 0 |
| refused as malformed | 6 | 0 |

First departure, by replays it stops first (5091 started):

| reason | replays stopped | median frame | frames after it |
|---|---:|---:|---:|

Every reason, by replays that reach it at all (a game keeps its first 16):

| reason | replays |
|---|---:|

Refusals:

| stage: reason | replays |
|---|---:|
| start: refused: Transmission or Center View of the local player under stock playback | 23 |
| malformed: the header's game template is empty (game type 0), so the replay does not hold the game that was played; a ShieldBattery bug wrote such files | 6 |
| load: replay: failed to fill whole buffer | 5 |
| load: the replay has no embedded map | 2 |
| commands: commands: the held batch of frame 6624 outgrew the batch buffers | 1 |
| load: refused: a UNIS unit whose weapon is past the section's | 1 |

Panics:

none

26128925 frames in 56.7 s on 28 threads: 461180 frames/s in all, 16471 per thread
