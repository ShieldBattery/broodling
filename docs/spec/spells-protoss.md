# Spells, part 2: Protoss, archons, the shield battery and the Arbiter

The application side of every Protoss spell, the two archon merges, the shield battery and the
Arbiter's initialisation. It continues `spells.md`: the cast framework (approach, range, facing,
energy, the `CastSpell` animation, the validity test) is that file's section 1 and is not repeated;
where this file needs a framework fact that `spells.md` did not yet state when this was written,
it is listed with its address in section 9 so the two can be reconciled. The per-frame side and
the removal of each status effect (status tick, expiry, overlays removed) are `unit-timers.md`;
the bullet, the explosion dispatch and the damage pipeline are `weapons.md`; this file owns what
an effect writes when it lands.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)* or *(derived)* (a consequence of read rules, not itself read). Nothing here is
witnessed yet. Addresses are for that executable; function names are the Binary Ninja database's.
Order, unit, weapon, image, sprite and tech ids are hex as the game uses them; rules values are
from `crates/broodling-rules/src/generated/`. "Raw" is the stored 1/256 fixed-point value.
"Border query" and "area query" are `unit-finder.md` 4.1 and 4.2; their result order is x-array
order and the list is complete before any callback runs.

| Effect | Order (id, handler, class) | How it lands |
|---|---|---|
| Psionic Storm | 0x8E, `order_cast_spell`, gated | bullet 0x54, behaviour 3, effect 2 (1.2) |
| Stasis Field | 0x93, `order_cast_spell`, gated | bullet 0x53, behaviour 5, effect 0xC (1.3) |
| Maelstrom | 0xBA ("Cast Shockwave"), `order_cast_spell`, gated | bullet 0x6C, behaviour 5, effect 0x16 (1.4) |
| Disruption Web | 0xB5, `order_cast_spell`, gated | bullet 0x65, behaviour 5, effect 0x11 (1.5) |
| Feedback | 0xB8, `order_feedback`, gated | directly in the body (1.6) |
| Mind Control | 0xB6, `order_mind_control`, gated | directly in the body (1.7) |
| Hallucination | 0x94, `order_hallucination`, gated | directly in the body (1.8) |
| Recall | 0x89 Teleport, `order_recall`, gated | directly in the body (1.9) |
| Archon / Dark Archon | 0x69, 0xB7, then 0x6A, every frame | 1.10 |
| Shield Battery | 0x43 (battery, gated), 0x42 and 0x5B (recharged unit, every frame), secondary 0x44 (battery) | 1.11 |
| Arbiter | 0x82, every frame | 1.12 |

## 1. Contract

### 1.1 Shared pieces

**Bullet-borne spells.** Storm, stasis, maelstrom and web are weapons fired by the caster's
`CastSpell` animation through `attack_with_weapon` (`weapons.md` 1.2). Behaviour 5 (appear on
attacker) creates a bullet at the caster with the order target as its target and makes no draw;
behaviour 3 (storm) moves the bullet to the target position (`weapons.md` 1.4). All four use the
stock script of `bullet\circle14` (iscript 292: `Wait(1)`, `SignalOrder(1)`) or the storm's own
(iscript 236: `Wait(5)` before the signal). For behaviour 5 the signal sends the bullet to
dying, which refreshes its target position from the target unit (`weapons.md` 2.2); its Death
script then waits 5 ticks before `DoMissileDamage`. So a stasis, maelstrom or web cast on a unit
lands at **where that unit was when the bullet started dying**, about five frames before the
effect *(timing derived from the scripts)*. Each handler below receives that stored position and
the bullet's parent (the caster, or null if it died in flight) and player.

**Targeted casts without a bullet** (Feedback, Mind Control, Hallucination) share
`prepare_targeted_tech_cast(unit, tech, range, error, &cost)`:

1. No order target unit: error message (UI), `unit_begin_next_queued_or_idle_order`, false.
2. `check_tech_targeting(unit, tech, target, 0xE4, target position, &error)` fails: the same.
   *(The targeting rules themselves are not read here; `commands.md` and `spells.md`.)*
3. `cost = techdata energy[tech] << 8`. Energy below it (and no cheat 0x800): status message,
   begin next, false.
4. Otherwise `spell_cast_target_movement(unit, range)`: the order target position
   becomes the target's position and the facing target that point. If the target is visible to
   the caster (`unit_can_see_order_target`) and `unit_target_in_range(unit, range)`: `stop_moving`,
   then true only when the facing target equals the caster's position or the caster's facing is
   within 5 direction units of the direction to it (`|facing - dir|` folded into 0..0x80), else
   false. Out of range or not visible: if the move-target reached state is 2, `stop_moving` and
   begin next; else move toward the target (`unit_update_move_target_unit_if_ready`, or the
   position variant with no unit); false.

The range is `units.dat sight range << 5` (`get_sight_range(unit, 1)` with blindness
ignored: 224 for the High Templar, 320 for the Dark Archon). Energy is spent by the caller only
after this returns true, so a cast that is never reached costs nothing. The effect happens in the
gated body that sees true: there is no animation and no bullet.

**`disable_unit`**, used by stasis and maelstrom (and lockdown), in order: the
subunit (only) gets disabled flag 0x400; `stop_moving(unit)`; a Ghost-family unit cancels its
nuclear strike; a Carrier-family unit recalls its interceptors (`order_carrier_interceptors_return`);
order 0x22 (Repair) or 0x46 (Drone Land) resets to state 0; if orders.dat column
`keep_target_while_disabled` is 0 for the current order, the order target unit is cleared (the
position is kept); run to idle (`unit_reset_unbreakable_iscript`, `orders.md` 1.4 step 9, iscript
inline); then UI only (the unit leaves the local client selection when that holds more than one
unit, buttons). The unit itself is disabled through its timer (`unit_is_disabled`,
`unit-timers.md` 2.1), not the flag.

### 1.2 Psionic Storm

The storm is **a bullet**, weapon 0x54: flingy 157 (`thingy\psiStorm`), behaviour 3 (persist on
target site), death time 60, effect 2 (radial splash), inner = medium = outer = 48, damage 14,
bonus 1 per level of upgrade 0x3C (nothing researches it in melee *(inferred)*, so the level is
0), damage type 4 (ignore armor), target flags 0x53 (air, ground, not building, 0x40). Its parent
is the casting High Templar, its player the caster's.

**Lifetime** (`weapons.md` 2.2). The bullet sits in state 0 until its Init script signals, five
script ticks after creation. In that bullet step (frame `F`) it enters state 4 and runs state 4
once: `t = timer` (60), `timer = t - 1`, and on every later step the same, with
`do_missile_damage` whenever `(t - 1) % 7 == 0` and death at `t == 0`. Hits therefore come at
`F + 3, F + 10, ..., F + 59`: **nine hit frames, seven apart**; at `F + 60` it starts dying
*(derived)*.

**Each hit** is `splash_full` over an area query of the bullet's sprite position `± 48`
(`weapons.md` 5.3), with these consequences for weapon 0x54:

- The caster itself is a candidate (the parent exclusion is lifted for 0x54).
- **Friendly fire**: effect 2 has no same-player filter; allies and the caster's own units are hit.
- Skipped: invincible units (so units in stasis, and the invincible types), buildings (target flag
  0x10), units not in the finder (passengers, units in production, hidden units).
- Within 48 of the unit's box (`bullet_is_within_distance_of_unit`).
- **No stacking**: a unit whose storm timer (+0x1A7) is not 0 is skipped; otherwise the timer is
  set to 1 before the damage. Since inner equals outer, every accepted unit takes the inner hit
  with divisor 1, so **burrowed units are hit**.
- Damage: `hit_unit(u, bullet, 1)` → `do_weapon_damage` (`weapons.md` 1.7) with `d = 14 << 8`:
  hallucinations take double; acid spores add `count << 8`; a defensive matrix absorbs first;
  then shields absorb with **no** plasma-shield reduction (type 4); no armor; size factor 0x100
  for sizes 1 to 3 and 0 for size 0 (then raised to 0x80 by step 9 when no shields were hit).
  Credit and the hit reaction go to the High Templar and its player.

**The storm timer** is decremented only by the unit's status tick (`unit-timers.md` 3.3 row 9),
which runs in the unit pass, before the bullet pass, every eighth frame at the unit's own phase.
A unit hit in frame `H` cannot be hit again until its next status tick after `H`. With hits seven
frames apart and ticks eight apart, exactly one of the nine hit frames is lost for a unit that is
in the storm from start to finish and had timer 0: it takes **8 hits, 112 damage** before the
pipeline's adjustments *(derived; the phase decides which hit is lost, not how many)*. Two storms
over the same unit share the one timer, so it takes at most one storm hit per status-tick window
whatever the number of storms.

A hallucination hit by a storm also dies at its next secondary-order step through the storm timer
(`order_hallucinated`, `death.md` 1.3), unless the hit killed it.

The order is 0x8E, `order_cast_spell` (`spells.md` 1.3). Witnessed: nine storms in the PvZ
(12183 to 18835), the first frame by frame from 12170 to 12260.

### 1.3 Stasis Field

Weapon 0x53 (behaviour 5, effect 0xC, flingy 172). `do_missile_damage` calls
`apply_stasis_field_at_position(target position, parent)` only if the stored target
position is not (0, 0):

1. Lone sprite 0x169 at the position, player 0; if created, sprite elevation 0x11 and its
   visibility point updated. Its Init runs inline.
2. Border query `[x - 48, y - 48, x + 48, y + 48]` (16-bit) with `stasis_field_area_callback`,
which always returns 0, so every unit found is visited in order.
3. A unit is affected unless it is the caster, invincible (this excludes units **already in
   stasis**), a building, or burrowed. Allies, the caster's own units, air units and
   hallucinations are affected.
4. `unit_apply_stasis(unit, 0x83)`: if the stasis timer was 0, a top overlay
   `0x16D + size` (`unit_overlay_size_index`, `unit-timers.md` 3.4) on the subunit or the unit,
   and invincible (flag 0x04000000) set; then `timer = max(timer, 0x83)` (u8); then
   `disable_unit` (1.1).

So the timer is 131 status ticks (1041 to 1048 frames, by phase) and a recast cannot refresh it
(the target is invincible). A hallucination in the field gets the timer and is killed by its 0x95
secondary order on its next body step. Expiry is `unit-timers.md` 3.4. Re-application after a
transformation (`unit_reapply_stasis`) zeroes the timer and calls the same function
with the old value, so the overlay and invincibility are recreated.

The callback's tests are exactly: not the caster, not invincible (`unit_is_invincible`, flag
0x04000000), not a building (`unit_is_building`: units.dat flag 1, false for ids
`>= 0xE4`), not burrowed. The position test is in `do_missile_damage` (bullet
+0x78 and +0x7A, either nonzero). `disable_unit`'s keep-target column is orders.dat column 9
(array (unnamed), two 0xC0-byte columns after column 7).
`cancel_unit_nuclear_strike` clears the ghost's and the missile's related links
only when the related unit is a Nuclear Missile. Expiry (`unit_expire_stasis`):
timer 0; if not disabled, the type's button card; `unit_clear_temporary_invincibility`
(flag 0x04000000 cleared unless the id is below 0xE4 with units.dat flag
0x20000000); `end_unit_disable_effect(0x16D, 0x16F)`.

Witnessed: `mix-long` 23303 (an Arbiter's stasis) through its expiry, exact to 27000.

### 1.4 Maelstrom

Weapon 0x6C (behaviour 5, effect 0x16). `apply_maelstrom_at_position(target position, parent)`,
only for a position other than (0, 0):

1. Lone sprite 0x202 at the position, elevation 0x11, visibility point; a sound at the caster (UI).
2. Border query `± 48` with `maelstrom_area_callback`, every unit visited.
3. **Any hallucination** found is killed (`kill_unit`) and skipped; this test comes first, so it
   applies to the caster's own and allied hallucinations, burrowed or invincible ones included.
4. Otherwise affected unless the caster, invincible (so not units in stasis), a building,
   burrowed, or not organic (units.dat organic flag).
5. `unit_apply_maelstrom(unit, 0x16)`: overlay `0x3D6 + size` on the subunit or unit
   if the timer was 0; `timer = max(timer, 0x16)`; `disable_unit`.

22 status ticks (169 to 176 frames). Unlike stasis, a recast refreshes a running maelstrom to at
least 22. `unit_reapply_maelstrom` re-adds the overlay unconditionally, then keeps
the larger of the old and current timer, then `disable_unit`.

Witnessed: a maelstrom in a legacy game frame by frame from its cast at 20424 to its expiry
at 20596 (`mael-windows`).

### 1.5 Disruption Web

Weapon 0x65 (behaviour 5, effect 0x11). `create_disruption_web_at_position(target position,
bullet player, parent)`, with no (0, 0) test:

1. Clamp the point by unit 0x69's extents (60, 40, 59, 39): `x < left` → `left`; `x >= map width -
   right` → `map width - right - 1`; `y < top` → `top`; `y >= map height - bottom - 32` → `map
   height - bottom - 33`. Signed 16-bit, the same rule as `transform_unit` (`production.md`).
2. `create_unit(0x69, x, y, player 11, skin of the caster)` (`unit-creation.md`, all its draws).
   On failure: an error message to the bullet's player (UI) and nothing else.
3. Unit flag 0x200000 (no unit collision) set; sprite elevation 0x0B;
   `complete_unit_without_placement`; `unit_shorten_death_timer(web, 0x168)`.

The web is an ordinary invincible (units.dat flag 0x20000000) player-11 unit of type 0x69 with a
360-frame death timer, counted in player 11's counters. It is killed by its timer
(`unit-timers.md` 3.2 step 10) and dies through the Die order like any unit.

**The flag** (`step_units`, `kernel.md` 3.2 passes 3 and 4; already in
`unit-timers.md` 3.9):

- Pass 3, every frame: for each active unit that is on the ground **or** already has flag 0x8000,
  clear 0x8000 on it and, for a unit that can carry units, on each of its 8 passenger slots, else
  on its subunit (`unit_clear_under_disruption_web`).
- Pass 4, only if player 11's completed count of 0x69 is not 0: for each 0x69 in player 11's unit
  list (head first), border query over the web's collision box (`unit_collision_rect`) with
  `apply_disruption_web_to_unit` (always 0): a unit in the air is skipped; otherwise
  set 0x8000 on it and on its passengers (transport) or its subunit.

Flag 0x8000 is the bit `weapons.md` and `orders.md` call "cannot attack". Only
`apply_disruption_web_to_unit` sets it, so the flag means "inside a web this frame". What it
stops, by its readers (`unit_has_cannot_attack_flag`):

- `do_attack` returns false at once, so no attack starts;
- `unit_try_stationary_attack` (Hold Position, towers, bunker guard);
- `create_bullet` refuses every weapon except 0x06, 0x20..0x22, 0x32, 0x33, 0x36, 0x38..0x3D,
  0x44, 0x45, 0x52..0x54, 0x66, 0x69..0x6C (`weapons.md` 1.4): spells, including Psionic Storm,
  Stasis and Maelstrom, still fire from inside a web;
- the Carrier move and Reaver idle bodies, the attack-target priority search, the Spider Mine's
  target search, and `step_order` step 3 for units that cannot move (`orders.md` 1.5).

Air units are never flagged: a Corsair, Arbiter or Carrier over a web attacks normally. A web
created in frame `F`'s bullet pass first flags units in `F + 1` and last in the frame its timer
kills it, 360 frames of effect *(derived)*.

Pass 4's query is `find_first_unit_in_rect_matching` (the border query) over
`unit_collision_rect(web)`; pass 3 tests `unit_is_air` and, when set, the flag, then clears the
unit and a transport's passenger slots (`transport_get_loaded_unit`) or else its subunit
((unnamed)..). Witnessed: Corsair webs in a 13515 seven-player melee from frame 13764, the first
frame by frame (`ffa7-windows`).

### 1.6 Feedback

`order_feedback`, gated, caster a Dark Archon:

1. No target, or the target is not a non-hallucinated spellcaster
   (`unit_is_non_hallucinated_spellcaster`: units.dat flag 0x200000 and unit flag 0x40000000
   clear): begin next. **A hallucinated spellcaster is refused here**, so the body's later
   hallucination branch (lone sprite, spend, `kill_unit`) is unreachable.
2. `prepare_targeted_tech_cast(unit, 0x1D, sight << 5, 0x532, &cost)` (1.1); false: return.
3. `e` = the target's energy (u16 raw). If `e == 0`: nothing, **no energy spent**; begin next.
4. Otherwise `do_weapon_damage(target, e, weapon 0x6A, divisor 1, direction 1, attacker = caster,
   player = caster's)` (`weapons.md` 1.7): the raw energy is the 24.8 damage, so **1 hp per point
   of energy**, type 4 (ignore armor: shields absorb first with no plasma reduction, no armor),
   through matrix and acid spores, with the hit reaction and kill credit. Then target energy = 0,
   caster energy `-= 50 << 8`, a sound (UI).
5. Target now removed or dying: lone sprite `0x1F4 + size` above it
   (`create_lone_sprite_above_unit`: at its position, elevation + 1, visibility
   point). Alive: top overlay image `0x3D3 + size` on its subunit or itself.
6. Begin next.

### 1.7 Mind Control

`order_mind_control`, gated:

1. No target, or the target already has the caster's owner: begin next.
2. `prepare_targeted_tech_cast(unit, 0x1B, sight << 5, 0x52E, &cost)`; false: return.
3. A hallucinated target: `kill_unit(target)`.
4. Otherwise: top overlay image `0x3CD + size` on its subunit or itself; `give_unit(target,
   caster's player)` (below); a Dark Archon (0x3F) target's energy = 0; then
   `unit_begin_next_queued_or_idle_order(target)`.
5. In both cases: **caster's shields = 0** (raw), caster energy `-= 150 << 8`, a sound, begin
   next.

The 32-bit body agrees, including a second, unreachable hallucination test after the
overlay. `give_unit` hands passengers and hangar children over through a predicate
that is `set_unit_player` returning 0, so the walks never stop early and children get
`set_unit_player`, not `give_unit`. `any_linked_child_matches_predicate` walks the
inside list (head +0x108, count +0x118), then the outside list (+0x110, +0x119), by count.
`set_unit_player` for a playing player only adds `apply_to_unit_and_subunit_chain` (
the sprite player of the unit and its subunit chain, marking each image for redraw) to the
player 11 path. Witnessed: `tvp-long` 28939, a Mind Control on an SCV, exact to 36300 (the end
of the capture). No replay of the corpus issues order 0xB8 (Mind Control appears in two,
Maelstrom in one); Feedback is witnessed by the scenario `feedback` (`docs/scenarios.md`): a Dark
Archon's cast on a Science Vessel with 100 energy, frame by frame. Its energy read is the whole u16
(`unit_energy_fraction` is `movzx eax, word [rcx+0xE6]`).

**`give_unit`** (the trigger Give Units path) does nothing, silently, for a hallucination, a
mineral field or geyser, a hangar child (Interceptor, Scarab), an add-on, or a unit already owned
by the player; a refusal still costs the energy, shows the overlay and zeroes the caster's shields
*(whether `check_tech_targeting` already refuses these targets is not read)*. Otherwise, in order:

1. A completed gas building gives its hidden worker first (`find_hidden_worker_targeting_unit`).
2. `set_unit_player(target, q)` (`death.md` 1.8): techs and upgrade levels the target's type uses
   pass to `q`, selections, counters and **supply** move to `q`, the unit moves to the head of
   `q`'s unit list, stale weapon targets on it are cleared, speed and upgrade flags re-applied,
   and the human idle order is issued immediately unless it is inside a transport.
3. A unit that can carry units: every passenger gets `set_unit_player` (they keep their orders:
   step 9 of `set_unit_player` stops at unit flag 0x40).
4. A hangar user: every linked hangar child gets `set_unit_player` (`any_linked_child_matches_predicate`;
   which of the inside and outside lists it walks is not read).
5. A landed building (not reachable by Mind Control in practice): its add-on, its add-on under
   construction and its Nydus partner too.

So the target's orders end as: queue cut back by the immediate idle issue, the idle order
activated, then begin next, which with the now empty queue issues the return-to-idle order
immediately a second time.

### 1.8 Hallucination

`order_hallucination`, gated, caster a High Templar:

1. `prepare_targeted_tech_cast(unit, 0x14, sight << 5, 0x383, &cost)`; false: return.
2. Twice, stopping at the first failure:
   1. `create_hallucination_copy(target, caster's player)`: `create_unit(target type,
      target position, caster's player, target's skin)` (all creation draws, `unit-creation.md`);
      failure: message, stop. Then `initialize_new_hallucination`, for the unit and
      then each subunit (stopping after a subunit type): all-units counter −1; buttons; unit flags
      `|= 0x40000001` (hallucination **and completed**, with no `finish_unit`); hp = units.dat
      maximum; both counters +1 (skipped for hallucinations, so it leaves every count, supply
      included); issue immediately the units.dat human idle order; local draw mode (UI); strength
      (AI); secondary order 0x95 if changed. Then the death timer is shortened to 1350 (0x546,
      `unit_get_default_death_timer`) on the top unit only. A Reaver (0x53) or Warbringer (0x51)
      copy then gets, for each Scarab in the target's inside hangar list and then its outside
      list (by their stored counts), a hallucinated Scarab copy (same function, recursively)
      whose parent is the copy, added with `add_fighter_to_hangar`. **A hallucinated Carrier gets
      no Interceptors** (`unit_is_reaver_family` is 0x51 or 0x53 only). Last,
      `add_ai_to_trained_unit(copy, copy)` for every type: a computer's copy takes AI as a unit it
      trained (`computer-ai-spells.md` 5); a human's, nothing. Witnessed by the scenario
      `hallucination-reaver` (a Scarab in flight copied too; the copies' Scarabs hit for 0).
      A map unit placed hallucinated is not a copy: `mark_unit_and_children_hallucinated` marks
      a Reaver's own Scarabs and kills a Carrier's Interceptors (`map-init.md` 3.8 step 6).
   2. Near-point search (`placement.md` 1.4) from the copy's position (the target's), default
      bounds, **no fallback**. Failure: `destroy_unit(copy)` and stop.
   3. `move_unit` to the point.
   4. If the copy can turn (unit flag 0x10000): `i = rand_between(0, 32, source 0x1E)` =
      `(rand * 33) >> 15`, so 0..=32; every image of its sprite takes direction index `i` (32
      draws frame 0 flipped); the flingy direction becomes `(i << 3) & 0xFF`.
   5. `show_unit` (`placement.md` 1.10).
3. Caster energy `-= 100 << 8` **whether or not any copy was made**; a sound (UI); a top overlay
   image 0x221 on the target's subunit or the target; begin next.

What a copy has: the target's type, owner = caster's, full hp, the shields and energy any new
unit gets (`unit-creation.md`; energy does not regenerate for hallucinations), no status effects,
no kills, the units.dat initial facing (or the drawn one), 1350 frames of life. Nothing else is
copied from the original. What kills it is `death.md` 1.3 (any status effect, the storm timer,
Maelstrom, Mind Control); its damage rules are `weapons.md` 1.7 step 3 and 1.8.

The placement search is `find_unit_placement_near_point(copy, origin, out, no bounds, 0, 0)`;
step 4 is `sprite_set_images_direction_index` then `flingy_set_direction(copy, i << 3)`; the idle
order is units.dat's human AI idle order. Witnessed: Hallucinations of Medics in a 13515
three-player melee from frame 10786, frame by frame through the copies' placement.

### 1.9 Recall (0x89, Teleport)

`order_recall`, gated (the body runs only on the caster's order gate, every 9
frames when left alone, `orders.md` 1.5):

**State 0** (any state but 1):

1. Energy below `techdata energy[0x15] << 8` (150): status message (UI), begin next.
2. Spend it. A target unit: the order target position becomes its position.
3. Lone sprite 0x17B at that position, elevation = caster's sprite elevation + 1, visibility
   point.
4. **Draw source 0x11**, always, for the sound choice (UI).
5. Order timer = 0x16 (22), state 1.

**State 1**, on a gate with order timer 0 (the timer counts every frame in the timer step, so the
teleport happens on the third gate after the cast, **27 frames** later for an undisturbed gate
*(derived)*):

1. A scratch flag = 0.
2. Border query `[tx - 64, ty - 64, tx + 64, ty + 64]` around the stored target position with
   `recall_area_callback` (always 0). A unit is taken if it is not hidden, has the
   caster's owner, is not a building, not invincible (**units in stasis stay**), not burrowed, not
   0x23 Larva, 0x24 Egg or 0x61 Lurker Egg, not a hallucination, and is not the caster. Disabled
   units (lockdown, maelstrom) are taken. Units inside a transport travel inside it (they are not
   in the finder).
3. Each taken unit, in query order, `move_unit_to_unit_position(unit, caster)`:
   1. Save its position; `move_unit` to the **caster's current position**; near-point search from
      there, default bounds, no fallback (`placement.md` 1.4). Failure: `move_unit` back and skip
      the unit (it is not counted).
   2. `remove_references(unit, include_hidden = 0)` (active units' order, secondary, move,
      related, previous-attacker and irradiator references to it cleared, their queued orders
      targeting it removed, worker and rally links; `death.md` 1.4); bullets' references to it
      cleared (`weapons.md` 2.3); `end_collision_tracking`; `reset_unit_movement`.
   3. Its own order target unit = null; `move_unit` to the found point; a subunit takes its exact
      position.
   4. `reveal_unit_area`, `update_unit_visibility`, `begin_collision_tracking`,
      `reset_unit_movement` on it and its subunit.
   5. Unless it is a Cocoon (0x3B): issue immediately its units.dat return-to-idle order.
   6. Lone sprite 0x17B at the point, elevation = the unit's + 1, visibility point.
   7. A Ghost-family unit cancels its nuclear strike (`cancel_unit_nuclear_strike`).
   8. Scratch flag = 1.
   Later units are placed with the earlier ones already at the destination.
4. If any unit moved: **draw source 0x12** (sound, UI).
5. Begin next.

The callback and `move_unit_to_unit_position` were re-read: the
hidden-unit branch of the latter (unhide, relink onto the active list) is unreachable from
Recall, since hidden units are skipped. State 1 with the order timer nonzero does nothing.
Witnessed: `mix-long` 37003 (cast) and its teleport, exact to 37600.

### 1.10 Archon and Dark Archon merges (0x69, 0xB7, 0x6A)

Witnessed for the Dark Archon on `anthem-long` (Merge Dark Archon at frame 12363; exact through
13300): the pairing, the approach, the merge with the cloaked Dark Templar's draw state carried
into the new sprite (`production.md` 1.4, `transform_unit`) and then decloaked, the partner's
removal, and the summon through to its idle order. The Archon's summon is witnessed by
`nydus-f27150` (frame 27151, every frame) and in the whole games that reach one.

The pairing and the two immediate orders are `commands.md` 4.11. Both bodies run every frame.
`order_archon_warp` (High Templar, 0x69) and `order_dark_archon_meld` (
Dark Templar, 0xB7) differ only in the order id, the distances, the new type and the Dark Archon
extras:

| | Archon | Dark Archon |
|---|---|---|
| order checked on the partner | 0x69 | 0xB7 |
| merge when `d <=` | 2 | 20 |
| midpoint approach when `d <=` | 10 | 19 |
| new type | 0x44 | 0x3F |
| extras | | `decloak_unit` (sound) before the animation; energy = 0x3200 (50) after it |

Each frame, for unit `U` with partner `P` = its order target unit:

1. `P` null, of another owner, not in the same order, or not targeting `U`:
   `stop_moving_and_reset_target_waypoint`, begin next.
2. If `U` has the ground-unit flag (0x100000) and is within `(U.next_speed * 2) >> 8`
   (arithmetic) of `P` (`unit_is_within_distance_of_unit`, box gap): clear the flag (it stops
   colliding) and **prepend 0x96 Reset Collision** to its queue (not activated).
3. `d = approximate_distance(U position, P position)` (sprite positions).
4. **Merge** (`d` within the merge distance):
   1. `unit_merge_status_effects(U, P)`: matrix absorb, matrix, stim, ensnare,
      lockdown, maelstrom, stasis and plague timers each the larger of the two; irradiate the
      larger, taking `P`'s irradiated-by and irradiate player when `P`'s is larger; parasite and
      blind masks OR-ed; acid spore count and all nine spore timers **copied from `P`**. The storm
      timer and the status cycle are `U`'s own.
   2. `transform_unit(U, new type)` (`production.md`): same slot, owner, position (clamped),
      order and target; new sprite (Init inline); **shields full** (350 or 200), energy reset
      by `initialize_unit_type`, **hp scaled from `U` alone**: `((new max >> 8) * (U.hp >> 8)) /
      (old max >> 8)`, then `<< 8`, 0 becomes 1 raw (High Templar 40 → Archon 10: `h / 4`; Dark
      Templar 80 → Dark Archon 25: `25 h / 80`); remaining build time = 300; counters: −1 old
      type, +1 new type for `U`; status overlays re-added for the merged timers.
   3. (Dark Archon: `decloak_unit`.) Sprite flag 0x80 cleared; animation 0x0D (SpecialState1)
      started inline (iscript 147 for the Archon: a sound and a frame loop, no no-break).
   4. Buttons (UI). `U.kills += P.kills` (+0xD3, **u8, wrapping**).
   5. (Dark Archon: energy = 0x3200.)
   6. `kill_unit_without_death_animation(P)`: order flag 4, so `P` is hidden and destroyed by its
      Die order with no death animation and no lone sprite (`orders.md` 1.6.1 steps 1 and 4); its
      death cleanup removes it from selections and the counters (−1 of the templar type; supply
      net unchanged in stock data: 2 + 2 → 4).
   7. Unit flag 0x20000 (can move) cleared; `reset_unit_movement`.
   8. Issue immediately 0x6A (Completing Archon Summon).
5. Otherwise, if the order state is not 0 and the move-target reached state is 2:
   `stop_moving_and_reset_target_waypoint`, begin next. Else state 1 and, when the move-target
   timer allows (`unit_update_move_target_position_if_ready`), move toward the midpoint
   `((Ux + Px) / 2, (Uy + Py) / 2)` (signed, toward zero, 16-bit) when `d` is within the midpoint
   distance, else toward `P`'s position.

**Which unit survives**: the first of the pair whose body sees `d` within the merge distance.
Both test the same symmetric distance on positions fixed since the movement pass, so it is the one
**earlier in the active list** *(derived)*. Whatever else either had queued: `U` keeps its queue
(the immediate issue only trims interruptible tail orders), `P`'s dies with it.

**Activation after the merge** *(derived from `orders.md` 1.3 and 1.4)*: step 2 has always put
0x96 at the head of `U`'s queue (a colliding approach must pass through it), and 0x96 is not
interruptible, so the immediate issue leaves `[0x96, 0x6A]` and activates **Reset Collision
first**. Its body runs the next frame (restoring the ground flag and the rules elevation, `orders.md`
1.6.7) and activates 0x6A, whose body first runs the frame after. OpenBW does the same.

**`order_archon_summon`** (0x6A):

- State 0: `step_remaining_build_time` (returns true if the remaining time is
  already 0, else subtracts 1, or 16 under the single-player cheat); while false, nothing. When
  true: sprite flag 0x80 cleared, animation 0 (Init) inline, state 1. So 300 decrements, then the
  Init on the 301st body. During state 0 a Dark Archon's energy cap is 50 (`unit-timers.md` 3.5),
  so its energy stays at 50.
- State 1: on order signal bit 4 (the Init script's `SignalOrder(4)`, after its eight two-tick
  frames, inside a no-break section it ends right after): unit flag 0x20000 set, the bit
  cleared, `reset_unit_movement`, buttons and notifications (UI), **queue** the human idle order
  (`clear` false), `unit_begin_next_queued_or_idle_order_clearing_flag_1000`.

### 1.11 Shield Battery

**Who may be recharged** (`can_shield_battery_recharge(target, battery)`): same owner
as the battery; the type has shields; completed; can move (flag 0x20000); not a landed building;
race Protoss; shields below `units.dat shields << 8`; the battery completed, with energy not 0 and
not disabled; the target not a hangar child (no Interceptors). Hallucinations are **not**
excluded. (A computer-AI target is also refused while in 0x42 or 0x60 or with 0x42 queued first.)

**0x43, the battery's order** (`order_recharge_shields_area` →
`process_shield_battery_recharge_order`), gated: battery secondary order = 0x44 if it
is not already. If the order has a target unit that qualifies: issue it Follow (0x31) on the
battery immediately. Otherwise border query `± 128` around the order target position; every
qualifying unit, in query order, gets Follow on the battery immediately. Begin next (battery).
Follow's state 0 turns into 0x42 on a qualifying battery (`combat-orders.md`, Follow).

**0x42, the recharged unit** (`order_recharge_shields_unit`), every frame. First: if
the battery is gone, has energy 0 or is disabled, begin next. Then by state:

- 0: `set_unit_move_target_unit(unit, battery)`; on success state 1 (else retried next frame).
- 1: move-target reached state 1 → stop and go to 2; another nonzero state → begin next; 0 →
  if within 128 of the battery (box gap) stop and go to 2, else wait. "Stop" is
  `stop_moving_and_reset_target_waypoint`.
- 2: battery secondary 0x44 if changed; overlay image `0x170 + size` **above the unit's main
  image** (`unit_add_overlay_above_main_image`, on the unit itself); **prepend 0x5B**; state 3;
  continue.
- 3, every frame: if the battery's order target unit is null it becomes this unit. Then

  ```
  gap  = (units.dat shields << 8) - shields          (i32)
  gain = gap < 0x500 ? gap : 0x500                    5 shields per frame
  cost = gap < 0x500 ? gap / 2 : 0x280                signed, toward zero
  if cost > battery energy: cost = energy; gain = energy * 2
  shields = min(shields + gain, max << 8);  battery energy -= cost
  ```

  When shields reach the maximum or the battery's energy is 0: if the battery's target is this
  unit it becomes null; begin next.

So 2 shield points per energy point, 5 per frame. Several units can recharge from one battery at
once; each pays from the same energy in list order.

**0x5B** (`order_harvest_interrupted_shield_recharge`, every frame, not
interruptible): free the first image 0x170..0x172 on the unit's own sprite; with an empty queue
queue the return-to-idle order; `unit_begin_next_queued_or_idle_order_clearing_flag_1000`.
Because it is not interruptible, a new order given during the recharge is appended behind it and
0x5B runs first, so the overlay is always removed. It is not a gathering order and not a worker
path; `gathering.md`'s description of it is this.

**0x44, the battery's secondary** (`order_shield_battery`, every frame while not
disabled): state 0: with an order target unit, animation 0x13 (Working) inline, state 1. State 1:
target null → state 2; target's order not 0x42 → target = null, state 2. State 2: target null →
animation 0x14 (WorkingToIdle) inline, state 0; else state 1. The battery's order target field
thus names one unit being recharged, for the animation only.

Built in `orders/battery.rs`. Witnessed, chained from game start and step by step:
`taucross-f6795` (a 1.16 PvP: 0x43 on the ground at 6807, the area query sending two Dragoons,
both recharged at once from one battery's energy and finishing at 6815 and 6823, the overlays,
0x5B and the battery's Working animations) and `nostalgia-f7660` (a 1.18–1.20 PvP: 0x43 with a
qualifying target unit at 7673 and 7829, Follow turning into 0x42, through to the end of each
recharge). And `battery-f6570` (a 1.09 PvP: a recharge cut off by the battery running dry at
6585) and `battery-f5500` (the same game: an order given during a recharge, which runs after
0x5B at 5513). A battery disabled during a recharge, which no corpus replay shows, is witnessed
by the scenario `battery-disabled` (`docs/scenarios.md`): its Pylon killed mid-recharge, the
battery loses power, and the Archon it recharged leaves on its next run. Not witnessed: a
computer-owned target (out of scope).

### 1.12 Arbiter initialisation (0x82)

`order_init_arbiter`, every frame, as `unit-modes.md` 1.15: with an empty queue
issue immediately the Arbiter's return-to-idle order; a non-hallucination gets secondary 0x83
(cloaking field) if changed; `unit_begin_next_queued_or_idle_order_clearing_flag_1000`. Nothing
else is set up. Stasis and Recall are 1.3 and 1.9; the field is `unit-modes.md` 1.15.

### 1.13 Other rows

| Unit | Order or piece | Where |
|---|---|---|
| High Templar | 0x8E storm, 0x94 hallucination, 0x69 merge | 1.2, 1.8, 1.10 |
| Dark Templar | 0xB7 merge | 1.10 |
| Dark Archon | 0xBA maelstrom, 0xB6 mind control, 0xB8 feedback; energy cap 50 while summoning | 1.4, 1.7, 1.6; `unit-timers.md` 3.5 |
| Corsair | 0xB5 web; Neutron Flare (weapon 0x64) air splash, effect 0x18 | 1.5; `weapons.md` 5.3 |
| Arbiter | 0x89 recall, 0x93 stasis, 0x82 init, secondary 0x83 field | 1.9, 1.3, 1.12; `unit-modes.md` 1.15 |
| Shield Battery | 0x43, secondary 0x44 | 1.11 |
| any | 0x8A Teleport to Location: no body (`orders.md` 1.9) | |

## 2. State

Per unit, written here:

| Field | Offset | Writers here |
|---|---|---|
| storm timer | +0x1A7 (u8) | storm splash sets 1 |
| stasis, maelstrom timers | +0x1A5, +0x1B4 (u8) | 1.3, 1.4 (max) |
| unit flags | +0x140 | 0x8000 web (per frame), 0x04000000 stasis, 0x200000 web unit, 0x40000001 hallucination, 0x20000 merge/summon, 0x100000 merge approach |
| energy | +0xE6 | spends; feedback target 0; MC'd Dark Archon 0; Dark Archon 50 |
| shields | +0x88 | MC caster 0; battery gain |
| kills | +0xD3 (u8) | archon merge (wrapping add) |
| death timer | +0x19C | web 360, hallucination 1350 |
| order timer | +0x70 | recall 22 |
| remaining build time | (`production.md`) | archon summon countdown, set to 300 by `transform_unit` |
| battery's order target unit | +0x80 | the unit being recharged (animation only) |

Per game: the recall scratch flag is scratch. A storm is an ordinary bullet; a web
an ordinary unit.

## 3. Ordering and RNG

| Source | Where | When |
|---|---|---|
| 0x31 | `order_cast_spell` | spell cooldown jitter at each cast start (storm, stasis, maelstrom, web; framework) |
| 0x11 | `order_recall` | every recall cast that has the energy |
| 0x12 | `order_recall` | recall teleport that moved at least one unit |
| 0x1E | `order_hallucination` | each placed copy that can turn, after its creation and placement |
| creation | `create_unit` | the web; each hallucination copy and each hallucinated Scarab, in creation order (`unit-creation.md`) |
| iscript | lone sprites 0x169, 0x202, 0x17B, 0x1F4..; overlays 0x16D.., 0x3D6.., 0x3CD.., 0x3D3.., 0x221, 0x170..; transform sprite Init, SpecialState1 and Init of the archon; battery Working animations; run to idle in `disable_unit` and every immediate issue | as the scripts dictate |
| damage | feedback and storm hits through `do_weapon_damage` | shield-hit overlays; flame draws (source 8) cannot occur (no buildings) |

No draw was seen in the stasis, maelstrom or web handlers, `disable_unit` itself, Mind Control's
own body, `give_unit`, the archon bodies, the battery bodies or `order_init_arbiter`. Behaviour 3
and 5 bullets make no miss or spin draw.

**Order within a frame.**

- Storm hits land in the bullet pass, after every unit's timers: a storm timer cleared by a status
  tick in frame `H` lets a hit in `H` through.
- Stasis, maelstrom and web effects land in the bullet pass at `DoMissileDamage`. Units disabled
  there are seen as disabled from the next unit step; the web flags first in the next frame.
- Recall and the targeted casts act inside the caster's gated body; the merge inside the first
  partner's every-frame body.
- Hallucinations killed by maelstrom or Mind Control enter Die at once (`kill_unit`); those given
  a stasis or storm timer die at their own next secondary-order step (active list only).

## 4. Observability

- **Storm**: the bullet's timer and the per-unit storm timers decide every hit; nothing else reads
  them. A unit's storm timer is read only by storm splash and `order_hallucinated`.
- **Stasis / maelstrom timers**: read as "disabled" everywhere (`unit-timers.md` 4); stasis also
  through the invincible flag (targeting, splash, recall, mind control filters).
- **Flag 0x8000**: true only between pass 4 and the next frame's pass 3; every reader is in the
  frame's body or bullet pass. It can be derived on demand from the set of live webs, provided
  the derived answer equals "in a web's collision box at pass 4 of this frame".
- **Battery energy and shields**: read by recharging every frame; closed forms
  (`unit-timers.md` 4) break at each recharge frame.
- **Archon summon countdown**: read only by 0x6A's state 0; a pure countdown to the Init.
- **Hallucination copies** are full units: slots, finder entries, list positions and creation
  draws are all observable.

## 5. Limits and failure

- Storm, stasis, maelstrom and web bullets can be refused by the bullet pool (`weapons.md` 1.4);
  the energy was already spent by the framework.
- The web is refused by a full unit pool: no web, a message, energy already spent.
- A hallucination copy is refused by the unit pool or by placement; the second copy is not
  attempted after a failure, and the energy is spent anyway.
- A recalled unit with no place near the caster stays where it was.
- Lone sprites and overlays fail silently on a full pool.
- A Dark Archon's or Archon's kill count wraps at 256 on merge.
- Units carried by an air transport keep flag 0x8000 from before they were loaded until they are
  unloaded (pass 3 clears only through ground or already-flagged transports) *(derived)*.

## 6. Differences from OpenBW (1.16.1)

- **Feedback visuals**: SC:R puts the hit overlay (0x3D3 + size) on the **target** and the death
  sprite (0x1F4 + size) above the **target**; OpenBW puts both on the caster. Image and sprite
  slots differ in location only.
- **Mind Control** goes through `give_unit`, which refuses hangar children, add-ons, resources and
  hallucinations, and gives a gas building's hidden worker; OpenBW calls `trigger_give_unit_to`
  (not compared in detail).
- **Recall** clears the recalled unit's own order target unit, removes queued orders that target
  it (`remove_references`), and calls `cancel_unit_nuclear_strike` for Ghosts; OpenBW clears the
  ghost-missile link by hand and its `remove_target_references` was not compared. The filter,
  area, placement and draws (0x11, 0x12) match.
- **Hallucination**: the direction draw has source 0x1E (OpenBW 32; source ids are debug only).
  OpenBW adds every hallucinated Scarab to the inside list; SC:R uses `add_fighter_to_hangar`
  (not read). Both give hallucinated Carriers no Interceptors.
- **Disruption web pass**: SC:R clears the flag on every ground unit each frame; OpenBW only while
  its count of flagged units is nonzero. Same result *(inferred)*.
- Stasis, maelstrom, storm splash, the archon bodies (including the Reset Collision ordering),
  the summon and the shield battery arithmetic match OpenBW's structure.
- **ShieldBattery** `LogicFix`: not looked for.

## 7. Design notes

- A storm is a bullet with a 60-step life; nothing about it needs a special structure. The
  storm-timer rule is the whole no-stacking contract: keep the per-unit byte and the tick phase.
- Webs are rare and short-lived: compute flag 0x8000 by testing a unit against the live webs when
  a reader asks, or keep a per-frame bitmap rebuilt only while a web exists.
- Recall, hallucination and the merges are rare one-shot events; implement them literally, in
  the order given, since each interleaves placement, list and RNG effects.

## 8. Open questions

- Not yet read: `check_tech_targeting` (which units each targeted spell accepts);
  `add_fighter_to_hangar` and `any_linked_child_matches_predicate` (hallucinated scarabs, MC'd
  hangar children); `cancel_unit_nuclear_strike`; `remove_worker_from_resource_gathering` under
  `include_hidden = 0`; `decloak_unit` on a fresh Dark Archon; `show_unit` and its draws for
  hallucinations; the targeting of 0x43 from a right-click (`order_right_click`).
- Whether Init and Death scripts of the lone sprites and overlays above draw from the RNG (the
  same question as `unit-timers.md` 8).
- Witnesses wanted: a full storm on an idle unit (8 hits, which one lost by phase); two
  overlapping storms; stasis and maelstrom durations; a recall's 27-frame delay and placement
  order; an archon merge's survivor, hp and the Reset Collision frame; hallucination slots and
  direction draws; a recharge's per-frame shields and energy.

## 9. Framework

The cast framework lives in `spells.md` section 1: `order_cast_spell` and its energy, cooldown
and animation (1.3), the validity test with every `check_tech_targeting` branch, Protoss ones
included (1.4), the cast animations (1.5), mid-cast events (1.6), `prepare_targeted_tech_cast` and
`spell_cast_target_movement` (1.7) and `disable_unit` (1.8). Section 1.1 here restates the last
two for convenience; `spells.md` is the reference if they ever differ.

## 10. Amendments made elsewhere

- `death.md` 1.3: the archon merge does not set unit flag 0x80000000.
- `orders.md` 1.5 step 3, 1.6.4, 1.8: the immobile-and-0x8000 test is met only inside a web, so
  idle buildings do not cycle their order timer. A scan of the executable for immediate writes of
  bit 0x8000 to unit +0x140 finds only `unit_set_under_disruption_web`.
- `gathering.md` 1.1 (0x5B), `kernel.md` 3.2 passes 3 and 4.
