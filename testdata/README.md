# Test data

Tests load these files from this directory and never from outside the repository. A test over
them fails if one is missing.

- `replays/` holds replay fixtures for the loader: broodrep's test fixtures, kept under their
  original names. The fuzz seeds are derived from them.
- `games/` holds whole games, which the engine plays to their end, with the state digests it must
  reach.

A replay carries its players' names, what they typed in chat, its lobby's title and its map, and a
ShieldBattery replay also carries the game's id and its players' user ids there. Add one only if
all of that may be published.

A game of other people's is anonymized first:

```
cargo run --release -p broodling-cli --bin broodling -- anonymize <replay> testdata/games/<name>.rep
```

The copy it writes names its human players `Player 1` and so on by slot and its lobby `Game`,
has every chat message's text blanked, and has no ShieldBattery game id or user ids. The seed,
which is the time the game started, the settings, the map and every command are as they were,
and a chat message keeps its place and size among the commands, so the copy plays the same
game. It is the copy that is checked in, so it is the copy the real game is captured playing.
`tvt-muzzle-flash-b13515.rep` is such a copy.

## Games

`games/digests.tsv` holds the engine's state digest (`Game::digest`) of each game every 500 frames
and at its last frame. A ShieldBattery replay has two lines, `sb` as ShieldBattery plays it and
`stock` as the unmodified game does, and any other replay has a `stock` line.
`crates/broodling-cli/tests/game_digests.rs` plays every game and compares, in a plain
`cargo test`: the first 2000 frames of each game in a debug build, every game to its end with
`--release`.

The real game has checked these games. Each was played in the real game with memory dumps taken
along the way, and the engine was compared with every dump. `games/verified.tsv` records how far
that reached for each game and mode, and the digests file repeats it as `verified=<frame>`. The
dumps are large and stay on the machine that made them, so the digests stand in for them: an
engine that reaches the same digests up to that frame reaches the states the real game showed.
Entries past the frame, and lines marked `unverified`, are regression pins: they hold the engine
to what it does now, which nothing has compared with the real game.

When a change to the engine moves a digest:

- At or before a line's verified frame, the change is wrong. The real game reached the state the
  old digest stands for.
- Only past it, or on an `unverified` line, the digests cannot say which state is right. If the
  change is meant to alter behavior there, regenerate the file in the same commit and say in the
  commit message why the new state is the right one:

  ```
  cargo run --release -p broodling-cli --bin broodling -- game-digests --out testdata/games/digests.tsv
  ```

To add a game, put its replay in `games/` and regenerate the file. A row in `verified.tsv` needs
captures of the game, and with them
`cargo test --release -p broodling-oracle --features captures --test games` holds every row and
the digests up to it to those captures.

| File | Game | Players | Map | Recorded by | Frames | `sb` checked to | `stock` checked to |
|---|---|---|---|---|---|---|---|
| `ai-ptt-ffa-outsider-b13515.rep` | Melee | Protoss (computer), Terran (computer), Terran | Outsider 2.2 | build 13515, ShieldBattery | 3066 | end | |
| `ai-pvp-fighting-spirit-1.16-2.rep` | Melee | Protoss, Protoss (computer) | Fighting Spirit 1.3 | 1.16 | 7044 | | end |
| `ai-pvp-fighting-spirit-1.16.rep` | Melee | Protoss, Protoss (computer) | Fighting Spirit 1.3 | 1.16 | 32095 | | 18442 |
| `ai-pvp-fighting-spirit-1.18.rep` | Melee | Protoss, Protoss (computer) | Fighting Spirit 1.3 | 1.18 to 1.20 | 23533 | | 17323 |
| `ai-pvp-fighting-spirit-b13515.rep` | Melee | Protoss (computer), Protoss | Fighting Spirit 1.3 | build 13515, ShieldBattery | 13450 | end | |
| `ai-pvt-fighting-spirit-1.18.rep` | Melee | Protoss, Terran (computer) | Fighting Spirit 1.3 | 1.18 to 1.20 | 2941 | | end |
| `ai-pvt-tau-cross-b10145.rep` | Melee | Protoss, Terran (computer) | Tau Cross 1.0 | build 10145, ShieldBattery | 10465 | 9690 | |
| `ai-pvz-aiolos-b13515.rep` | Melee | Protoss (computer), Zerg (computer) | Aiolos 1.0b | build 13515, ShieldBattery | 77412 | 74000 | |
| `ai-pzpt-2v2-fighting-spirit-b13515.rep` | Top vs Bottom | Protoss (computer), Zerg (computer), Protoss (computer), Terran | Fighting Spirit 1.3 | build 13515, ShieldBattery | 10507 | end | |
| `ai-tpt-team-melee-polaris-rhapsody-b13515.rep` | Team Melee | Terran (computer), Protoss, Terran | Polaris Rhapsody 1.0 | build 13515, ShieldBattery | 9086 | 6000 | |
| `ai-ttp-ffa-polypoid-b13515.rep` | Melee | Terran (computer), Terran (computer), Protoss | Polypoid 1.65 | build 13515, ShieldBattery | 10087 | 9500 | |
| `ai-tvp-aiolos-b13515.rep` | Melee | Terran, Protoss (computer) | Aiolos 1.0b | build 13515, ShieldBattery | 24555 | 19200 | |
| `ai-tvp-bottleneck-b10870.rep` | Top vs Bottom | Terran (computer), Protoss | Bottleneck | build 10870 | 10826 | | 10665 |
| `ai-tvp-eclipse-b9411.rep` | Melee | Terran, Protoss (computer) | Eclipse 1.1 | build 9411, ShieldBattery | 9002 | end | |
| `ai-tvp-space-madness-b8319.rep` | Melee | Terran (computer), Protoss | Space Madness | build 8319 | 1725 | | end |
| `ai-tvp-tau-cross-b12409.rep` | Melee | Terran, Protoss (computer) | Tau Cross 1.0 | build 12409, ShieldBattery | 2887 | end | |
| `ai-tvz-andromeda-1.16.rep` | Melee | Terran, Zerg (computer) | Andromeda 1.0 | 1.16 | 3688 | | end |
| `ai-tvz-bottleneck-b12409.rep` | Melee | Terran, Zerg (computer) | Bottleneck | build 12409 | 7667 | | end |
| `ai-tvz-colosseum-b13515.rep` | Melee | Terran (computer), Zerg | Colosseum 2.0 | build 13515, ShieldBattery | 11126 | 9320 | |
| `ai-tvz-fighting-spirit-b13515.rep` | Melee | Terran, Zerg (computer) | Fighting Spirit 1.3 | build 13515, ShieldBattery | 8718 | 7875 | |
| `ai-tvz-fighting-spirit-b9651.rep` | Melee | Terran, Zerg (computer) | Fighting Spirit 1.3 | build 9651, ShieldBattery | 3241 | end | |
| `ai-zvp-demonio-azul-b9373.rep` | Melee | Zerg (computer), Protoss | Demonio Azul | build 9373, ShieldBattery | 7509 | end | |
| `ai-zvp-fighting-spirit-b13515.rep` | Melee | Zerg (computer), Protoss | Fighting Spirit 1.3 | build 13515, ShieldBattery | 9239 | end | |
| `ai-zvp-ground-zero-b11504.rep` | Melee | Zerg (computer), Protoss (computer) | Ground Zero 2.0 | build 11504, ShieldBattery | 9035 | 7950 | |
| `ai-zvt-fighting-spirit-b13515.rep` | Melee | Zerg (computer), Terran | Fighting Spirit 1.3 | build 13515, ShieldBattery | 10993 | end | |
| `ai-zvt-fighting-spirit-b8974.rep` | Melee | Zerg (computer), Terran | Fighting Spirit 1.3 | build 8974 | 15869 | | end |
| `ai-zvt-fighting-spirit-b9713.rep` | Melee | Zerg, Terran (computer) | Fighting Spirit 1.3 | build 9713, ShieldBattery | 4034 | end | |
| `ai-zvt-team-melee-fighting-spirit-b13515.rep` | Team Melee | Zerg (computer), Terran | Fighting Spirit 1.3 | build 13515, ShieldBattery | 3669 | end | |
| `ai-zvz-colosseum-b13515.rep` | Melee | Zerg (computer), Zerg | Colosseum 2.0 | build 13515, ShieldBattery | 15599 | end | |
| `ptz-ffa-fighting-spirit-b13515.rep` | Melee | Protoss, Terran, Zerg | Fighting Spirit 1.3 | build 13515, ShieldBattery | 12471 | end | 12400 |
| `pvp-fighting-spirit-b13515.rep` | Melee | Protoss, Protoss | Fighting Spirit 1.3 | build 13515, ShieldBattery | 10702 | end | end |
| `pvp-longinus-1.16.rep` | One on One | Protoss, Protoss | Longinus | 1.16 | 31931 | | 27759 |
| `pvt-fighting-spirit-b13515.rep` | Melee | Protoss, Terran | Fighting Spirit 1.3 | build 13515, ShieldBattery | 26500 | end | end |
| `pvt-python-1.16.rep` | One on One | Protoss, Terran | Python 1.3 | 1.16 | 21482 | | 18640 |
| `tpz-team-melee-fighting-spirit-b13515.rep` | Team Melee | Terran, Protoss, Zerg | Fighting Spirit 1.3 | build 13515, ShieldBattery | 8750 | 8700 | |
| `TvP-1v1-Pole_Star_1.1-1775940490.rep` | One on One | Terran, Protoss | Pole Star 1.1 | build 13515, ShieldBattery | 14576 | end | end |
| `tvp-blue-storm-1.16.rep` | Melee | Terran, Protoss | Blue Storm 1.1 | 1.16 | 25017 | | 23500 |
| `tvt-muzzle-flash-b13515.rep` | One on One | Terran, Terran | Muzzle Flash 0.85 | build 13515, ShieldBattery | 32065 | end | end |
| `ums-2v2v2v2-unity-b13515.rep` | Use Map Settings | Protoss, Terran, Protoss, Zerg, Protoss, Terran, Protoss, Zerg | Unity (high $) 0.99 | build 13515, ShieldBattery | 38920 | end | |
| `z-solo-fighting-spirit-scr.rep` | Melee | Zerg | Fighting Spirit 1.3 | Remastered | 50095 | | 48890 |
| `ZvP-1v1-Anthem_0.910-1774561239.rep` | One on One | Protoss, Zerg | Anthem 0.910 | build 13515, ShieldBattery | 14274 | end | end |
| `zvp-longinus-1.16.rep` | One on One | Zerg, Protoss | Longinus | 1.16 | 28508 | | 20609 |
| `zvz-gaia-1.16.rep` | One on One | Zerg, Zerg | Gaia | 1.16 | 9612 | | 9589 |

Game is the game type and Recorded by the client that wrote the replay. The last two columns give
the frame the real game checked each mode to; `end` is the game's last frame, and an empty cell
means the game has that line only as a pin, or not at all.

Under stock playback a Use Map Settings game's trigger waits count down by the speed a replay is
watched at, so its digests, taken at the frame time the game was played at, are not of the run a
stock capture at 16x checks. Its `stock` line is checked against a capture at a speed with that
frame time instead (`tools/capture.ps1 -ReplayMultiplier 1` for the game's own speed).
ShieldBattery playback counts the waits as the game was played at every speed, so any capture in
that mode checks its `sb` line. `ums-2v2v2v2-unity-b13515.rep` is such a game: its frame 10
commands are a held batch past 512 bytes, which ShieldBattery playback runs whole and stock
playback does not, so its `stock` line ends there as inexact (`docs/spec/commands.md` 1.1).
