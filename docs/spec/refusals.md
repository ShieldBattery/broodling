# Refusals

Every reason the loader or the start refuses a replay, in one place: how many replays of the soak's
corpus (`docs/soak.md`) each turns away, whether stock data can reach it, and why it stays refused
or how it was lifted. The owning specs give the detail.

A refusal stays only where the game that was played cannot be known from the replay: it depends on
the viewer, on memory the simulation does not model, or on data outside the file; or where the game
itself refuses the input, so no real replay holds it.

## Reached by the corpus

| Refusal | Replays | Why it stays |
|---|---:|---|
| Transmission or Center View of the local player under stock playback (`map-settings.md` 5) | 23 | The replay's local player's wait ends on the viewer's clock or keys (`live-vs-replay.md` C3, C4), which no replay holds. The count is from when the refusal read slot 0 as the local player (`docs/soak.md`). |
| Malformed: an empty game template, game type 0 (`game-start.md` 2.1) | 6 | A ShieldBattery bug wrote the file with an all-zero template and without the game's seed. The game's own reading of it is built (`LoadOptions::accept_malformed`) and matches the real game, but it is not the game that was played. |
| The replay ends inside a block ("failed to fill whole buffer") | 5 | The file is truncated. |
| No embedded map | 2 | The map is outside the replay. |
| A held command batch that outgrows the batch buffers (`commands.md` 1.1) | 1 | The engine cannot know what the game would run. |
| A `UNIS` unit whose weapon is past the section's (`map-settings.md` 2.3) | 1 | For a weapon of 100 or more the game's values do not come from the map or any file, so the engine cannot know them (`read_chk_unis_section`); the detail is recorded privately. |

## Reached by no corpus replay

| Refusal | Reachable | Status |
|---|---|---|
| Victory condition 3, Greed, and 6, Slaughter | a lobby of those types | Built (`game-start.md` 2.2), witnessed by the scenarios `greed` and `slaughter`. |
| Greed or Slaughter with a target that names no file | a crafted header only | Stays: the game loads nothing and returns a failure whose use by its caller is unread (`game-start.md` 2.2). |
| Victory condition 5, Sudden Death | a lobby of that type | Built (`game-start.md` 2.2, `death.md` 1.8), witnessed by the scenario `sudden-death`. |
| Victory condition 4, Capture the Flag | a lobby of that type | Built (`game-start.md` 2.2), witnessed by the scenario `ctf-game`; in a shared control game the beacons go to each team's representative player, which is not built and marks the run. |
| A victory condition above 7 | a crafted header only | Built: the game loads no trigger file, as for High Score (`game-start.md` 2.2); witnessed by the scenario `victory-none`. |
| Map-default starting units without the map's settings | a crafted header only | Built (`game-start.md` 3.1 step 3.4): every `UNIT` entry of an active slot or of player 8 and above is created with its properties, and no starting units; witnessed by the scenario `map-units`. |
| Slot type 5 ("computer controlled") | a crafted header only: a lobby makes such a slot a computer (type 1); in a replay it stays 5 | Stays. Read in part: the slot is not active (no triggers, no starting units, no AI, no beacon) and its units take human idle orders, but its supply, alliances and start location are unread, and no real replay holds one. |
| An EUD map (`map-settings.md` 5) | Use Map Settings maps | Stays, by intent. Replays of EUD games are not meant to exist: the stock game never saves one, and the few that exist were saved by a ShieldBattery bug. So refusing one at start is the intended answer, not a gap in coverage. Simulating a live EUD game is a possible later feature, not planned. Such a trigger reaches outside the death table, which only a model of the 32-bit layout could follow. Only a Deaths comparison or Set Deaths modifier below 12 counts, as the game's classification has it; a map whose out-of-range Deaths and Set Deaths all have 12 or more plays as any other (`scn-trig-eud-cmp12`). No corpus replay is classified EUD under either rule: the 23 refused at start are all refused for the local player's Transmission or Center View. |
| A race above Protoss | none: the game resolves races before it writes the header | Stays. |
| A map the game refuses: dimensions 0 or above 256, more than 5000 regions, missing or badly sized sections, a map version with no settings table | none | Stays. |
| A `TRIG` section that is not a multiple of 2400 bytes on its own, even where the map's `TRIG` sections together are (`map-settings.md` 2.5) | a crafted map only | Stays: the game plays no game from such a map (the stagings `trigsplit-halves`, two sections each half a record, and `trigsplit-odd`, a section of 2403 bytes, loaded none), and the engine and the scenario tool refuse it. |
| A start location off the map | a crafted map only | Stays: the resource areas and the starting units look up its region, which has no tile on the map, so the engine cannot know what they find. Found by the `chk_in_replay` fuzz target. |
| A tileset index of 8 or more | a crafted map only | Not a refusal: `read_chk_era_section` masks the index with 7, as the loader does. It fails tilesets 5 to 7 without the Brood War flag, which in SC:R is the client's own and always set (`live-vs-replay.md` A8), so the check never fires. |
| A malformed file: the header's player count, a bad replay section, a truncated command stream, a command id the game never writes, stray bytes after the last command | none: the game does not play such a file | Stays. |
| Malformed: a template whose game type is not the header's own (0x3C) (`game-start.md` 2.1) | a crafted header only: a lobby writes both from one template | Stays unless the caller opts in (`LoadOptions::accept_malformed`), as for an empty template. |
| A setup whose template uses the map's settings but carries none (`StartError::MapSettings`) | none: the loader reads the map's settings for every such template | Stays: a check on a hand-built setup, not on a replay. |
| A computer player in a live game (`live-play.md`) | live games | Stays: the live driver does not run the computer AI (`StartError::LiveComputer`). |

Not a refusal but a mark: Pause Game from a trigger for a human outside multiplayer
(`live-vs-replay.md` C2, `trigger_action_pause_game`) marks the run inexact, and
stays marked; the engine marks Unpause Game there too. In a replay Pause Game pauses playback
itself (`set_replay_paused`), and the game loop then steps no frame until the
viewer resumes; no trigger can run the Unpause meanwhile. What follows would be simulable (the
game runs on, with the leaderboard, the elapsed seconds and the countdown held until an Unpause),
but whether the game goes on at all is the viewer's, and a capture of the real game cannot get
past the pause.

Also a mark, not a refusal: Order to a destination param past 255, and Move Unit to a non-zero
multiple of 256 (`map-settings.md` 6). The engine marks the run when such an action runs, for a
reason recorded privately (`scn-destination-256`, kept in staging); refusing the map at the start
would also turn away every map that holds such a trigger without ever running it.
