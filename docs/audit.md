# The exactness audit

The soak (`docs/soak.md`) plays every replay of a private corpus to its end with no oracle. "Exact to
the end" there means only that no unbuilt code path was reached; it cannot see a built path that is
wrong. This audit measures that: replays the soak calls exact are played in the real game under
brooddump, captured sparsely, and compared state for state from frame 0 to their last frame.

## Method

- **Sample.** Chosen from the soak's exact replays by stratum (matchup, player count, length, build,
  map size and tileset, heavy air, spell use and Zerg buildings), shuffled with a fixed seed and
  taken greedily per stratum. A replay is named by its index (see "Replay indices" below); the
  folder is private, so this file gives aggregates only.
- **Capture.** `tools/capture.ps1` with `init,early`, then every 500 frames (every 1000 for games
  over 30000 frames) and the last frame (the replay's engine frame count less one; the game runs to
  the end with an exit frame past it). About 1.5 to 3 MB a dump, at most about 150 MB a game.
  A capture plays a replay and saves none.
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

**Re-audited with the widened comparison** (the classes in the table below, at bbf73b2): every
kept capture compared again (`-Recompare -RecompareKept`), and 454 replays captured afresh
(`-Redo`): every Team Melee and Team Free For All replay with teams (54, 14 of them with a
computer player) and a fixed-seed random sample of 400 other human-only replays. Of the 454,
451 match to their end, two computer games stop at a mark before any difference (#4151, #4152),
and one is the malformed #3686, matching as the game plays it; every one has its terrain equal.
Against the comparison of 8692313 the kept captures had 46 new differences, all `sprite.size`;
with the rule of bbf73b2 they match again (one stops at its mark as before). Every human-only
replay was later captured again under the whole comparison ("Human players only, re-audited
whole" below).

**Terrain.** Before 8613f5e the audit did not compare the map's terrain beyond tile flags and ids:
the state comparison holds no region table, split table or contours, so a wrong region table was
seen only where something read region ids (a computer's AI regions, a path record), and a
human-only game could match on one. The `audit` command now also runs `terrain::check` (tile
flags, the region table, contours) against the `init` and static dumps, and a difference there is
a difference at frame 0. The corpus holds 178 distinct region tables (by `broodling corpus`'s
digest); all 178 now match the game, 82 through the kept audit captures and 96 through an `init`
capture of the shortest replay of each. Only one table changed with 5cc45e5's region seed fix,
#2603's, a computer game: the old table differs from the game and the new one matches.

## Human players only, re-audited whole

Every human-only replay of the corpus, 3277 by the digest listing's kind, the six malformed ones
among them, captured afresh into a new root and compared with engine da5cbbb under the whole
comparison of that commit (every class in the table below, the terrain check included): 23.7
million frames (23,740,482), each replay captured once, at 16x, with no retry. 3271 match the
real game at every dump to their last frame, and the six malformed replays match to their end as
the game plays them: #3681 through frame 3885, #3682 through 3929, #3683 through 3368, #3684
through 3652, #3685 through 2810 and #3686 through 3054, each its last frame. None diverges,
stops at a mark or fails to capture. Only the six malformed captures are kept
(`assets/oracle/corpus-reaudit`); every match's capture was deleted.

## The 64-bit client

brooddump also captures from the 64-bit client of build 13515. Such a dump's csv says `arch,64`
and its capture folder holds an `arch` file; the captures sit under `assets/oracle/x64`, are
discovered as `x64/<name>` and are played by the engine under the 64-bit client's rules
(`Capture::setup`). The oracle decodes them through the X64 layout
(`snapshot/layout/x64.rs`, which grades each offset against these captures).

- **Enrolled**: `aud-22-f18440`'s window and 108 scenarios, each with the same replay, frames,
  boundaries and playback mode as its 32-bit capture. All 109 match the engine to their last dump
  (`replay_run`'s frontiers). One scenario is not captured on the 64-bit client; the reason is
  recorded privately.
- **The two builds against each other** (`tests/x64_dumps.rs`): every 64-bit state dump against
  the 32-bit dump of the same frame, directly and through the engine, and each region graph:
  3602 dump pairs over the 109 captures, all equal but one known difference. With nothing queued
  for a worker on its way to build, the 32-bit client's AI takes 360 gas off its budget and the
  64-bit client's takes nothing (`computer-ai-towns.md` 2.2): in `aud-22-f18440`, player 3 from
  frame 18443, checked as exactly 360 there and nowhere else.
- **A human-only corpus sample**: 50 replays (the first 50 matched replays in the runner's fixed
  shuffle: 35 ShieldBattery, 15 stock, 383,511 frames), captured on both clients at the audit's
  dump frames. All 50 match the engine to their end on the 64-bit client, and their 879 dump
  pairs and 50 region graphs are equal across the builds. These captures are not enrolled.
- **brooddump's labels**: brooddump names the unit finder's two coordinate arrays the other way
  round in a 32-bit dump only; the layout's `finder_ranges` says which is which.

## The whole corpus on the 64-bit client

Every replay of the corpus the soak starts, and the six malformed ones, captured on the 64-bit
client (`tools/audit.ps1 -Client 64`, its own root `assets/oracle/corpus-audit-x64`) and compared
with engine 472849a under the whole comparison of that commit, the viewer's vision mask and the
exact cloaked draw function included (every 64-bit dump records the mask): 5095 replays,
26,179,149 frames, each captured once with no retry and none failing to capture.

- **Human players only: 3279 of 3279.** 3273 match the real game at every dump to their last
  frame, and the six malformed replays match to their end as the game plays them: #3681 through
  frame 3885, #3682 through 3929, #3683 through 3368, #3684 through 3652, #3685 through 2810 and
  #3686 through 3054 (23,804,882 frames).
- **With computer players: 1816 of 1816** match to their last frame; none stops at a mark
  (2,374,267 frames).

Only the six malformed captures are kept; every match's capture was deleted.

## What the comparison covers

The audit compares, at every dump from `init` on, `compare::compare` (units, sprites and images,
tiles, bullets, globals, the rest of the modelled state, the computer AI), the path pool
(`compare::paths`), the draw counts, and the map's terrain against the `init` and static dumps
(`terrain::check_terrain`: tile flags, the region table, contours). `replay_run` makes the same
comparison without the terrain. Classes that joined it:

| Classes | Commit | Why |
|---|---|---|
| `terrain.tiles`, `terrain.regions`, `terrain.contours` | 8613f5e | No region table, split or contour was compared before; a wrong table showed only where a computer's AI or a path read region ids (#2603). |
| a match needs the terrain check (`noterrain`, `error`) | dab2aad | A capture without the init or static dump, or a check that failed, was still recorded as a match. |
| the run's own terrain | 2ab2876 | The check built a second terrain through another map reader; it now checks the tables the started game holds. A game the engine does not start gets a standalone build, and the output says so. |
| `game.main players` | 6ce3d3e | Read by commands, triggers and the shared control start and departure; compared only after an import before. Zero outside shared control. |
| `game.starting races`, in shared control games | 46d8a7c | Read only by the shared control start. `cache_initial_player_types_and_races` writes them in every game, from lobby state a replay does not hold (an open or random slot's race), and nothing reads them outside shared control, so they are not modelled there. |
| `bullet.active count` | c1823dc | The game's counter, read by the Halo Rockets refusal; only the list length was compared. |
| `viewer.local visions`; `image.draw function` exact where the dump records the viewer's mask | this batch | The viewer's mask (`sync_local_visions`) was not compared and a cloaked image's draw function was folded into its family everywhere, which hid two wrong rules for the replay viewer's mask (`sprites.md` 8.3). |
| `sprite.size` | 8692313, rule bbf73b2 | The width and height bytes. The comparison first derived them from the current sprite id and differed on burrowed units; the game writes them once from the id the sprite is created with (`sprites.md` 2 step 5). |

### Where the comparison is relaxed

Every place the oracle compares less than the whole value, or sets a class aside, with why it is
sound or not. A relaxation hides whatever the engine gets wrong inside it, so each needs a reason
that the hidden part is not simulation state, or a statement of what goes unchecked.

| Where | What is relaxed | Sound? |
|---|---|---|
| `compare/sprites.rs` `cloak_family` | A cloaked image's draw functions 5 to 7 folded into 2 to 4 | Only where the dump does not record the viewer's mask (`sync_local_visions`, absent from older captures) or the engine holds another, which `viewer.local visions` then reports. Where the mask is recorded and equal the draw function is compared exactly. The fold hid two wrong rules before it was narrowed: a defeat's clearing of the viewer's bit (92 corpus replays) and the placement mask of a replay's local player (7 kept captures). |
| `compare/sprites.rs`, `import/objects.rs` | `sprite.flags & !0x0f` | Sound: selection display bits, zero in every dump (`unsynced.rs`). |
| `snapshot/read.rs` | `image.flags & !0x1` and the render bits | Sound: redraw and render bits, which differ between two runs of one replay (runA, runB). |
| `compare/sprites.rs` | A remap image's (draw function 9) parameter not compared | Sound: a heap pointer to a colour table. |
| `compare/sprites.rs`, `pool.rs` | Images 0x230 to 0x244 left out of image lists; the pool free counts corrected for fog sprites and their images | Sound for the lists (own pools, never read). The fog correction holds below the pool limits, and is why PoolExhausted stays marked (`sprites.md` 8.2, 8.4). |
| `compare/tiles.rs` | `tile.flags & !0x40000000`; a creep tile's id compared by its group (`& 0x7ff0`) | Sound: creep as the local client draws it, and the subtile from the unsynced C runtime generator (`creep.md` 2.5, 2.6). |
| `terrain/compare.rs` | Tiles creep spread rewrote at the start: flags, id and megatile not compared, the original id is; the occupied bit not compared | Sound: the creep comparison covers those tiles at every dump, and the unit comparison the placement the occupied bit follows. |
| `snapshot::Local` fields (`unsynced.rs` `UNSYNCED`) | Decoded, ignored by `==` and `Hash` | Sound by the list's evidence (runA/runB and the binary). |
| `compare/ai.rs` | AI pool records off every list not compared, except a free script's flag bits 1 and 2 | Sound: stale records no list reaches; reuse rewrites a record. |
| `held` fields (below) | Compared after an import only, not in `replay_run` | Partly: a write between two enrolled dumps shows; one between sparse corpus dumps does not. |
| `step_conformance` `EXACT_CLASSES_ALLOWED`, `KNOWN_DIFFERENCES` | Classes and pairs set aside | Both empty. |
| `step_conformance` `IMPORT_LIMITS` | Two frame-0 pairs (`scn-query-third-search`, `scn-cloaked-scourge-death`) | Sound: the border-query generation and marks no dump holds (`unit-finder.md` 4.6); `replay_run` checks those games whole. |
| `snapshot/layout/x64.rs` notes | `minimap_draw`, `sprite_flash_timer`, `sprite_position_words`, image map and screen positions and GRP bounds, "equal by design" | Sound: local drawing state, the same set as `Local`. |

What a full dump holds that the comparison leaves out, and why. Each was read in the 13515
binary (64-bit database) for whether the simulation reads it:

- **Display and local state**, masked or skipped where the decoder says (`snapshot/unsynced.rs`
  lists each with its evidence): sprite flag bits 0x0f, selection and flash state, image flag
  0x1, draw functions 5 to 7 folded with 2 to 4 where the viewer's mask is not recorded, remap
  parameters, images 0x230 to 0x244, fog sprites, megatiles after `init`, tile flag 0x40000000,
  creep borders, `game_frame_count`.
- **Scratch and list tails**: `unit_query_*`, `air_splash_candidates`, `dcreep_lookup`, the
  `last_*` list tails (implied by the walks), the dynamic pathing scratch, contour edges past the
  count and the edge arrays' capacities.
- **Region record bytes 0x22 to 0x2b** (64-bit +0x2a): zeroed at map build and read only by
  whole-record copies (`compact_pathing_regions_and_remap_ids`, the save game's
  `pack_pathing_state_v14`, `deserialize_pathing_state`). **Neighbour slots past the count**: set
  to 0x1fff by `collect_pathing_region_neighbors`; every simulation reader goes through the
  neighbour pointer and stops at the count. One edge is open: `get_choke_point_regions` with
  `temporarily_remove_choke_region` would have no defined result if region adjacency were ever
  asymmetric.
- **`starting_player_types`** (Game +0xc4): written by `cache_initial_player_types_and_races`;
read only by the saved game lobby (`rebuild_saved_game_team_or_ums_lobby_slots`).
**Starting races outside shared control**: the same function's lobby leftovers,
  read by nothing outside shared control.
- **The Game struct's undecoded ranges**: +0xe8 and +0xea, chat masks (network and chat code);
  +0xf2, the local player's race, read by simulation functions only to choose a local sound;
  +0xf3, the custom single player flag; +0x150, written by saves only; +0x154, the campaign
  mission, read by local wav paths and by single player trigger wait cancelling; +0x156, the
  next scenario, which a trigger writes and only the game's end reads; +0x176, single player
  race picks; +0xc44 and +0xc48, the view; +0xc4c, the map path; +0xd50, the map title;
  +0xe3e8, the legacy upgrade table, read only when loading an old save; +0xe4cc, force names
  (lobby); +0xe60c, the legacy switches, read only when loading an old save. No accessor was
  found for +0xf4..0xfb, +0x17f, +0xc3c..0xc43 or +0xe430..0xe4bf. None is read by the
  simulation.
- **EUD maps**: the EUD runtime (`initialize_eud_runtime_mappings`) maps the whole
  Game struct (G+0..0x17700) where triggers can read and write it, and sprite fields through
  `read_eud_sprite_u32`, so in an EUD game every range above becomes simulation
  state.
- **The resource area table** in a game with no computer player: nothing in the simulation reads
  it there (only the computer AI, EUD and saved games do; `gathering.md` 2.5), so the engine
  neither holds nor recounts it, as it carries no state nothing observable reads. Each unit's
  area byte, which the engine keeps in every game, is compared at every dump. In a game with a
  computer the table is compared as `ai.resource areas`. The table built at the start is held
  to the game in every game by `frame0`'s `area_table_differences`.
- **Unit fields the engine keeps at zero** (`held`: `unk86`, `attack_notify_timer`,
  `ai_spell_flags`, `unk106`, `unk125`, `spread_high`, `ai_used_resource`) and the other `held`
  state: compared after an import (`round_trip`, `step_conformance`, `step_chain`), where a
  write between two dumps of an enrolled pair would show.

## Checking an engine change against the corpus

The audit's matches stand for the engine that made them. A later commit that changes code they ran
through can break one without failing the suite, since the suite holds only the enrolled
captures. `broodling digests <dir> [--threads n]` plays every replay of a folder that the soak
starts (and each malformed one) to its end and prints, by soak index, whether a computer player
is in it and `Game::digest` every 500 frames and at the last frame; a run that leaves the exact
contract ends with `frame!inexact <frame>: <reason>`, a panic with `frame!panic`. Two commits'
listings that agree on a replay played it to the same state at every sample; the first differing
entry bounds the frame window where they part. No real game and no capture is needed.

Before landing an engine change, compare it with main:

```
tools\digests.ps1 -Base main -Head HEAD -Threads 4
```

It builds each commit (one not checked out in a detached worktree beside the repository,
removed after), keeps each listing as `assets\oracle\corpus-audit\digests-<commit>.tsv` with the
fingerprint of the corpus it was made over beside it (the replay count and a hash over the
sorted paths and sizes; no name is stored), reuses a listing only over the same corpus, refuses to
compare listings over different corpora or from a commit without the replay manifest, and
reports the replays that part, human-only and with a computer player apart, with each human-only
one's window. A human-only replay that parts under a change meant to leave human games alone is
a finding: the audit matched it before. A replay with a computer player is expected to part under
AI work; its audit row is the check for it (`-Recompare` over the kept captures).

First run, ef0a6cd (main before the computer AI's batch of 39 commits) against 5847949: of the
3277 human-only replays none parts, over 49,301 samples, so the batch's changes outside `ai/`
(orders, combat, requirements, the finder) left every human-only game as it was. 1807 of the
1815 replays with a computer player part, as expected; 108 of them left the contract at ef0a6cd
and 19 at 5847949.

## Replay indices

Every corpus replay is named by an index, never by its file. A position in the sorted listing of
the folder renumbers every later replay when one joins, which made a cached digest listing compare
against a shifted one, so the index now comes from a manifest kept under `assets\replay-manifests`
(untracked), one per folder. A replay keeps the index it was first seen with, by content (a hash
of its bytes, its length and which copy it is among identical files); a new replay takes the next
index after the highest, and a retired index is never reused. `broodling soak`, `corpus`,
`digests` and `fixes`, and so the audit runner and `tools\digests.ps1`, all read it. The manifest
was seeded from the audit's own listing, so every index given before it still names the same
replay; every capture named by an index (626 under `assets\oracle`) was checked against it by
content.

#5124 to #5126 joined after the manifest was seeded and match the real game to their end. #4784
is retired: its file was replaced, and the game audited under that index is no longer in the
folder.
