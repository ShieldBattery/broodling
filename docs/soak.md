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
so an overflow is caught as a panic. The corpus below is a private folder of 1825 replays

| outcome | stock playback | ShieldBattery playback |
|---|---:|---:|
| exact to the end | 531 | 1247 |
| left the contract | 15 | 22 |
| refused | 10 | 0 |

First departure, by replays it stops first (1815 started):

| reason | replays stopped | median frame | frames after it |
|---|---:|---:|---:|
| an AI's spell cast | 15 | 6452 | 79823 |
| placing an AI bunker or turret | 7 | 6307 | 12695 |
| start_ai_expansion_script_for_town | 4 | 14651 | 87197 |
| clear_combatdata | 2 | 186 | 11167 |
| send_suicide | 2 | 5285 | 6977 |
| an AI meld | 1 | 13198 | 6083 |
| an AI town's units migrating | 1 | 9725 | 2775 |
| an AI's supply with a disabled unit | 1 | 9203 | 1717 |
| an AI's transport requests | 1 | 15051 | 8482 |
| rush | 1 | 7873 | 1162 |
| scoring a loaded transport as an AI target | 1 | 8832 | 9588 |
| start_areatown | 1 | 3 | 475 |

Every reason, by replays that reach it at all (a game keeps its first 16):

| reason | replays |
|---|---:|
| an AI's spell cast | 23 |
| placing an AI bunker or turret | 18 |
| an AI's transport requests | 8 |
| start_ai_expansion_script_for_town | 7 |
| an AI meld | 4 |
| an AI town's units migrating | 4 |
| an AI's supply with a disabled unit | 3 |
| an AI unit fetching a transport | 2 |
| clear_combatdata | 2 |
| rush | 2 |
| send_suicide | 2 |
| a campaign AI's town building | 1 |
| a computer Arbiter's assist | 1 |
| a rich AI producer's request | 1 |
| an AI attack prepared by air | 1 |
| an AI requesting detection | 1 |
| an AI script ordering units | 1 |
| defaultbuild_off | 1 |
| junkyard_dog | 1 |
| max_force | 1 |
| non-stock data: an AI script's error path | 1 |
| scoring a loaded transport as an AI target | 1 |
| start_areatown | 1 |
| update_ai_air_focus_for_unit | 1 |

Refusals:

| stage: reason | replays |
|---|---:|
| start: refused: Transmission or Center View of player 0 under stock playback | 10 |

Panics:

none

2373781 frames in 7.9 s on 28 threads: 302155 frames/s in all, 10791 per thread
