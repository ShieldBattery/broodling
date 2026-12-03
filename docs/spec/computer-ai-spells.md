# Computer AI: spell casts

How a unit with AI decides to cast a spell and at what: `ai_spell_cast`, its
target searches and filters, the per-player spell mark, the target marks, and what the casting
order does differently for a unit with AI. The spells' own orders and effects are the human ones
(`spells.md`, `spells-protoss.md`). Code: `crates/broodling-core/src/ai/spells.rs` (the chains)
`ai/spell_targets.rs` (the searches) and `ai/spell_filters.rs` (their filters). What is witnessed is in 7 and `computer-ai-status.md`.

## 1. `ai_spell_cast(unit, react)`

Callers: `unit_ai_military` (react 0, `computer-ai-military.md` 4.3), `ai_unit_was_hit` (react
1, `computer-ai-military.md` 7), AI Guard (0xA0, react 0, `computer-ai-guards.md` 7), the Medic
idle order 0xAF with AI (react 0), and the building turn's Comsat (react 0, no case: nothing).
True means the unit took (or kept) a cast and the caller's turn ends.

1. Not reacting: nothing while the player's **spell mark** (PlayerAi +0x425 in 64-bit, +0x22D in
   32-bit; `ai_player_can_cast_spell` tests it for 0) is set.
2. **The prologue's obfuscated block.** `rdtsc % 100`; below 25 a block of opaque-predicate
   jumps (`clc; jae`, `jg`/`jle` pairs into the middle of instructions) reads
   `KUSER_SHARED_DATA` (0x7FFE0000: the OS version at +0x26C/+0x270, the tick count at +0x320
   and its multiplier at +0x4) and calls `GetTickCount`; when the two clocks disagree by more
   than 7500 ms it calls a tamper report. Every path rejoins the switch
    with the unit and `react` intact (`rbp`, the Spawn Broodlings queue flag, is
   zeroed before the `rdtsc` on both paths). Read by linear disassembly: **no game state, no
   draw**.
3. A switch on the unit type; any other type returns false.

Each spell in a chain is tried as follows: `ai_spell_use_requirements_met(unit, order, tech)`
(the energy of the order's tech, `unit_has_insufficient_energy`, then
`check_tech_use_requirements(tech) == 1`); then its search (3); then:

- **already casting it**: the unit's order is the spell's and its order target unit equals what
  the search returned (a null equals a null): **return false**, without trying the next spell;
- `ai_issue_target_order_and_mark(unit, order, target, mask)`: no target, or one
  whose `ai_spell_flags` (Unit +0xD6) has `mask`: fails, **next spell**. A unit not already in
  that order takes it at once at the target (`issue_immediate_order_targeting_unit`: order flag
  1, the target's sprite position, fog type 0xE4) and the target gets `mask`; a unit already in
  that order (at another target) keeps it. Either way **return true**.

The last spell of a chain returns false where another would go on.

| Type | Chain (order, tech, mask 1 unless given) |
|---|---|
| Ghost (0x01) | Lockdown (0x73, 1); then the nuke (2.1) |
| Science Vessel (0x09) | EMP (0x7A, 2); Defensive Matrix (0x8D, 6); Irradiate (0x8F, 7) |
| Battlecruiser (0x0C) | Yamato Gun (0x71, 8) |
| Medic (0x22) | Restoration (0xB4, 0x18) with the cached Medic's fallback (2.2); at full energy, Optical Flare (0xB9, 0x1E) |
| Queen (0x2D) | 2.3 |
| Defiler (0x2E) | Plague (0x90, 0xF); Dark Swarm (0x77, 0xE) |
| Corsair (0x3C) | Disruption Web (0xB5, 0x19) |
| Dark Archon (0x3F) | Feedback (0xB8, 0x1D); Mind Control (0xB6, 0x1B); Maelstrom (2.4) |
| High Templar (0x43) | Psionic Storm (0x8E, 0x13); at full energy, Hallucination (0x94, 0x14) |
| Arbiter (0x47) | Stasis Field (0x93, 0x16); Recall (0x89, 0x15) |

"Full energy" is `unit_energy_displayed` (energy >> 8, a byte) equal to
`unit_max_energy_points` (`unit_max_energy` >> 8: 250 for a hero or with the type's energy
upgrade, else 200).

### 2.1 The nuke

After Lockdown fails or is not ready. No tech, no energy and no "already casting"
test:

1. `ai_nuke_cooldown_elapsed(player)`: player below 8 and elapsed seconds (game
   +0xE608) at least `nuke_rate` minutes (PlayerAi +0x40A) * 60 + the last launch time (+0x40C),
   32-bit unsigned. Both start at 0 (as `scn-ai-nuke` dumps them), so the first test passes
   until a campaign script's `nuke_rate` or `fake_nuke` writes them (`scn-ai-camp-nuke`).
2. `find_player_nuclear_silo_with_nuke(unit, 1, unit)`: the player's units in
   list order, the first Nuclear Silo with its missile ready (+0x130) whose missile's related
   unit is none, this Ghost, or a silo (as Nuke Train leaves it). None: false.
3. `ai_find_nuclear_strike_target(unit)`: `find_nearest_unit_in_area` over the
   map with `ai_nuclear_strike_target_filter`: not invisible to the caster and an
   enemy (no sprite visibility test, so a unit under fog counts), and the score of the square
   of half-size 0xC0 around it (`find_unit_in_square_with_callback`, a border query, with
   `ai_accumulate_nuclear_strike_score`) at least 800. Each unit of the square that
   is not invincible and is an enemy of the caster adds its health (`unit_current_health`) when
   it is a worker or cannot move (status 0x20000 clear); then, if it is a building that is an
   active detector, a Sunken Colony (0x92) or type 0x67, the sum is **set** to 800. 32-bit,
   unsigned. The candidate is among the units scored.
4. `ai_issue_target_order_and_mark(unit, 0x7E Nuke Paint, target, 1)` (1). Failed: false.
5. The silo's missile is related to the Ghost (`unit_set_related`), and `mark_ai_nuke_launched`
    sets the last launch time to the elapsed seconds; true.

A Ghost already in Nuke Paint keeps it and still goes through 5. The order then runs as for a
human (`special-units.md` 1.12), with two branches for a unit with AI: Nuke Ground tries to cloak
within three times sight range, and Nuke Track's end retreats to the nearest town region.

### 2.2 The Medic

Restoration ready: the search (3); already casting it: false; issued: true. Otherwise, if the
unit is its player's **cached Medic** (PlayerAi +0x6D0, `unit_is_cached_ai_medic`) and not in
0xB4: `ai_find_restoration_fallback_target` (none when reacting; else the map's nearest unit of
its player, parasited or under Maelstrom, that weapon 0x66 can target). Found and without mark 1:
immediate 0xB4 at it, mark 1, true. Then Optical Flare at full energy. Only `add_ai_to_trained_unit`
and `give_ai` cache a Medic (`cache_ai_medic`), so a map-placed Medic never takes the fallback.

### 2.3 The Queen

A campaign AI (player flag 0x20) draws once (`rand_synced(0x2A)`, the low byte of the 15-bit
value compared with 1) and goes to Parasite on a 1; a melee AI goes to Parasite at full energy.
Otherwise Spawn Broodlings first.

- **Parasite** (0x78, 0x12, **mask 4**): not ready: a campaign AI returns false, a melee one
  goes to Spawn Broodlings. Ready: the last of the chain.
- **Spawn Broodlings** (0x79, 0xD): not ready, or the mark fails: Ensnare. Issued: then
  `issue_order_at_position(unit, Move 0x06, its own position, queued)` (fog 0xE4, not clearing),
  true.
- **Ensnare** (0x92, 0x11): a melee AI below full energy returns false first. The last.

### 2.4 Maelstrom

Not `ai_spell_use_requirements_met`: the reserve is the energy of Maelstrom plus Mind Control
(`order_energy_cost` 0xBA + 0xB6, 100 + 150 in 1/256), capped at `unit_max_energy`, truncated to
16 bits for `unit_has_insufficient_energy`; then `check_tech_use_requirements(0x1F)`. The last.

## 3. Searches

Every search is `find_nearest_unit_around_unit(caster, r, filter)` (square of half-size `r`
around the caster) or, where "map" is written, `find_nearest_unit_in_area(caster,
map_search_bounds_pixels)` (`unit-finder.md` 4.4). `react` gives 0x120 to every radius search.
"Campaign" doubles the melee radius.

| Spell | Radius (melee / campaign) | Filter |
|---|---|---|
| Lockdown | 0x400 / 0x800 | common, weapon 0x20, not disabled; a moving Shuttle or Dropship with passengers, a Carrier or Reaver, or a unit whose order target is friendly |
| EMP | 0x800, shields then energy | common, shields (spellcaster), weapon 0x21, at least 200 shields (energy) shown among non-invincible enemies with shields (non-hallucinated spellcasters) in the 0xA0 square around it; the energy search only when the shields search found nothing and not reacting |
| Defensive Matrix | 0x800 | no matrix, not an enemy, an order target, not cloaked (status 0x100), maximum hit points shown 100 or more and 75 or fewer left, not invincible, not in stasis, not a building |
| Irradiate | 0x800 | common, not irradiated, weapon 0x22, organic, not a building, Larva, Egg or Lurker Egg; force, a melee AI, or a worker, Overlord or Medic |
| Yamato | map (react: 0x200) | common; a landed building that can attack, a Bunker with passengers, or (not an Egg) health 200 to 450 and not a hero |
| Restoration | 0x400 | its player's, weapon 0x66, health above 60, ensnared, plagued, irradiated, locked down, maelstromed or with acid spores |
| Optical Flare | 0x400 | common, not a building, not blind, an active detector or health above 80 |
| Parasite | 0x800 | common; not parasited by the caster's player (a campaign AI: by anyone); a campaign AI, an active detector, a transport, a spellcaster, a worker or health 300 or more; then weapon 0x38 |
| Spawn Broodlings | 0x800 | common, weapon 0x39, not a hero; force, health 100 or more, a worker, a Siege Tank (either mode), a Medic, or in orders 0x7B to 0x81 |
| Ensnare | 0x400 / 0x800 | common, weapon 0x3A, not ensnared, can move, order target friendly, area score |
| Plague | 0x1000 | common, weapon 0x3C, not plagued, not a hero, area score (hit points only) |
| Dark Swarm | 0x400 / 0x800 | common; its order target friendly, on the ground with no subunit, its ground weapon of behaviour 5; the candidate's (its turret's) ground weapon of behaviour 0, 1, 2, 4 or 7 with miss chance 0 against it. An air result gives its order target |
| Disruption Web | 0x800 / 0x1000 | common; its (a loaded Bunker's first passenger's) order target a friendly air unit; can attack (status 0x8000 clear); on the ground within 256 of the caster, or a Missile Turret, Bunker, Spore Colony or Photon Cannon (0x7C, 0x7D, 0x90, 0xA2) |
| Feedback | 0x400 / 0x800 | common, non-hallucinated spellcaster, not a landed building, not a hero, energy shown at least its health |
| Mind Control | 0x400 | common, not a hero; a loaded Shuttle or Dropship, one of 16 types (ids 5 + 0, 4, 7, 0x19, 0x1D, 0x22, 0x25, 0x28, 0x29, 0x39, 0x3A, 0x3E, 0x42, 0x43, 0x4E, 0x62), or minerals and gas each at least a Dark Templar's |
| Maelstrom | 0x400 / 0x800 | common, weapon 0x6C, organic, not maelstromed; a moving loaded Overlord; else not a building, order target friendly, not Larva, Egg, Cocoon or Lurker Egg, area score (organic unmaelstromed enemies) |
| Psionic Storm | 0x400 / 0x800 | common, weapon 0x54, area score |
| Hallucination | 0x400; none reacting | its player's, not invincible, not in stasis, not a building; an Archon, Scout, Arbiter or Carrier |
| Stasis Field | 0x400 / 0x800 | common, weapon 0x53, not a building, order target friendly, area score |
| Recall | map; none unless the caster's region is safe | its player's Carrier or Reaver (0x48, 0x51 to 0x53) with an order target and 10 shields shown or fewer |

**Common** (`ai_spell_target_passes_common_checks`): the candidate's sprite
visibility has the caster's player bit, it is not invisible to the caster (status 0x300 and no
detection bit), it is an enemy, not an Interceptor, Spider Mine or Scarab, and not in orders
0x51 to 0x53. **Friendly** order target: a unit of a player below 8 that is not an enemy of the
caster. **Weapon w**: `check_weapon_targeting_flags(caster, w, candidate)` (the splash test of
`weapons.md` plus flag 0x100, own units only). **Health**: `unit_current_health`, hit points
shown plus shields shown for a shielded type, signed. **Active detector**: detector type,
completed, not disabled, not blind.

### 3.1 The area score and the force flag

Psionic Storm, Plague, Ensnare, Stasis Field and Maelstrom score the 0x60 square around the
candidate with `find_unit_in_square_with_callback` (a border query, `unit-finder.md` 4.1) run
inside the nearest search: the health (Plague: hit points shown) of the enemies, not the caster,
not invincible, that the weapon can target, must reach 250 unless the **force flag** is set,
and must exceed twice the health of the non-enemies the weapon can target (the caster among
them). Sums are 32-bit unsigned.

The force flag is one game-wide global (`ai_spell_target_force`): Psionic Storm,
Spawn Broodlings, Irradiate and Maelstrom set it to their `react` before searching; Plague,
Ensnare and Stasis Field read it **without setting it**, so they see the last of those four
searches' `react`, from any player's caster, any frame earlier. It is not in the dumps; a game
imported mid-way starts it clear. The score globals (`ai_spell_target_score_accumulator`, the
non-enemy sum, the weapon id) are reset before each use and carry nothing.

## 4. The marks

- **Spell mark** (PlayerAi +0x425): set to 1 by `mark_ai_spell_cast_for_player`
  when a unit with AI completes the cast step of `order_cast_spell` (`spells.md` 1.3 step 8.5);
  counted down with the other two countdowns at the start of each spending turn
  (`ai_spend_money`). So after a bullet spell, no unit of the player casts until the next
  spending turn, except in reaction to a hit. The instant casts (Feedback, Mind Control,
  Hallucination, Recall) do not set it.
- **Target marks** (Unit +0xD6, `ai_spell_flags`): bit 1 for every spell, bit 4 for Parasite;
  cleared in `step_order` each time the unit's 9-frame order gate resets, after
  `update_ai_air_focus_for_unit`. So two casters of a player do not pick the same target within
  that window.

## 5. The cast for a unit with AI

`order_cast_spell`, at the cast step (`spells.md` 1.3 step 8), for a unit whose AI pointer is
set: with an order target unit and a weapon in 0x20..=0x6C, the order is given up
(`unit_begin_next_queued_or_idle_order`, nothing paid) when the target is irradiated and the
weapon is Lockdown, Irradiate, Parasite, Ensnare, Plague, Optical Flare or Maelstrom, or when the
target is disabled (Lockdown 0x20, Maelstrom 0x6C), parasited by anyone (0x38), ensnared (0x3A),
plagued (0x3C) or blind (0x6B). Other weapons in the range cast regardless. After the cast step,
the spell mark (4).

Before that, at the top of each run of the order and again at the iscript's `CastSpell`,
`spell_order_is_invalid` (`spells.md` 1.4) has a branch of its own for a unit with AI, by order:
Lockdown and Stasis Field refuse a disabled target, Parasite a parasited one, Irradiate an
irradiated one, Plague a plagued one, Ensnare an ensnared one, and **EMP Shockwave a target with
neither 100 energy shown (a non-hallucinated spellcaster) nor 100 shields shown**. A refused
order stops the unit and idles it with nothing paid and no spell mark. So the EMP search (3),
which asks only for 200 shields around the candidate, can pick a Zealot (60) that the order then
refuses; the target mark is gone by the next turn, the search picks it again, and the Vessel's
chain never reaches Defensive Matrix while that Zealot stands (`scn-ai-spells-v`).

A hallucination's copies of a computer's caster take AI as units it trained
(`create_hallucination_copy` ends with `add_ai_to_trained_unit(copy, copy)`): military AI for a
melee computer's Scout copies (`scn-ai-spells-p`). Spawn Broodlings does the same for a caster
with AI (`spawn_broodlings`: `add_ai_to_trained_unit(caster, broodling)`), which for
a Broodling is `add_broodling_ai`: the record of the region the Broodling stands
in, of the caster's player, woken from state 0 to 1, then `add_military_ai` forced
(`scn-ai-spells-z`).

## 6. Design

The searches run the finder's nearest search with a filter over `&Game`. The area score's
border query runs inside it as `Finder::border_each`, a walk over `&Finder` that yields the same
units in the same order as `border_query` and writes the visit marks only after it (a unit's first
x edge in the range is its left one unless that lies before the range; `unit-finder.md` 4.6).
Dark Swarm's miss chance tests the target
against player 11's Dark Swarms directly rather than through an area query, which for a box
narrower than any unit is the same inclusive intersection (`unit-finder.md` 4.2). Nothing
allocates.

## 7. Witnessed and marked

Built and witnessed, each to the end of its capture: Psionic Storm (a corpus game:
`aud-4418-f18960` across the cast, and the sparse `corpus-audit/c4418` to the game's end);
Restoration and Optical Flare, the spell mark holding the second Medic back
(`scn-ai-spells-t`); Hallucination and its copies' military AI (`scn-ai-spells-p`); Lockdown on
a Vulture attacking the Ghost's side, Irradiate by a Vessel with energy for it alone, and
the Yamato Gun across the map at a Missile Turret (`scn-ai-spells-t2`); Disruption Web on a
Marine shooting the Corsair's side, Feedback on a full Vessel (`scn-ai-spells-p2`); Plague,
Parasite (mask 4), Spawn Broodlings with the queued Move and the Broodlings' military AI, and
Dark Swarm by a burrowed Defiler, unburrowing through the order preamble (`scn-ai-spells-z`).
EMP Shockwave chosen at a Zealot and refused by `spell_order_is_invalid` every turn, the Matrix
behind it never reached (`scn-ai-spells-v`); EMP on an Archon, then Defensive Matrix on a Goliath
at half hit points attacking a turret (`scn-ai-spells-v2`); Ensnare by a Use Map Settings
(campaign) computer's Queen short of Spawn Broodlings' energy, on Hydralisks walking past to
attack (`scn-ai-spells-q`); Mind Control of a human Medic, which `give_ai` caches, and that
Medic's map-wide Restoration of a parasited Zealot (`scn-ai-spells-mc`); Maelstrom at full energy
with no Mind Control target (`scn-ai-spells-m`); Stasis Field (`scn-ai-spells-s`); Recall of a
shieldless Reaver attacking a Command Center, by an Arbiter in a safe region
(`scn-ai-spells-r`); Nuclear Strike by a Use Map Settings computer's guard Ghost at a human
Missile Turret out of its sight, chosen at 171 (Nuke Paint, the turret marked, the missile
related to the Ghost, the launch time 10), launched at 227, the Ghost retreating to its town
as the missile falls (534), the turret killed by the detonation (586, dead at 591)
(`scn-ai-nuke`). The fixes they found are outside this file: the
hallucination's and Broodlings' AI (5, `add_broodling_ai`), the generic requirement 0xFF11
passing a burrowed unit with AI (`production.md`), `spell_order_is_invalid`'s branch for a
caster with AI (5, `spells.md` 1.4), and Nuke Track's retreat (`special-units.md` 1.12).

Not witnessed, without a mark: the Medic's fallback on a maelstromed unit (the same search as
the parasited one), the Queen's campaign draw for Parasite, the Arbiter's Recall of a
Carrier, and Nuke Ground's cloak for a Ghost with Personnel Cloaking (the decloak on a later
Computer AI turn is `computer-ai-abilities.md` 1's, witnessed).

Every spell is built.
