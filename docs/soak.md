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
| exact to the end | 1341 | 3466 |
| left the contract | 124 | 155 |
| refused | 32 | 0 |
| refused as malformed | 6 | 0 |

First departure, by replays it stops first (5086 started):

| reason | replays stopped | median frame | frames after it |
|---|---:|---:|---:|
| ai_train_military with defence lists | 177 | 2563 | 894988 |
| a cheat in a game whose template allows them | 61 | 94 | 165414 |
| add_trained_nonworker_ai | 12 | 2675 | 29947 |
| capt_expand | 11 | 1270 | 33302 |
| ai_unit_was_hit | 6 | 32 | 10646 |
| update_ai_player_strength_flags_and_attacks | 6 | 5763 | 21043 |
| clear_combatdata | 2 | 186 | 11167 |
| order 0xa0 Guard Post (gated) | 2 | 0 | 3562 |
| a computer Reaver's idle order | 1 | 0 | 6177 |
| send_suicide | 1 | 5285 | 3914 |

Every reason, by replays that reach it at all (a game keeps its first 16):

| reason | replays |
|---|---:|
| ai_train_military with defence lists | 219 |
| add_trained_nonworker_ai | 151 |
| update_ai_player_strength_flags_and_attacks | 103 |
| capt_expand | 77 |
| a cheat in a game whose template allows them | 63 |
| an AI town's upgrade or tech request | 62 |
| place_guard | 58 |
| attack_prepare | 39 |
| a computer unit's special ability | 37 |
| ai_unit_was_hit | 34 |
| an AI morph from another unit | 27 |
| an AI request with prerequisites | 27 |
| clear_ai_attack_region_states | 24 |
| attack_do | 23 |
| placing an AI bunker or turret | 17 |
| cache_ai_medic | 16 |
| ai_update_attack_target | 15 |
| ai_unit_was_hit on a miss | 10 |
| an AI producer's default army | 7 |
| an AI's transports and observers | 7 |
| an AI upgrade, tech, add-on or special request | 4 |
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
| non-stock data: animation with no entry in its script | 1 |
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

26093341 frames in 334.9 s on 4 threads: 77907 frames/s in all, 19477 per thread
