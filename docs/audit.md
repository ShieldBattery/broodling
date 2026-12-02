# The exactness audit

The soak (`docs/soak.md`) plays every replay of a private corpus to its end with no oracle. "Exact to
the end" there means only that no unbuilt code path was reached; it cannot see a built path that is
wrong. This audit measures that: replays the soak calls exact are played in the real game under
brooddump, captured sparsely, and compared state for state from frame 0 to their last frame.

## Method

- **Sample.** Chosen from the soak's exact replays by stratum (matchup, player count, length, build,
  map size and tileset, heavy air, spell use and Zerg buildings), shuffled with a fixed seed and
  taken greedily per stratum. A replay is named by its soak index, its position in the sorted
  listing of the folder; the folder is private, so this file gives aggregates only.
- **Capture.** `tools/capture.ps1` with `init,early`, then every 500 frames (every 1000 for games
  over 30000 frames) and the last frame (the replay's engine frame count less one; the game runs to
  the end with an exit frame past it). About 1.5 to 3 MB a dump, at most about 150 MB a game.
- **Compare.** `replay_run` from frame 0 with the capture (`BROODLING_CAPTURE`), recording the last
  matching dump, the first differing dump and its classes, and the first unbuilt departure.
- **Keep.** A game that matches to its end keeps one line in the table below and its dumps are
  deleted. A divergence is narrowed with dense captures (every 10 or 20 frames, then every frame),
  fixed from the binary, and its dense captures are kept and enrolled.

## Sample (first batch)

36 replays the soak called exact, 763,033 frames in all, plus the three replays of known silent
desyncs (soak #38, #746, #756).

| Stratum | Replays |
|---|---:|
| PvT / TvZ / PvZ / ZvZ / PvP / TvT | 9 / 7 / 4 / 3 / 2 / 2 |
| 3, 4 or 6 players; one single-player game | 3 / 2 / 3; 1 |
| Length under 8000 / 8000-20000 / 20000-40000 / over 40000 frames | 9 / 10 / 14 / 3 |
| No build number in the file (legacy and older files) / 9xxx / 10145-12409 / 13515 | 20 / 6 / 5 / 5 |
| Maps 128x128 / 128x96 / 128x112 | 33 / 2 / 1 |
| Tilesets: 4 / 6 / 7 / 1 / 0 | 25 / 5 / 3 / 2 / 1 |
| Heavy air (20+ air units at once) / heavy spells (12+ casters) / 25+ Zerg buildings | 9 / 7 / 4 |

## Results

Of the **36** sampled exact replays, **33** matched the real game at every dump to their last frame
on the first pass, and **3** diverged silently (no unbuilt path reported): **92 %**. Each had its
own cause; all three are fixed and all 36 now match to the end.

| Replay | Frames | First differing dump (sparse) | First class | What it was |
|---|---:|---|---|---|
| #6 (6 players) | 28940 | 12000 (11640 dense) | `player.minerals` | **Fixed.** `cancel_unit` refused only a unit in Die state 1; the binary refuses any removed or dying unit (`unit_is_removed_or_dying`), so the engine refunded a building killed earlier in the frame. Witness `audit6-f11630`. |
| #4901 (no build, TvP) | 53540 | 35000 (34906 dense) | `unit.order target` | **Fixed.** A targeted order's turret is issued at its parent's group destination (reuses the parent's context); the engine computed one from the turret's own position and ground flag. Witness `audit4901-f34900`. |
| #4973 (no build, ZvZ) | 9612 | 9611 (9579 dense) | `unit.order` | **Fixed.** The right-click resolvers' enemy test is `units_are_enemies`, which reads a player 11 unit's owner from its sprite; the engine read the alliance table, so Mutalisks followed a defeated player's unit instead of attacking it. Witness `audit4973-f9500`. |

The three known desync replays:

| Replay | Frames | Result |
|---|---:|---|
| #38 (legacy, 7 players) | 29194 | Matches to its last frame since the hotkey fix (1a861a8). |
| #756 (build 9411 TvT) | 69943 | Matches to 57000; the engine then reports an unbuilt order (0x71, Fire Yamato Gun, being built) at 57264, so the sparse dumps show no silent desync before it. |
| #746 (build 9411 ZvT) | 19780 | Matches every frame from 16000 to 16043 (`audit746-f16000`). The engine then reached the Nydus exit, unbuilt at the time and since landed (6016a3f); the window's earlier difference is no longer reproduced. |

## Second batch

Captured concurrently (`tools/capture.ps1`, eight games at a time). 59 more of the soak's exact
replays, 1,068,695 frames, plus #746 again now that the Nydus exit has landed. ShieldBattery
replays were captured in ShieldBattery playback (`-SbPlayback`), as the engine plays them.

| Stratum | Replays |
|---|---:|
| ShieldBattery playback / stock | 39 / 20 |
| TvZ / PvT / PvZ / ZvZ / PvP / TvT | 11 / 10 / 9 / 6 / 6 / 5 |
| 3, 4, 7 or 8 players; one single-player game | 6 / 1 / 2 / 2; 1 |
| Length under 8000 / 8000-20000 / 20000-40000 / over 40000 frames | 17 / 20 / 15 / 7 |
| No build number / 9xxx / 10145-12409 / 13515 | 16 / 7 / 7 / 29 |
| Maps 128x128 / 112x128 / 128x112 / 128x96 | 50 / 4 / 3 / 2 |
| Tilesets: 4 / 7 / 1 / 5 / 6 / 0 / 3 | 34 / 9 / 4 / 4 / 4 / 3 / 1 |

**58 of 59** match the real game at every dump to their last frame (98 %), all 39 ShieldBattery
games among them, and 59 of 59 with the fix below. #746 now matches to its last frame (19779).

| Replay | Frames | First differing dump (sparse) | First classes | Status |
|---|---:|---|---|---|
| #5063 (stock PvP, no build number) | 31931 | 28000 (27000 matches) | bullets, finder, flingy, counters | Fixed: a merging High Templar has dropped the ground flag, and WaitFree's collision search (`find_colliding_unit_for_movement`) has no ground-flag early-out, so the game kept it blocked where the engine let it walk (frame 27749). Now matches to the end. Witness `audit5063-f27740`. |

## Malformed replays

Six replays of the corpus, all ShieldBattery games whose header says Melee, carry an all-zero game
template and not the seed the game was played with: a ShieldBattery bug wrote them. The real game
plays such a file as Use Map Settings with no starting units and no resources, which is not the game
that was played (`game-start.md` 2.1). The loader refuses them as malformed, so the soak and the
corpus listing count them as refused for that reason, not as started, and the audit does not count
them. #3686 stays as a witness of how the game reads such a file: its capture,
`corpus-audit/c3686`, is loaded with `LoadOptions::ACCEPT_MALFORMED` and plays as Use Map
Settings (`map-settings.md`), as `notemplate-sb-zero` does.

## Whole-corpus runner, first results

Of the first 332 replays the runner (`tools/audit.ps1`) compared, six diverged. One is #3686, a
malformed replay (above). The other five all match the real game to their last frame with the
engine of this commit; the runner's engine was built from a branch without 82a25eb's fix to
right-clicks on enemies. Four (#4982, #4961, #5071 and #280) differ only at their last dump, after
a player left: the leave makes the leaver's units player 11's, and in #4982 and #280 the remaining
player right-clicks them. Bisected on #4982: its runner capture differs at 8371 with 82a25eb's
parent and matches with 82a25eb. #5024 differs from 28000, before its leave, and was not bisected.

With the runner rebuilt from main, 1399 of 1403 replays match to their last frame; two are
malformed (#3686, #3683), one capture failed (a replay of no frames), and one diverged: #882, a
ShieldBattery melee game of build 9411, whose trigger execution timer alone read 29 in the game and
4 in the engine from frame 500. Its observer (a header record past slot 7, slot id 0x81) leaves at
frame 6. ShieldBattery's `process_replay_commands` finds a sender only among `players[0..8]` and
`players[12..16]`, so it drops that command whole, the trigger timer write after a Leave Game
included; the engine ran it and set the timer to 1, a 25-frame phase shift. Fixed
(`live-vs-replay.md` 3.2); witness `sbobs-f0`, every frame to 40 and the last, now matching to the
end.

## Use Map Settings, first runner results

Of the 57 Use Map Settings captures the runner compared first, 53 matched to their end and four
stopped at actions not yet built (#4851, #4932 Create Unit; #4830 Move Unit; #4227 cloaked or
burrowed map units). With the unit actions, the traps' orders and map units placed cloaked or
burrowed, those four and the soak's other four stops (#4223, #4224, #4931, #4938) all match the
real game to their end (`map-settings.md`, Status). Two silent differences were found on the way:

- #4224 (and #4223, the same map) differed at `init` in the hit points of two map-placed turrets,
  256 in the game and 1 in the engine. Not a percentage rounding: `finish_unit` gives a placed
  unit's subunit its type's hit points, which the engine skipped, and this map's
  `UNIx` raises the turrets to one whole point. The hit point, shield and energy percentages of
  `apply_unit_properties` were checked against the binary and already matched. Witness
  `ums-4224-trap` (`init`), and a unit test.
- #4938 kept a landing Command Center's reserved tiles occupied after a trigger removed it: a
  flying-building type dying mid-landing gives its reservation back (`death.md` 1 step 13), which
  the engine did not do.

## Whole corpus

Every replay of the corpus the soak starts, and the six malformed ones, captured and compared by
`tools/audit.ps1`: 5092 replays, 26,114,045 frames. Each is captured with `init`, `early` and
`objects` at every 500th frame to 30000, every 1000th after, and its last frame, at Fastest and
16x in its loader-default playback mode, and compared by the oracle's `audit` command
(`broodling_oracle::replay`, the comparison `replay_run` makes, here from `init` on). A run that
leaves the exact contract before any dump differs is `unbuilt`, not a divergence. Each row names
the engine commit it was compared with: every human-only row is from ec1f538 or later, every
computer row from e66c838 or later. A match against an older engine stands; every kept non-match
was compared again (`-Recompare`) after each fix that touched it, with no re-capture.

**Human players only: 3277 of 3277.** 3271 match the real game at every dump to their last frame,
and the six malformed replays (#3681 to #3686) match to their end as the game plays them: 23.7
million frames. By playback: stock 919 of 919, ShieldBattery 2358 of 2358. By format: legacy
(pre-1.18) 661, 1.18 to 1.20 98, 1.21 and later without a build number 5, with one 155, all
matching. The first pass, against a branch behind main, found 24 divergences; all are matches
with the fixes since (right-clicks on a leaver's units, a turret's targeted order, an observer's
commands under ShieldBattery playback (#882), a placed unit's subunit hit points (#4224), and the
Use Map Settings actions the corpus uses).

**With computer players, at engine e5ce3a5: 1709 of 1815 match, 106 stop at a mark of something
not yet built before any dump differs, and none diverges** (2.37 million frames). The marks: an
AI town's upgrade or tech request 40, a computer unit's special ability 36, `attack_prepare` 19,
an AI upgrade, tech, add-on or special request 5, `send_suicide` 2, and one each of
`start_areatown`, an AI's supply with a disabled unit, an AI's spell cast and an AI town's units
migrating.

The first pass, at e66c838, matched 1520, stopped 168 at marks and found 127 silent divergences,
nearly all in the computer AI's state; the AI work since took them to the numbers above. By the
first differing sparse dump they were:

| Group | Replays | First differing dump | What differs |
|---|---:|---|---|
| A | 70 | 715 to 3000 | `ai.player` and its flags (some with budget and heap), often `unit.order timer`; 52 go on to stop on `ai_train_military` or `add_trained_nonworker_ai` within a few hundred frames |
| B | 32 | 910 to 1000 | `ai.free head`, `ai.player`, its budget and heap, `ai.town` and `ai.worker list` (2 each), `unit.ai`, `worker.current target` |
| B2 | 5 | 500 to 1000 | `ai.town` and the worker list without the player fields: #2109, #3895, #3955, #4153, #4154 |
| D | 5 | 1000 to 2500 | `unit.order timer` alone: #2850, #3947, #4146, #4158, #4306 |
| F | 7 | 0, an early step | the AI's town and worker lists (#2180, #2181, #2183); `unit.order` (#900, #4225, #4226, #5105) |
| C | 3 | 1000 | unit movement only: #399, #416, #2910 |
| E | 2 | 0, `init` | `player.alliances`, player 0 allied with player 2 in the engine only: #192, #4342 |
| G | 2 | 47 | `ai.state`: #2600, #2608 |
| H | 1 | 500 | `ai.region` and `path.record`: #2603 |

Their captures are kept under `assets/oracle/corpus-audit` for the computer AI's work. The results
file there (`results.tsv`, one row per soak index) is not committed: it is rewritten by
`-Recompare` and has 5092 rows.

**Terrain.** Before 8613f5e the audit did not compare the map's terrain beyond tile flags and ids:
the state comparison holds no region table, split table or contours, so a wrong region table was
seen only where something read region ids (a computer's AI regions, a path record), and a
human-only game could match on one. The `audit` command now also runs `terrain::check` (tile
flags, the region table, contours) against the `init` and static dumps, and a difference there is
a difference at frame 0. The corpus holds 178 distinct region tables (by `broodling corpus`'s
digest); all 178 now match the game, 82 through the kept audit captures and 96 through an `init`
capture of the shortest replay of each. Only one table changed with 5cc45e5's region seed fix,
#2603's, a computer game: the old table differs from the game and the new one matches.
