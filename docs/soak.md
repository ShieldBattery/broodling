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
| exact to the end | 1374 | 3466 |
| left the contract | 91 | 155 |
| refused | 32 | 0 |
| refused as malformed | 6 | 0 |

First departure, by replays it stops first (5086 started):

| reason | replays stopped | median frame | frames after it |
|---|---:|---:|---:|
| ai_train_military with defence lists | 199 | 2555 | 939885 |
| add_trained_nonworker_ai | 15 | 2659 | 40145 |
| capt_expand | 13 | 1270 | 42016 |
| ai_unit_was_hit | 7 | 32 | 13639 |
| update_ai_player_strength_flags_and_attacks | 6 | 5763 | 21043 |
| clear_combatdata | 2 | 186 | 11167 |
| order 0xa0 Guard Post (gated) | 2 | 0 | 3562 |
| a computer Reaver's idle order | 1 | 0 | 6177 |
| send_suicide | 1 | 5285 | 3914 |

Every reason, by replays that reach it at all (a game keeps its first 16):

| reason | replays |
|---|---:|
| ai_train_military with defence lists | 217 |
| add_trained_nonworker_ai | 156 |
| update_ai_player_strength_flags_and_attacks | 103 |
| capt_expand | 78 |
| an AI town's upgrade or tech request | 63 |
| place_guard | 59 |
| attack_prepare | 40 |
| a computer unit's special ability | 39 |
| ai_unit_was_hit | 34 |
| an AI morph from another unit | 27 |
| an AI request with prerequisites | 27 |
| clear_ai_attack_region_states | 23 |
| attack_do | 22 |
| cache_ai_medic | 18 |
| placing an AI bunker or turret | 18 |
| ai_update_attack_target | 14 |
| ai_unit_was_hit on a miss | 10 |
| an AI producer's default army | 7 |
| an AI's transports and observers | 7 |
| an AI upgrade, tech, add-on or special request | 5 |
| a computer SCV's repair | 3 |
| junkyard_dog | 3 |
| order 0xa0 Guard Post (gated) | 3 |
| rush | 3 |
| start_ai_expansion_script_for_town | 3 |
| clear_combatdata | 2 |
| send_suicide | 2 |
| a campaign AI's town building | 1 |
| a computer Carrier's idle order | 1 |
| a computer Reaver's idle order | 1 |
| an AI script ordering units | 1 |
| an AI town's units migrating | 1 |
| defaultbuild_off | 1 |
| give_ai | 1 |
| max_force | 1 |
| non-stock data: an AI script's error path | 1 |
| start_areatown | 1 |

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

26093341 frames in 144.0 s on 28 threads: 181191 frames/s in all, 6471 per thread
