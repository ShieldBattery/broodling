# Surveying a map

`broodling-survey` (`crates/broodling-survey`) tells a mapmaker how each base of a map mines. It
models nothing: it puts a town hall and workers at the base, plays the game in the engine, and
counts what the workers bring in. A number in its report is what the game does with those
commands on that map.

```
cargo run --release -p broodling-survey -- "<map.scx>"                    # the report
cargo run --release -p broodling-survey -- "<map.scx>" --boost both --json report.json
cargo run --release -p broodling-survey -- replay "<map.scx>" --base 1 --race terran `
    --patch 3 --boost return --out patch3.rep                             # a run, to watch
```

The built tool (`target\release\broodling-survey.exe`) is one file that needs nothing beside it
but the map: no game install and no data files. `--race`, `--workers`, `--base` and `--threads`
narrow a run, and `--help` lists them.

The same measurements run in a browser: the map report page (`web/`, `web/README.md`) takes a
map dropped onto it and measures there, through `crates/broodling-wasm`, with nothing uploaded.
Its results are held to this tool's, number for number, and its replays byte for byte.

Rates are per minute of game time at the Fastest speed (42 ms a frame). A trip is the frames
from one hand-in to the next.

## 1. What is measured

**Each patch, one worker alone.** A single worker is sent to the patch and timed over 3000
frames after 600 to settle. Its trip time is a property of the map: it moves by a frame or two
with the frame the worker is first sent on, no more. Every race is measured with its own worker
and town hall, whose sizes differ and with them the walk.

**The same with commands** (2): with a Return Cargo on the way back where one helps, and with a
right click on the patch on the way out as well.

**Income by worker count.** The workers are sent to the patches in turn, nearest patch first,
and left alone; the minerals of five minutes are counted after 1500 frames to settle. Past one
worker a patch the game moves workers between patches itself and the result depends a little on
the random seed, so it is the mean of a few seeds.

**Gas.** The race's gas building stands on the base's geyser and two, three and four workers
are sent to it.

**The bases** are the map's start locations and every other group of resources a town hall can
be built beside (3). `--base` keeps the report to some of them.

## 2. Commands that shorten a trip

A worker's gathering orders act only at its order gate, every ninth frame (`spec/gathering.md`
1.3): a worker that reaches its patch or its town hall between two gates stands until the next,
up to eight frames each time. Activating an order restarts the gate's count, and a command
activates one. So a Return Cargo given on the right frame of the walk back puts a gate on the
frame the worker arrives, and the wait is gone. It also sends the worker to the town hall anew
from where it stands, which can change where it hands in and so the walk back out. A right
click on the patch the worker is already walking to does the first of these for the walk out.

None of that is assumed. A copy of the whole game costs microseconds (`Game::copy_from`), so the
search plays every choice: from each pickup, a Return Cargo on each frame of the walk back, and
after each a right click on each of the first frames of the walk out (frames nine apart restart
the gate alike, so two periods cover it). A trip is judged whole, by when the worker next starts
to dig, because the hand-in that comes soonest is not always the best start for the walk out.
One command a leg at most.

What the search finds is a floor: a better sequence may exist, never a worse outcome than
reported, and a searched rate is never given below the rate with fewer commands. The report's
`return` column is Return Cargo alone, the command players use; `both` (with `--boost both`)
adds the right click.

The gain is a few percent on most patches and far more on some: a patch whose plain trip falls
badly against the gate can lose a quarter of its rate to waiting, all of which the right Return
Cargo gives back. Which patches those are differs between start locations of one map, which is
what makes it a map-balance number.

## 3. Finding the bases

The map says where its start locations are and nothing of its other bases, so they are found
from the resources (`bases.rs`).

**Resources** are the mineral fields and geysers. A mineral field holding fewer than 64
minerals is a blocker, put there to be mined out of the way: it belongs to no base and keeps no
town hall away.

**Groups.** Resources whose boxes are within 128 pixels of each other are one group, and so on
along the line (single linkage, the way the BWTA and BWEM base finders group them).

**The town hall's place.** A town hall may stand where the Build command would let a player
put one at the start of a game (`spec/construction.md` 1.1): on buildable ground clear of
neutral units, no closer to a resource than the game allows. Of those places within reach of
every resource of a group, the one chosen has the least summed distance from the town hall's
footprint to the resources, a geyser counting twice. That measure is fitted, not derived: with
it the place chosen for a main's resources is the map's start location on the ladder maps
checked (`tests/bases.rs`), which is the evidence that it picks where a player would build.

**Joining.** Groups whose chosen places overlap are one base if one place works them all, and
a geyser standing apart joins the nearest mineral line that one place works with it.

**What counts as a base.** A group with a geyser, or with at least 3000 minerals: walls of
mineral fields and scattered blockers are not. A group no town hall can stand beside is not.

A start location takes the base whose resources lie nearest it, and there the town hall stands
on the start location, not on the place chosen. The report lists the start locations first
(`Start N`, N the map's own number), then the rest by row and column (`Base N`), each with its
clock position. Mineral fields are numbered nearest the town hall first.

Reachability is not checked: a group a worker cannot walk to is still listed.

## 4. How a base is put in play

A field (`field.rs`) is built the way the scenario replays are (`scenarios.md`): a Use Map
Settings map holding the base map's terrain, its resources and its other neutral units, the
town hall on the base and the workers on open ground beside it, written as a replay and loaded.
The start locations' own units are not there, and no other player is.

So every run of the survey is a game the real client can play. `Field::replay` writes it out
with the commands the survey gave, each on the frame it gave it, and the `replay` command of the
tool does that for one patch or one worker count. Playing that file through the loader gives
the same minerals as the run it was written from, which the tool checks before it reports.

## 5. Checking it against the real game

The engine is held to the real game by the oracle (`subsystems.md`, the validation ladder), and
a survey's replay is checked like any other: capture it and compare.

```
tools\capture.ps1 -Replay patch3.rep -OutDir assets\survey-check\patch3 -Client 64 `
    -Boundaries "init,early,objects" -Frames "250,500,750,1000" -ExitFrame 1002
cargo run --release -p broodling-oracle --bin audit -- assets\survey-check\patch3
```

Runs of each kind have been through it and matched at every dump to their last frame: one
worker with the searched commands of both legs, a base past two workers a patch left alone,
workers on a gas building, and a base found away from any start location.

## 6. What it does not say

- **A base alone.** No army walks through the mineral line, nothing is built or trained, and no
  worker is added or lost. A Zerg base has its larvae, which the Hatchery makes.
- **Workers left alone** are sent once, patch by patch. A player's split and later transfers are
  not played.
- **The search's commands are frame-exact.** They show what the map allows, not what a hand can
  do; how wide the window around each command is, is not reported yet.
- **Past one worker a patch nothing is searched.** Workers there wait on each other, and a
  command that helps one can cost another.
