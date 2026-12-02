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
| exact to the end | 914 | 2349 |
| left the contract | 5 | 3 |
| refused | 578 | 1269 |
| refused as malformed | 6 | 0 |

First departure, by replays it stops first (3271 started):

| reason | replays stopped | median frame | frames after it |
|---|---:|---:|---:|
| Create Unit | 3 | 134 | 59150 |
| order 0xa7 Hidden Gun (gated) | 2 | 0 | 9489 |
| Give Units to Player | 1 | 126 | 22506 |
| Move Unit | 1 | 2 | 27989 |
| cloaked or burrowed map units | 1 | 0 | 0 |

Every reason, by replays that reach it at all (a game keeps its first 16):

| reason | replays |
|---|---:|
| Kill Unit | 5 |
| Create Unit | 3 |
| Give Units to Player | 3 |
| Move Unit | 3 |
| order 0x99 CTF COP Init (gated) | 3 |
| Kill Unit at Location | 2 |
| Modify Unit Energy | 2 |
| Modify Unit Hanger Count | 2 |
| Modify Unit Shield Points | 2 |
| Order | 2 |
| Remove Unit | 2 |
| Remove Unit at Location | 2 |
| Set Invincibility | 2 |
| order 0xa7 Hidden Gun (gated) | 2 |
| Create Unit with Properties | 1 |
| cloaked or burrowed map units | 1 |

Refusals:

| stage: reason | replays |
|---|---:|
| start: player N is a computer player | 1815 |
| start: refused: Transmission or Center View under stock playback | 23 |
| malformed: the header's game template is empty (game type 0), so the replay does not hold the game that was played; a ShieldBattery bug wrote such files | 6 |
| load: replay: failed to fill whole buffer | 5 |
| load: the replay has no embedded map | 2 |
| commands: commands: the held batch of frame 6624 outgrew the batch buffers | 1 |
| load: refused: a UNIS unit whose weapon is past the section's | 1 |

Panics:

none

23719560 frames in 316.4 s on 4 threads: 74970 frames/s in all, 18742 per thread
