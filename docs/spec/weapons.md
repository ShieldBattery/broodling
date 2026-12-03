# Weapons, bullets and damage

Everything from "fire this weapon at that target" onward: the bullet a weapon creates, how it flies
and dies, what its hit does, the damage pipeline down to hit points and shields, the reaction of
the unit that was hit, splash, miss chance, and the lurker hit ring. The attack orders that decide
*when* to fire (range, facing, cooldown) belong to `combat-orders.md`; section 1.1 only summarises
what they write so the two specs meet. Spell effects are dispatched here (5.3) and specified in a
later spells pass.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*. Addresses are for that executable; function names
are the Binary Ninja database's. Weapon, unit, image and flag ids are hex as the game uses them.
Several of these functions are interleaved with anti-tamper code (opaque predicates, `rdtsc`
checks, a 10% `rdtsc`-gated integrity check inside `damage_unit`); none of it touches simulation
state and it is ignored below.

**Witnessed** by `crates/broodling-oracle/tests/opening.rs` (Pole Star, runA and runB, frames 96
to 104, both boundaries of each frame) for the SCV's harvest spark, weapon 0x0E (behaviour 5,
effect 0) fired by `UseWeapon` from the mining animation: creation at the order target position
with the firing unit's player and facing (1.2, 1.4), parent, target unit and position, sprite
elevation, death time 255 and flags; state 0 to state 5 with Death at the first signal (2.2),
the effect-0 `DoMissileDamage` doing nothing (5.2); removal once the sprite has gone; the active
list's order and the free list's order (second-position insertion for both, `kernel.md` 5.1); and
the stale-slot flingy flag 0x1 (1.4 step 1). The draw counts stay equal through frame 104, so no
step of the spark's path draws. **The Probe's spark**, weapon 0x3F (behaviour 2, effect 0), is
witnessed by `tests/replay_run.rs` on the whole Pole Star replay (`polestar-long`): its creation
makes the one miss-roll draw of 1.4 (the first at frame 112), with a mineral field as the target
and the Probe as the parent, and both sparks stay exact through frame 3700. **Moving bullets** (2.2 states 1 and 2): a Photon
Cannon's shots from Pole Star frame 7411 (`polestar-long`, exact through 7600), the init exit,
the flingy step with its re-face and walk-animation requests (`movement.md` 5.6), the follow
retarget and arrival. **Splash** (5.3): a sieged tank's shell, effect 2, from Pole Star frame
10420 (`polestar-long` exact through 10500, `polestar-f10495` every frame through 10592); a
Corsair's air splash, effect 0x18, from Anthem frame 9030 (`anthem-long`, exact through 9900). A
second reading of effects 2 and 3 made independently on the Pole Star branch agrees step for step.
Nothing else here is witnessed yet.

Weapons table columns used (one byte per weapon unless noted; each byte table is 0x90 long, so
ids 0x82..0x8F read padding *(inferred zero)*):

| Column | Address | Column | Address |
|---|---|---|---|
| flingy (u32) | | inner splash (u16) | |
| max range (u32) | | medium splash (u16) | |
| damage type | | outer splash (u16) | |
| behaviour | | damage (u16) | |
| death time | | damage factor | |
| effect (explosion) | | launch spin | |
| forward offset | | upward offset | |

## 1. Contract

### 1.1 What the attack orders hand over (summary; owned by `combat-orders.md`)

- `reset_last_bullet_spawner` (the spawner global becomes null) has two callers:
  `do_attack` on **every** call, before any test, and `unit_try_stationary_attack`
   only when it fires (`combat-orders.md` 1.5, step 10). Nothing else resets it.
- When an attack starts (`do_attack_main` or the stationary attack): flingy flag 0x8,
  the attack refusal (`combat-orders.md` 1.1), until `GotoRepeatAttack` or run-to-idle clears it;
  the jittered cooldown into **both** cooldowns (draw 0x0C, or 0x0D for the stationary attack);
  then the attack animation is forced. Range and facing are tested there (`combat-orders.md` 1.5;
  `unit_can_fire_weapon` is the same test without side effects). Neither is checked
  again when the weapon fires: firing has no range or angle precondition.

### 1.2 Firing (the iscript attack instructions)

All run only outside test mode and act on the context unit (`iscript.md` 4).

| Instruction | Handler | Weapon | Target needed |
|---|---|---|---|
| `AttackWith(n)` (0x25) | `fire_unit_weapon(unit, n)` | `n == 1`: ground weapon; else air | order target unit, else nothing |
| `Attack` (0x26) | same, `n` = 2 if the target is in the air, else 1 | | same |
| `AttackShiftProjectiles(o)` (0x31) | `forward offset[ground weapon] = o`, then `fire_unit_weapon(unit, 1)` | ground | same, but the write happens regardless |
| `CastSpell` (0x27) | `attack_with_weapon` | `unit_order_weapon_id` (orders.dat weapon of the current order) | none; skipped if the weapon is >= 0x82 or `spell_order_is_invalid` |
| `UseWeapon(w)` (0x28) | `fire_weapon_at_order_target_position` | `w` | none |
| `AttackMelee` (0x1C) | `apply_melee_weapon_damage` (1.6) | ground | order target unit, else nothing |
| `DoMissileDamage` (0x1B), `DoGroundDamage` (0x44) | `do_missile_damage(context bullet)` (5) | | |

**Ground weapon** (`unit_ground_weapon_id`): units.dat ground weapon, except an
unburrowed Lurker gets 0x82 (none). Air weapon: units.dat air weapon.

**Fires twice.** `fire_unit_weapon`, `attack_with_weapon` and `UseWeapon` each create the bullet,
then create it again if the damage factor is exactly 2. The two creations are independent: each
can fail on its own, and each makes its own draws.

**Forward offset is per-game state.** `AttackShiftProjectiles` writes the rules table itself,
for every unit of every player using that weapon, until the game ends. An unburrowed Lurker
writes index 0x82, which is padding. The stock data uses it in one script (iscript 69 = 0x45,
GndAttkInit/Rpt, offsets 24, 52 and 80).

### 1.3 Spawn position (`fire_weapon`)

By behaviour:

- **2, appear on target unit:** no order target unit, no bullet. Else take the target's
  collision box (`unit_collision_rect`: units.dat extents around its sprite position, 16-bit),
  inset each side by a quarter of the width and height (`(right - left) >> 2`, arithmetic). The
  inset box's centre is `left + (w / 2)` with `w = right - left` divided toward zero, likewise y.
  Clip the segment from that centre to the firing unit's sprite position against the inset box
  (`clip_line_to_rect`, the same clip as `iscript.md` 5.7): the clipped end if the clip succeeds,
  else the centre.
- **4, appear on target site:** the order target position.
- **every other behaviour:** `(dx, dy) = (dirvec[facing] * forward) >> 8` per axis (signed,
  `flingy_direction_speed_components`), `x = sprite x + dx`,
  `y = sprite y - upward + dy`. Forward and upward are unsigned bytes. The facing is the firing
  unit's facing direction.

Then, if the weapon's flingy is not 0, `create_bullet(w, x, y, unit player, unit facing,
unit)`. `UseWeapon` skips all of this: flingy check, then the order target position, with the
same player, facing and parent. Read: `create_bullet(w, order target x, order
target y, player, facing direction, unit)`, the order target position taken as stored (for a
mining SCV, the point 20 pixels ahead that `gathering.md` 1.3 0x57 writes), and a second identical
call when the damage factor is 2, the facing re-read. Witnessed for weapon 0x0E: the sparks sit at
the SCVs' order target points with their facings (Pole Star, frames 96 to 104).

### 1.4 Creation (`create_bullet`, `initialize_bullet`)

Refusals, in order, each with no draw and no state change:

1. The bullet free list is empty.
2. Weapon 0x67 (Halo Rockets) and the active bullet count is not below
   `trunc(bullet capacity * 0.8f)` (`cvttss2si`): 80 for the legacy pool of 100,
   320 for the extended pool of 400.
3. The parent has unit flag 0x8000 (cannot attack) and the weapon is not one of 0x06, 0x20,
   0x21, 0x22, 0x32, 0x33, 0x36, 0x38 to 0x3D, 0x44, 0x45, 0x52, 0x53, 0x54, 0x66, 0x69 to 0x6C.
4. Flingy initialisation fails (sprite or image pool; the slot stays at the head of the free
   list). The sprite's Init animation has run inline by then.

On success the slot moves to the **second position** of the active bullet list (`kernel.md`
3.4) and the active count increments. Initialisation, in order:

1. Flingy and sprite from the weapon's flingy at `(x, y)`, with the given direction and player.
   The flingy step zeroes the order signal, so the `step_initializing_bullet_frame` call that
   follows is a no-op. The slot is not cleared first: `initialize_flingy` zeroes
   the flingy flags and then, only if `(x, y)` differs from the slot's stale move target, sets
   the move target and next waypoint to `(x, y)`, clears the move target unit and sets flingy
   flag 0x1. Behaviours 2 to 6 never rewrite the move target after
   that (1.4 step 6), so the previous occupant decides flag 0x1 and the move target of every
   appear-type bullet: **bullet slot identity is observable** (`kernel.md` 4). Witnessed: the
   three harvest sparks at frame 96 on Pole Star carry flags 0x09, 0x09 and 0x08.
2. Weapon id; flingy flag 0x8 (for a bullet: no start/stop walk animations, `movement.md` 5.4);
   death timer = weapons death time; flags = 0; bounces = 0; state 0 with no target
   (`unit_set_order_raw`).
3. **Launch spin**, if the weapon's spin `s` is not 0: if the parent is the last bullet spawner,
the side is the opposite of the last side; otherwise the side is
   `rand(0) & 1`. Both globals are written. Side 1 adds `s`, side 0 subtracts it, to the movement
   direction (8-bit wrap); the facing becomes the movement direction. Velocity is not recomputed.
4. **Parent.** The parent is the firing unit; if that is a subunit type, its base unit instead
   (witnessed: a sieged tank's turret, Pole Star frame 10419);
   if the *firing unit* is a Scarab (0x55), its Reaver. A hallucinated firing unit sets bullet
   flag 0x2. Previous bounce target = null.
5. **Target**, from the firing unit's order target: with a target unit, sprite elevation =
   target's + 1, target = (unit, its sprite position). Otherwise elevation = firing unit's + 1,
   target = (null, firing unit's order target position).
6. **Behaviour** (table; a value above 9 fails creation, leaking the sprite; not
   in stock data):

| Behaviour | Creation |
|---|---|
| 0 fly, don't follow; 1 fly and follow; 7 bounce | Bounce sets bounces = 3. With a target unit and a non-null parent: **one draw** `rand(1)`; if `(r & 0xFF) <= miss_chance(parent, target)` (unsigned), flag 0x1 and the target position moves by `-(dirvec[d] * 30) >> 8` per axis, `d` the direction argument (the firing unit's facing, before spin). Move target = target position (16-bit, `set_flingy_move_target`: next waypoint too, facing target untouched). |
| 2 appear on target unit; 4 appear on target site | The same draw and test (one branch for both): only with the bullet's target unit (the firing unit's order target unit) and its parent both non-null. Since the test is `<=`, a chance of 0 still misses on a low byte of 0. On a miss, flag 0x1 and the **bullet** moves to its current sprite position minus that offset (`flingy_set_position`: exact position `(x << 8, y << 8)`, pixel position, then `move_sprite`, unconditionally and nothing else). The target position is not changed. |
| 3 persist on target site | Bullet moved to the target position. No draw. |
| 5 appear on attacker | Nothing. |
| 6 self-destruct | If the parent is not null: parent flag 0x80000000, then `kill_unit_without_death_animation(parent)` (`orders.md` 1.6.1). No draw. Witnessed: Scourge, Anthem frame 11623. |
| 8 attack 3x3 area | `i` = the firing unit's spread index (unit +0x1C0, low byte). Bullet spread index = `i`; target position `-=` table[i] per axis (16-bit). Move target = that. The unit's index becomes `i + 1`, or 0 if table[i + 1].x is 0. No draw. |
| 9 go to max range | `r` = max range (0 for ids >= 0x82 outside extended data). `(dx, dy) = dirvec[bullet facing] * ((r + 20) << 8) >> 8`, then each `>> 8` arithmetic. Target position = firing unit's sprite position + that (16-bit); move target = target position. No draw. |

The spread table (signed 32-bit pairs, subtracted): (1,1) (51,31) (7,12) (-36,-52)
(-49,25) (40,-46) (-4,-19) (28,50) (50,-15) (-54,-13) (11,-53) (15,-9) (-19,50) (-17,8), then the
(0,0) sentinel. The index therefore cycles 0..13.

**Miss chance** (`unit_attack_miss_chance`), attacker = the bullet's parent (so the
Reaver for a Scarab):

1. `c` = the target's cover (`unit_existing_cover_score`): 0 for an air target.
   Otherwise 0xFF if the target is not a building (`unit_is_building`: units.dat
   flag 0x1, false for ids from 0xE4), the neutral player (11) has a completed Dark
   Swarm (0xCA, `G+0x5CF4`), and the area query (`unit-finder.md` 4.2) over the target's
   collision box finds a 0xCA. Otherwise 0x77 if the tile under the target's sprite position has
   tile flag 0x00100000 (`get_map_tile_flags_at`, position / 32 truncating toward
   zero); else 0.
2. If either unit is in the air (`unit_is_air`: unit flag 0x4), `c`.
3. If the attacker's terrain elevation is at least the target's, `c`. Elevation
   (`get_terrain_elevation_at_position`) reads the creep-original tile where one is
   recorded: 2 if the minitile is high, else 1 if mid, else 0.
4. Otherwise `max(c, 0x77)`.

So under Dark Swarm every roll misses; uphill (ground to ground) misses `0x78 / 0x100` of the
time; the draw is made whenever there is a target unit and a parent, whatever the chance.

### 1.5 Hits from a bullet (`hit_unit`)

With flag 0x2: `hallucination_hit(target, weapon, bullet facing, parent)` (1.8). Otherwise
`do_weapon_damage(target, bullet_damage_amount(bullet, target), weapon, divisor, bullet facing,
parent, bullet player)`.

**Damage amount** (`bullet_damage_amount`), 24.8 fixed:

- Effect 5 (nuclear): `m` = displayed max hp, plus units.dat max shields if the type has
  shields; `d = max(m * 2 / 3, 500)`, signed division; `d << 8`.
- Otherwise `(damage + bonus * upgrade level) << 8`, the level of the weapon's upgrade for the
  **bullet's** player, all unsigned 32-bit.

### 1.6 Melee (`apply_melee_weapon_damage`)

No order target unit: nothing. Weapon = ground weapon (0x82 for an unburrowed Lurker). A
hallucinated attacker: `hallucination_hit`. Otherwise `do_weapon_damage(target, ((u16)(bonus *
level) + damage) << 8, w, 1, attacker facing, attacker, attacker player)`. No bullet, no miss
roll, no cover: melee ignores Dark Swarm and high ground.

### 1.7 The damage pipeline (`do_weapon_damage`)

All values 24.8 fixed, signed 32-bit compares unless noted.

1. Return if the target's hp is 0 or it has unit flag 0x04000000 (invincible).
2. Power Overwhelming (cheat 0x4, outside multiplayer): damage 0 when the attacking player's
   slot type is not human (`cheats.md` 2).
3. Hallucinated target: `d *= 2`.
4. `d = (acid spores << 8) + d / divisor`, unsigned division; `d = max(d, 0x80)`.
5. **Defensive matrix** (u16 matrix hp `M`, if not 0): `a = d <= M ? d : M`; `d -= a`;
   `damage_defensive_matrix(a)`: if `a < M`, `M -= a`; else `M = 0`, matrix timer
   0, front images 0x173..0x175 and back 0x176..0x178 removed. Then, if the timer is still set
   and the unit is not burrowed, a hit overlay `0x179 + size index` on the unit or its subunit
   (added inside `damage_defensive_matrix`; witnessed frame by frame, TvZ 16790 to 16865).
6. **Shields**, if the type has shields and shields `>= 0x100`: unless damage type 4 (ignore
   armor), `sa = plasma shields level (upgrade 0x0F) << 8` and `d = sa < d ? d - sa : 0x80`.
   Then `s = min(d, shields)`, `d -= s`.
7. **Armor**, unless damage type 4: `ar = (units.dat armor + armor bonus) << 8`,
   `d -= min(d, ar)`. Armor bonus (`unit_armor_bonus`, u8): the type's armor
   upgrade level; with the Brood War flag (`G+0x10350`) set, +2 for 0x27 Ultralisk with
   Chitinous Plating (upgrade 0x34) and **always** for 0x30 Torrasque (hero flag).
8. **Size** (`scale_damage_for_unit_size`): `d = (factor * d) >> 8`, unsigned
   32-bit, factor indexed `type * 5 + size`:

   | Type \ size | 0 independent | 1 small | 2 medium | 3 large |
   |---|---|---|---|---|
   | 0 independent | 0 | 0 | 0 | 0 |
   | 1 explosive | 0 | 0x80 | 0xC0 | 0x100 |
   | 2 concussive | 0 | 0x100 | 0x80 | 0x40 |
   | 3 normal | 0 | 0x100 | 0x100 | 0x100 |
   | 4 ignore armor | 0 | 0x100 | 0x100 | 0x100 |

9. If `s == 0` and `d < 0x80`: `d = 0x80`. So a hit that touched no shields always takes at least
   half a hit point, even through a full matrix or against size 0.
10. `damage_unit(target, d, attacker, player, reveal = weapon != 0x22)` (1.9).
11. If `s != 0`: shields `-= s`; if the damage type is not 0 and shields are now not 0, the
    shield overlay (1.8).
12. `unit_update_strength`: the air and ground strengths, synced unit state that
    captures compare (`unit-timers.md` 3.6).

### 1.8 Hallucinated hits and the shield overlay

`hallucination_hit`: nothing if hp is 0 or invincible. With an attacker:
`unit_was_hit(target, attacker, weapon != 0x22)`, and the local "under attack" notification
(`notify_unit_attacked`, UI only). Then, attacker or not: if the type has shields, shields
`>= 0x100` and damage type not 0, the shield overlay. No damage, no matrix, no spores.

Shield overlay (`show_shield_overlay_for_direction`): image 0x1A8 added at the top of
the sprite's image list, direction index `((facing - 0x7C) >> 3) & 0x1F` (unsigned), offset from
the main image's shield LO table, indexed by the main image's direction field and **not negated
for a flipped main image** (`sprites.md` 5.1). It takes an image slot. Witnessed frames 3828 to
3845 (`polestar-f3800`): list head, offset (5, 8) with the main image flipped.

Witnessed: hallucinated melee hits at 20574 and 20576 of a legacy 1.09 game
(`hallu-windows`).

### 1.9 Hit points, death and credit (`damage_unit`)

Nothing if hp is 0. Then `unit_was_hit(unit, attacker, reveal)` if the attacker is not null.

- **Not lethal** (`d < hp`): `hp -= d`; strength; flame state if completed with a damage
  overlay (`unit-timers.md` 3.8); the UI notification if the attacker's player differs and
  `reveal`.
- **Lethal**: a non-building transport (`unit_can_transport_units`, so an Overlord without
  Ventral Sacs is skipped) kills each of its 8 passenger slots
  (`transport_get_loaded_unit`) that is not removed (`unit_is_removed`: no sprite)
  and whose order is not Die (`kill_unit`, then `record_unit_death_statistics(passenger, player)`);
  `hp = 0`; `kill_unit`; `record_unit_death_statistics(unit, player)` (`unit-timers.md` 3.10).
  Then if the attacker is not null and `units_are_enemies(attacker, unit)`, the attacker's kill
  count (unit +0xD3, u8) increments, saturating at 0xFF (`increment_unit_kills`).
  Its tail also credits an Interceptor's hangar parent. Read from the 32-bit build, whose body
  is plain (kill byte +0x8F): a loop that increments the unit's byte (saturating), then
  while the unit is an Interceptor (0x49) with a non-null hangar parent (32-bit +0xC0, read by
  (unnamed)) moves to the parent and increments again. Only the Interceptor type climbs: a Scarab
  that is itself credited (never through a bullet, whose parent is already the Reaver) does not
  credit its Reaver. An orphaned Interceptor (its Carrier died, which nulls the link) credits only
  itself. The caller then calls an empty function.

Credit goes to the bullet's parent and player, so a Scarab's kill counts for the Reaver and a
turret's for its base. A parent that died in flight is null (2.3): no kill count, but the score
still goes to the player. A Spider Mine and an Infested Terran fire their own weapon, so their
kills count for themselves, not the Vulture (`special-units.md` 1.2, 1.3).

**Boundary.** This spec owns the killing hit: the passenger kills, `hp = 0`, the score records
and the kill count above, in that order. What `kill_unit` and the Die order then do is
`death.md`. Other kills that do not go through `damage_unit` (spells, self-destruct, timed life)
give no kill count here.

### 1.10 The hit reaction (`unit_was_hit`)

`combat-orders.md` 1.3 summarises this for its consumer (Player Guard's retaliation); this is the
full reading.

1. Return if the attacker is null or has the victim's player.
2. Victim's last attacking player (+0xD4) = attacker's player.
3. Computer-AI victims only (unit +0x1C8 not null): if its previous attacker (+0xB8) is null,
   set it to the attacker, and copy both fields to its turret.
4. `ai_unit_was_hit` (`computer-ai-military.md` 7): returns unless the victim's
   player is a computer. It may already order the victim; step 7 reads the previous attacker
   after it.
5. **Reveal**: if `reveal`, the attacker is not invisible to the victim (`unit_is_invisible_to`:
   cloak flags 0x300 and not detected by the victim's player) and the victim's player is below
   8: `reveal_fog_area(attacker position, attacker air, 1 << victim player, range 1)`
   (`vision.md` 1.3).
6. `src` = the attacker, or its bunker (`related`, +0xC0) if it is in one. Witnessed: a
   unit hit by a Marine in a Bunker, `tvz-f9110` (frame 9122), frame by frame.
7. If `should_switch_attack_target(victim, victim's previous attacker, src)` (`src`
   differs and is an enemy; and the current one is null, unattackable, not an enemy, or out of
   weapon range while `src` is in range):
   - Larva (0x23): nothing.
   - Burrowed, not irradiated, not a Lurker: if it can burrow, `begin_unburrow`.
   - A building, or a non-worker that `can_attack_unit(victim, src)`: previous attacker = `src`,
     copied with last attacking player to its turret.
   - Otherwise, except a burrowed Lurker (without AI always; with AI while irradiated,
     (unnamed) being the irradiate timer): **flee**. `s` = the victim, or its base if it is a
     subunit. If orders.dat column (unnamed) (OpenBW's `unk11`, `UNKNOWN_11` in the generated
     rules: set for the idle and guard orders, clear for every gathering order) is set for `s`'s
     order, it can move, it is not a guard off its home (`guard_ai_unit_at_home`,
     exact position) and its cover is not 0xFF: issue Move (6) immediately (clearing the queue)
     to the flee point. Witnessed at frame 3828 (`polestar-f3800`).
8. Computer-AI victims stop here. Otherwise, **alert**: border query (`unit-finder.md` 4.1)
   `[x - 96, y - 96, x + 96, y + 96]` around the victim's sprite position. Each other unit of the
   victim's player that is not an Arbiter-family unit, not a worker, not burrowed, has an attack
   capability and passes `should_switch_attack_target(it, its previous attacker, src)` gets
   previous attacker = `src` (and its turret both fields; its own last attacking player is not
   written). Result order is the query order.

**Flee point** (`find_reachable_position_near_target`): `dir` = direction from the
attacker's sprite position to the victim's. For `L` in 192, 128, 64, 32, 16: `p` = victim's
position + `(dirvec[dir] * L) >> 8`, clamped to `[0, map - 1]` per axis. Taken at once if the
victim lacks the primary pathing flag; otherwise only if it is in the victim's pathing group and
`ai_unit_can_reach_position` (`ai_regions_are_reachable` of the victim's player,
`computer-ai.md` 2.4). If none qualifies, the victim's own position. For a human's unit the
flood's answer is the pathing-group test's, since the region targets it reads are only set for
computer players, but in a game with AI data it still writes that player's reachability cache. An
accepted point becomes the home of a victim with guard AI (`set_guard_ai_home`).

## 2. State

### 2.1 Per bullet

| Field | Offset | Meaning |
|---|---|---|
| flingy | 0x00..0x67 | position, exact position, speeds, directions, move target, next waypoint, facing target, flags (`movement.md` 2), sprite |
| player | 0x68 | firing unit's player at creation |
| state | 0x69 | 0..6, 2.2 |
| order signal | 0x6B | bit 0x1 set by the bullet's script |
| target | 0x78 / 0x80 | position (i16 x, y) and unit |
| weapon | 0x88 | |
| death timer | 0x89 | u8 |
| flags | 0x8A | 0x1 missed, 0x2 hallucinated |
| bounces remaining | 0x8B | u8 |
| parent | 0x90 | 1.4 step 4 |
| previous bounce target | 0x98 | unit |
| spread index | 0xA0 | behaviour 8 |

The unit-shaped fields order state (0x6A), order signal (0x6B), fog unit type (0x6C), order timer
and the three cooldowns (0x70..0x73) read 0, 0, 0xE4, 0 and 0 on every live bullet of every
capture, whatever the slot held before, so creation writes them *(witnessed; the writer is not
traced)*. Apart from the signal, bullet code never reads them.

### 2.2 States (`step_bullet_frame`; table)

Every state change writes state, order state 0 and the target through
`set_object_order_target_unit` when there is a target unit, **refreshing the
target position to that unit's current sprite position**, or `set_object_order_at_position`
 with the stored position. "Dies" below is: state 5 by that rule, then the Death
animation (1) forced (`unit_set_iscript_animation`, stepped once inline).

| State | Step |
|---|---|
| 0 init (`step_initializing_bullet_frame`) | Nothing until signal bit 0x1. Then clear it and: behaviours 0, 9 → state 1, anim GndAttkInit (2); 1 → 2, GndAttkInit; 7 → 3, GndAttkInit; 8 → 6, GndAttkInit; 3 → 4, SpecialState2 (0xE); 2, 4, 5, 6 → 5, Death. The animation is forced and stepped inline, then the new state's step runs **in the same call**. |
| 1 move (`step_moving_bullet_frame`) | Flingy step (`step_flingy_and_commit`, `movement.md` 5). If the pixel position is outside `[0, map width) x [0, map height)`, death timer = 0. Clamp to the map (`flingy_clamp_position_to_map`: an out-of-range axis is set to 0 or size - 1 and the exact position of both axes is rebuilt from the pixel position). `t` = timer; timer = `t - 1` (u8). Dies if `t == 0` or the position equals the move target. |
| 2 follow | No target unit: state 1. Missed (flag 0x1): state 1 (with the unit, so the position refreshes). Otherwise move target, next waypoint and facing target = the target's sprite position (`set_flingy_move_target_and_waypoints`, writing only what differs; a changed move target goes through `set_flingy_move_target`, so turn pending is set and the bullet turns, which the cumulative turn-rate increase of `movement.md` 5.6 shows: witnessed, Dragon's Lair frame 9100, `dlair-long`). Then the state-1 step. |
| 6 hit near target | As 2, except the point is the target's sprite position minus spread[index], each axis clamped to `[0, size - 1]`. |
| 3 bounce | If a target unit and not missed: move target and waypoints = its sprite position. Flingy step; out of bounds sets the timer to 0, which this state never reads; clamp. At the move target (position equal to move target after the clamp): bounces `-= 1` (u8), and dies if the result is 0. Else, if the parent is not null, search (below); previous bounce target = current target (parent null or not). Found: SpecialState1 (0xD) forced and stepped inline, **then** target unit = found (position not refreshed). Not found: dies. |
| 4 persist | `t` = timer; timer = `t - 1`. `t == 0`: dies. Else if `(t - 1) % 7 == 0`: `do_missile_damage` directly. |
| 5 dying | If the sprite is gone: unlink from the active list, insert into the free list at the second position, active count `-= 1`. |

**Bounce search**: `find_unit_in_square_with_callback(bullet sprite position, 96)` (
border query, `unit-finder.md` 4.1, first accepted), callback `is_valid_bullet_bounce_target`,
in order: `can_attack_unit(parent, u, 1)`, not invisible to the parent's player,`
units_are_enemies(parent, u)`, not the current target and not the previous bounce target.
Witnessed: Mutalisk glaives from Fighting Spirit 2v2 frame 7972 (`fs2v2-long`).

**Bounce damage**: the bullet's SpecialState1 and Death scripts call `DoMissileDamage`, so each
arrival hits the old target before the target changes; the divisor is `3^(2 - bounces)` in u8
arithmetic: 1, 3, 9 for the three hits. A missed bounce bullet keeps flag 0x1 for all three and
stops tracking, so its later "bounces" happen on consecutive frames at the same point with no
damage.

### 2.3 Unit references

`clear_unit_references_from_bullets`, called from `unit_death_cleanup`,
`hide_unit`, `move_unit_to_unit_position`, `detach_unit_references_and_reset_movement` and the
removal cleanup: for every active bullet, a target unit equal to the unit becomes null with the
target position set to its sprite position; a parent equal to it becomes null. **The previous
bounce target is not cleared.** Cloaking, burrowing and stasis clear nothing; a bullet keeps
following and hitting a cloaked or burrowed unit.

### 2.4 Globals

| Global | Address | Carried between frames |
|---|---|---|
| active list head, tail | | yes |
| free list | | count only (`kernel.md` 4) |
| active count | | yes; read by the 0x67 cap |
| last bullet spawner, last side | | yes |
| lurker hit ring, row, fill | | yes, 5.4 |
| bounce search arguments |/648/650 | scratch |
| air splash candidates, count | * | scratch, 5.2 |
| splash mode | | scratch |

## 3. Ordering and RNG

### 3.1 Within a frame

- Bullets are stepped in `step_bullets` (`kernel.md` 3.1 pass 5), from the head,
  next chosen before the step. Per bullet: context flingy and bullet = it (the context unit stays
  stale, `iscript.md` 4); visibility point update; sprite step (its iscript); if the sprite
  emptied, the bullet's sprite reference becomes null; then `step_bullet_frame`.
- The visibility point update (`update_visibility_point`) is skipped for no sprite
  or a hidden one (sprite flag 0x20). Otherwise the sprite's visibility mask becomes the
  complement of the low byte of the flag word of the tile under the sprite's position (the
  players that see the tile), written only when it changes; a change in the local player's bit
  also sets image flag 0x1 (redraw, local only). It writes nothing else, and its input is synced
  tile vision. Witnessed with the sparks' sprites (Pole Star, frames 96 to 104).
- A bullet created during the unit step goes to the second position before the bullet walk
  starts, so it is stepped in the same frame. No stock Init animation signals before its first
  wait (checked over all 398 scripts), so the signal always comes from the bullet's own step with
  itself as context flingy. Of the Init animations that send `SignalOrder(1)`, 33 do it after a
  single `Wait(1)`: such a bullet leaves state 0 in the frame it was fired. One waits 5 first
  (iscript 236), and two are unit scripts (92, 193). Most Death animations reach
  `DoMissileDamage` before any wait, so an appear-type bullet (2, 4, 5, 6) usually hits in its
  firing frame's bullet pass; six (246, 258, 268, 292, 296, 298) wait 1 to 16 waits first. Which
  weapon uses which script was not tabulated.
- A bullet created during the bullet walk is not stepped that frame.
- A bullet's Death animation started by its step runs `DoMissileDamage` inline; the bullet is
  freed in the first later bullet step whose sprite step empties the sprite.

### 3.2 Draws

| Source | Where | Condition |
|---|---|---|
| 0 | launch spin, `initialize_bullet` | spin not 0 and parent is not the last spawner |
| 1 | miss roll / | behaviours 0, 1, 2, 4, 7, with a target unit and a non-null parent |
| 0x3A | air splash pick, `do_missile_damage` | effect 0x18 with 2 or more candidates |
| 0x0C, 0x0D | cooldown jitter, `do_attack_main` / `unit_try_stationary_attack` | when an attack starts (`combat-orders.md` 1.5), before any bullet of it |
| 4 | `AttackMelee` sound | `iscript.md` 5.6 |

Per bullet the order is: Init iscript draws (inline, in sprite creation), spin, miss. With damage
factor 2 the whole sequence happens twice. Spell effects may draw; not read here.

## 4. Observability

- **Bullet slots are observable** through the stale record `initialize_flingy` reads (1.4 step
  1, `kernel.md` 4), so the free list's order matters: `0, N-1, ..., 1` at game start, allocation
  from the head, a freed slot at the second position (witnessed on Pole Star, `kernel.md` 5.1).
  List order is observable too, through the order hits land and draws happen.
- **Target position** matters for the position spells (plague, stasis, dark swarm, disruption
  web, maelstrom) and as the fallback move point when the target unit is cleared.
- **Unit identity leaks** through stored unit references compared by identity: the previous
  bounce target is never cleared, so a new unit in a dead one's slot is excluded from that
  bullet's next bounce; the lurker ring and the last spawner compare by identity too.
- **Kill count** (+0xD3) is read by the UI and by the bot layer; it never changes simulation.
- **Previous attacker** (+0xB8) and **last attacking player** (+0xD4) are read by acquisition
  (combat-orders) and the computer AI.
- The local "under attack" notification and minimap flash write only local UI state.
- Shield and matrix overlays are drawing, except that each takes an image slot.

## 5. Limits and failure

### 5.1 The bullet pool

Pool and the 0x67 cap: 1.4. A refused bullet makes no draw. Fire-twice weapons try twice.

### 5.2 Explosion dispatch (`do_missile_damage`, table)

| Effect | Name | Action | Handler |
|---|---|---|---|
| 0 | none | nothing | |
| 1 | normal | Target null: nothing. Missed: if the target has computer AI and the parent is not null, `unit_was_hit(target, parent, 1)`. Else `hit_unit(target, bullet, 3^(2 - bounces))` for behaviour 7, divisor 1 otherwise. | |
| 2, 3, 5 | radial splash, enemy splash, nuclear | 5.3 | `splash_full` / `splash_lurker` |
| 4 | lockdown | target alive: `apply_lockdown(target, 0x83)` | |
| 6 | parasite | target alive: sound, `unit_add_parasiting_player(target, bullet player)`, `ai_unit_was_hit(target, parent, 0, 0)` if parent | |
| 7 | broodlings | parent and target alive: `ai_unit_was_hit`, `spawn_broodlings(parent, target)` | |
| 8 | EMP | `apply_emp_shockwave_at_position(bullet position, parent)` | |
| 9 | irradiate | target alive: sound, `apply_irradiate(target, parent, bullet player)` | |
| 0xA | ensnare | `apply_ensnare_at_position(bullet position, parent)` | |
| 0xB | plague | `apply_plague_at_position(target position, parent)` | |
| 0xC | stasis | target position not (0, 0): `apply_stasis_field_at_position` | |
| 0xD | dark swarm | `create_dark_swarm_at_position(target position, bullet player, parent)` | |
| 0xE | consume | parent and target alive: `consume_unit(parent, target)` | |
| 0xF | yamato | target not null: `hit_unit(target, bullet, 1)`, **no miss check** | |
| 0x10 | restoration | target alive: sound, `restore_unit(target)` | |
| 0x11 | disruption web | `create_disruption_web_at_position(target position, bullet player, parent)` | |
| 0x12 | corrosive acid | target and not missed: `hit_unit(target, bullet, 1)`; then unless hallucinated, `apply_corrosive_acid_at_position(bullet position, bullet player)` | |
| 0x15 | optical flare | target alive: `apply_optical_flare(target, bullet player)` | |
| 0x16 | maelstrom | target position not (0, 0): `apply_maelstrom_at_position(target position, parent)` | |
| 0x18 | air splash | 5.3 | `collect_air_splash_target`, `splash_air_secondary` |
| 0x13, 0x14, 0x17, > 0x18 | mind control, feedback, unused | fatal error "CBullet: Damage" | |

"Alive" is `unit_is_removed_or_dying` false. "Bullet position" is its sprite position; "target
position" the stored one, refreshed by the last state change (2.2), so a position spell cast on a
unit lands where that unit was when the bullet died. Only effects 1 and 0x12 read the missed flag;
every spell effect lands whether or not its bullet missed. The handlers are specified in
`spells.md` and `spells-protoss.md`.

### 5.3 Splash

**Ground** (effects 2, 3, 5): area query (`unit-finder.md` 4.2, every unit, x-array order) over
the bullet's sprite position `± outer`. Callback `splash_full` (mode 1); weapon 0x6D (Subterranean
Spines) uses `splash_lurker` instead. For each candidate `u`, `splash_full`:

1. Skip `u == parent` unless the weapon is 0x54 (Psionic Storm).
2. Effects 3 and 0x18: skip `u` of the bullet's player unless it is the target.
3. Skip unless `check_weapon_targeting_flags(w, u)` (not invincible; air bit 0x1 or
   ground bit 0x2; 0x4 mechanical, 0x8 organic, 0x10 not building, 0x20 not robotic (units.dat
   0x4000), 0x80 organic or mechanical).
4. Skip unless within outer (`bullet_is_within_distance_of_unit`: `u`'s collision box
   with right and bottom + 1; per axis gap = `p - (right + 1)` if not negative, else
   `max(left - p, 0)`; `approximate_distance(gap x, gap y) <= r`, unsigned).
5. Weapon 0x54: skip if the storm timer (+0x1A7) is set, else set it to 1.
6. Within inner: `hit_unit(u, 1)`, done.
7. Skip burrowed `u`.
8. `hit_unit(u, within medium ? 2 : 4)`.

**Lurker** (`splash_lurker`): steps 1 to 3 (with step 2 for every effect: same player only if it
is the target), then within **inner** only; then, if the parent is not null, skip if the pair
(parent, `u`) is anywhere in the ring (5.4), else record it in the current row if that row has
fewer than 16; then `hit_unit(u, 1)`. Burrowed units are hit.

**Air** (effect 0x18): count = 0. Area query `± outer` with `collect_air_splash_target`: steps
1 to 4 of `splash_full`; then if `u` is the target and within inner, the list becomes just `u`
and the query **stops**; otherwise `u` is appended. With one candidate it is hit; with more, the
one at `rand(0x3A) % count` (the 15-bit draw, unsigned); each with divisor 1. Then a second area
query with `splash_air_secondary` (mode 0): steps 1 to 5 of `splash_full`, skip burrowed, skip
the target and Interceptors (0x49), then divisor 2 within medium, else 4. The randomly picked
unit can be hit again by the secondary pass unless it is the target.

Hallucinated bullets run the same queries and the same draw, ending in `hallucination_hit`.

### 5.4 The lurker hit ring

32 rows of 16 (lurker, unit) pairs. `advance_lurker_hit_tracking_frame` runs once
per frame in the unit step (`kernel.md` 3.2 pass 13): row = `(row + 1) % 32`, that row zeroed,
fill = 0. So a pair hit in frame F's bullet pass cannot be hit again by any spine until frame
F + 32. A full row records nothing more that frame, but the hits still land.

## 6. Differences from OpenBW (1.16.1)

- **Target position refresh.** Every bullet state change rewrites the target position from the
  target unit. OpenBW fixes it at creation. Position spells cast on a unit use its position at
  impact, not at firing.
- **Size table**: size 0 (independent) takes factor 0 from every damage type, normal and ignore
  armor included; OpenBW zeroes only explosive and concussive.
- **Armor bonus**: Torrasque always +2; both +2 cases need the Brood War flag. OpenBW: Chitinous
  Plating on any Ultralisk, unconditionally.
- **Missed normal hit** on a computer-AI target calls `unit_was_hit`; OpenBW does nothing.
- **0x67 cap** is 80% of the bullet capacity (320 with the extended pool); OpenBW fixes 80.
- **Lurker splash** may hit a same-player unit that is the bullet's target; OpenBW skips every
  same-player unit.
- **Bounce search** excludes units invisible to the parent's player *(OpenBW's
  `unit_can_attack_target` may cover this; not compared)*.
- **Hallucination hit**: the shield overlay appears even without an attacker.
- **Kill credit**: SC:R increments the attacker's kill byte when the victim is an enemy; OpenBW
  leaves it as a to-do.
- **Hit reaction**: SC:R records the previous attacker unconditionally only for computer units,
  runs the ally alert only for non-computer victims, and filters alerted allies on Arbiter
  family, worker, burrowed and attack capability; the flee test adds a reachability check and
  writes the computer AI's guard home. OpenBW's `on_unit_damage` has the same shape otherwise.
- **Source ids**: spin draws use 0, not the weapon id. They are debug-only.
- `hide_unit` and the other removal paths clear bullet targets and parents (2.3); OpenBW's
  equivalent not compared.
- **ShieldBattery**: no `LogicFix` touching this subsystem was looked for yet.

## 7. Design notes

- **Instantaneous bullets.** Behaviours 2, 4, 5 and 6 never move and go straight to dying; with
  a `Wait(1)` Init and an immediate `DoMissileDamage` Death they resolve in the frame they are
  fired, and only their sprite's Death animation keeps the slot (3.1 lists the exceptions). They still need
  the pool count, the draws and the ordering, but not a flight state.
- **A bullet in flight depends on** its target unit's sprite position (follow, bounce, 3x3), the
  map size, its flingy rules, the RNG only at creation, and unit references cleared at death or
  hide. Nothing about it is read by units until it hits, so a flying bullet is a pure function of
  its state and its target's path.
- **Weapon forward offsets** are per-game state initialised from the rules (`iscript.md` 10).
- **Damage** is one pure function of (target state, amount, weapon, divisor) plus the reaction;
  test it exhaustively against the table in 1.7.
- **Splash keeps its own query buffer.** A hit's reaction can run its own area query
  (`unit_was_hit`'s ally alert, 1.10) while the splash walks its candidates, so the two cannot
  share one. The air splash counts its candidates, draws, then walks the same list again for the
  pick, rather than storing them: nothing changes between the two walks.

## 8. Open questions

- Resolved: the spell handlers in 5.2 and `spell_order_is_invalid` (`spells.md` 1.4, 2, 3;
  `spells-protoss.md`).
- Not yet read in full: `ai_unit_can_reach_position` for a computer player. The tail of
  `increment_unit_kills` (the Interceptor parent credit, 1.9) and `unit_update_strength`
  (`unit-timers.md` 3.6) are read. (`can_attack_unit`, `units_are_enemies` and `unit_has_attack_capability` are in
  `combat-orders.md`.)
- That human players' units never have unit +0x1C8 (AI) set is *(inferred)*; every "computer AI
  only" branch above rests on it.
- Weapon ids 0x82..0x8F read table padding, assumed zero (no flingy, factor 0).
- What draws a failed flingy initialisation leaves behind (Init scripts of images created before
  the pool ran out).
- Whether a new game reloads the weapons table, resetting forward offsets changed by a previous
  game in the same process.
- Witnesses needed: a uphill miss (draw and 30-pixel offset), a glave wurm's three hits, an air
  splash pick among two or more candidates (the Corsair's splash at Anthem is witnessed, not
  whether it drew), a lurker spine ring, a storm's timer, and a plague cast on a moving unit.
