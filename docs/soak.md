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
| exact to the end | 1429 | 3556 |
| left the contract | 36 | 65 |
| refused | 32 | 0 |
| refused as malformed | 6 | 0 |

First departure, by replays it stops first (5086 started):

| reason | replays stopped | median frame | frames after it |
|---|---:|---:|---:|
| a computer unit's special ability | 36 | 4258 | 219330 |
| a computer unit burrowing | 20 | 10918 | 84402 |
| attack_prepare | 19 | 2789 | 99010 |
| an AI's spell cast | 9 | 6422 | 36143 |
| placing an AI bunker or turret | 6 | 6307 | 11671 |
| clear_combatdata | 2 | 186 | 11167 |
| send_suicide | 2 | 5285 | 6977 |
| a computer Comsat or Nuclear Silo | 1 | 7973 | 2490 |
| a computer SCV's repair | 1 | 7894 | 3252 |
| an AI town's units migrating | 1 | 9725 | 2775 |
| an AI's supply with a disabled unit | 1 | 9203 | 1717 |
| attack_do | 1 | 7873 | 1162 |
| scoring a loaded transport as an AI target | 1 | 8832 | 9588 |
| start_areatown | 1 | 3 | 475 |

Every reason, by replays that reach it at all (a game keeps its first 16):

| reason | replays |
|---|---:|
| attack_prepare | 54 |
| a computer unit's special ability | 41 |
| attack_do | 37 |
| a computer unit burrowing | 24 |
| an AI's spell cast | 23 |
| placing an AI bunker or turret | 19 |
| ai_attack_prepare | 14 |
| an AI's transport requests | 9 |
| start_ai_expansion_script_for_town | 6 |
| an AI meld | 4 |
| an AI town's units migrating | 3 |
| a rich AI producer's request | 2 |
| an AI's supply with a disabled unit | 2 |
| clear_combatdata | 2 |
| rush | 2 |
| send_suicide | 2 |
| a campaign AI's town building | 1 |
| a computer Comsat or Nuclear Silo | 1 |
| a computer Reaver's idle order | 1 |
| a computer SCV's repair | 1 |
| a computer unit's cloak | 1 |
| an AI region's burrowed military at its target | 1 |
| an AI requesting detection | 1 |
| an AI script ordering units | 1 |
| an AI unit fetching a transport | 1 |
| an AI unit's burrowed preamble | 1 |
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
| start: refused: Transmission or Center View of player 0 under stock playback | 23 |
| malformed: the header's game template is empty (game type 0), so the replay does not hold the game that was played; a ShieldBattery bug wrote such files | 6 |
| load: replay: failed to fill whole buffer | 5 |
| load: the replay has no embedded map | 2 |
| commands: commands: the held batch of frame 6624 outgrew the batch buffers | 1 |
| load: refused: a UNIS unit whose weapon is past the section's | 1 |

Panics:

none

26093341 frames in 66.9 s on 28 threads: 389964 frames/s in all, 13927 per thread
