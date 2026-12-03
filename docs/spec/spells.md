# Spells: the cast framework and the Terran and Zerg abilities

This spec owns the **application** side of every spell and ability: how a caster's order gets it
into range, when energy is paid, what the effect writes when it lands, which units it reaches,
and what it creates. The per-frame side and the removal of every status effect (timers, the status
tick, overlay removal, periodic damage) is `unit-timers.md`; bullets, the miss roll and the
explosion dispatch are `weapons.md`; the CastSpell iscript opcode is `iscript.md` 5.6; the queue,
activation and the gate are `orders.md`. Section 1 is the framework shared by every spell, then
one subsection per ability. The Protoss spells are `spells-protoss.md` (section 4 points into
it).

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*. Nothing here is witnessed yet. Addresses are for that executable; function names are
the Binary Ninja database's. Order, unit, image, weapon, tech and flag ids are hex as the game
uses them. Raw hit points, shields and energy are 1/256 units. Scope: melee, human players. Paths
taken only by computer-owned units (`unit->ai` set) are named, not specified. Several functions
here carry `rdtsc`-gated integrity checks (`check_tech_targeting`, `unit_spend_energy`,
`spell_cast_target_movement`); they touch no simulation state and are left out.

## 1. Contract

### 1.1 The rules behind each cast

From `orders.dat` (`crates/broodling-rules/src/generated/orders.rs`), `weapons.dat` and
`techdata.dat`. "WT" is the orders.dat `use_weapon_targeting` column (OpenBW `targets_enemies`):
when it is 1 the validity test is the weapon's target flags, otherwise the tech's. Energy is the
techdata cost; the order charges `cost << 8` raw. Range is `weapons.dat` max range in pixels
(`get_attack_range`, `combat-orders.md` 1.1; no stock bonus applies to these weapons). Behaviour
and effect are `weapons.md` 1.4 and 5.2.

| Order | Body | Tech | Energy | WT | Weapon | Range | Behaviour | Effect | Section |
|---|---|---|---|---|---|---|---|---|---|
| 0x71 Fire Yamato Gun | `order_cast_spell` | 0x08 | 150 | 1 | 0x1E, flags 0x03 | 320 | 0 fly | 0xF yamato | 2.7 |
| 0x73 Magna Pulse (Lockdown) | `order_cast_spell` | 0x01 | 100 | 1 | 0x20, flags 0x17 | 256 | 1 follow | 4 lockdown | 2.5 |
| 0x77 Dark Swarm | `order_cast_spell` | 0x0E | 100 | 0 | 0x3B | 288 | 5 on attacker | 0xD | 3.1 |
| 0x78 Cast Parasite | `order_cast_spell` | 0x12 | 75 | 1 | 0x38, flags 0x13 | 384 | 1 follow | 6 | 3.5 |
| 0x79 Summon Broodlings | `order_cast_spell` | 0x0D | 150 | 1 | 0x39, flags 0xB2 | 288 | 1 follow | 7 | 3.6 |
| 0x7A EMP Shockwave | `order_cast_spell` | 0x02 | 100 | 0 | 0x21 | 256 | 0 fly | 8 | 2.6 |
| 0x8D Defensive Matrix | `order_defensive_matrix` | 0x06 | 100 | 0 | none | sight range × 32 | no bullet | none | 2.4 |
| 0x8F Irradiate | `order_cast_spell` | 0x07 | 75 | 0 | 0x22 | 288 | 2 on target unit | 9 | 2.3 |
| 0x90 Plague | `order_cast_spell` | 0x0F | 150 | 0 | 0x3C | 288 | 4 on target site | 0xB | 3.2 |
| 0x91 Consume | `order_cast_spell` | 0x10 | 0 | 0 | 0x3D | 16 | 2 on target unit | 0xE | 3.4 |
| 0x92 Ensnare | `order_cast_spell` | 0x11 | 75 | 0 | 0x3A | 288 | 1 follow | 0xA | 3.3 |
| 0xB4 Restoration | `order_cast_spell` | 0x18 | 50 | 0 | 0x66 | 192 | 2 on target unit | 0x10 | 2.8 |
| 0xB9 Cast Optical Flare | `order_cast_spell` | 0x1E | 75 | 0 | 0x6B | 288 | 1 follow | 0x15 | 2.9 |
| 0x8B Place Scanner | `order_scanner_sweep` | 0x04 | 50 | 0 | none | none | no bullet | none | 2.10 |
| 0x1B, 0x1D, 0x0F Infest | | 0x0C | 0 | 0 | none | none | | | 3.7 |
| 0xAF..0xB3 Medic | 1.9 of `orders.md` | 0x22 Healing | per hp | | none | 30 | | | 2.1 |

All these orders are interruptible (orders.dat column 1) and, except the medic orders, **not
queueable**: a queued spell command is issued immediately (`orders.md` 1.3, "Commands"). Every
spell weapon has spin 0, damage factor 1 (one bullet), minimum range 0 and attack angle 16. The
spell's iscript animation is orders.dat animation 7 (CastSpell) for the `order_cast_spell` orders.

### 1.2 At command time

The targeted-order command (`commands.md` 4.3) checks only the requirement programs: for an order
with a tech, `check_tech_use_requirements(tech)` (owner, completed, not disabled, not a
hallucination, then the techdata use program, `production.md`, baked as `TECH_USE`). **Energy,
range and target validity are not checked.** A defiler may target itself only with 0x77. Stim is
a command of its own (2.2). Yamato at a fogged unit uses 0x72, an `order_obscured_target` order
(`combat-orders.md` 1.7) whose obscured order is 0x71; no other stock spell has an obscured form.

### 1.3 `order_cast_spell`, gated

`w` = orders.dat weapon of the current order, read on entry. `T` = order target unit.

**State 2 (animation running).** If order signal bit 2 is set: clear it, then
`unit_begin_next_queued_or_idle_order`. Otherwise, if `T` exists: order target position = `T`'s
sprite position and the facing target = that point (`flingy_set_facing_target`, stores only on
change). Nothing else: no validity, energy, range or visibility test in this state.

**States 0 and 1**, in order:

1. **Validity.** If `spell_order_is_invalid` (1.4): the local action error (UI), `stop_moving`,
   `unit_begin_next_queued_or_idle_order`; return.
2. **Energy.** `cost = techdata energy[orders.dat tech] << 8` (`order_energy_cost`:
   0 when the tech is 0x2C or above, `u16`). If `energy < cost` (unsigned): a local status message
   and `unit_begin_next_queued_or_idle_order`; return. No `stop_moving`. (Single-player cheat flag
   0x800 skips this and the payment.)
3. `s0` = the order state as it is now. With `T`: order target position = `T`'s sprite position.
4. **In range** `R`: false unless `unit_can_see_order_target` (with `T`, `T` is not
   invisible to the caster and its sprite visibility mask has the caster's player bit; without
   `T`, the tile under the order target position is visible to the caster's player). Then:
   - with `T`: `unit_target_in_range(caster, get_attack_range(caster, w), T)` (box to box with the
     moving lead, `combat-orders.md` 1.1);
   - without `T`: `unit_position_in_range(caster, get_attack_range(caster, w) +
     (flingy_stopping_distance >> 8), x, y)`: `approximate_distance` from the
     caster's **exact** position to `(x << 8, y << 8)`, shifted right 8, `<=` the distance
     (unsigned). The stopping distance is added always, not only when moving.
5. **Movement.** `R`: `stop_moving` unless flingy flag 0x4 (coasting to a stop point) is set.
   Not `R`: without `T`, `unit_update_move_target_position_if_ready(order target position)`
   (only when the move-target update timer is 0); with `T` and `s0 == 0`,
   `unit_update_move_target_unit(T)`; with `T` and `s0 != 0`,
   `unit_update_move_target_unit_if_ready(T)` (`combat-orders.md` 1.6), which **can
   itself activate the next order** (see 1.6).
6. Facing target = order target position. If the order state is 0, it becomes 1.
7. **Not `R`:** if `unit_move_target_reached_state == 2` (at its move target and immovable),
   `unit_begin_next_queued_or_idle_order`. Return.
8. **`R`: fire** only if all hold: spell cooldown (+0x73) is 0; `unit_can_fire_weapon(caster, w)`
   (flingy flag 0x8 clear; box to box to `T`, or box to point to the order target
   position, at least the minimum range and at most `get_attack_range`, **no moving lead**;
   pathing flag 0x2 clear; facing within `attack angle[w]` = 16 of the direction to the facing
   target, else **order wait = 0** and false); flingy flag 0x2 (moving) clear; and
   `unit_move_target_reached_state != 0` (position equals move target). Then:
   1. `unit_spend_energy(cost)` (`energy -= cost`, `u16`). **Energy is paid here**,
      before the animation, so a cast whose bullet is later cancelled is still paid for.
   2. Spell cooldown = `(u8)(unit_weapon_cooldown(caster, w) + (rand(0x31) & 3) - 1)`.
      `unit_weapon_cooldown` (`unit-timers.md` 3.7) includes acid spores and the
      stim/ensnare/cooldown-upgrade modifier, then clamps to 5..250; so a cooldown-1 spell weapon
      gives 4..7, Irradiate (75) 74..77, Restoration and Optical Flare (22) 21..24, Yamato (15)
      14..17.
   3. Flingy flag 0x8 set; order signal bit 2 cleared.
   4. `unit_set_iscript_animation(caster, orders.dat animation, force = 1)`: CastSpell, stepped
      inline (`iscript.md` 6.2).
   5. Order state = 2. (Computer owners: `mark_ai_spell_cast_for_player`.)

   A unit with AI first runs a skip test on the target (already irradiated, parasited, ensnared,
   plagued, blind, or disabled for 0x20/0x6C) that ends the order (`computer-ai-spells.md` 5);
   a unit without AI never does.

The body is gated, so all of this happens once every 9 frames, except that a facing failure in
step 8 sets the order wait to 0 and the body runs again next frame (`orders.md` 1.5).

Witnessed for Psionic Storm (a position spell, no `T`): nine casts in the PvZ from frame 12183,
the first frame by frame from 12170 to 12260 (approach, cooldown draw, animation, bullet and hits).

### 1.4 Validity: `spell_order_is_invalid`

With `T` the order target unit and `(x, y)` the order target position. A caster with AI (Unit
+0x1C8 set) is first tested by its order (`computer-ai-spells.md` 5): Lockdown (0x73) and Stasis
Field (0x93) are invalid on a disabled `T`, Parasite (0x78) on a parasited one, Irradiate (0x8F)
on an irradiated one, Plague (0x90) on a plagued one, Ensnare (0x92) on an ensnared one, and EMP
Shockwave (0x7A) on one with neither 100 energy shown (a non-hallucinated spellcaster) nor 100
shields shown; with no `T`, all but EMP and Ensnare are invalid. Then, as for any caster:

- **WT = 1:** valid iff `check_weapon_targeting_flags(caster, w, T)`: false for
  `w >= 0x82`; with no `T`, weapons.dat flag 0x40; else not invincible (unit flag 0x04000000),
  air flag 0x1 or ground flag 0x2 matching `T`, 0x4 mechanical, 0x8 organic, 0x10 not building,
  0x20 not robotic (units.dat 0x4000: no Spawn Broodlings on a Probe), 0x80 organic or
  mechanical, and 0x100 same player as the caster. No stock spell weapon has 0x40, so a WT spell
  with no target unit is invalid.
- **WT = 0:** tech 0x2C or above is valid. Otherwise valid iff
  `check_tech_targeting(caster, tech, T, 0xE4, x, y, null)`:
  1. Techs 0x02, 0x04, 0x0E, 0x0F, 0x11, 0x13, 0x15, 0x16, 0x19, 0x1F (EMP, Scanner, Dark Swarm,
     Plague, Ensnare, Storm, Recall, Stasis, Disruption Web, Maelstrom): **valid, whatever the
     target**. These are the position spells.
  2. Tech 0x03 (Spider Mines): valid iff the tile at `(x, y)` has a flag in 0x00410000
     (`pixel_tile_matches_flag_masks`).
  3. No `T`: invalid (the fow argument is always 0xE4 here). `T` invincible: invalid
     (`unit_id_is_weapon_targetable(0xE4)` is false). `T` in stasis: invalid.
  4. Per tech: 0x06, 0x07, 0x18, 0x1E (Matrix, Irradiate, Restoration, Optical Flare): `T` not a
     building. 0x0C (Infestation): `unit_can_be_infested(T)` (3.7). 0x10 (Consume): not a building,
     same player as the caster, Zerg (units.dat group flag 0x1, `unit_race` 0), not 0x23 Larva.
     0x14 Hallucination: not 0x49 Interceptor, not a building. 0x1B Mind Control: another
     player, not a building, not 0x0D, 0x23, 0x24, 0x3B, 0x49, 0x55 or 0x61. 0x1D Feedback: not
     a building, a non-hallucinated spellcaster (`unit_is_non_hallucinated_spellcaster`). Every
     other tech is invalid.

The 64-bit body is obscured; the 32-bit build reads plainly: `check_tech_targeting`
(an `rdtsc` integrity check, then the logic) and the per-tech rules
(target in stasis: error 0x384; then a jump table on `tech - 6`: 6, 7, 0x18, 0x1E not a building,
error 0x36D; 0x0C infestable, 0x366; 0x10 Consume, 0x381; 0x14 not 0x49 (0x36C) and not a
building; 0x1B same player 0x52F, a building 0x36D, then a type table on `id - 0x0D` refusing
exactly 0x0D, 0x23, 0x24, 0x3B, 0x49, 0x55, 0x61 with 0x36C; 0x1D a building 0x36D, not a
non-hallucinated spellcaster 0x532; any other tech 0x36C). This confirms the list above.

The CastSpell iscript opcode re-runs this test when it fires (`iscript.md` 5.6): an invalid order
fires no bullet, and the energy and cooldown stay spent.

### 1.5 From animation to effect

The stock CastSpell animations share one shape: `NoBreakCodeStart`, a few frames, `CastSpell`
(fires `w` through `attack_with_weapon`, `weapons.md` 1.2 and 1.3), then `NoBreakCodeEnd`,
`GotoRepeatAttack` (clears flingy flag 0x8) and `SignalOrder(2)`, in script-specific order.
`CastSpell` runs this many frames after the animation starts (`Wait(n)` = `n` frames,
`iscript.md` 3):

| Caster | iscript | `CastSpell` at | Notes |
|---|---|---|---|
| Ghost (0x01) | 70 | +1 | |
| Science Vessel (0x09) | 88 | +3 | adds image 0x21B overlay first |
| Battlecruiser (0x0C) | 66 | +44 | the animation adds overlay image 0x21F (`ImageOverlayOriginal`), whose own Init script (iscript 314) holds the no-break, waits 22 × `Wait(2)` (**the Yamato charge**), fires `CastSpell`, then signals 2 five frames later |
| Medic (0x22) | 360 | +3 | starts with `OrderDone(1)` |
| Queen (0x2D) | 27 | +3 | `SignalOrder(2)` before `NoBreakCodeEnd` |
| Defiler (0x2E) | 9 | +4 | |

While the no-break is held an immediate order only sets order flag 1 and waits for
`NoBreakCodeEnd` (`orders.md` 1.4). The order then ends at the first gate after signal 2.

The bullet (`weapons.md` 1.4, 2.2): created at the caster with the caster's player, its parent the
caster, target the caster's order target at that moment. A spell bullet with a target unit and a
parent makes the miss roll (source 1) for behaviours 0, 1, 2, 4; **no spell effect reads the
missed flag**, so a "miss" only moves the bullet's aim point. Every state change refreshes the
bullet's target position from the target unit, so the position spells land where the target unit
was when the bullet died. The effect handlers (`do_missile_damage`, `weapons.md` 5.2) pass the
bullet's target unit, its parent (null if the caster died in flight) and the bullet's player.

### 1.6 Mid-cast events

- **Target dies or is hidden** (loaded into a transport, entering a nydus): `remove_references`
  clears the caster's order target unit and keeps the position (`hide_unit` runs it too;
  `death.md` 1.7). In states 0 and 1 the next gate finds no `T`: the WT spells and the tech
  spells of 1.4 step 3 are invalid (stop, next order); the position spells (Dark Swarm, Plague,
  Ensnare, EMP) carry on at the last position. In state 2 nothing is checked until the opcode,
  which then fires nothing for an invalid order; the bullet in flight loses its target unit
  (`weapons.md` 2.3).
- **Target cloaks, burrows undetected or leaves vision:** `unit_can_see_order_target` is false,
  so the caster keeps closing in (`unit_update_move_target_unit_if_ready` follows a unit whose
  sprite is visible to the caster's player or within 0x1C0) and never fires. If the unit is
  neither visible nor within 0x1C0 and the caster is at its move target, that helper activates the
  next order.
- **Position out of sight:** a position spell fires only when the target tile is visible to the
  caster's player, even in range.
- **A second activation in the same body.** When `unit_update_move_target_unit_if_ready`
  activates the next order (step 5), `order_cast_spell` continues with the new order: it sets the
  facing target from the new order's target, turns the new order's state 0 into **1**, and may
  activate yet again through step 7 *(read; the consequence for a queued Move, whose state-1 body
  only tests arrival, is inferred)*.
- **Caster disabled** (lockdown, stasis, maelstrom): `disable_unit` (2.5) runs to idle, which
  turns CastSpell into WalkingToIdle, so the caster's own opcode and `SignalOrder(2)` never run.
  Disabled units run no order, so when the effect ends the caster is still in state 2. A
  Battlecruiser's Yamato charge is the exception that is witnessed (the scenario
  `cast-disabled`, `docs/scenarios.md`): its charge overlay's script, paused with the unit,
  resumes when the lockdown ends, reaches its `CastSpell`, which fires nothing, and signals 2,
  so the order ends 15 frames after the expiry; the energy spent at the start is not returned.
  For a caster with no such overlay the state 2 lasts until a new order *(inferred)*.
- **Queue:** spells are not queueable (1.1). A queued order behind a spell is activated by its
  end.

### 1.7 Instant casts: `prepare_targeted_tech_cast`

Used by Defensive Matrix (2.4) and by Hallucination, Mind Control and Feedback (section 4). With
`range` from the caller:

1. No `T`, or `check_tech_targeting(caster, tech, T, 0xE4, T's position)` fails: action error
   (UI), `unit_begin_next_queued_or_idle_order`, false. **No `stop_moving`.** For tech 6 the
   target fails only when invincible (unit flag 0x400_0000), in stasis or a units.dat building;
   any owner, air or ground, hallucination or not.
2. `energy < techdata energy << 8`: status message, begin next, false.
3. `spell_cast_target_movement(caster, range)`: order target position and facing
   target = `T`'s position. If `T` is visible to the caster (as in 1.3 step 4) and
   `unit_target_in_range(caster, range, T)` (moving lead): `stop_moving`, then true unless the
   facing target differs from the caster's position and the circular distance between the facing
   and the direction to it is **above 5** (false then writes nothing more; the gate retries). Otherwise: at the move target and immovable → `stop_moving`,
   begin next, false; else `unit_update_move_target_unit_if_ready(T)` (or the position form
   without `T`), false.

No bullet, no animation, no spell cooldown and no draw: the caller applies the effect in the same
body.

### 1.8 Shared application rules

- **Overlay placement.** "Top overlay" is `unit_add_top_overlay_to_subunit_or_self`:
  `sprite_add_top_overlay` on the **subunit's** sprite if there is one, else the unit's. The size
  variant is `unit_overlay_size_index` (`unit-timers.md` 3.4). Each new image takes an image slot
  and runs its Init inline; creation fails silently on a full pool. Every status overlay is added
  only when its timer was 0 **and the unit is not burrowed**; a burrowed unit gets the timer and no
  image (unburrowing re-adds it, `unit-timers.md` 3.4). Lockdown alone has no burrow test.
- **Area queries.** Ensnare, Plague, Corrosive Acid and EMP use the border query
  (`unit-finder.md` 4.1) of half-size `r` around a point, acting on every unit in x-array order;
  hidden units (passengers, units in production, a queen inside a command center) are not in the
  finder and are never reached.
- **`disable_unit`**, run by every lockdown application: the subunit gets unit flag
  0x400; `stop_moving`; a ghost-family unit cancels its nuke (`cancel_unit_nuclear_strike`); a
  carrier recalls its interceptors; order 0x22 (Repair) or 0x46 (Drone Land) gets order state 0;
  the order target unit is cleared unless orders.dat "keep target while disabled" is set for the
  order; run to idle (`unit_reset_unbreakable_iscript`, `orders.md` 1.4 step 9, which can draw).
  The selection trim and button refresh that follow are local UI.
- **Hallucinations** (unit flag 0x40000000). Killed at once by `kill_unit`: EMP, Restoration,
  Optical Flare; Spawn Broodlings and Consume kill any target and skip their benefit for a
  hallucination. Killed on their next secondary-order step by `order_hallucinated`
  (`death.md` 1.3, `unit-timers.md` 3.9) because a status field became nonzero: Irradiate,
  Lockdown, Ensnare, Plague, Defensive Matrix, Parasite. Yamato damages them (doubled, `weapons.md`
  1.7). Dark Swarm does not touch units.

## 2. Terran

### 2.1 Medic: 0xAF, 0xB0..0xB3

Built from this section. Witnessed on `pvt-long` (exact through 18400): Medics in 0xAF searching
every gate and finding nothing, and Heal Move (0xB1). Not witnessed: a heal (no Medic's energy
drops in that stretch), Medic Heal's states, Hold Position and 0xB3. Since witnessed: real heals
frame by frame, a 13515 seven-player melee from frame 7352 (`ffa7-f7340`).

**Heal target search** (`find_medic_heal_target`): null unless
`check_tech_use_requirements(0x22, medic's player, medic)`. Then, without AI,
`find_nearest_unit_around_unit(medic, 0xA0, is_valid_medic_autoheal_target, medic)`: the nearest
unit to the medic's position in the square of half-size 160, ties to the first found in the
cursor order of `unit-finder.md` 4.4, accepting `c` when `c` is not being healed (+0x193 zero), not
a hallucination, and `medic_can_heal_target(medic, c)`. **With AI**, over its
player's list, the whole map: the nearest (`approximate_distance`, first of equals) unit shown,
complete, not being healed, healable and not a hallucination, less the targets of the units in
0xB0 (or with it queued first) from the first such candidate that is a Medic on; with none a
Medic, none is struck (`aud-2076-f10650`).

**`medic_can_heal_target(m, t)`**: `t` exists and is not `m`; **`m` is not a
hallucination** (the target's own hallucination flag is not tested here); `t` organic, not a
building, not in the air; not an enemy (`units_are_enemies`); both players below 8; `t`'s hp below
units.dat hp (signed); `t` not disabled.

**`medic_try_heal_target(m, t)`**, result 0 fail, 1 healed, 2 no energy, 3 out of
range:

1. 0 unless the Healing requirement passes and `medic_can_heal_target(m, t)`.
2. If `t` is being healed: `t = find_medic_heal_target(m)`; none → 0; else order target = `t`
   (`set_unit_order_target`, position too) and `unit_update_move_target_unit(t)`.
3. Not within 30 box to box (`unit_is_within_distance_of_unit`) → 3.
4. `a = min(units.dat hp - hp, 0xC8)` (`u32`), `cost = (u16)(a >> 1)`. `energy < cost` → 2.
5. `energy -= cost`; `unit_add_hitpoints(t, a)` (clamped, `unit-timers.md` 3.6); `t`'s being-healed
   flag = 1; result 1.

So a heal is at most 200 raw hp (0.78 hp) per call for half that in energy: one energy per two hit
points. The flag is cleared in `t`'s own `step_unit_timers`, so whether a second medic sees it
depends on list order (`unit-timers.md` 4).

**0xAF Medic** (`order_medic_idle`, gated; hidden units skip it): `t =
find_medic_heal_target`; if found, `issue_immediate_order_without_target(0xB0)` (activated now,
target (0, 0)), then order target = `t` with its position and `unit_update_move_target_unit(t)`.
(A Medic with AI: `ai_spell_cast` first, `computer-ai-spells.md`; return orders.) Its 0xB0 body runs from the next frame.

**0xB0 Medic Heal** (`order_medic_heal`, every frame): `r = try_heal(order target)`.

1. `r == 0`: `stop_moving`, `unit_begin_next_queued_or_idle_order`.
2. **State 0:** if there is no target, or `unit_update_move_target_unit_if_ready` returns false, or
   the reached state is 2: begin next. (When the helper itself returned false it has already
   activated the next order, so this is **a second activation**: the order it activated is
   replaced by the next one, or by the idle order.) Else, within 30 box to box: `stop_moving`,
   state 1. A heal can already happen in state 0.
3. **State 1:** `r != 1` → state 0. `r == 1`: if order signal bit 1 is clear, start SpecialState1
   (0xD) forced, and if the queue head is not 0xB3, `prepend_order_without_target(0xB3)`; then
   facing target = the target's position.

The medic's SpecialState1 (iscript 360) sends `SignalOrder(1)` one frame in and loops; its
WalkingToIdle and Walking begin with `OrderDone(1)`.

**0xB1 Heal Move** (`order_medic_move`, every frame), `U` = order target unit:

1. `U` and `medic_can_heal_target(U)`: issue 0xB0 immediately (no target), order target = `U`,
   `unit_update_move_target_unit(U)`; return. Else with `U`: order target position = `U`'s.
2. `unit_update_move_target_position_if_ready(order target position)` (with the update
   timer at 0, `unit_update_move_target_position`; only a computer's `ai_prepare_moving_to` can
   refuse it, which returns); reached state not 0 (at the move target) → begin next.
3. Order timer not 0 → return; set it to 15. `t = find_medic_heal_target`; none → return.
4. Issue 0xB0 immediately with the current target (`issue_immediate_order_with_target`),
   `unit_update_move_target_unit(t)`, order target = `t`, then `append_order` 0xB1 (fow 0xE4) at the
   old point, or on `U` at its position if there was one. Witnessed: Medics from TvZ frame 11468
   (`tvz-long`).

**0xB2 Medic Hold Position** (`order_medic_hold_position`, every frame):

1. State 0: `stop_moving_and_reset_target_waypoint`, unit flag 0x08000000 on the unit and its
   subunit, state 1, WalkingToIdle (0xC) forced.
2. `r = try_heal(order target)`. `r == 1`: as 0xB0 state 1 (SpecialState1, prepend 0xB3, face);
   return. `r == 3`: order target unit = null. For `r` 0, 2 or 3: **WalkingToIdle forced, every
   frame**.
3. Order timer not 0 → return; 15; order target unit = `find_medic_heal_target` (null included),
   and its position if found.

**0xB3 Medic Heal, to idle** (`order_medic_heal_to_idle`, every frame, not
interruptible): if flingy flag 0x2 is clear, WalkingToIdle forced; then
`unit_begin_next_queued_or_idle_order_clearing_flag_1000`.

**WalkingToIdle draws.** The medic's WalkingToIdle runs `OrderDone(1)`, then the idle loop, whose
first stop is `WaitRandom(63, 75)`: **one source-3 draw each time it is started**
(`iscript.md` 6.1 refuses only a repeated Walking or IsWorking). A medic on Hold Position with
nothing to heal therefore draws every frame, and 0xB3 draws once when the medic is not moving.

The medic's command interplay (right click and attack-move become 0xB1, Patrol's heal search) is
`commands.md` 4.2, 4.3 and `combat-orders.md` 1.7.

### 2.2 Stim Packs

Witnessed: Marines stimmed from TvZ frame 15201 (`tvz-long`), the timer's expiry through the
status tick and the halved cooldown.

Command 0x36 (`commands.md` 4.7) calls `try_activate_stim` on each selected unit
passing tech 0's use requirement. If `hp > 0xA00` (signed; 10 hp): one draw for the sound,
`rand_between_synced(first, last, 0x1F)` (`((rand × (max - min + 1)) >> 15) + min`,
a single draw); `damage_unit(unit, 0xA00, no attacker, player 0xFFFFFFFF, reveal 1)` (never
lethal here, credits nobody); if the stim timer (+0x1A1) is below 37 it becomes 37 and
`unit_update_speed` runs (`unit-timers.md` 3.7). The timer counts status ticks, so it lasts 289 to
296 frames, ending on the unit's own status phase. A unit with 37 or more still pays the hp and
the draw. No overlay; no order is changed.

### 2.3 Irradiate

`apply_irradiate(target, source, player)`, from effect 9 when the target is alive:

1. If the irradiate timer is 0 and the target is not burrowed: top overlay `0x17C + size`.
2. Irradiated by = the bullet's parent (may be null), timer = `weapons.dat cooldown[0x22]` (75),
   irradiate player = the bullet's player.

Recasting refreshes the timer to 75 and replaces the credit; no overlay is added. Valid on any
non-building, non-invincible, non-stasis unit of any player (1.4), including air and mechanical
units; only organic units take the damage (`unit-timers.md` 3.5). A transport carrying the target
spreads the damage to its passengers there, not here. Witnessed: seven irradiates in a build-9411
TvZ from frame 20262, the first frame by frame from 20200 to 20300 and around its expiry.

### 2.4 Defensive Matrix (0x8D)

`order_defensive_matrix`, gated: if `prepare_targeted_tech_cast(caster, 6,
get_sight_range(caster, 1) << 5, …)` (1.7; sight range in tiles ignoring blindness, 10 for a
Science Vessel, so 320 pixels):

1. `unit_spend_energy(techdata energy[6] << 8)` (100 << 8 in stock data), the cost prepare
   checked.
2. `apply_defensive_matrix(T)`: if the matrix timer is 0 and `T` is not burrowed,
   front image `0x173 + size` as a top overlay (subunit or self, at the head of the list) and back
   image `0x176 + size` inserted directly after the main image of `T`'s **own** sprite
   (`sprite_insert_image_into_list`), both at offset (0, 0), direction 0. Then timer
   (+0x1A0) = **168** (0xA8) status ticks, absorb (+0x19E) = **0xFA00** (250 hp).
3. Sound (`play_sound_at_unit`, fixed id, no draw); image 0x21B directly before the main image of
   the caster's own sprite (`unit_add_overlay_above_main_image`), offset (0, 0),
   direction 0.
4. `unit_begin_next_queued_or_idle_order`.

Recasting resets both values to full and adds no image. The matrix applies when the vessel is in
range and facing, on the gate; there is no cooldown and no draw. Absorbing is `weapons.md` 1.7;
the tick and expiry `unit-timers.md` 3.3 and 3.4. Witnessed: the cast at TvZ 16793, absorbs and
hit flashes frame by frame to 16865, a matrix running out at 18136 and a second cast at 18215.

### 2.5 Lockdown

Effect 4 calls `apply_lockdown(target, 0x83)` when the target is alive: if the
lockdown timer is 0, top overlay `0x169 + size` (no burrow test); timer (+0x1A3) = `max(timer,
131)`; `disable_unit` (1.8). So recasting never shortens it, never adds a second image, and runs
`disable_unit` again. Valid targets (WT, flags 0x17): mechanical, not a building, air or ground,
not invincible. The unit is disabled from then on (`orders.md` 1.8); expiry is
`unit-timers.md` 3.4. No corpus replay the engine plays casts it; witnessed by the scenario
`lockdown` (`docs/scenarios.md`, capture `scn-lockdown`): the cast on a Dropship, the effect and
the disable, and the expiry, frame by frame.

### 2.6 EMP Shockwave

`apply_emp_shockwave_at_position(x, y, source)`, at the bullet's sprite position:

1. `r = weapons.dat inner splash[0x21]` (64). Rectangle `[x - r, y - r, x + r, y + r]` (16-bit).
   If the left is negative it becomes 0, otherwise the right is clamped to the map width; the same
   in y. (The right is not clamped when the left was negative.)
2. Border query over it. For each unit, skipping the source and the source's subunit:
   - a hallucination: `kill_unit`;
   - else, unless its stasis timer is set: **energy = 0 and shields = 0**.

No player, invincibility, burrow, air or type test: allies, the caster's other units, buildings
and units without energy or shields are all included. No draw.

`do_missile_damage` effect 8 calls it with the bullet's sprite position and parent;
the source's subunit is `unit_subunit` (the raw field). Witnessed: `mix-long` 37625
(a Science Vessel's EMP), exact to 43900, the end of the capture; and hallucinations killed by
it, which no corpus replay shows, by the scenario `emp-hallucination` (`docs/scenarios.md`).

### 2.7 Yamato Gun

Order 0x71 through 1.3, weapon 0x1E (WT, flags 0x03: any air or ground unit, buildings included,
not invincible), 150 energy paid when the animation starts. The Battlecruiser's CastSpell adds the
charge overlay 0x21F, whose script fires the weapon 44 frames later (1.5) and re-tests validity
then: a target that died, hid or entered stasis during the charge gets no shot, and the energy is
gone. The bullet (behaviour 0) flies to the target's position at firing (miss roll, source 1) and
on arrival effect 0xF calls `hit_unit(target, bullet, 1)` if the target unit is
still set, **with no miss check** and no test that it is alive: 260 damage, explosive (type 1),
through the normal pipeline (`weapons.md` 1.7). Two shots landing on one target in a frame both
hit, the second on whatever the first left.

Witnessed: `yamato2-f57250`, a build-9411 TvT, exact from frame 0 to 57450: an obscured 0x72 from
57096 turning into 0x71 at 57264 for six Battlecruisers on one Command Center, the casts from
57306 (energy paid, the charge overlay) and two shots landing at 57349 and 57428. And
`yamato-f46390` and `yamato-f46590`, a build-10145 TvZ (soak #4), exact from frame 0 to 46790:
six Battlecruisers approaching Spore Colonies from 46406, the casts from 46563, two shots on one
colony in frame 46608 (the second killing it) and more to 46690.

### 2.8 Restoration

`restore_unit(target)`, from effect 0x10 when the target is alive (a local sound
first):

1. A hallucination: `kill_unit`; stop.
2. Top overlay `0x3C7 + size` (added before the clears, regardless of burrow).
3. Parasite mask = 0; blind mask = 0.
4. Ensnare: timer 0, then `unit_expire_ensnare` (overlay removed, speed updated). Plague: timer 0,
   `unit_expire_plague`. Irradiate: timer 0, one image in 0x17C..0x17E removed, irradiated by =
   null, irradiate player = 8. Lockdown: timer 0, `end_unit_disable_effect(0x169..0x16B)`.
   Maelstrom: timer 0, `end_unit_disable_effect(0x3D6..0x3D8)`. Acid spores: count 0, the nine
   timers 0, one image in 0x3DA..0x3E5 removed. Each only if it was active; the disable ends run
   in that order (lockdown first), each with its side effects (`unit-timers.md` 3.4: order wait 15,
   subunit re-enabled, worker resume).

Not cleared: stasis, defensive matrix, stim, storm timer. Valid on any non-building target of any
player. The overlay size is read before the hallucination test (no effect). The lockdown and
maelstrom branches are their expiries (`unit_expire_lockdown`,
`unit_expire_maelstrom`): the buttons back unless the unit is still disabled, then
`end_unit_disable_effect`. Acid spores are `unit_clear_acid_spores`, blindness
`unit_clear_blindness` (the mask only: vision is not refreshed here).

Witnessed: `restore-f22690`, a build-10145 TvZ (soak #4), exact from frame 0 to 22890: Medics
restoring Science Vessels from 22712, three of them plagued (22712 and twice at 22751, the
overlay removed and the timer cleared) and the rest unaffected. The ensnare, irradiate,
lockdown, maelstrom, acid spore, parasite, blindness and hallucination branches are
witnessed by the scenario `restoration` (`docs/scenarios.md`), one station each.

### 2.9 Optical Flare

`apply_optical_flare(target, player)`, effect 0x15 when the target is alive:

1. A hallucination: `kill_unit`; stop.
2. **Blind mask (+0x1B3) |= `1 << player`** (`unit_add_blinding_player`): the field is a mask of
   blinding players, not a flag. Sound (local); top overlay `0x3D0 + size`.
3. The vision update counter is set to 1, so vision is recomputed on the next object step
   (`vision.md` has what blindness does to sight).

The weapon is behaviour 1 (follow), target flags 0x02 (ground) and its bullet makes the miss
roll; validity is the tech's (not a building), so an air target is valid. The mask bit is
`(1 << (player % 32))` truncated to a byte, as for parasites. Witnessed: six flares in a 13515
three-player melee from frame 9277, the first frame by frame.

### 2.10 Scanner Sweep (0x8B)

`order_scanner_sweep`, gated, issued at a point with no movement or range: if energy
is below 50 << 8, status message and begin next. Else the point is clamped to unit 0x21's move
bounds (`x` to `left .. W - right - 1`, `y` to `top .. H - bottom - 33`), `create_unit(0x21, point,
caster's player)` (all of `unit-creation.md` 2 and 3); on failure the error message and begin next,
**with no energy spent**. On success `complete_unit_without_placement` (it becomes a revealer,
`unit-creation.md` 4.3), sound, energy spent, begin next. The sweep's own idle order 0x8C
 kills it when its script sets order signal 4.

## 3. Zerg

### 3.1 Dark Swarm

`create_dark_swarm_at_position(x, y, player, source)`, effect 0xD at the bullet's
target position (the caster's order target position, refreshed from the target unit if any; the
bullet appears on the caster, behaviour 5, no miss roll):

1. Clamp to unit 0xCA's move bounds as in 2.10.
2. `create_unit(0xCA, point, player 11)`; failure: an error message for the caster's player, no
   swarm.
3. Unit flag 0x200000 ("normal", no unit collision); sprite elevation 0xB;
   `complete_unit_without_placement` (shown, in the finder, completed and counted for player 11:
   `unit-creation.md` 4); death timer shortened to **900 frames** (`unit_shorten_death_timer`: set
   if 0 or larger).

Unit 0xCA is invincible by type and its idle order is 0x17. The cover rule (`weapons.md` 1.4) is
what makes it matter: player 11's completed 0xCA count (game struct +0x5CF4) gates an area query
over the target's collision box for any 0xCA, so overlapping swarms are independent units and a
target is covered while any of them overlaps its box. The swarm dies by its death timer like any
timed unit (`unit-timers.md` 3.2 step 10). Step 3's flag is `unit_set_is_normal_flag(unit, 1)`
(bit 0x200000 set) and the elevation is written by `set_unit_sprite_elevation`
(the sprite's elevation only). Witnessed: eight swarms in a build-9411 TvZ from frame
21173, the first frame by frame.

### 3.2 Plague

`apply_plague_at_position(x, y, source)`, effect 0xB at the bullet's target
position: border query of half-size 64 (`find_unit_in_square_with_callback`, callback always 0,
so every unit). For each unit that is not the source, not invincible and not burrowed:

1. `apply_plague`: if the plague timer was 0, top overlay `0x184 + size` (the burrow
   test is moot here); timer (+0x1A6) = 75.
2. If the source is not null: `unit_was_hit(unit, source, reveal 1)` (`weapons.md` 1.10: hit
   reaction, reveal, ally alert; nothing for the caster's own units).

Buildings and allied units are included. Recasting refreshes the timer to 75 without an image.
The tick damage, expiry and reapply are `unit-timers.md` 3.3 to 3.5. Witnessed: a plague on eight
units at `ffa8` 23701, frame by frame to 23719 (`ffa8-f23655`), and five more casts to 45900, a
hundred frames from the end, at 100-frame dumps (`ffa8-long`).

### 3.3 Ensnare

`apply_ensnare_at_position(x, y, source)`, effect 0xA at the **bullet's sprite
position**:

1. Lone sprite 0x16C at `(x, y)`, player 0; on success elevation 0x13 and its visibility point
   updated.
2. Border query of half-size 64 (`find_unit_in_square_with_callback`, the source as context).
   For each unit that is not the source, not a building, not invincible and not burrowed
   (`ensnare_area_callback`): `apply_ensnare`: if the timer was 0 and
   the unit is not burrowed, top overlay `0x180 + size`; ensnare timer (+0x1A2) = 75;
   `unit_update_speed`.

Allies are included. Air units are included. No corpus replay the engine plays casts Ensnare;
witnessed by the scenario `ensnare` (`docs/scenarios.md`): the cast, the explosion, the tick and
the expiry. Its cast order 0x92 runs `order_cast_spell`, as the table says, which the engine's
dispatch had missed until that scenario.

### 3.4 Consume

`consume_unit(caster, target)`, effect 0xE when the parent and the target are alive:

1. Return unless `check_tech_targeting(caster, 0x10, target)` (1.4: not a building, the
   caster's player, Zerg, not a Larva, not invincible, not in stasis).
2. `record_unit_death_statistics(target, caster's player)` (same owner: deaths only, no kill
   credit, `unit-timers.md` 3.10); `kill_unit(target)`.
3. Unless the target is a hallucination: `energy = min(energy + 0x3200, unit_max_energy(caster))`
   (`u32` compare; the cap is 200 or 250, `unit-timers.md` 3.5, not the regeneration cap).

Witnessed: eight consumes in a build-9411 TvZ from frame 21951, the first frame by frame.

### 3.5 Parasite

Effect 6 when the target is alive: a local sound, `unit_add_parasiting_player(target, bullet
player)` (parasite mask +0x1B1 `|= 1 << player`), and for computer-owned victims the AI hit hook.
No timer, no overlay, no unit-was-hit reaction. Valid targets (WT, flags 0x13): air or ground, not
a building, not invincible. What the mask does for vision is `vision.md`; finishing a building and
Restoration clear it. The mask bit is `(1 << (player % 32))` truncated to a byte
(`unit_add_parasiting_player`). Witnessed: two parasites in a 13515 three-player melee
from frame 11083, the first frame by frame.

### 3.6 Spawn Broodlings

Effect 7 when the parent and the target are alive: the computer AI hit hook (nothing for humans),
then `spawn_broodlings(caster, target)`:

1. Unless the target is a hallucination, twice, starting from `p = target position - (2, 2)`:
   1. If `unit_type_can_fit_at_position(0x28, p)` (terrain fit, `placement.md` 1.1): use `p`.
   2. Else `find_unit_placement_near_point(caster, p, &out, bounds [p - 32, p + 32], 0, 0)`
      (`placement.md` 1.4). **The unit placed is the caster**, so the blocker test and the
      extents are the Queen's and an air unit takes the origin when nothing air-blocks it
      *(read; consequence inferred)*. Found: `p = out`. Not found: no broodling this time.
   3. Clamp a copy of `p` to unit 0x28's move bounds; `create_unit(0x28, copy, caster's player)`;
      on success `complete_unit_without_placement` and death timer shortened to the default
      (1800, `death.md` 1.3); on failure an error message.
   4. `p += (4, 4)`, from the unclamped `p`, so after a placement search the second broodling
      starts next to the first one's position, not the target's.
2. `record_unit_death_statistics(target, caster's player)`; `kill_unit(target)`;
   `increment_unit_kills(caster)` (saturating at 0xFF, no enemy test).

Broodlings are created before the target dies, while it is still in the finder. Each creation and
finish makes `unit-creation.md` 2's draws (0x0E, Init iscript, 0x0F, the direction draw 0x24:
units.dat direction 32); a Broodling's idle order is Guard (0x02), whose first gate draws 0x1D
(`orders.md` 1.6.3). Valid targets (WT, flags 0xB2): ground, not a building, not robotic, organic
or mechanical, not invincible.

### 3.7 Infestation (0x1B, 0x1D, 0x0F)

`unit_can_be_infested(cc)`: completed, type 0x6A (Command Center), and `(displayed
hp × 100) / displayed max < 50` (signed; max is units.dat hp >> 8, or the displayed hp if that is
0, or 1). No owner test here, nor in `check_tech_targeting(0x0C)` or right-click action 2: an
allied Command Center, or a lifted one, can be infested. No energy and no tech.

- **0x1B** (`order_infest`, gated), on the Queen: state 0: no target → begin next; not infestable
  → error, begin next; `set_unit_move_target_unit` succeeds → state 1. State 1: at its move target
  (reached state not 0): no target, not infestable, or reached state 2 → begin next; else issue
  0x1D immediately on the command center. Not at it: `unit_update_move_target_unit_if_ready`.
- **0x1D** (`order_infest3`; gated while the Queen is active, every frame before the gate while
  hidden, `orders.md` 1.7): state 0: no target, not infestable, or the target's order already
  0x0F → `stop_moving_and_reset_target_waypoint` and leave (below). Else `hide_unit(queen)`, issue
  0x0F immediately to the command center targeting the Queen, state 3, the Queen's remaining build
  time = 60. State 3: while that time is not 0, decrement and return; then
  `find_unit_placement_near_point(queen, own position, no bounds)`: none → return and retry next
  frame; else `move_unit` there, `stop_moving_and_reset_target_waypoint`, `show_unit`, leave.
  **Leave:** with an empty queue, queue the return-to-idle order; then begin next (clearing
  0x1000).
- **0x0F** (`complete_unit_infestation`, gated), on the command center: no target
  (the Queen) or no longer infestable → begin next (clearing 0x1000). State 0: state 2, remaining
  build time 3, return. Then each gate decrements it, finishing on the gate that reads 0
  (the field is left at 0xFFFF), in this order: detach the add-on (to player 11); rally target =
  itself, its position kept; `record_unit_death_statistics(cc, queen's player)`; counters out, the
  type alone set to the units.dat infestation type (0x82; no transform: sprite, images, flingy and
  collision stay the Command Center's), counters in; `unit_changing_player(cc, queen's player,
  1)`; `set_sprite_player_chain`; secondary order 0x17, written unconditionally; build queue and
  order queue cleared; a landed building starts WorkingToIdle forced; the construction image of
  0x82 (101) as an overlay above the main image; hp set to the new type's maximum; its buttons;
  begin next (clearing 0x1000), which issues 0x17. Two consequences the game keeps: the queue is
  cleared after the owner changes, so every queued unit is refunded in full to the infester; and
  the unit in production, like an add-on under construction, is left as it was, incomplete and its
  old owner's. Witnessed by the scenario `infest`.
- **An Infested Command Center** idles on 0x17, trains Infested Terrans through the ordinary
  secondary 0x26, and lifting off starts its creep receding (`update_creep_spread_for_unit` in
  `order_liftoff`).
- **The Infested Terran** attacks with 0x86 (`order_sap_unit`) or 0x87
  (`order_sap_location`): move in (state 0 sets the move and falls through into state 1 in the same run), then within the Suicide weapon's outer splash (60)
  of the target or point set the target to itself, SpecialState1 forced (its script fires weapon
  0x36 and signals the order at once), mark it not interruptible, and on the signal kill it as
  self-destructed. A unit target it cannot attack sends it moving there (0x06). Attack-move
  reaches 0x86 through acquisition; a plain Attack (0x0A) keeps 0x0A, and its attack animation,
  whose entry in the script is 0, runs the file from offset 0 (`iscript.md` 6.1). Witnessed by the
  scenario `infested-terran`.

### 3.8 Corrosive acid (acid spores)

Effect 0x12 (Devourer), after `hit_unit` on an unmissed target, unless the bullet is
hallucinated: `apply_corrosive_acid_at_position(bullet position, bullet player)`,
border query of half-size 64, for each unit that is not of the bullet's player, not a building,
in the air, not invincible, and not invisible-and-undetected by the bullet's player:

1. Count (+0x1B6) `+= 1` if below 9.
2. If the unit (or its subunit) does not carry exactly image `0x3DA + 4 × size + min(count >> 1,
   3)`: remove one image in 0x3DA..0x3E5 and add that one as a top overlay.
3. The timer slot: the first of the nine timers that is 0, else the first holding the smallest
   value; it becomes **150** (0x96). Decay is `unit-timers.md` 3.3 row 10.

The hit itself (`hit_unit(target, bullet, 1)`) comes first and needs the target; a missed bullet
(flag 1) does nothing at all, a hallucination's (flag 2) only its hallucinated hit. The square is
around the bullet sprite's position, not the target's. Witnessed by `acid-f19400`: Devourer volleys
on Corsairs from frame 19418, counts building to 3 with their timers and overlays,
every frame to 19600.

## 4. Protoss spells and remaining abilities

| Order or effect | Where |
|---|---|
| 0x8E Psionic Storm | `spells-protoss.md` 1.2 |
| 0x93 Stasis Field, effect 0xC | `spells-protoss.md` 1.3 |
| 0xBA Maelstrom, effect 0x16 | `spells-protoss.md` 1.4 |
| 0xB5 Disruption Web, effect 0x11 | `spells-protoss.md` 1.5 |
| 0xB8 Feedback | `spells-protoss.md` 1.6 |
| 0xB6 Mind Control | `spells-protoss.md` 1.7 |
| 0x94 Hallucination | `spells-protoss.md` 1.8 |
| 0x89 Recall | `spells-protoss.md` 1.9 |
| 0x69, 0xB7, 0x6A archons | `spells-protoss.md` 1.10 |
| 0x42, 0x43, 0x44, 0x5B shield battery | `spells-protoss.md` 1.11 |
| 0x82 Arbiter, secondary 0x83 | `spells-protoss.md` 1.12; `unit-modes.md` 1.15 |
| 0x95 hallucinated, hallucination marking | `death.md` 1.3 |
| 0x84 Place Mine, 0x14 Vulture Mine | `combat-orders.md` 1.8; Spider Mines validity is 1.4 step 2 here |
| 0x7D..0x81 nukes | `orders.md` 1.9 *(not yet read)* |

The Protoss branches of `spell_order_is_invalid` and `check_tech_targeting` (Hallucination, Mind
Control, Feedback targeting) are in 1.4 here.

## 5. State

Per unit, written here (offsets from `unit-timers.md` 2.1 unless new):

| Field | Offset | Written by |
|---|---|---|
| energy | +0xE6 `u16` | cast payment, medic heal, EMP (0), Consume |
| spell cooldown | +0x73 `u8` | 1.3 step 8 |
| hit points | +0x10 | medic heal, stim |
| shields | +0x88 | EMP (0) |
| matrix absorb, matrix timer | +0x19E, +0x1A0 | 2.4 |
| stim, ensnare, lockdown, irradiate, plague timers | +0x1A1, +0x1A2, +0x1A3, +0x1A4, +0x1A6 | 2.2, 3.3, 2.5, 2.3, 3.2 |
| irradiated by, irradiate player | +0x1A8, +0x1B0 | 2.3, 2.8 |
| parasite mask, blind mask | +0x1B1, +0x1B3 (`u8` player masks) | 3.5, 2.9, 2.8 |
| acid spore count and timers | +0x1B6, +0x1B7..+0x1BF | 3.8, 2.8 |
| being healed | +0x193 | 2.1 |
| order state, signal, target, timer, wait | `orders.md` 2 | the bodies above |
| death timer | +0x19C | broodlings, dark swarm (via creation) |
| remaining build time | unit field | 3.7 (Queen 60, command center 3) |
| unit flags 0x400 (subunit), 0x200000 (swarm), 0x08000000 (medic hold) | +0x140 | 1.8, 3.1, 2.1 |

Per game: the vision update counter (2.9), player 11's 0xCA count (3.1), unit and image pools.

## 6. Ordering and RNG

### 6.1 Draws

| Source | Where | When |
|---|---|---|
| 0x31 | `order_cast_spell` | every cast start (state 1 → 2), after the energy payment, before the animation |
| 0x1F | `try_activate_stim` | every stim with `hp > 0xA00` |
| 1 | `initialize_bullet` (miss roll) | every spell bullet of behaviour 0, 1, 2 or 4 with a target unit and a parent: Yamato, Lockdown, Irradiate, Parasite, Broodlings, Consume, Restoration, Optical Flare; EMP, Ensnare and Plague when cast on a unit. Not Dark Swarm |
| 3 (iscript) | ensnare overlay 0x180..0x182, plague overlay 0x184..0x186, acid spore overlays 0x3DA..0x3E5 | each creation: their Init starts with `WaitRandom(1, 3)` before any wait |
| 3 (iscript) | medic WalkingToIdle | every 0xB2 frame without a heal; 0xB3 when not moving |
| creation | broodlings (2 × the unit-creation draws), dark swarm, scanner sweep | `unit-creation.md` 2 |
| 0x1D | a new broodling's Guard | its first gate |
| run to idle | `disable_unit` (lockdown) | per the target's scripts (`orders.md` 1.4 step 9) |
| death | hallucinations killed by EMP, Restoration, Flare; units killed by Consume, Broodlings | `death.md` |

The other stock status overlays (lockdown 0x169, matrix 0x173/0x176/0x179, irradiate 0x17C,
restoration 0x3C7, flare 0x3D0, the vessel glow 0x21B, the Yamato charge 0x21F) and the ensnare
lone sprite 0x16C have no drawing instruction. Bullet Init scripts draw as `weapons.md` 3.2 says.

### 6.2 Order within a frame

- A cast's draws come in this order: 0x31 at the gate, then the CastSpell animation inline (no
  stock caster draws before its first wait), then, frames later in the caster's iscript step, the
  bullet's Init draws and its miss roll, then in the bullet pass (or the same frame for
  appear-type bullets) the effect and its overlays' draws in finder order.
- Area effects act in border-query order (x-array order of each unit's first edge in range).
- Medic heals and the being-healed flag depend on the active-list order of medic and target
  (2.1).

## 7. Observability

- Energy, spell cooldown, all status timers and masks, order state and the order signal are synced
  and appear in captures. The energy drop happens at the cast start, the effect later.
- Status overlays are drawing except for their image slots and, for ensnare, plague and acid
  spores, one draw each.
- The being-healed flag is read only by the medic search and heal.
- The parasite and blind masks are read by vision (`vision.md`) and by the AI-only skip test; the
  blind mask also by `get_sight_range`, whose second argument ignores it *(inferred from the
  parameter name)*.
- Kill credit from Broodlings and death statistics from Consume, Broodlings and infestation feed
  scores and triggers only.

## 8. Limits and failure

- Overlays, the ensnare lone sprite, broodlings, the swarm and the sweep fail silently on a full
  pool (an error message for units). A failed sweep costs no energy; a failed swarm or broodling
  still cost the cast.
- Bullet creation can fail (pool, `weapons.md` 1.4): the cast is then paid and has no effect.
- Status timers are `u8`; every write is a constant at most 168. The acid count is capped at 9;
  the kill count saturates at 0xFF.
- A Queen that cannot be placed after infesting retries every frame for good.

## 9. Differences from OpenBW (1.16.1)

- **Medic target**: SC:R tests that the **medic** is not a hallucination; the target's hallucination
  flag is tested only by the auto-search, so a commanded heal works on a hallucination. OpenBW
  refuses hallucinated targets and accepts a hallucinated medic.
- **Medic 0xB0 state 0** activates twice when the chase helper gives up (2.1). OpenBW does the
  same (`try_follow_unit` calls `order_done`, then `order_MedicHeal` calls it again).
- **Range for a unit target**: SC:R folds the moving lead into `unit_target_in_range`; OpenBW adds
  `unit_target_movement_range` first. Not compared in detail. Point targets: both add the stopping
  distance unconditionally.
- **Fire condition**: SC:R's `unit_can_fire_weapon` tests range without the moving lead, the
  pathing flag and the facing arc (setting the order wait to 0 on a facing failure); OpenBW's
  version was not compared.
- **Consume** requires a Zerg target; OpenBW only excludes Terran.
- **Spawn Broodlings**: SC:R tests terrain fit at each spawn point and places the second broodling
  relative to the first one's final point; OpenBW tests fit at the target's position and spawns
  both from the target. SC:R records the death for the caster's player and increments the caster's
  kill count; OpenBW leaves both as a to-do.
- **Medic heal-to-idle and hold position** match OpenBW, including the WalkingToIdle restart.
- **Restoration, Optical Flare** (vision counter, per-player mask), **Defensive Matrix** (sight
  range, facing within 5), **Scanner** (energy only after the sweep exists) and the cast
  cooldown draw (0x31 = OpenBW's 49) match.
- **Area spells** use the border query in both; EMP's clamp of the query rectangle to the map
  (2.6 step 1) has no OpenBW counterpart.
- **Bullet target refresh** makes the position spells land at the target's position when the
  bullet dies (`weapons.md` 6); OpenBW fixes the point at firing.
- Lockdown 131, stasis-free checks, irradiate 75 from weapons.dat, ensnare 75, plague 75, matrix
  168 and 250, swarm 900, stim 37 and 10 hp, consume 50, heal 200 raw for 100 raw energy: all
  match OpenBW.
- **ShieldBattery**: no `LogicFix` touching these functions was looked for.

## 10. Design notes

- One cast state machine (1.3) with a per-order row of the table in 1.1 covers every
  `order_cast_spell` order; the effect is a function of (effect id, bullet target, parent,
  player).
- Status applications are small writes plus an optional overlay; the overlay creation is the only
  part with pool and RNG consequences, so it must stay eager.
- The medic's every-frame WalkingToIdle restart on Hold Position costs one draw per frame; it
  cannot be skipped even when nothing is visible.

## 11. Open questions

- The caster left in state 2 after being disabled mid-cast (1.6): witnessed for the Yamato
  charge only; a caster with no charge overlay is inferred.
- `find_unit_placement_near_point` for broodlings uses the caster's type and air flag: confirm in
  a capture that a broodling can spawn on an air-free but ground-blocked point.
- Which column is orders.dat "keep target while disabled" in the generated table (`unknown_9` by
  position; 0xB0 has it set).
- Witnesses wanted: a stim timing, an irradiate recast, an ensnare with several units (draw
  count), a medic on hold position (one draw per frame), a Yamato on a target that dies
  during the charge, and a broodling spawn against a wall.
