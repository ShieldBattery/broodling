# The corpus soak

Written by `broodling soak <dir>` (`crates/broodling-cli/src/soak.rs`): every replay in a folder
loaded, started and played to its end with no oracle, in parallel, each guarded so that a panic
stops only its own replay. It ranks what stops a whole replay from staying exact, which is how
the remaining build work is ordered. Regenerate with

```
cargo run --profile soak -p broodling-cli --bin broodling -- soak <dir> > docs/soak.md
```

(then put this header back). The `soak` profile is release with overflow checks, so an
overflow is caught as a panic. The corpus below is a private folder of 5124 replays of every
kind; the report is aggregates only, and names a replay, when it must, by its position in the
sorted listing.

"Exact to the end" means no step reached a subsystem that is not built; with no oracle it is
not proof the game matched (the captures are that proof). A run that leaves the contract keeps
playing to its end, so the second table counts every reason a replay reaches (a game remembers
its first 16), not only the first.

5124 replays

| outcome | replays |
|---|---:|
| exact to the end | 3025 |
| left the contract | 72 |
| refused | 2027 |

First departure, by replays it stops first (3097 started):

| reason | replays stopped | median frame | frames after it |
|---|---:|---:|---:|
| following a nydus or battery | 11 | 7485 | 209721 |
| requirement op 0xFF0D (no unit-specific link), generic interpreter | 9 | 22810 | 61693 |
| command 0x34 Cancel addon | 8 | 15690 | 183450 |
| requirement op 0xFF1A (subunit type), generic interpreter | 7 | 23778 | 162401 |
| landing with a move queued | 6 | 15653 | 66481 |
| order 0x43 Recharge Shields (gated) | 5 | 7179 | 7039 |
| order 0x90 gPlague (gated) | 5 | 28789 | 37205 |
| a trained unit with no room to exit | 4 | 20104 | 64908 |
| explosion 18 (Corrosive Acid) | 4 | 24519 | 34817 |
| a Nuclear Silo's missile changing owner | 3 | 17755 | 39916 |
| cancelling a cocoon or lurker egg | 3 | 18258 | 12865 |
| burrowing under a status effect | 2 | 20648 | 20379 |
| unburrowing under a status effect | 2 | 19361 | 15303 |
| a burrowed Hydralisk morphing | 1 | 48700 | 1395 |
| a hallucination's or Lurker's melee hit | 1 | 20574 | 2837 |
| order 0xba Cast Shockwave (gated) | 1 | 20397 | 8111 |

Every reason, by replays that reach it at all (a game keeps its first 16):

| reason | replays |
|---|---:|
| following a nydus or battery | 16 |
| requirement op 0xFF1A (subunit type), generic interpreter | 12 |
| requirement op 0xFF0D (no unit-specific link), generic interpreter | 11 |
| command 0x34 Cancel addon | 8 |
| order 0x90 gPlague (gated) | 8 |
| landing with a move queued | 6 |
| a trained unit with no room to exit | 5 |
| order 0x43 Recharge Shields (gated) | 5 |
| explosion 18 (Corrosive Acid) | 4 |
| a Nuclear Silo's missile changing owner | 3 |
| burrowing under a status effect | 3 |
| cancelling a cocoon or lurker egg | 3 |
| order 0x7c Nuke Train (every frame) | 3 |
| requirement op 0xFF10 (no nuke), units interpreter | 3 |
| unburrowing under a status effect | 3 |
| order 0x7e Nuke Paint (gated) | 2 |
| a burrowed Hydralisk morphing | 1 |
| a hallucination's or Lurker's melee hit | 1 |
| order 0x6d Cloak (hidden secondary) | 1 |
| order 0xb4 Restoration (gated) | 1 |
| order 0xba Cast Shockwave (gated) | 1 |

Refusals:

| stage: reason | replays |
|---|---:|
| start: player N is a computer player | 1781 |
| start: game type 10 is not a melee game | 183 |
| start: game type 11 is not a melee game | 51 |
| load: replay: failed to fill whole buffer | 5 |
| start: game type 12 is not a melee game | 3 |
| load: the replay has no embedded map | 2 |
| start: game type 16 is not a melee game | 1 |
| start: game type 20 is not a melee game | 1 |

Panics:

none

19302109 frames in 44.5 s on 28 threads: 433362 frames/s in all, 15477 per thread
