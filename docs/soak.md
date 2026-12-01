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
| exact to the end | 2773 |
| left the contract | 324 |
| refused | 2027 |

First departure, by replays it stops first (3097 started):

| reason | replays stopped | median frame | frames after it |
|---|---:|---:|---:|
| order 0x70 Move Unload (gated) | 163 | 14969 | 2073876 |
| damage overlays on a building the map places damaged | 28 | 0 | 77975 |
| non-stock data: a map sprite id beyond sprites.dat | 22 | 0 | 34306 |
| an add-on at its building's death | 20 | 22187 | 108081 |
| order 0x82 Initializing Arbiter (every frame) | 20 | 24683 | 219165 |
| powering a busy building | 16 | 9872 | 112705 |
| following a nydus or battery | 8 | 6356 | 116738 |
| requirement op 0xFF0D (no unit-specific link), generic interpreter | 7 | 21252 | 36835 |
| command 0x34 Cancel addon | 6 | 15160 | 128773 |
| a trained unit with no room to exit | 4 | 20104 | 64908 |
| landing with a move queued | 4 | 15653 | 57053 |
| order 0x43 Recharge Shields (gated) | 4 | 7179 | 5151 |
| cancelling a cocoon or lurker egg | 3 | 18258 | 12865 |
| explosion 18 (Corrosive Acid) | 3 | 19908 | 17596 |
| order 0x90 gPlague (gated) | 3 | 28789 | 12160 |
| requirement op 0xFF1A (subunit type), generic interpreter | 3 | 16495 | 83330 |
| status effects across a type change | 2 | 24616 | 16005 |
| unburrowing under a status effect | 2 | 19361 | 15303 |
| a Nuclear Silo's missile changing owner | 1 | 17755 | 7394 |
| a burrowed Hydralisk morphing | 1 | 48700 | 1395 |
| burrowing under a status effect | 1 | 20648 | 1448 |
| order 0x7a EMP Shockwave (gated) | 1 | 21598 | 610 |
| order 0xb6 Cast Mind Control (gated) | 1 | 28003 | 5257 |
| order 0xba Cast Shockwave (gated) | 1 | 20397 | 8111 |

Every reason, by replays that reach it at all (a game keeps its first 16):

| reason | replays |
|---|---:|
| order 0x70 Move Unload (gated) | 178 |
| requirement op 0xFF1A (subunit type), generic interpreter | 38 |
| order 0x82 Initializing Arbiter (every frame) | 31 |
| an add-on at its building's death | 28 |
| damage overlays on a building the map places damaged | 28 |
| non-stock data: a map sprite id beyond sprites.dat | 22 |
| powering a busy building | 18 |
| following a nydus or battery | 15 |
| requirement op 0xFF0D (no unit-specific link), generic interpreter | 11 |
| command 0x34 Cancel addon | 8 |
| order 0x7a EMP Shockwave (gated) | 7 |
| a trained unit with no room to exit | 6 |
| landing with a move queued | 6 |
| order 0x90 gPlague (gated) | 6 |
| order 0x43 Recharge Shields (gated) | 5 |
| status effects across a type change | 5 |
| a Nuclear Silo's missile changing owner | 3 |
| cancelling a cocoon or lurker egg | 3 |
| explosion 18 (Corrosive Acid) | 3 |
| order 0x7c Nuke Train (every frame) | 3 |
| unburrowing under a status effect | 3 |
| burrowing under a status effect | 2 |
| order 0xb6 Cast Mind Control (gated) | 2 |
| requirement op 0xFF10 (no nuke), units interpreter | 2 |
| a burrowed Hydralisk morphing | 1 |
| a ghost's nuke link at death | 1 |
| order 0x7e Nuke Paint (gated) | 1 |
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

19302109 frames in 44.8 s on 28 threads: 431147 frames/s in all, 15398 per thread
