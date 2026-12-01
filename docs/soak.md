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
| exact to the end | 790 | 2346 |
| refused | 707 | 1281 |

First departure, by replays it stops first (3136 started):

| reason | replays stopped | median frame | frames after it |
|---|---:|---:|---:|

Every reason, by replays that reach it at all (a game keeps its first 16):

| reason | replays |
|---|---:|

Refusals:

| stage: reason | replays |
|---|---:|
| start: player N is a computer player | 1795 |
| start: game type 10 is not a melee game | 183 |
| load: replay: failed to fill whole buffer | 5 |
| load: the replay has no embedded map | 2 |
| commands: commands: the held batch of frame 6624 outgrew the batch buffers | 1 |
| start: game type 16 is not a melee game | 1 |
| start: game type 20 is not a melee game | 1 |

Panics:

none

20399598 frames in 89.4 s on 28 threads: 228171 frames/s in all, 8149 per thread
