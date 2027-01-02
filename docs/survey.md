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
but the map: no game install and no data files. `--race`, `--workers`, `--base`, `--setup off`
and `--threads` narrow a run, and `--help` lists them.

The same measurements run in a browser: the map report page (`web/`, `web/README.md`) takes a
map dropped onto it and measures there, through `crates/broodling-wasm`, with nothing uploaded.
Its results are held to this tool's, number for number, and its replays byte for byte.

Rates are per minute of game time at the Fastest speed (42 ms a frame). A trip is the frames
from one hand-in to the next.

## 1. What is measured

**Each patch, one worker alone.** A single worker is sent to the patch from beside the town
hall and timed over 3000 frames after 600 to settle. Its trip time is a property of the map: it
moves by a few frames with the frame the worker is first sent on, and by more with where it
comes to the patch from (3). Every race is measured with its own worker and town hall, whose
sizes differ and with them the walk.

**The same with commands** (2): with a Return Cargo on the way back where one helps, and with a
right click on the patch on the way out as well.

**The same from a setup** (3): the worker first moved to a spot beside the patch and sent from
there, where that puts it on a faster path, and given no command after.

**The best rate** (4), for tools that show one: a worker sent straight from below the town hall,
the best one can do, and every spot that gives it. The report does not list it.

**Income by worker count.** The workers are sent to the patches in turn, nearest patch first,
and left alone; the minerals of five minutes are counted after 1500 frames to settle. Past one
worker a patch the game moves workers between patches itself and the result depends a little on
the random seed, so it is the mean of a few seeds.

**Gas.** The race's gas building stands on the base's geyser and two, three and four workers
are sent to it.

**The bases** are the map's start locations and every other group of resources a town hall can
be built beside (5). `--base` keeps the report to some of them.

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

The search gives a command on nearly every trip, each on its own frame, which no player keeps
up for long. Its columns are a ceiling on what commands can gain, not a rate a mineral line
holds. What players do is the setup (3): a command once, at the start, and none after.

## 3. Paths and the setup

A worker alone on a patch settles within a few trips into a steady path: it picks its cargo up
on one spot of the patch and hands it in on one spot of the town hall, the same each trip.
Which path it settles into depends on where it first comes to the patch from, and paths can
differ by a tenth of a trip or more: a hand-in at a corner of the town hall, for one, lets the
worker turn around without stopping. Within one path the trip time still moves by a few frames
with the frame the worker arrives on (2). The plain run's path is the one a worker sent from
beside the town hall happens to take.

Players choose the path once: the worker is moved to a spot beside the patch, then sent to the
patch, and needs no command after. The survey plays that from every point of a grid around the
patch, 16 pixels apart and out to 96 across and 64 down either way, less points off the map, on
ground a worker cannot walk, or inside a unit, where a right click would not be a move. Each
try is a move to the point, a wait until the worker stops, and a right click on the patch
(`setup.rs`). A point the worker does not stop on, having no room to stand there, is left out:
it would not say where the worker was sent from.

A try is played only until two trips in a row take the same path, which is enough to know its
path. Then four tries of each path, spread over the grid, are timed the way the plain run is,
and a path is judged by the median of its tries, the plain run counting as one of its own
path's: a median is little moved by the frame a try happens to arrive on.

Paths whose medians are within 4% of each other are one speed (`MARGIN`). Within one path the
trip already moves by about that much with the arrival frame, and a move that gains less is
not worth a mapmaker's notice. A patch whose long side faces the town hall often has many
paths and one speed: the worker digs wherever along that side it came in. The paths are taken
fastest first, and each joins the speed before it while within the margin of that speed's
fastest path.

Where the plain run's path is of the fastest speed, the `setup` column is the plain run's and
no point is given. Otherwise many points lead to the fastest speed, and they differ in what
the move costs: a spot behind the mineral line puts the worker on the same path as one in
front of it, a trip later. So the sixteen tries of that speed that settle earliest are timed
too, and the setup is the timed try that has handed in most by the frame the plain run is
timed to, counted from the frame the worker could first have been sent on, the earlier last
hand-in deciding between equal counts. Its point is under `move to`.

A setup comes with its cost against the plain run from the same start. `late` is how many
frames its first hand-in comes after the plain run's first, and `ahead from` is the hand-in
from which each of the setup's comes before the plain run's of the same number. Both are
counted from where the survey's worker starts, beside the town hall, and a worker coming from
somewhere else pays a little more or less.

A patch of more than one speed lists them in the report's note, `paths 149.6 (70%), 175.3
(30%)`: each speed's median trip over all its timed tries, and its share of the points tried.
That share says how easily a worker sent from somewhere near the patch falls onto each. The
JSON gives the same as `paths`, fastest first, with the count of points, and the cost as
`cost`.

The setup plays around a hundred short games a patch and a dozen or more timed ones, which adds
about half again to a survey's work; `--setup off` leaves it out. `replay --patch P --setup on`
writes a patch's setup as a replay.

## 4. The best rate, and keeping it

The setup is for a report: one spot, where it is a clear gain. A tool that shows a player how a
patch mines wants the rate of a worker sent straight there, the best it can be, and every spot
that gives the best (`best.rs`). The paths are told apart and timed as in 3, with these
differences.

- The points are 8 pixels apart and reach 120 across and 80 down. The ground that leads to a
  path can be a strip that points 16 apart step over.
- Straight means sent from a row of points below the town hall, where a melee game's first
  workers stand and new ones appear, and the rate is the median of those runs. The setup's plain
  run starts wherever the survey has room for its worker, which can be above the town hall, and
  a patch can be a tenth slower from there.
- The best is the fastest path's median, and the points of every path within 1 mineral a minute
  of it are given. Where that is no more than 1 above the straight rate, the spot makes no
  difference, so the two are one rate and no points are given.

A result is checked by playing its own points and no others (`best_rate_from`), which gives the
same numbers in a fraction of the time. That proves that the rate is real, not that nothing
better exists.

**Return Cargo on every trip.** The report's Return Cargo (1) is given on the best frame of each
trip, which no player can hit. `timed_return` finds the one moment after the pickup to aim for on
every trip, and what that brings in with each press up to 3 frames early or late. It gives a result
where that gains 4 a minute or more over the best rate.

- Every moment of the walk back is looked at in one run of 3000 frames, with presses that are early
  and late already: a press on the same frame of every trip locks the trips to the order gate and
  says little of one that isn't. The best three are then timed in four runs of 6000 frames each.
- A command acts 5 to 7 frames after its key is pressed in a game between players, and the key does
  nothing before the worker has its cargo. So no moment sooner than 9 frames after the pickup is
  tried. That costs the patches it matters for up to 2 a minute.
- The result has the moments that keep at least half the gain, and the walk back with the press and
  without.

Against timing every moment in four long runs, on three maps, this found each of the 41 patches
that gain enough and gave a rate at most 1 below. It adds about two thirds to the work of finding
the best rates. `timed_return_from` checks a result by playing its own moment.

**A building beside the geyser.** Three workers on gas often take a detour on their way between the
geyser and the town hall, and a building in the right place puts them on a shorter one.
`gas_spots` tries one in every place within 6 tiles of the two, and gives those that gain more than
4 a minute, best first. A place is left out where the building takes more than 1 mineral a minute
from the base's patches, each with a worker sent straight to it. It knows nothing of creep, of power,
or of units that move, so whether the game lets a player build there is still to be asked.

**A base alone.** These rates belong to a base and not to a map: they are measured with nothing
on the map but what stands within 8 tiles of the base (`SurveyMap::alone`). On the whole map,
units far away move the workers to other places in the unit list, their order gates to other
frames, and the rates by a little.

**Identity.** `SurveyMap::base_identity` gives the bytes that tell a base from every other: the
map's size, the town hall's place, the resources with their amounts, the other neutral units and
the ground within 8 tiles, and the pathing regions there. Two versions of a map that leave a base
alone give it the same bytes, so what was measured in one holds in the other. The regions are
part of it because they are cut from the whole map: a change far away can cut them differently
beside a base whose own ground is untouched, and move its rates. Bases that look alike in
different places are told apart, since the gate and the pathfinder tell places apart.

**In a running game** the bases change: a town hall goes up beside its place, a patch is moved, a
building stands in the way. `SurveyMap::as_it_stands` takes what the game has and the file doesn't,
and the other way around, and gives that map with its bases, a town hall that stands taking the
place of the one the survey would put there. They are measured like any others. A base nothing was
done to keeps its identity, and one put back as it was has its old one again, so only what changed
has to be measured.

**Version.** `best::VERSION` is raised with every change that can alter one of these rates, an
engine fix included. `tests/best.rs` and `tests/timed_return.rs` pin a base's rates to catch one.

## 5. Finding the bases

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

## 6. How a base is put in play

A field (`field.rs`) is built the way the scenario replays are (`scenarios.md`): a Use Map
Settings map holding the base map's terrain, its resources and its other neutral units, the
town hall on the base and the workers on open ground beside it, written as a replay and loaded.
The start locations' own units are not there, and no other player is.

So every run of the survey is a game the real client can play. `Field::replay` writes it out
with the commands the survey gave, each on the frame it gave it, and the `replay` command of the
tool does that for one patch or one worker count. Playing that file through the loader gives
the same minerals as the run it was written from, which the tool checks before it reports.

## 7. Checking it against the real game

The engine is held to the real game by the oracle (`subsystems.md`, the validation ladder), and
a survey's replay is checked like any other: capture it and compare.

```
tools\capture.ps1 -Replay patch3.rep -OutDir assets\survey-check\patch3 -Client 64 `
    -Boundaries "init,early,objects" -Frames "250,500,750,1000" -ExitFrame 1002
cargo run --release -p broodling-oracle --bin audit -- assets\survey-check\patch3
```

Runs of each kind have been through it and matched at every dump to their last frame: one
worker with the searched commands of both legs, a base past two workers a patch left alone,
workers on a gas building, a base found away from any start location, and a worker put on a
faster path by a setup.

## 8. What it does not say

- **A base alone.** No army walks through the mineral line, nothing is built or trained, and no
  worker is added or lost. A Zerg base has its larvae, which the Hatchery makes.
- **Workers left alone** are sent once, patch by patch. A player's split and later transfers are
  not played.
- **The search's commands are frame-exact.** They show what the map allows, not what a hand can
  do; how wide the window around each command is, is not reported yet.
- **The setup's point is one that works.** Other points around it put the worker on the same
  path, and which ones is not reported.
- **Past one worker a patch nothing is searched.** Workers there wait on each other, and a
  command that helps one can cost another.
