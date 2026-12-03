# Computer AI: attacks

How a computer prepares an attack, gathers its force in a staging region, launches it at a
target region and follows the enemy from there. Engine `ai/prepare.rs` (sections 1, 2),
`ai/assault.rs` (3 to 5), the dispatch in `ai/attack.rs`, the opcodes in `ai/ops.rs`, the
detectors in `ai/units.rs` (6). The strength comparison that calls the dispatch is
`computer-ai-military.md` 6; region states and `change_ai_region_state` are `computer-ai.md`
6.1 and 6.6. All addresses are the 64-bit 13515 build.

PlayerAi fields (64 / 32): attack region + 1 (+0x416 / +0x21E, engine `attack_grouping_region`),
attack time in elapsed seconds (+0x420 / +0x228, `last_attack_second`), countdown 0 the dispatch
cooldown (+0x424), countdown 2 the preparation throttle (+0x426), the attack force (+0x428 /
+0x230, 64 u16 holding id + 1, 0 ending it). Flag 0x100 (engine `ATTACK_PREPARED`) is set by
every preparation that gets past its two shortcuts and never cleared; the detectors read it (6).

No draw anywhere here but the campaign AI's random region choice (2.2) and the three draws each
`add_military_ai` makes when it orders a unit (`computer-ai-military.md` 2).

## 1. The opcodes

The script's centre `(cx, cy)` is the point each passes (`computer-ai-scripts.md` 5.4).

| Op | Name | Effect |
|---|---|---|
| 0D | attack_prepare | `ai_attack_prepare(p, cx, cy, 1, 0)`; continue |
| 0E | attack_do | the same; returning 0 (a staging region was just chosen, or one is still in state 8): block (1) |
| 63 | wait_finishattack | `ai_player_has_attack_region(p)` (a region in state 1, 2, 8 or 9): block (1) |
| 64 | quick_attack | the same preparation, then `schedule_ai_attack_region_timeout(p, 5)`: the attack time becomes `elapsed + 5 - 180` |
| 1F | send_suicide b | `ai_attack_clear(p, 1)`, `dispatch_ai_attack_force(p, b)` (`computer-ai-military.md` 6.2), the attack time `elapsed + 5 − 180`; continue |
| 2F | clear_combatdata | `clear_ai_regions_in_rect(p, area)`: each region 1.. whose centre lies in the script's area (inclusive, signed) goes to state 0 (`change_ai_region_state`), whatever its state |
| 49 | rush b j | 8 below; no rush: jump to `j` |

So `attack_do` waits, 31 frames at a time, until the force has left its staging region, and
continues at once when the preparation finds nothing to attack.

## 2. `ai_attack_prepare(p, x, y, replace_time, retry_air)`

Returns 1 (nothing set up now) or 0 (a staging region chosen by this call).

```
if throttle (+0x426) != 0: return 1                       // no write
if attack region + 1 != 0: return region.state != 8       // no write
marks = flood(p)                                          // 2.1
air = force non-empty and every entry a flyer (units.dat special flag 0x4)
flags |= 0x100
for (second, by_air) in (0, air), (1, air): if choose(p, marks, x, y, second, by_air): return 0
if !retry_air or air: return 1
for second in 0, 1: if choose(p, marks, x, y, second, 1): return 0
throttle = 1; return 1
```

The scripts pass `replace_time = 1, retry_air = 0`; the dispatch `0, 1`.

By air: an all-flyer force's first pass in `c4342` (`aud-4342-f44310`: staged f44322, launched
f46287, its region ended f47968).

### 2.1 The flood

A byte per region slot (2500), 0 to start:

1. Each of the player's units, not removed or dying and not a subunit, that is a building
   (units.dat flag 0x1) marks its region 5 (own). With no such building, every such unit does.
2. Each active unit, not removed or dying, with attack capability or a building, not cloaked
   from `p` (status 0x300 without `p`'s detection bit) and an enemy of `p`, marks its region 1.
3. Rounds until a round grows nothing: over a copy of the marks, every region marked 5 or more
   turns each available neighbour (all but the ignored trailing one) marked 1 into 2 and marked 0
   into 6, writing the live marks; then over a new copy, every region marked 2 becomes 3 (a
   target) and turns its live-0 available neighbours into 4 (a closed border).

Own and reached empty regions spread; an enemy region the flood touches becomes a target and
fences itself with border regions the flood cannot cross.

### 2.2 `ai_rebuild_region_table(p, marks, x, y, second, air, replace_time)`

For each region `t` 1..2499 marked 3, the staging search (2.3); each that finds one is a
candidate (target, staging). None: 0. One: it. Several: a campaign AI (flag 0x20) takes
`rand(0x28) % n`; a melee AI `choose_ai_attack_region_candidate_index`:

```
home = the player's town list head's position (none: index 0)
best_d = best_s = 99999999; best = 0
for each candidate i in order, c = its target's centre:
    d = approximate distance home..c; if d > best_d + 0x280: next
    s = max(air sum, ground sum) of the cached strengths of p's enemies the finder returns in
        the square of 0x200 around c (i16 wrapping)
    if s < best_s or d + 0x280 < best_d: best_d, best_s, best = d, s, i
```

The chosen staging region `s`: `set_ai_attack_region(p, s, replace_time)` (with
`replace_time` or a zero attack time, the time becomes now; the region + 1 is stored),
`change_ai_region_state(s, 8)`, then its target region = the target (after the change, which
cleared it).

### 2.3 The staging search

```
ring[t] = 1
for k in 1..=5: for r in 1..n with ring[r] == k:
    for nb in (air ? available neighbours : ground neighbours of r):
        if region(p, nb).state in {0, 4, 5} and ring[nb] == 0 and marks[nb] == 6: ring[nb] = k + 1
largest = none; near = (99999999, none)
for k in [4, 3, 5, 6, 2], only k >= 4 unless second:
    for r in 1..n with ring[r] == k and region flag 0x20 clear:
        the largest tile count so far (strictly) is remembered
        tile count >= 60 and approximate distance (x, y)..centre(r) < near: near = r
    near found: return it
return flag20(p) ? largest : none
```

A staging region is an empty region the flood reached, of 60 tiles or more, four steps from the
target by preference, then three (second pass), five, six, two; the one nearest the preparing
point wins within a ring.

## 3. The force's training: `ai_train_military`'s state-8 branch

For each region in state 8 (before any other state's passes; no decay after it):

```
missing = collect_missing_ai_attack_force_units(R, skip_unfinished = !flag20(p)) // (unnamed)
priority = (!flag20(p) and (guard stamp +0x41C is 0 or elapsed - stamp >= 30)) ? 0xA0 : 0x3C
for id in missing, id < 0xE4:
    if !ai_add_military_to_region(R, id, priority): ai_request_unit(p, R, id, 0x3C, 1, 1)
```

`collect_missing_ai_attack_force_units`: the force's ids (entry - 1, to the first 0); then over
the player's unit list, each not removed or dying and not a subunit, id 0x1E read as 5: a
completed unit not in order 0x6A or 0x96 strikes (only) if units.dat AI flag 1 is clear and it
has military AI in `R`; an unfinished one is skipped with `skip_unfinished`, else (an Egg, Cocoon
or Lurker Egg read as its queued unit, twice for a two-per-egg type) strikes if AI flag 1 is
clear. A strike turns the first equal entry into 0xE4 and shortens the list when it was the last.
An entry already fulfilled reads 0xE4 (5).

## 4. Region states 8 and 9: `step_ai_attack_region`

```
update strength; update target
flag 0x20 (unsafe) and abandon if overwhelmed: return
if (any ground unit in the military and the region unwalkable) or threat(R, R):   // 4.1
    state 0; t = pick attack target (4.2)
    none: every unit moves to the region it stands in; return
    T = t's region: state 9; T takes R's detector if it has none; R's military but the
        noncombat casters (Science Vessel, Queen, Defiler, High Templar) and (without
        flag 0x20) units in a bunker moves to T; return
if attack time not elapsed (4.3):
    if some missing force entry < 0xE4 (3, skip_unfinished = 1): return
    if some unit of p, not removed or dying, with military AI in a state-8 or 9 region, stands
        outside that region with no enemy order target and no previous attacker: return
if R's target region == 0: state 0; return
target region: state 1; it takes R's detector if it has none; R's military (but casters and
bunkered units as above) moves to it; R: state 0
```

Each move is `remove_military_ai_from_region`, the AI pointer cleared and `add_military_ai(new,
unit, 1)`, so the unit gets AI Harass Move (0x9E) to the new region's centre, jittered with three
draws (`computer-ai-military.md` 1.3, 2). The walk takes each record's successor first and stops
when the old list empties.

The retargeting branch through the threat test, and so state 9, is witnessed in `scn-ai-state9`:
Ter3's only target stands on the Space Madness bottom platform, a ground group of its own, so
the staging search (which walks ground neighbours from the target) stages there too (758,
region 52). Two guard Zerglings join it (763) and, unable to walk there, retarget at 787: the
nearest reachable enemy, a Medic on their platform that the flood never marked (no weapon, not
a building), puts region 3 in state 9 and takes them. With the force complete and no target
region, region 3 goes back to 0 (907). The unwalkable-region arm is not staged.

### 4.1 `ai_update_region_threat_profile(R, R)`

Only called with the region as both arguments, where it reduces to: the military holds a ground
unit, the player has no transport (`ai_player_has_transport`: a completed Shuttle or
Dropship, or Ventral Sacs and a completed Overlord), and the first record's unit cannot path to
the region's own centre (`unit_can_path_to_position`: a ground pather in another ground group).
Its other arms (an enemy in region B that the force cannot hit) need two different regions.

### 4.2 `ai_region_pick_attack_target(R)`

No military: none. Over the force: `no_ground` (no unit has a ground weapon, `unit_ground_weapon_id`
with no subunit), `no_air` (none an air weapon, the subunit's when the type has none), `ground`
(some unit is not a flyer). Over the active units, `c` the region's centre:

```
skip removed or dying, or not an enemy of p
its region (of p) not in state 0: fallback = it; next
ids 0xC2..0xC7: next
fallback = fallback or it
ground: skip an unwalkable region, and (without a transport) a unit the first record's unit
        cannot path to
else: skip Missile Turret, Bunker, Spore Colony, Photon Cannon
skip a flyer when no_air, a ground unit when no_ground
by approximate distance to c, strictly nearer: the nearest landed building, the nearest other unit
```

The nearest building, else the nearest unit; else the fallback, which with ground units must also
stand in a walkable region and be reachable (or the player have a transport).

### 4.3 `ai_attack_region_timeout_elapsed(p)`

An attack time of 0: no. Else `elapsed - time >= 120` (180 under flag 0x20), clearing the time
when it is.

## 5. States 1 and 2, and the dispatch

**States 1 and 2** (`ai_step_region`): update target (no strength update); no
military: state 0; state 1 with 20 or more ground units: state 2; the slowest unit recomputed if
none (flag 0x20 only); with a target, nothing more unless the threat test (4.1) holds; then the
attack target (4.2): none, state 0; else its region takes this region's state (1 or 2), the
detector and military as in 4, and this region goes to 0. A region's force so walks from enemy to
enemy until none is left.

`ai_prepare_moving_to`, the move-target hook of a unit with AI, skips its
reachability flood for a unit whose military region is in state 1 or 2
(`unit_is_in_ai_attack_region(unit, 1)`), and for an SCV repairing a flyer; a
Reaver's reachable target 0x3C0 or more away goes on to the transport search.

**The dispatch** (`computer-ai-military.md` 6.2): the first unit taken clears the attack
(`ai_attack_clear(p, 0)`) and prepares from its position, `ai_attack_prepare(p, x, y, 0, 1)`;
on 0 the dispatch cooldown becomes 24 and the staging region is the attack region; on 1 the next
taken unit clears and prepares again. From the success on, each taken unit (that one included)
leaves its records (`ai_remove_unit(unit, 0)`) and joins the staging region
(`add_military_ai(staging, unit, 1)`).

**Fulfilled entries** (`mark_ai_attack_force_unit_fulfilled`): a military record
removed from a state-8 region (`ai_remove_unit_military`) turns the first of the first 63 force
entries for its type (0x1E as 5) into 0xE5, which reads as id 0xE4: never missing again.

## 6. Detectors (`order_ai_patrol`)

AI Patrol (0x9F), the Overlord's computer idle order, every 15 frames:

- State 0: an order target: follow it. Else `update_ai_region_detector_assignment`, failing that
  `assign_detector_to_ai_region`: either succeeding, state 1, else 2.
- State 1: `update`; failing, state 0.
- State 2: `assign`, succeeding: state 1; else at its move target, the patrol choice
  (`computer-ai.md`).

`update_ai_region_detector_assignment`: the first region 1.. whose detector is the
unit (none: 0). Its state in 1, 2, 7, 8, 9: within 0x160 of the centre, stop; else move there; 1.
Any other state: the region forgets its detector, the unit's move target becomes its own
position; 0. `assign_detector_to_ai_region`: with flag 0x100, the first region 1..
with military, in state 1, 2, 7, 8 or 9 and no detector takes the unit, which moves to its
centre; 1.

## 7. Marks

A campaign AI's attack region, its random choice and its largest-region fallback, both in one
preparation: `scn-ai-attack-campaign` (a Use Map Settings Zerg computer running Ter3, 758).
The retargeting and state 9 (4), with the harass order's slowest-unit helpers (flag 0x20,
`computer-ai-military.md` 4.6): `scn-ai-state9` (the same computer, its force staged on a
platform it cannot walk to). `wait_finishattack` and `quick_attack` report themselves but no
stock script holds them. Not built: `ai_target_expansion` (armed only by the
unbuilt `target_expansion`), transports and spells.

## 8. `rush`

`ai_attack_prepare(p, cx, cy, 0, 0)`; nothing staged: no rush. From the centre of the staging
region's target region, over the active units: live enemy buildings by `approximate_distance`;
the nearest's owner (ties to the later), except that one within 0x140 of the player already
nearest ends the search. None: no rush. Else `ai_attack_clear(p, 1)`, then kind `b` sizes the
enemy `e` up (completed counts, kind 0 all counts; `M` = Marines plus four a Bunker, at most the
Marines; `G` = Hydralisks plus two a Sunken; `A` = Hydralisks, Mutalisks and two a Spore; `Z`
Zealots; `D` Dragoons plus Scouts). The rush goes on when:

| b | test | b | test |
|---|---|---|---|
| 0 | no Barracks, Spawning Pool or Gateway (all) | 7 | no tank (5), no 0x2D, Z ≤ 6 |
| 1 | M ≤ 16, G ≤ 10, Z ≤ 6 | 8 | M ≤ 5, G ≤ 2, Z ≤ 1 |
| 2 | M ≤ 24, A ≤ 10 | 9 | M ≤ 9, G ≤ 4, Z ≤ 5 |
| 3 | M ≤ 5, G ≤ 2, no Hydralisk Den, Z ≤ 1 | 10 | M ≤ 4, G ≤ 4, Z ≤ 2 |
| 4 | M ≤ 16, G ≤ 10, Z ≤ 8 | 11 | M ≤ 10, G ≤ 10, Z ≤ 5 |
| 5 | M ≤ 6, G ≤ 6, Z ≤ 3 | 12 | M ≤ 16, A ≤ 5, D ≤ 2 |
| 6 | M ≤ 12, Sunkens ≤ 1, Dragoons ≤ 1 | 13 | M ≤ 24, A ≤ 10, D ≤ 7 |

Any other kind never rushes. Witnessed in `c2259` and `c2330` to their ends (`aud-2259-f7850`);
`send_suicide` in `c818`, `c900`; `clear_combatdata` in `c4225`, `c4226` (`aud-4225-f0`).
