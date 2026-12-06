# Production: economy, requirements, training, morphing, research and upgrades

How a player's resources, supply and unit counters change, how the requirement programs decide
what a unit may build, research or order, and the bodies that turn a queued type into a unit:
training in a building (secondary order 0x26), the Zerg larva, egg and cocoon morphs (0x2A, 0x29),
research (0x4B) and upgrades (0x4C), and every cancel and refund. Command-time validation and what
a command writes at once are `commands.md` 4.4, 4.8 and 4.9; this spec starts where they stop.
Construction of buildings by workers, build-self orders and add-ons belong to the construction
spec (`construction.md`); here a completed building is only a producer.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*. Addresses are for that executable; function names are
the Binary Ninja database's. Unit, order, tech and upgrade ids are hex as the game uses them.
`G` is the game struct (`map-init.md` 2.8); per-player arrays are `u32[12]` unless stated.

**Witnessed** by `crates/broodling-oracle/tests/opening.rs` (Pole Star, runA and runB, both
boundaries of frames 96 to 104) for one SCV trained by the Terran Command Center at frame 11:
Train's checks and reservation (the unit program `FF02 0x6A, FF08, FF05`, the queue slot, the
spend of 50 minerals at the command, secondary order 0x26); `order_train`'s creation of the child
in the next object step (state 2, IsWorking, the child hidden with order 0x17 and not in the unit
finder); the child's hit points growing by its build gain every frame (5484 at frame 96) and its
build time counting down (216 at frame 96); the producer's secondary state and target; and the
resources, the supply provided, used and max of every race and player, and the all and
completed unit counters by type, at all 36 points. Later witnesses (completion, rally, cancels,
research and upgrades) are noted in the sections they cover.

**Witnessed** for the larva morph (1.4) by `anthem-long` (Anthem ZvP, played from game start,
every dump to frame 1500): the Unit Morph command on a larva (frame 9 and five more Drones), the
spend, the egg with the Drone's build time counting down, the hatch on `sigorder 4`, the Drone's
birth image, Zerg Birth with its -7 offset, and the supply and counters through the egg. Later
dumps of the same capture witness Overlords (-42, frame 2076) and Zerglings (frame 2819, hatched
at 3273: the egg moved to landing-dust offset 0, the twin created at offset 1 and completed
before the egg, its status cycle copied), every dump through frame 3500. Cocoons, the rally and
the supply-refused path are not witnessed yet.

Three bodies are partly hidden in the 64-bit build by the anti-tamper code `orders.md` describes:
`cancel_unit_impl`, the middle of `cancel_queued_unit`
 and of `player_gained_upgrade`. The readable
code on each side is specified; the hidden spans of the first two are assumed to be integrity
checks with no game effect, as in `orders.md`. The third is read whole in the 32-bit build (1.5).

## 1. Contract

### 1.1 Player economy state

**Resources** (all `u32`, `G+0x00` minerals, `+0x30` gas, `+0x60` cumulative gas, `+0x90`
cumulative minerals). Spending and refunds touch only minerals and gas; the cumulative counters
change only at game start (`map-init.md` 2.8) and on deposit (`gathering.md`).

| Change | Where | Amount |
|---|---|---|
| spend, train / unit morph | `prepare_build_unit` at the command (`commands.md` 4.4) | units.dat cost; buildings in a queue are not charged |
| spend, research | `start_research` at the command | techdata cost |
| spend, upgrade | `start_upgrade` at the command | `u16(base + factor * level)` |
| spend, building morph | `order_building_morph`, the first gated body of 0x2B | units.dat cost of the queued type (resolves `commands.md` 4.8's *inferred*) |
| refund 100 % | `refund_unit_resources` | units.dat mineral and gas cost |
| refund 75 % | `refund_unit_cost_to_player` | `(cost * 3) / 4` per resource, signed division of a non-negative value (truncates) |
| refund research | `cancel_research` (100 %), `cancel_research_on_unit_death` (75 %) | techdata cost |
| refund upgrade | `cancel_upgrade` (100 %), `cancel_upgrade_on_unit_death` (75 %) | `u16(base + factor * current level)`, then `* 3 / 4` for death |

**Supply**, in half-supply units (units.dat values: Zergling 1, Marine 2). Per race and player:

| Race | Provided | Used | Max |
|---|---|---|---|
| Zerg | `G+0x3054` | `G+0x3084` | `G+0x30B4` |
| Terran | `G+0x30E4` | `G+0x3114` | `G+0x3144` |
| Protoss | `G+0x3174` | `G+0x31A4` | `G+0x31D4` |

A type's race comes from units.dat group flags: bit 0x01 Zerg, 0x02 Terran, 0x04 Protoss, none
otherwise (`unit_type_race_index`). Max is 400 for every player outside a live team
game, set by `count_team_race_slots` (`map-init.md` 2.8), and every race's max reads
400 for all twelve players in the Pole Star captures (runA, runB, from
`init` to frame 104; OpenBW uses a constant 200 supply). The same dumps confirm the provided and
used offsets above (Terran 20 provided and 10 used with a Command Center and five SCVs, one in
production; Protoss 18 and 8 with a Nexus and four Probes).

**Supply check** (`check_unit_supply`; `check_unit_resources_and_supply`
has the same supply half), for player `p` and type `T`:

1. `c = units.dat supply required[T]` (`u8`, table (unnamed)); doubled if T has units.dat flag
   0x400 (two units per egg).
2. Pass if `c == 0` or T has flag 0x01000000.
3. Lurker (0x67): `c -= supply required[0x26]` (Hydralisk).
4. `used`, `provided`, `max` of T's race. Fail ("supply max") if `used + c > max`, signed `i32`.
5. `avail = min(provided, max) - used` as `u32` (`get_player_unit_type_supply_available`;
a type with no race gives 0). Fail ("insufficient supply") if
   `(i32)(avail - c) < 0`. Otherwise pass.

Cheat flag 0x20000 makes `avail = max - used`; cheats are outside melee. The failure messages and
sounds are UI. The per-player `cached_*_costs` globals the checks write are scratch.

**Unit counters**, kept by two functions that skip hallucinations and subunit types:

`player_unit_counters_apply_b(amount, unit)`, the "all units" set:

- per-type count `G+0x3234 + (type * 12 + player) * 4`, `+= amount`; clamped to 0 if negative
  unless EUD is on;
- race supply used `+= supply * amount`, where for a Zerg unit `supply` is: for an egg (0x24,
  0x3B Cocoon, 0x61 Lurker Egg) the supply of the build queue's current entry, doubled if that
  type has flag 0x400; otherwise the type's own, doubled if it has flag 0x400 and the unit is not
  completed. Terran and Protoss use the type's own supply;
- factories `G+0x2F94` (group flag 0x20); men `G+0x2CF4` (group 0x08, or any egg); else buildings
  `G+0x2E44` (group 0x10).

`player_unit_counters_apply_a(amount, unit, score)`, the "completed" set: per-type
completed `G+0x5CF4` (clamped to 0), race supply provided `+= supply provided * amount` (table
(unnamed)), completed factories `G+0x2FC4`, men `G+0x2D24` or buildings `G+0x2E74`. With
`score` and a player other than 11: units produced `G+0x2D54` (not for 0x2C, 0x3E, 0x3F, 0x44,
0x67), unit score `G+0x2DE4`, buildings constructed `G+0x2EA4` (not for 0x84, 0x85, 0x89, 0x90,
0x92), building score `G+0x2F34`. The scores feed only triggers and the end screen.

Callers, which is every place the counters change:

| Event | `apply_b` | `apply_a` |
|---|---|---|
| creation (`initialize_unit`) | +1 | |
| completion (`finish_unit_post`; a two-per-egg type re-applies `b` around the flag, `unit-timers.md` 3.10) | -1/+1 for 0x400 types | +1 |
| `transform_unit` (every morph, 1.4) | -1 old type, +1 new | -1/+1 if completed |
| unit morph start (`order_unit_morph` state 0) | | -1, no score |
| death (`unit_death_cleanup`, `cancel_building_activities_on_death`) | -1 | -1 if completed |
| owner change (`unit_changing_player`), hallucination marking, infestation | both | both |

Nothing resets these at game start in any function read; they start at zero because the game
struct does *(inferred; `map-init.md` 8 asks the same)*.

**Tech and upgrade state.** Researched flags `G+0xDE54 + p * 0x18 + t` for `t < 0x18`, else
`G+0x10038 + p * 0x14 + t` (= `G+0x10050` for tech 0x18), the second written only when the
Brood War byte `G+0x10350` is set (`player_set_tech_researched`). Upgrade levels
`G+0xE1C0 + p * 0x2E + u` for `u < 0x2E`, else `G+0x1020E + p * 15 + u` (= `G+0x1023C`), the
same Brood War gate (`player_set_upgrade_level`). **In-progress bits**: researching
`G+0x10140 + p * 6`, bit `t` (`player_clear_tech_researching`); upgrading
`G+0x102F0 + p * 8`, bit `u`. These are the two ranges `map-init.md` 2.8 zeroes.

### 1.2 Requirement programs

Five word streams in the executable's `.data` decide what may be built, researched, upgraded,
used or ordered. The `.dat` files' requirement columns are all 0xFFFF in SC:R, so the executable
tables are the only source.

| Stream | Address | File offset | Words | Records | Offset table | Interpreter |
|---|---|---|---|---|---|---|
| units | | | 545 | 91 | `u16[0xE4]` | `check_unit_requirements` |
| upgrades | | | 419 | 51 + 32 level sections | `u16[0x3D]` | `check_dat_requirements` |
| tech research | | | 159 | 26 | `u16[0x2C]` | the same |
| tech use | | | 344 | 33 | `u16[0x2C]` | the same |
| orders | | | 658 | 112 | `u16[0xBD]` | the same |

**Format.** Word 0 is 0. From word 1, records follow: `id, ops..., 0xFFFF`; a record id of 0xFFFF
ends the stream. On first use the offset table (initially 0xFFFF) is filled with "index of the
record's first op" for each id (ids at or above the table size are skipped, which is how the
upgrade stream's 0xFF20 and 0xFF21 sections stay out of it) and every id without a record gets 0
(an unnamed function, and inline in each `check_*`). Offset 0 means "no program": refused, error 0x17.

**Extraction for baking.** The installed `x86_64\StarCraft.exe` of build 13515 holds `.data`
unencrypted on disk (`.text` is not; it is decrypted at run time): file offset
`= VA - (unnamed) +`. Read each stream as little-endian `u16` from its file offset and
walk records until the 0xFFFF id. Word counts and declared Binary Ninja sizes agree (0x1A3, 0x9F,
0x158, 0x292 words for the last four). Appendix A lists the unit, tech-research and upgrade
programs decoded. `cargo xtask gen-rules` reads all five this way and bakes them as decoded ops
(`crates/broodling-rules/src/generated/requirements.rs`).

**Evaluation, common to both interpreters.** A program is a sequence of *groups*: consecutive ops
joined by 0xFF01 (Or) form one group. Each group keeps a `sum` (starts 0) and a `fail_if_empty`
flag (starts 1). Count ops add to `sum`; test ops either add 1 or end the whole check at once.
At the end of a group, if `sum == 0` and `fail_if_empty`, the check fails with error 8 and result
-1. After the last group (the record's 0xFFFF), it passes with result 1. Callers in the
simulation accept only result 1 (`recv_train` tests `== 1`), but for three order bodies that
test `check_tech_use_requirements` `!= 0` and so take -1 as well: `find_medic_heal_target`,
`medic_try_heal_target` and `order_place_mine`.
Elsewhere -1 versus 0 matters only to the button UI. The generic interpreter returns -1 from an
empty group and from 0xFF22 alone; its other failures, a pending mismatch (0x19) and the
hallucination refusal (0x16) included, return 0, as do the wrappers' own tests. So a Vulture
without Spider Mines researched (the first group of tech 3 counts nothing) still lays a mine
once it runs Place Mine; no command gives it the order, since those test `== 1`. Healing's
program is one current-unit test, which never returns -1. The error code (`dat_requirement_error`) is read by the UI and by the
computer AI, which discards a spending request on some codes (`computer-ai-towns.md` 2.10).

**Ops.** "count" adds to `sum`; "+1" adds 1; "fail e/r" ends the check with error `e`, result
`r`. `X` is the next word. `U` is the unit asking, `p` its player.

| Op | Units interpreter | Generic interpreter |
|---|---|---|
| any id below 0xFF02 or above 0xFF26 | count completed `X` (`G+0x5CF4`), +1 more with cheat 0x2000 | count completed `X` |
| 0xFF02 `X` "current unit is" | see below | see below |
| 0xFF03 `X` "has any" | count all `X` + completed `X` (`G+0x3234` + `G+0x5CF4`) | the same |
| 0xFF04 `X` "has add-on" | add-on (`unit_get_hangar_parent_or_addon`) of type `X`: +1; none or another: fail 4/-1 (keeps an earlier error if a current-unit mismatch is pending); cheat 0x2000: +1 | count (unused) |
| 0xFF05 landed | landed building (unit flag 0x2): +1, else fail 7/0 | the same |
| 0xFF06 lifted | count of id 0xFF06 (unused) | not landed: +1, else fail 6/0 |
| 0xFF07 idle | build queue current entry not 0xE4, or constructing an add-on (secondary 0x25 on an incomplete target), or order 0x1F on an incomplete target, or researching, or upgrading: fail 5/0; else +1 | the same |
| 0xFF08 not constructing | the add-on or order-0x1F tests of 0xFF07: fail 5/0; else +1 | the same |
| 0xFF09 / 0xFF0A | researching / upgrading: fail 5/0; else +1 | the same |
| 0xFF0B | SCV (7) in order 0x21: fail 5/0; else +1 | count (unused) |
| 0xFF0C no add-on | has one: fail 4 (or pending error)/0; else +1 | count (unused) |
| 0xFF0D | count (unused) | unit-specific pointer at +0x128 (nydus exit, silo nuke) set: fail 8/0; else +1 |
| 0xFF0E hangar space | (held + queued children) `< capacity` in `u8`: +1; else fail 3/0. Held is the child count for a Carrier but the **inside** count for a Reaver (`special-units.md` 1.4); a unit without a hangar starts from 0xFF and always fails | count (unused) |
| 0xFF0F | count (unused) | the checked tech researched (or a Lurker for tech 0x0B, or cheat 0x1000): +1; else nothing |
| 0xFF10 no nuke | +0x128 set: fail 3/0; else +1 | count (unused) |
| 0xFF11 not burrowed | burrowed: fail 5/0; else +1 | not burrowed or AI-owned: +1, else fail 5/0 |
| 0xFF12 / 0xFF13 | count (unused) | not landed / landed: +1, else fail 0x13/0 |
| 0xFF14..0xFF17, 0xFF19, 0xFF1A | count (unused) | right-click action eligible, can attack, worker, flying-building type, single entity, subunit type: +1, else fail 0x13/0 |
| 0xFF18, 0xFF1C | count (unused) | can transport, hero: +1, else nothing |
| 0xFF1B, 0xFF1D | count (unused) | has spider mines, has a right-click action: +1, else fail 8/0 |
| 0xFF1E | count (unused) | allow hallucination; +1 |
| 0xFF1F | count (unused) | upgrade level jump, below |
| 0xFF20, 0xFF21 | count (unused) | count (never executed, only jumped to) |
| 0xFF22 | fail 0x15/-1 | the same |
| 0xFF23 | fail 0x17/0 | the same |
| 0xFF24 Brood War | `G+0x10350` set: +1; else fail 0x1A/0 | the same |
| 0xFF25 `X` researched | tech `X` researched or cheat 0x1000: +1; else fail 9/-1 | count (unused) |
| 0xFF26 burrowed | burrowed: +1; else fail 5/-1 | burrowed: +1; else fail 5/0 |

"Unused" means no shipped program of that stream contains the op; one has no defined result, and
the engine marks the run inexact where it meets one.

Two of the generic tests, read in `check_dat_requirements`:

- **0xFF14** is `unit_has_eligible_right_click_action`: the unit is not a landed
  building (unit flag 0x2 clear) and `get_unit_right_click_action` is neither 0
  nor 3. Move (0x06, `FF14 FF1E`) therefore refuses landed buildings and burrowed Lurkers.
  0xFF1D is the plain "right-click action is not 0" test.
- **0xFF16** (worker) is units.dat special ability flag 0x8 (`unit_is_worker`). It is the whole
  program of the gathering orders 0x4F, 0x50, 0x54, 0x55, 0x56 and 0x5A.
- **0xFF0D** is `unit_specific2_unit_pointer` (the union at +0x128) null. Its only
  stock program is order 0x2E (Build Nydus Exit), `is Nydus Canal, FF0D`; the current-unit group
  leaves a mismatch pending for any other type, which fails the check with 0x19 at the group's
  end whatever the op reads; a set +0x128 fails it first with 8. The engine reads +0x128
  through the view the type uses (a canal's exit, a silo's missile, a pylon's aura, a
  hatchery's larva weights, a resource's amount, a worker's harvest target, a powerup's origin,
  a Ghost's nuke dot), and as null for a type with none. The units 0xFF10 is read the same way:
  the Nuclear Missile's program first requires a Silo, so any other unit trains nothing, with
  error 3, 5 or 0x19 (scenario `nuke-nonsilo`, a Command Center given Train 0x0E). Witnessed
  passing, by the exit being placed: `nydus-f27150` (legacy, frame 27284) and `nydus3-f18445`
  (frame 18452). A canal that already has an exit failing it, which no corpus replay asks for, is
  witnessed by the scenario `nydus-exit-refused` (`docs/scenarios.md`).
- **0xFF19** is `unit_is_single_entity_type` (units.dat flag 0x800), the whole
  program of 0x61 Powerup. A targeted 0x61 to a unit of one's own fails it, 0x13:
  scenario `powerup-own`.
- **0xFF1A** is `unit_is_subunit_type` (units.dat flag 0x10). Its stock programs are
  0x04 Turret Guard and 0x16 Turret Attack, both `FF1A FF1E`. A right click whose selection holds
  a turret checks 0x16 against the turret itself (`issue_right_click_to_command_selection`).
  Witnessed: `turret-f23760` (legacy, a Goliath turret at 23778) and `turret-f30430` (1.23, a
  Goliath turret at 30445), each step equal to the game, played from game start.

**0xFF02 in the units interpreter.** State across the program: `pending` (starts 0) and
`unmatched` (starts 1). For 0xFF02 `X`:

1. If player `p` has a completed `X`, the group's `fail_if_empty` becomes 0.
2. `U`'s type is `X`: `pending = 0`, `unmatched = 0`, `sum += 1`.
3. Otherwise, if `unmatched`: `pending = 1`, and **with the current rule** (a live game, or a
   replay whose `GCFG` build is 6342 or above, `replay_gcfg + 4 >= 0x18C6`) `fail_if_empty = 0`.
   The legacy rule leaves `fail_if_empty` as step 1 left it.

After the last group, `pending` set fails with error 0x19, result -1.

**0xFF02 in the generic interpreter.** Steps 1 and 2 the same (no version gate). A mismatch while
`unmatched` sets `pending`. **At the end of every group**, `pending` set fails with error 0x19,
result 0, before the empty-group test.

**What the 6342 gate changes** (`CurrentUnitRequirement`). In every shipped unit program the
0xFF02 ops are all in the first group. If one of them matches, the group's `sum` is at least 1
under both rules. If none matches, `pending` stays set and the result is -1 under both rules,
reached either through error 8 at the first group (legacy, when `p` has no completed `X` for every
`X` tested) or error 0x19 at the end (current). So for the stock programs **the gate changes only
the error code, never whether the check passes**. It would matter only for a program with a
current-unit op outside the first group.

**Units interpreter preconditions** (`check_unit_requirements(T, p, U)`), in order, each failing
with result 0: `T >= 0xE4` (0x10); `U`'s owner is not `p` (1); `U` incomplete (0x14); disabled
(0xA); `T` unavailable to `p` (`G+0x18C + p * 0xE4 + T` zero, 2); the build queue's entry at
relative slot 4 is a unit type (`<= 0x69`), "queue full" (3); `U` a hallucination (0x16); no
program (0x17). A program whose first word is 0xFFFF passes.

**Generic preconditions** are in each caller (`check_order_requirements`,
`check_tech_research_requirements`, `check_tech_use_requirements`,
`check_upgrade_requirements`; `commands.md` 4 lists the first three). The order
check also refuses (error 8), before its program, a constructing SCV, a nuking ghost-family unit
and a merging archon unit (`commands.md` 4). Research adds:
tech `>= 0x2C` (0x11), unavailable and no cheat 0x1000 (2), already researching (bit set, 0xC),
already researched or cheat 0x1000 (0xD). Upgrade adds: id `>= 0x3D` (0x12), level `>=` max
(0xE), already upgrading (0xC). After the program, a hallucination fails (0x16, result 0) unless
the program ran 0xFF1E. An empty program (first word 0xFFFF) passes, hallucination test aside.

**Upgrade level jump** (0xFF1F, generic). With `L` the player's current level: `L == 1` seeks
forward from the 0xFF1F word to the next word equal to 0xFF20, `L == 2` to 0xFF21, any other
level to 0xFF1F itself. It adds 1 and continues after the marker. The upgrade stream stores each
leveled upgrade as `id, ops..., 0xFF1F, 0xFFFF, 0xFF20, ops..., 0xFFFF, 0xFF21, ops..., 0xFFFF`,
so level 0 needs only the main record, level 1 also the 0xFF20 section, level 2 the 0xFF21
section. The jump crosses record boundaries, so the stream must be baked contiguously.

### 1.3 Training in a building (secondary order 0x26)

**State.** Build queue `u16[5]` at unit +0xDC (0xE4 empty) read circularly from the current slot
`u8` +0xE8; the child in production is the secondary order's target unit (+0x158); the secondary
order state (+0x146) is the phase.

`order_train`, every frame after the main order (`orders.md` 1.5):

1. A disabled unit returns (it would not get here). A Zerg unit (race 0) other than the Infested
   Command Center (0x82) returns.
2. **State 0 or 1.** `T = queue[current]`.
   - `T == 0xE4`: secondary order 0x17 (if changed), then iscript animation 0x14 (WorkingToIdle),
     started inline. Done.
   - Otherwise, if the producer is a landed building, or uses a hangar, or is type 0x24: if
     `check_unit_supply(p, T)` passes (1.1; the error message only on a state-0 attempt),
     `create_unit(T, x, y, p)` at the producer's **sprite position** (`unit-creation.md` 2, 3; a
     failure shows a message). Any other producer skips creation.
   - The secondary target becomes the new unit or none. None: state 1 (try again next frame, with
     no draw and no message). A unit: state 2 and animation 0x13 (IsWorking), inline.
   - `order_train` writes nothing to the child and calls nothing on it: the child's hidden-list
     place, order 0x17, flags and build fields all come from `create_unit` and
     `initialize_unit` (re-read; witnessed, the child at frame 96 has order 0x17,
     movement state 6 and status 0x00130000). Only the secondary target's unit is set; its
     position stays as `unit_set_secondary_order` left it (0, 0 in the capture).
   - Both animations go through `unit_set_iscript_animation(unit, anim, 1)`, which reaches
     `image_set_iscript_animation` per image: IsWorking is not restarted on an
     image already playing it (nor Walking), so a producer that keeps training does not restart
     the animation. State 2 makes no animation call; WorkingToIdle comes from state 0 finding an
     empty slot.
3. **State 2.** With no target (it died and `remove_references` cleared it): state 0, target
   cleared. Otherwise `step_train(child, gain, true)`:
   1. `unit_add_hitpoints(child, build_hp_gain)` (`gain` is +0xEC; cheat 0x2 multiplies by 16):
      hit points (+0x10, `i32`) plus the gain, clamped at the units.dat maximum. No shields and
      no other synced field are written (a health-bar redraw flag is UI); the overlay and
      strength updates run only for a completed unit.
   2. If `remaining_build_time` (+0xF0) is not 0: decrement it (cheat 0x2: subtract 16, floor 0)
      and report success.
   3. Otherwise `finish_unit(child)` (`unit-creation.md` 4): `finish_unit_pre`, then the placement
      search from the child's own position, which is the producer's sprite position, then
      `finish_unit_post`. If placement fails, report failure. A finished landed building of race
      Terran links a matching add-on (`construction.md` 1.6.3).
   - On failure: `cancel_queued_unit(producer, 0)` (1.6), state 0, target cleared. **A blocked
     exit is not retried**: the child is canceled with a full refund and the queue moves on.
     Witnessed, chained from game start: `noexit-f18490` (a PvT, a unit with no room to
     leave its producer at 18516, exact to 18640).
   - On success with the child completed: if the child is a Nuclear Missile (0x0E) hide it;
     otherwise apply the rally below. Then `queue[current] = 0xE4`, `current = (current + 1) % 5`,
     state 0, target cleared. The next queued type is created on the next frame.
   - Success without completion: stay in state 2.

**Build time.** `initialize_unit` gives the child `remaining_build_time = build time` (0 becomes
1), hit points `rules hp / 10` (raw, unsigned) and `build_hp_gain = (bt - 1 + M - M / 10) / bt`
(`u32`, that is `ceil((M - M/10) / bt)` with `M` the raw units.dat hit points and `bt` the build
time), at least 1 (`unit_update_heal_increment_from_build_time`). A building also gets
shields `max * 256 / 10` and `build_shield_gain = (max * 256 - shields) / bt`, at least 1;
a trained non-building keeps full shields. Counting the creation frame as frame 0,
the child gains hit points on frames 1 to `bt + 1`, its timer reaches 0 on frame `bt`, and it
finishes on frame `bt + 1`. `finish_unit_pre` resets hit points and shields to the maximum only
when `remaining_build_time` is not 0, so a trained unit keeps the hit points it accumulated
(clamped at the maximum by `unit_add_hitpoints`, `unit-timers.md` 3.6).

**Rally** (inline in `order_train`; the same as `apply_rally_point_order_to_unit`).
Only if the producer can rally (`unit_can_rally`: 0x6A, 0x6F, 0x71, 0x72, 0x82..0x85,
0x9A, 0x9B, 0xA0, 0xA7). With rally unit `R` (+0x178) and point `(rx, ry)` (+0x170, +0x172,
`i16`): nothing if `R` is the producer itself, nothing if `rx == 0`; else if `R` exists and has
the child's owner, immediate Follow (0x31) on `R`; else immediate Move (0x06) to `(rx, ry)`. A
rally on a mineral field (player 11) is therefore a Move (`gathering.md`). Witnessed: the SCVs
and Probes trained after their Command Center's and Nexus's rallies to a point (Pole Star from
frames 146 and 581, `polestar-long`) are sent there with Move.

**First order of the produced unit.** `finish_unit_post` issues the human idle order immediately
(`unit-creation.md` 4.3; Guard for every trained combat unit and worker). A rally then issues
Move or Follow immediately, which replaces it before Guard's body ever runs, so a rallied unit
makes no source-0x1D draw. Without a rally the Guard body runs at the child's first gate.

**Hangars and nukes** (specified in `special-units.md`):

| Order | Handler | Address | Notes |
|---|---|---|---|
| secondary 0x3F Train Fighter | `order_train_fighter` | | `special-units.md` 1.5; queued count an unnamed function, capacity `unit_max_hangar_capacity` (1.4); the child goes through `step_train(child, gain, false)`, which completes it **without placement** (`complete_unit_without_placement`), so it stays hidden |
| main 0x7C Nuke Train | `order_nuke_train` | | `special-units.md` 1.12; the silo's own path; `order_train` only hides a finished 0x0E |
| main 0x2B Morph (building) | `order_building_morph` | | resources and supply checked with the queued type; failure queues the return-to-idle order (not immediate); success spends, clears the completed flag, switches to the construction image, sets the build time, issues 0x2D and plays animation 0x0D. The rest is construction's (`construction.md` 1.5.4, 1.5.5). |

### 1.4 Zerg unit morph (main 0x2A) and birth (main 0x29)

The command (`commands.md` 4.8) leaves the target type in the build queue's current slot, has
spent its cost, and issues 0x2A immediately. Both orders run every frame (`orders.md` 1.9).

`order_unit_morph`, `T = queue[current]`:

- **State 0**, only for a Larva (0x23), Hydralisk (0x26) or Mutalisk (0x2B); any other type
  waits.
  1. `check_unit_supply(p, T)` (with message). Fail: `clear_build_queue` (1.6, which refunds `T`
     in full) and issue the units.dat return-to-idle order immediately. Done.
  2. `apply_a(-1, score 0)` (the larva, hydralisk or mutalisk leaves the completed counts), clear
     the completed flag.
  3. `transform_unit(unit, egg)` with egg 0x24 for a Larva, 0x61 for a Hydralisk, 0x3B for a
     Mutalisk; buttons; `remaining_build_time = build time(T)`; state 1.
- **State 1**: if `remaining_build_time` is 0, animation 0x0D (SpecialState1) inline and state 2;
  otherwise decrement it (cheat 0x2: minus 16, floor 0). So an egg waits `bt` frames counting
  down, then one more to start hatching.
- **State 2**: wait for order signal 4 (iscript `sigorder 4`). Then clear the bit;
  `transform_unit(unit, T)`; `queue[current] = 0xE4`. If units.dat construction image of `T` is 0,
  complete it without placement and, if it was an Egg (0x24), apply the rally of its related unit
  (the hatchery). Otherwise, the Zerg case for every Zerg unit type, switch to the construction
  image, animation 0x0D inline, and issue Zerg Birth (0x29) immediately.

**Paid, not started.** Between the command and state 0's first run the unit is still a completed
Larva, Hydralisk or Mutalisk with `T` in its build queue, and it takes orders like any other. The
two can be frames apart: the command issues 0x2A immediately, but a unit that cannot be
interrupted (a Hydralisk in its attack animation) only queues it. An order that takes 0x2A's
place in that window ends the morph with nothing refunded and `T` left in the queue: a Stop
handled in the same turn as the morph command, or any order that is not queued while 0x2A waits
in the queue, which clears the queue. A second Lurker morph command while the first waits is
charged again, for one egg, since the command only tests that the current order is not 0x2A.

ShieldBattery's `UnstartedMorphRefusesOrders` (game logic version 8) closes the window: for a
Larva, Hydralisk or Mutalisk with the completed flag set, `queue[current]` not 0xE4, and 0x2A
either current in state 0 or anywhere in the order queue (looked at only when 0x2A is not
current), `check_order_requirements` and `check_tech_use_requirements` return 0 where they would
have returned 1. It is a hook around the two functions, so it holds for every caller, and the
requirement error is left as the passing check set it. The unit then takes no order and uses no
tech until it is an egg, which both checks refuse as incomplete. `check_unit_requirements` is not
hooked: a Larva or Mutalisk told to morph again is stopped by the command's own 0x2A test, or by
its queue slot. Witnessed by the scenarios `unstarted-morph` (version 8) and
`unstarted-morph-control` (version 7), each window once (`docs/scenarios.md`).

**`transform_unit`** keeps the unit's slot, owner, position (clamped into the map,
below), order, order state, order target, related unit, build queue and status timers, and the
completed flag. In order: end collision tracking unless hidden; adjust counters around the change
(`apply_b` -1 old, `apply_a` -1 if completed, re-initialize, `apply_b` +1, `apply_a` +1 if
completed) inside `transform_unit_preserving_sprite_state`, which also carries a
cloak over: with `m = (flags >> 8) & 3` not 0, the old main image's draw level and timer are saved,
and after the counters `set_unit_images_draw_function(new sprite, m, level, timer)` runs (1
resumes a cloak, 2 a decloak, 3 draws it cloaked), then `update_image_draw_functions` if the
detection status meets `local_visions` (`vision.md` 1.8); a turret does the same with its
parent's detection status; a building with invisibility gets secondary 0x17 and visibility cleared; local
selection fix-ups (UI); clamp the position to `left <= x < map_width - right`, `top <= y <
map_height - bottom - 32` by the new type's collision extents (`x` below `left` becomes `left`,
at or past the limit becomes `map_width - right - 1`; `y` likewise with `- 33`) and `move_unit`
if it changed; begin collision tracking unless hidden; the subunit is re-initialized the same
way; status effects re-applied.

The re-initialization (`transform_unit_reinitialize`):

1. `previous_unit_id` (+0xCC) = old type; `previous_hp` (+0xF2) = `hp >> 8`, 0 becomes 1.
2. The sprite is destroyed and the path freed; `initialize_unit_type` (`unit-creation.md` 3.2
   step 2) builds a new sprite and image with Init inline and steps it once, and resets: flingy
   speeds, unit-specific block (32 bytes at +0x108), shields to the new maximum, energy to a
   quarter of the maximum (shield battery 100), the flags 0x2, 0x4, 0x10000, 0x20000 and
   0x100000 from the rules, `remaining_build_time = build time` (0 becomes 1), the build hit point
   and shield gains, speed upgrade flags and speed.
3. Disabled flag cleared. **Hit points scale**: with `h = old hp >> 8` (signed),
   `n = (new max >> 8) * h`, then `n / (old max >> 8)` (signed; 1 if the old max is below 256),
   then `<< 8`; a result of 0 becomes 1 (raw). Strength recomputed.
4. Unit flag 0x1000 from the saved order's `interruptible` column (set if 0), flag 0x2000
   cleared; a landed building's `queue[current] = 0xE4`; order, state and target restored;
   buttons.

**`order_zerg_birth`**, waiting for order signal 4:

1. Clear the bit. `offset_y` applies when the type is not two-per-egg and the previous type is
   not a Cocoon (0x3B).
2. **Two units per egg** (flag 0x400: Zergling 0x25, Scourge 0x2F), `create_second_egg_unit`
   (named `clamp_unit_position_to_collision_extents`):
   1. Read the main image's landing-dust overlay offsets 0 and 1 at its current frame
      (`sprites.md` 5.2). `a = position + offset 0`, `b = position + offset 1`, each coordinate
      added as `i16`.
   2. Clamp each into the map exactly as `transform_unit` does, by this type's extents.
   3. `move_unit(egg, a)`.
   4. `create_unit(type, b, owner)`. Failure: a message, no second unit.
   5. Set the new unit's direction to 0x90 (Zergling) or 0x10 (Scourge); then
      `complete_unit_without_placement`, whose `finish_unit_pre` sets the direction again from
      the rules (Zergling 10, so 80; Scourge 0), so the first write is lost *(read; the rules
      direction is not 32, so no draw)*; then copy the egg's status effects onto it
      (`copy_and_reapply_unit_status_effects`). The copy (`copy_unit_status_effects`)
takes the death timer, every status timer, irradiate's credit, parasites,
      blind, acid spores, **the status cycle** (0x1B2, so the twin ticks in phase with its egg,
      `unit-timers.md` 3.2) and **the bullet spread index** (0x1C0); each active effect is then
      reapplied and the speed updated. If the egg was selected by the local player, the new unit
      is added to the local selection (UI). Witnessed by the scenario `egg-twin-effects`
      (irradiate, ensnare and plague on a Zergling egg).
3. Switch to the finished image (Init inline), then `complete_unit_without_placement(unit)`:
   hit points and shields to the maximum (its build time was set by the transform), direction
   from the rules, completed, counters, shown, idle order issued.
4. If `offset_y`: `y -= 7` for a type whose units.dat byte "unknown 0" is 0xC1 (Drone among Zerg
   units), else `y -= 42` for an air unit, else 0. Clamp `(x, y)` into the map as above; move if
   changed.
5. Unless the previous type is 0x3B or 0x61, apply the related hatchery's rally to the unit and
   then to the second unit.
6. `unit_begin_next_queued_or_idle_order_clearing_flag_1000` (`orders.md` 1.4).

**Supply through the egg.** At morph start the larva's `apply_b` (supply 0) is replaced by the
egg's, which uses `T`'s supply, doubled for a two-per-egg type, so the egg holds the full cost.
At hatching `transform_unit(unit, T)` removes the egg's share (the queue entry is cleared only
after the transform) and adds `T`'s (doubled while incomplete); completion halves a two-per-egg
type's share, and the second unit is created (+2) and completed (to +1). A Lurker egg holds the
Lurker's 4 after removing the Hydralisk's 2, matching the check's cost of 2.

**Lurker, Guardian and Devourer** take the same path from a Hydralisk or Mutalisk; the egg is
0x61 or 0x3B, the birth makes no position offset for the Cocoon, and neither egg type rallies.

### 1.5 Research (main 0x4B) and upgrades (main 0x4C)

Fields: timer `u16` +0x112 (shared), tech +0x114 (`u8`, 0x2C none), upgrade +0x115 (`u8`, 0x3D
none), target level +0x119 (`u8`). `start_research` sets tech, timer = techdata research time,
spends, sets the researching bit, plays 0x13. `start_upgrade` sets the upgrade, timer
`u16(time base + time factor * level)`, target level = level + 1, spends, sets the upgrading bit,
plays 0x13. Both orders run every frame.

`order_research_tech`:

1. If tech is not 0x2C: read the timer `t`, store `t - 1` (wrapping, so a finished building shows
   0xFFFF). If `t != 0` and the tech is not already researched and no cheat 0x2, return.
   Otherwise set the tech researched (1.1); notification and observer UI.
2. Animation 0x14 inline; clear the researching bit (for tech 0x2C too, a no-op); tech = 0x2C;
   a human owner then `unit_begin_next_queued_or_idle_order` (`orders.md` 1.4), a computer owner
   0x9C.

So research completes on the `T + 1`-th body after the command (the body runs in the same frame
as the command, `orders.md` 3.2).

`order_upgrade` (body):

1. If the unit is not a landed building, or the upgrade is 0x3D, go to step 3.
2. Read `t`, store `t - 1`. If `t != 0` and the player's level is below the target and no cheat
   0x2, return. Otherwise: notification (UI); if the level is still below the target and below
   the maximum (`unit_player_upgrade_below_max`), set the level to the target and run
   `player_gained_upgrade`; UI refresh.
3. Animation 0x14 inline; clear the upgrading bit; upgrade = 0x3D; target level = 0; the idle or
   0x9C order as for research.

**Details from a second reading**:

- The commands take a single live selected unit, run the requirement check, then `start_*`,
  and issue 0x4B/0x4C immediately only if `start_*` succeeded. **Resources are checked only in
  `start_*`** (`check_tech_resources` / `check_upgrade_resources`: minerals then gas, signed
  `>=`), after the requirements; a failure spends and issues nothing.
- Upgrade cost and time at the current level `L`, all `u16` wrapping: minerals
  `base + factor * L`, gas likewise, time `factor * L + base`. Spending touches only current
  minerals and gas.
- The researching and upgrading bits are per player, a bit per id (game +0x10140, 6 bytes a
  player; +0x102F0, 8 bytes a player). The requirement preambles: id bound, owner, completed,
  not disabled; research then tests availability, the researching bit and researched; upgrade
  tests `level >= max` and the upgrading bit; then the program, then the hallucination rule.
  There is no busy test in the preamble: 0xFF07 in the programs does that.
- A Brood War tech or upgrade (0x18 and up, 0x2E and up) is written on completion only in a
  Brood War game.
- **Cancel** (0x31, 0x33): single selection, completed, owned (and a building). A full refund
  at the current level, the bit cleared, the field reset with the timer 0, WorkingToIdle
  forced. **The order is not touched**: 0x4B/0x4C ends on its next body through its tail,
  forcing WorkingToIdle a second time.

Witnessed: Siege Tech (tech 5) started by a Machine Shop at Pole Star frame 7321
(`polestar-long`, exact through 7400).

**Immediate effects.** No tech has one: tech flags are read when used. Upgrades are read when
used (armor, weapon damage and range, sight, energy maximum, hangar capacity), except those
`player_gained_upgrade` applies to the owner's existing units, walking the player's
unit list in its order (`get_first_player_unit`, `unit_next_player_unit`):

| Upgrade | Units | Effect |
|---|---|---|
| 0x11 Ion Thrusters | 0x02, 0x13 | speed flag 0x10000000, `unit_update_speed` |
| 0x1A Pneumatized Carapace | 0x2A | speed |
| 0x1B Metabolic Boost | 0x25 | speed |
| 0x1C Adrenal Glands | 0x25 | cooldown flag only (`unit_set_cooldown_upgrade`), no speed update |
| 0x1D Muscular Augments | 0x26 | speed |
| 0x22 Leg Enhancements | 0x41 | speed |
| 0x25 Gravitic Drive | 0x45 | speed |
| 0x27 Gravitic Boosters | 0x54 | speed |
| 0x2A Gravitic Thrusters | 0x46 | speed |
| 0x35 Anabolic Synthesis | 0x27, 0x30 | speed |

The effects of the speed flag are `unit-timers.md` 3.7. The table is the jump table
 (byte index (unnamed) by `upgrade - 0x11`).

**What is readable of `player_gained_upgrade`.** (unnamed): the switch, which
leaves three locals: a predicate (`unit_id_matches`, or `unit_is_vulture_family` for 0x11) with
its type (`rsp+0x34`, `rsp+0x38`), a cooldown flag (`rsp+0x408`, set only for 0x1C) and a speed
flag (`rsp+0x410`, cleared only for 0x1C). The decompiler shows the cases for 0x11, 0x1A, 0x1B,
0x1C, 0x1D, 0x22 and 0x25; the others of the table were read from the jump table.
(unnamed) is anti-tamper code (an `rdtsc` gate and self-modifying jumps) and is
unreadable there. (unnamed): with a type other than 0xE4 and a predicate, walk the
owner's unit list (`get_first_player_unit`, `unit_next_player_unit`) and for each unit the
predicate accepts: the cooldown flag (`unit_set_cooldown_upgrade`, flag 0x20000000) if set; then,
if the speed flag is set, unit flag 0x10000000 and `unit_update_speed`.

**The 32-bit build reads whole** (`player_gained_upgrade`, thiscall: the unit in `ecx`,
the upgrade byte on the stack; Binary Ninja splits it). Its obfuscation
is junk bytes behind opaque branches (complementary pairs aimed at one place, or always-taken
`jno`/`jbe`/`jae` after a flag-fixing instruction), so every `rdtsc` in it is unreachable. Each
case only stores the predicate and type and jumps to the join; the join and the loop
(to (unnamed)) are straight-line code. The walk reads the player byte (+0x4C) of the function's
own unit argument, which nothing reassigns: the upgrading building's owner. The only game-state
writes are the two flags and `unit_update_speed`. The switch (index table (unnamed), jump table
(unnamed)) agrees with the table above, including the three cases the 64-bit decompiler did not
show: 0x27 → `unit_id_matches` 0x54, 0x2A → `unit_id_matches` 0x46, 0x35 → the Ultralisk-family
predicate (0x27 or 0x30, the type argument ignored). This is a static reading: the
anti-tamper code patching these bytes at run time is not excluded, and nothing suggests it.

Witness: Metabolic Boost started at Anthem frame 5869 completes at frame 7484 (`anthem-f2700`,
every frame 7470 to 7500): the six Zerglings of the upgrading player all carry flag 0x10000000
from that frame, with their Walking-measured top speeds, and nothing else differs.

### 1.6 Cancel and refunds

**`cancel_queued_unit(producer, k)`**, `k` relative to the current slot:

1. Nothing if `k > 4` or the slot is empty.
2. `k == 0` with a child in production: `cancel_unit(child)`. Otherwise, if the slot's type is
   not a building (units.dat flag 0x1), refund it in full.
3. Shift: from the canceled slot, while the slot being filled is not already 0xE4 and at most
   `4 - k` times, copy the next slot (circularly) into it (and move the AI's per-slot record);
then write 0xE4 to the last slot reached. Return 1.

The shift is read from the readable tail; the hidden span before it is assumed to
do nothing else.

**`cancel_last_queued_unit`** cancels the highest non-empty relative slot.
**`clear_build_queue`** cancels relative slots 4 down to 0 that are not empty, then
writes 0xE4 to all five and sets the current slot to 0.

**`cancel_unit(U)`**, the cancel for anything incomplete. Refused (returns 0) if `U`
is removed or dying (`unit_is_removed_or_dying`: no sprite, or order Die in **any**
state, so a building killed earlier in the frame is not refunded; witnessed `audit6-f11630` 11640),
completed, or a Guardian (0x2C), Lurker (0x67) or Devourer (0x3E). The body
(`cancel_unit_impl`; readable code):

1. Refused if `U` is a Nydus Canal (0x86) with a partner (+0x128: a canal's exit, or an exit's
   canal, so an exit under construction cannot be canceled), or a Mutalisk (0x2B) or Hydralisk
   (0x26).
2. A landed building: a Zerg one goes to `cancel_unit_construction` (
   `construction.md` 1.5.6) and returns 1. Any other refunds 75 % of its own type and continues
   at step 4.
3. Anything else (Cancel Morph, `recv_cancel_morph`: `cancel_unit` on every selected
   unit of the commanding player; witnessed for a larva Egg at frame 6231 of `tvz-long`): refused
   if `check_order_supply_available(U, 0)` fails (the order pool full or
   8 highlighted orders; `subsystems.md` gate 1). An egg (0x24, 0x3B, 0x61) refunds 100 % of its
   queue's current type, anything else 100 % of its own type. Witnessed: a Zealot in production
   canceled from its Gateway's queue (Cancel Train, slot 0), Dragon's Lair frame 10477
   (`dlair-long`).
4. A Cocoon or Lurker Egg reverts: `transform_unit` to 0x2B or 0x26, `remaining_build_time = 0`,
   `queue[current] = 0xE4`, the sprite's images replaced by the egg type's image
   (`previous_unit_id`'s flingy, sprite, image), order signal bit 4 cleared,
   animation 0x0E (SpecialState2) inline, immediate Zerg Birth (0x29). Birth then completes the
   reverted unit (no offset after a Cocoon, the Hydralisk gets none as a ground unit), with no
   rally. Returns 1. Witnessed: a Lurker Egg canceled at frame 14645 of `cocoon-f14630`, the
   Hydralisk reverting, hatching through Zerg Birth, walking off and morphing again by 14800.
5. A Nuclear Missile: its related silo's +0x128 and order state are cleared. Then, and for
   everything else, `kill_unit(U)`. Returns 1. Witnessed for the missile by the scenario
   `cancel-nuke-train` (Cancel Train on a Silo, refunded in full).

The 75 % refund is `cost * 3 / 4` per resource, minerals and gas. Witnessed through step 2 for a
Protoss building (the Cancel Construction command on a warping Pylon, `polestar-long` frame
3970).

**Refund summary.**

| What is canceled | Refund | Unit |
|---|---|---|
| queued, not started (cancel train, `clear_build_queue`, producer death) | 100 % of the type; buildings in a queue nothing | |
| unit in production (cancel train slot 0, blocked exit, producer death) | 100 % via `cancel_unit` | killed (it is hidden, so it is destroyed without a death animation, `orders.md` 1.6.1) |
| larva egg | 100 % of the queued type | killed; its counters and supply leave at death |
| cocoon, lurker egg | 100 % of the queued type | reverts to Mutalisk or Hydralisk |
| morph refused at the order for supply | 100 % (via `clear_build_queue`) | stays, returns to idle |
| Terran or Protoss incomplete building | 75 % | killed |
| research, command | 100 % | |
| research, producer dies | 75 % | |
| upgrade, command | 100 % of the current level's cost | |
| upgrade, producer dies | 75 % of it | |

**Canceling research or an upgrade by command** does not change the order. The building's next
body (the same frame) sees tech 0x2C or upgrade 0x3D, plays 0x14 a second time and goes idle.

**Producer death** (`cancel_building_activities_on_death`, from `unit_death_cleanup`), for a
landed building: cancel an add-on under construction; detach an add-on; cancel research (75 %);
cancel an upgrade (75 %); if the current queue entry is a unit type, `clear_build_queue`; Zerg
creep handling; later, a child of secondary 0x26 or 0x3F still referenced is killed.

## 2. State

Per unit, owned here:

| Field | Offset | Width |
|---|---|---|
| build queue, current slot | +0xDC, +0xE8 | `u16[5]`, `u8` |
| build hit point gain, shield gain | +0xEC, +0xEE | `u16` |
| remaining build time | +0xF0 | `u16` |
| previous hit points, previous type | +0xF2, +0xCC | `u16` |
| research or upgrade timer | +0x112 | `u16` |
| tech, upgrade, target level | +0x114, +0x115, +0x119 | `u8` |
| rally point, rally unit | +0x170, +0x178 | `i16` x 2, reference |
| secondary target (child), secondary state | +0x158, +0x146 | |

Per player: the `G` fields of 1.1. Derived and immutable: the five requirement streams and their
offset tables (baked), units.dat costs, times, supply and flags.

## 3. Ordering and RNG

### 3.1 Draws

| Source | Where | When |
|---|---|---|
| creation (0x0E, Init iscript, step, 0x0F, per `unit-creation.md` 2) | `order_train` state 0 or 1; `create_second_egg_unit` | each unit created, including the subunit of a Goliath or Siege Tank |
| iscript | animations 0x13 and 0x14 on the producer; 0x0D on eggs; 0x0E on a canceled cocoon; Init of every image `transform_unit` and `switch_construction_image` create | inline, when started |
| 0x24 | `finish_unit_pre` | a turning unit with rules direction 32 (every Terran and Protoss trained unit that turns); no Zerg unit, whose directions are fixed |
| 0x25 | `finish_unit_post` | an air unit shown for the first time in its slot (`unit-creation.md` 7); the second Zergling or Scourge before the first |
| 0x1D | Guard body | a produced unit left without a rally |

No draw in the requirement interpreters, the supply and resource checks, the queue operations,
the research and upgrade bodies, `player_gained_upgrade`'s readable code or the refunds.

### 3.2 Order within a frame

- A command's spend happens in the command phase; the order bodies run in the object step of the
  same frame. Research, upgrade and morph bodies (every-frame orders) therefore take their first
  step that frame; a training producer's secondary order likewise.
- A trained child finishes inside its producer's secondary order (pass 9 of `kernel.md` 3.2).
  `finish_unit_post` moves it from the hidden list to the active list; whether its first gate
  runs this frame depends on where it lands relative to the producer *(kernel's insertion rule)*.
- On the birth of two units the second is created, completed and shown before the first.
- `player_gained_upgrade` updates the owner's units in player-list order, during the building's
  body.

## 4. Observability

- Resources, supply (provided, used, max) and the per-type counts are read by every command
  check, the requirement programs, `order_train`'s supply retry and the morph order. The scores
  only by triggers and the end screen.
- The build queue, current slot, remaining build time and the research and upgrade timers are
  synced and appear in captures, including the timer's 0xFFFF after completion and the egg's
  countdown.
- `secondary_order_state` 1 (supply-blocked) retries every frame; the frames spent blocked are
  observable only through when creation happens.
- The requirement messages and observer hooks are UI. The error codes are UI too, except that
  the computer AI discards a spending request on some of them (`computer-ai-towns.md` 2.10).
- A blocked exit is observable as the child vanishing, a full refund and the queue advancing,
  after the source-0x24 draw of `finish_unit_pre`.

## 5. Limits and failure

- A failed `create_unit` in `order_train` leaves state 1: retried every frame.
- `cancel_unit` is refused at a full order pool or 8 highlighted orders; `cancel_queued_unit`
  then still shifts the queue, leaving an orphaned hidden child *(read; edge case)*.
- Upgrade cost and time are `u16` and wrap above 65535; no stock upgrade comes close.
- The research timer wraps to 0xFFFF on the completing body; no reader sees it before the next
  `start_research`.
- An Egg type in `order_train`'s producer test is unreachable (Zerg producers return earlier).
- Requirement ops that are "unused" in a stream have no defined result.
- A requirement offset of 0 (no record) refuses: every order, tech and upgrade without a record
  cannot be issued through the checks.

## 6. Differences from OpenBW (1.16.1)

- **No requirement interpreter in OpenBW**; replays are assumed valid. SC:R's two interpreters,
  their programs and the 6342 gate are absent.
- **Supply cap**: OpenBW uses a constant 200 supply; SC:R reads a per-race per-player max field
  and `min(provided, max)`. Signed comparisons in SC:R.
- **Train queue**: OpenBW is a vector erased at the front; SC:R a 5-slot ring with a current slot.
  The observable sequence is the same; the slot array differs in a dump.
- **Rally** is inline in `order_train` with the same rules as OpenBW's `rally_unit`.
- **Blocked exit**: both cancel and refund; SC:R goes through `cancel_queued_unit(0)`, which also
  shifts the queue.
- **`cancel_unit`**: SC:R refuses at a full order pool (`check_order_supply_available`); OpenBW
  never refuses for that reason.
- **Research and upgrade timers**: the same post-decrement test (`time-- == 0`) in both, so the
  same completion frame and the same 0xFFFF left behind.
- **Upgrade completion**: OpenBW re-applies every speed upgrade to all the player's units
  (`apply_upgrades_to_player_units`); SC:R touches only the units of the one upgrade (1.5 table),
  and for Adrenal Glands sets the cooldown flag without a speed update.
- **Zerg Birth**: both set the second unit's heading before finishing it, and in both the rules
  direction then overwrites it *(OpenBW's finish not re-read)*. OpenBW's `else` branch sets the
  egg's heading for other two-unit types, which do not exist.
- **Building morph** charges in the order body in both; SC:R queues the return-to-idle order on
  failure exactly as OpenBW does.
- **Death refunds** of research and upgrades are 75 % in SC:R (`*_on_unit_death`); OpenBW's death
  path was not compared.
- Everything else compared matches: egg types, hit point scaling, supply through the egg, the
  birth offsets (-7 for class 0xC1, -42 for air), the landing-dust positions, cancel refunds and
  the cocoon revert.

ShieldBattery: `UnstartedMorphRefusesOrders` (game logic version 8) holds a unit with a paid
morph not yet started to it (1.4). No other `LogicFix` touching production was looked for.

## 7. Design notes

- The five requirement streams are small and immutable: the engine bakes them as decoded ops
  (1.2) and interprets them (`requirements.rs`). The version gate only changes an error code for
  the stock programs, but the computer AI discards a request on some codes and not others
  (`computer-ai-towns.md` 2.10: 8 discards, 0x19 does not), so the engine keeps
  `CurrentUnitRequirement`.
- Training and morph countdowns are linear: a child's hit points and remaining time are a function
  of its creation frame, so they can be computed on read and the producer woken only at
  `creation + bt + 1` (the deadline lever in `subsystems.md`), as long as the supply-blocked
  state 1 keeps polling.
- The queue can be stored as an ordered list of up to five types; the ring and its current slot
  need reconstructing only for a full-state comparison.

## 8. Open questions

- The hidden spans of `cancel_unit_impl` and `cancel_queued_unit` are assumed to be integrity
  checks only. The cancel-train and blocked-exit witnesses (1.6 `dlair-long`, 1.3
  `noexit-f18490`) agree with that.
- A cancel of a child in production in the same frame as its timer reaches 0: the producer's body
  runs before the hidden child's `order_die`, so `step_train` may finish a unit already given Die.
- Whether a Siege Tank or Goliath trained into a blocked exit leaks its turret (the turret is
  completed only inside a successful `finish_unit`).
- `unit_can_turn` was not read; the second Zergling's lost direction write assumes Zerglings turn.
- Which caller-side tests other than `recv_train` use `== 1` versus `!= 0` on the units
  interpreter (`recv_unit_morph`, `recv_building_morph`, `check_build_command_requirements`).

## Appendix A. Decoded programs

### A.1 Extracting the streams

Source: the 64-bit SC:R executable of build 13515 (`x86_64\StarCraft.exe`, file version
1.23.10.13515). Its `.data` section starts at virtual address (unnamed) and at file offset
(unnamed) and is stored unencrypted, so `file offset = VA - (unnamed) +`. (`.text` is
encrypted on disk; only the data is needed.) A generator can also locate the section from the PE
header: section `.data`, virtual address (unnamed) from image base (unnamed), raw pointer
(unnamed).

| Stream | VA | File offset | Words | Bytes | First words (validation) | Offset table VA, entries |
|---|---|---|---|---|---|---|
| units | | | 545 | 1090 | `0000 0000 FF02 006F FF08 FF05 FFFF` |, 0xE4 |
| upgrades | | | 419 | 838 | `0000 0000 FF02 007A FF05 FF07 FF1F FFFF` | 0x3D |
| tech research | | | 159 | 318 | `0000 0000 FF02 0070 FF07 FF05 FFFF` | 0x2C |
| tech use | | | 344 | 688 | `0000 0000 FF1C FF01 FF0F` | 0x2C |
| orders | | | 658 | 1316 | `0000 0000 FF1E FFFF` | 0xBD |

Each stream is little-endian `u16` words:

1. Word 0 is 0 and is never read.
2. From word 1, records: an id word, then op words, then 0xFFFF. The next word is the next
   record's id. An id word of 0xFFFF ends the stream; the word count above includes it.
3. Offset table: for each record whose id is below the table's entry count, `offset[id] = index
   of the word after the id` (the record's first op). Every entry left unset is 0, meaning "no
   program". The game builds this lazily; a generator can precompute it. In the upgrade stream
   the records with ids 0xFF20 and 0xFF21 are level sections, not upgrades, and get no entry.
4. Bake the stream words verbatim and contiguously (0xFF1F seeks across record boundaries).

Op words, as interpreted (full semantics in 1.2): 0xFF01 Or (joins the previous and next op into
one group); 0xFF02 `X` current unit is `X`; 0xFF03 `X` has any `X` (all plus completed count);
0xFF04 `X` has add-on `X`; 0xFF05 landed; 0xFF06 lifted (generic only); 0xFF07 idle; 0xFF08 not
constructing; 0xFF09 not researching; 0xFF0A not upgrading; 0xFF0B not an SCV constructing;
0xFF0C no add-on; 0xFF0D no unit-specific link (generic); 0xFF0E hangar space; 0xFF0F the checked
tech researched (generic); 0xFF10 no nuke; 0xFF11 not burrowed; 0xFF12 not landed / 0xFF13 landed
(generic); 0xFF14 eligible right-click action; 0xFF15 can attack; 0xFF16 worker; 0xFF17 flying
building type; 0xFF18 can transport; 0xFF19 single entity; 0xFF1A subunit type; 0xFF1B has
spider mines; 0xFF1C hero; 0xFF1D has a right-click action; 0xFF1E allow hallucination; 0xFF1F
upgrade level jump; 0xFF20, 0xFF21 level section markers; 0xFF22 always fail (-1); 0xFF23 always
fail (0); 0xFF24 Brood War; 0xFF25 `X` tech `X` researched (units only); 0xFF26 burrowed; any
other word: has completed unit of that id. Ops taking an operand are 0xFF02, 0xFF03, 0xFF04 and,
in the units stream, 0xFF25. Which interpreter reads which stream, and which ops each treats as a
plain count, is the table in 1.2. A.2 lists the decoded unit, tech-research and upgrade records.

### A.2 Programs

Notation: `is X` current unit (0xFF02), `has X` completed count (plain id), `any X` (0xFF03),
`addon X` (0xFF04), `landed` 0xFF05, `idle` 0xFF07, `not-building` 0xFF08, `not-scv-building`
0xFF0B, `no-addon` 0xFF0C, `hangar` 0xFF0E, `no-nuke` 0xFF10, `unburrowed` 0xFF11, `bw` 0xFF24,
`tech X` 0xFF25, `|` Or (0xFF01), `jump` 0xFF1F, `never` 0xFF23. Groups are separated by commas.

**Units** (stream order):

| Type | Program |
|---|---|
| 0x00 Marine | is 0x6F, not-building, landed |
| 0x01 Ghost | is 0x6F, not-building, landed, has 0x75, has 0x70 |
| 0x02 Vulture | is 0x71, landed, not-building |
| 0x03 Goliath | is 0x71, landed, not-building, has 0x7B |
| 0x05 Siege Tank | is 0x71, landed, not-building, addon 0x78 |
| 0x07 SCV | is 0x6A, not-building, landed |
| 0x08 Wraith | is 0x72, not-building, landed |
| 0x09 Science Vessel | is 0x72, not-building, landed, addon 0x73, has 0x74 |
| 0x0B Dropship | is 0x72, not-building, landed, addon 0x73 |
| 0x0C Battlecruiser | is 0x72, not-building, landed, addon 0x73, has 0x76 |
| 0x20 Firebat | is 0x6F, not-building, landed, has 0x70 |
| 0x0E Nuclear Missile | is 0x6C, no-nuke, idle |
| 0x22 Medic | bw, is 0x6F, not-building, landed, has 0x70 |
| 0x3A Valkyrie | bw, is 0x72, not-building, landed, addon 0x73, has 0x7B |
| 0x25 Zergling | is 0x23, has 0x8E |
| 0x26 Hydralisk | is 0x23, has 0x87 |
| 0x27 Ultralisk | is 0x23, has 0x8C |
| 0x29 Drone | is 0x23 |
| 0x2A Overlord | is 0x23 |
| 0x2B Mutalisk | is 0x23, has 0x8D \| any 0x89 |
| 0x2C Guardian | is 0x2B, has 0x89 |
| 0x2D Queen | is 0x23, has 0x8A |
| 0x2E Defiler | is 0x23, has 0x88 |
| 0x2F Scourge | is 0x23, has 0x8D \| any 0x89 |
| 0x32 Infested Terran | is 0x82, landed |
| 0x3E Devourer | bw, is 0x2B, has 0x89 |
| 0x67 Lurker | bw, is 0x26, tech 0x20 |
| 0x40 Probe | is 0x9A, not-building |
| 0x41 Zealot | is 0xA0 |
| 0x42 Dragoon | is 0xA0, has 0xA4 |
| 0x43 High Templar | is 0xA0, has 0xA5 |
| 0x45 Shuttle | is 0x9B |
| 0x46 Scout | is 0xA7 |
| 0x47 Arbiter | is 0xA7, has 0xAA |
| 0x48 Carrier | is 0xA7, has 0xA9 |
| 0x49 Interceptor | is 0x48 \| is 0x52, hangar |
| 0x53 Reaver | is 0x9B, has 0xAB |
| 0x55 Scarab | is 0x53 \| is 0x51, hangar |
| 0x54 Observer | is 0x9B, has 0x9F |
| 0x3C Corsair | bw, is 0xA7 |
| 0x3D Dark Templar | bw, is 0xA0, has 0xA5 |
| 0x6A Command Center | is 0x07, not-scv-building |
| 0x6B Comsat Station | is 0x6A, no-addon, idle, has 0x70 |
| 0x6C Nuclear Silo | is 0x6A, no-addon, idle, has 0x75 |
| 0x6D Supply Depot, 0x6E Refinery | is 0x07, not-scv-building |
| 0x6F Barracks | is 0x07, not-scv-building, has 0x6A |
| 0x70 Academy, 0x71 Factory, 0x7D Bunker | is 0x07, not-scv-building, has 0x6F |
| 0x72 Starport, 0x7B Armory | is 0x07, not-scv-building, has 0x71 |
| 0x73 Control Tower | is 0x72, no-addon, idle |
| 0x74 Science Facility | is 0x07, not-scv-building, has 0x72 |
| 0x75 Covert Ops, 0x76 Physics Lab | is 0x74, no-addon, idle |
| 0x78 Machine Shop | is 0x71, no-addon, idle |
| 0x7A Engineering Bay | is 0x07, not-scv-building, has 0x6A |
| 0x7C Missile Turret | is 0x07, not-scv-building, has 0x7A |
| 0x83 Hatchery, 0x8F Creep Colony | is 0x29, unburrowed |
| 0x84 Lair | is 0x83, has 0x8E, idle |
| 0x85 Hive | is 0x84, has 0x8A, idle |
| 0x8E Spawning Pool, 0x8B Evolution Chamber | is 0x29, unburrowed, has 0x83 \| any 0x84 \| any 0x85 |
| 0x87 Hydralisk Den | is 0x29, unburrowed, has 0x8E |
| 0x88 Defiler Mound, 0x8C Ultralisk Cavern, 0x86 Nydus Canal | is 0x29, unburrowed, has 0x85 |
| 0x89 Greater Spire | is 0x8D, idle, has 0x85 |
| 0x8A Queen's Nest, 0x8D Spire | is 0x29, unburrowed, has 0x84 \| any 0x85 |
| 0x90 Spore Colony | is 0x8F, has 0x8B |
| 0x92 Sunken Colony | is 0x8F, has 0x8E |
| 0x95 Extractor | is 0x29 |
| 0x9A Nexus, 0x9C Pylon, 0x9D Assimilator | is 0x40 |
| 0x9B Robotics Facility, 0xA3 Citadel of Adun, 0xA7 Stargate | is 0x40, has 0xA4 |
| 0x9F Observatory, 0xAB Robotics Support Bay | is 0x40, has 0x9B |
| 0xA0 Gateway, 0xA6 Forge | is 0x40, has 0x9A |
| 0xA2 Photon Cannon | is 0x40, has 0xA6 |
| 0xA4 Cybernetics Core, 0xAC Shield Battery | is 0x40, has 0xA0 |
| 0xA5 Templar Archives | is 0x40, has 0xA3 |
| 0xA9 Fleet Beacon | is 0x40, has 0xA7 |
| 0xAA Arbiter Tribunal | is 0x40, has 0xA7, has 0xA5 |

Rows sharing a program are merged here; the stream stores one record per type, and record order
does not matter because each is reached through the offset table.

**Tech research:** Stim Packs 0x00 `is 0x70, idle, landed`; Lockdown 0x01 and Personnel Cloaking
0x0A `is 0x75, idle, landed`; Spider Mines 0x03 and Siege Mode 0x05 `is 0x78, idle, landed`; EMP
0x02 and Irradiate 0x07 `is 0x74, idle, landed`; Yamato 0x08 `is 0x76, idle, landed`; Cloaking
Field 0x09 `is 0x73, idle, landed`; Restoration 0x18 and Optical Flare 0x1E `bw, is 0x70, idle,
landed`; Burrowing 0x0B `is 0x83 | is 0x84 | is 0x85, idle`; Spawn Broodling 0x0D, Parasite 0x12,
Ensnare 0x11 `is 0x8A, idle`; Plague 0x0F, Consume 0x10 `is 0x88, idle`; Lurker Aspect 0x20 `bw,
is 0x87, has 0x84 | has 0x85, idle`; Psionic Storm 0x13, Hallucination 0x14 `is 0xA5, idle`;
Recall 0x15, Stasis 0x16 `is 0xAA, idle`; Disruption Web 0x19 `bw, is 0xA9, idle`; Mind Control
0x1B, Feedback 0x1D, Maelstrom 0x1F `bw, is 0xA5, idle`.

**Upgrades:** leveled (`..., jump` then sections 0xFF20 for level 1 to 2 and 0xFF21 for 2 to 3):
Terran Infantry Armor 0x00 and Weapons 0x07 `is 0x7A, landed, idle, jump` / `has 0x74` /
`has 0x74`; Vehicle Plating 0x01, Ship Plating 0x02, Vehicle Weapons 0x08, Ship Weapons 0x09
`is 0x7B, landed, idle, jump` / `has 0x74` / `has 0x74`; Zerg Carapace 0x03, Melee 0x0A, Missile
0x0B `is 0x8B, idle, jump` / `has 0x84 | any 0x85` / `has 0x85`; Flyer Carapace 0x04, Flyer
Attacks 0x0C `is 0x8D | is 0x89, idle, jump` / `has 0x84 | any 0x85` / `has 0x85`; Protoss Armor
0x05 and Ground Weapons 0x0D `is 0xA6, idle, jump` / `has 0xA5` / `has 0xA5`; Plating 0x06 and
Air Weapons 0x0E `is 0xA4, idle, jump` / `has 0xA9` / `has 0xA9`; Plasma Shields 0x0F `is 0xA6,
idle, jump` / `has 0xA4` / `has 0xA4`. Single level: `is B, landed, idle` for 0x10 (B 0x70),
0x11 (0x78), 0x13 (0x74), 0x14 and 0x15 (0x75), 0x16 (0x73), 0x17 (0x76); `is 0x84 | is 0x85,
idle` for 0x18, 0x19, 0x1A; `is B, idle` for 0x1B (0x8E), 0x1D and 0x1E (0x87), 0x1F (0x8A), 0x20
(0x88), 0x21 (0xA4), 0x22 (0xA3), 0x23..0x25 (0xAB), 0x26 and 0x27 (0x9F), 0x28 (0xA5), 0x29..0x2B
(0xA9), 0x2C (0xAA); 0x1C `is 0x8E, idle, has 0x85`; Brood War: 0x2F `bw, is 0xA9, idle`, 0x33
`bw, is 0x70, landed, idle`, 0x31 `bw, is 0xA5, idle`, 0x34 and 0x35 `bw, is 0x8C, idle`, 0x36
`bw, is 0x78, idle, has 0x7B`; 0x3C `never`.
