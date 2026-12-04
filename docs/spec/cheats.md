# Cheats

What the cheat codes do to synced state. Read from the 64-bit 1.23.10g (build 13515) executable.
**Witnessed** by seven scenario replays (`docs/scenarios.md`): `cheat-grants`, `cheat-cwal`,
`cheat-gathering`, `cheat-requirements`, `cheat-vision`, `cheat-results` and `cheat-power`, each
matching its capture; and by two corpus games against computers, sparsely to their end:
`cheat-corpus-2000` (Operation CWAL, Show Me the Money, Food for Thought, whose effect on the
computer's spending it found) and `cheat-corpus-3566` (Medieval Man, Something for Nothing and
There Is No Cow Level). Of the corpus, 63 replays send a cheat; like every replay the soak
starts (`docs/soak.md`), each that starts plays to its end with nothing unbuilt reached.

## 1. The word

One process global, `cheat_flags` (u32): one word for the game, not per player. It
lies outside the game struct, so no dump holds it; the engine keeps it with the players
(`Players::cheat_flags`) and the oracle rebuilds it for an imported dump from the replay's Cheat
commands before the dump's frame (`cheats::word_before`). Nothing resets it at game start.

**Cheat (0x12, five bytes: the id and the word)**, `recv_cheat`: ignored unless
the game template allows cheats (`are_game_template_cheats_enabled`, template +0x11 =
1). Then `apply_cheat_flags_and_grant_resources`, which returns at once in
multiplayer: so only stock playback (and a single-player game) runs it; ShieldBattery playback
and a live multiplayer game never do (`live-vs-replay.md` A11). The sender does not matter: the
user byte only names a name the multiplayer message would print, and no slot is checked.

1. The word **replaces** the old one. Toggling happens on the sender, which XORs its copy of the
   word with the code's bit and sends the whole word.
2. If bit 0x1 changed, `clear_map_tile_flags_for_cheat` on the new word: with 0x1
   every tile's vision bits (0 to 15, not visible and not explored for each player) are cleared;
   without 0x1 but with 0x4000, the not-visible bits (0 to 7); else nothing.
3. The bits acted on once, in this order, each for every slot whose type is human (2), whoever
   sent it, and then cleared from the word: 0x10 Show Me the Money (minerals and gas +10000),
   0x40000 Whats Mine Is Mine (minerals +500), 0x80000 Breathe Deep (gas +500), 0x8 Something
   for Nothing (each upgrade 0 to 0x3B below its upgrades.dat maximum gains a level, through
   `player_set_upgrade_level`, so a Brood War upgrade only in a Brood War game; then
   `player_gained_upgrade` for the player's units). The cumulative resource counts are not
   touched. Resending a word with one of these bits grants again.

No cheat draws from the game's generator.

## 2. Readers

| Bit | Cheat | Where | Effect |
|---|---|---|---|
| 0x1, 0x4000 | Black Sheep Wall, War Aint What It Used To Be | `reset_tile_visibility_for_vision_update` | the refresh frame's reset of the not-visible bits is skipped (`vision.md` 1.2), so a tile seen stays visible |
| 0x2 | Operation CWAL | `step_remaining_build_time` (Protoss Build Self, Archon summon, Zerg Build Self, Unit Morph) and `step_train` (training, hangar children, Terran construction, add-ons) | a build time steps down by 16, floored at 0, not 1 |
| 0x2 | | `unit_effective_build_hp_gain` and `_shield_gain`: the build gains of the same sites, Repair, and Repair's cost basis | the stored gain shifted left 4, in 16 bits |
| 0x2 | | `order_research_tech`, `update_unit_upgrade_research` | research and upgrades finish on their first step |
| 0x4 | Power Overwhelming | `do_weapon_damage` | the incoming damage is 0 when the attacking player's slot type is not human; the floors that follow (0x80 at least, the matrix and shields absorbing) still apply |
| 0x4 | | `damage_unit`, after the hit is recorded | the damage is 0 when the attacking player is none (-1) or not human: plague ticks, a stim's cost, a building's burn from no attacker |
| 0x800 | The Gathering | `unit_has_insufficient_energy`, `unit_spend_energy`, and the inline tests of `start_cloaking`, `order_cast_spell` and `prepare_targeted_tech_cast` | energy is never too little and never spent: casts, Recall, Scanner Sweep, cloaking and its upkeep, heals, and a Shield Battery's recharge |
| 0x1000 | Medieval Man | `check_tech_use_requirements`, `check_tech_research_requirements`, op 0xFF0F of the generic interpreter, op 0xFF25 of the units interpreter (`production.md` 1.2) | every tech counts as available and researched, so a tech can be used without research and none can be researched |
| 0x2000 | Modify the Phase Variance | `check_unit_requirements` only | a unit type op counts one more of the type, and 0xFF04 "has add-on" passes; the type's availability is still required |
| 0x20000 | Food for Thought | `get_player_unit_type_supply_available`, for players and for the computer AI's spending alike | the available supply is the maximum less the used, whatever is provided |
| 0x40, 0x80, 0x100 | Game Over Man, There Is No Cow Level, Staying Alive | `update_trigger_victory_states`, outside multiplayer, at each trigger run that ran a trigger | the **local** player's state (`local_player_id`: in stock playback the first open slot of the playing client's lobby, `sprites.md` 8.3): 0x80 gives 3, else 0x40 gives 2; then with 0x100 a state of 2 or more becomes 0. The rest of the resolution follows (`death.md` 1.10), so a victory there gives every other active player still at 0 a defeat |

0x200 Ophelia and 0x20000000 Noglues are interface only; 0x100000 has no reader. Nothing else
in the simulation reads the word.

## 3. The engine

`crates/broodling-core/src/cheats.rs` keeps the bits, the command and the shared helpers
(`spend_energy`, `lacks_energy`, `build_time_step`, `effective_build_gain`,
`cheat_cancels_damage`); each reader is at its own site. Power Overwhelming against an observer's
attack, whose slot type the engine does not keep, marks the run inexact with its own reason.
No AI function reads the word itself; the AI reaches it only through the helpers above
(`get_player_unit_type_supply_available`, `check_unit_requirements`, the tech and upgrade
requirement checks, `unit_has_insufficient_energy`), and the engine's AI calls the same
helpers: its supply, unit requirements and the 0x9C burrow test's `check_tech_use_requirements`
(not a read of the researched flag). The AI's spell casts (`computer-ai-spells.md`) reach it the
same way, through `ai_spell_use_requirements_met`; its upgrade and tech requests too.
