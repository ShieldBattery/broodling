# Lobby resolution: from a lobby to resolved players

A replay records players after the game has resolved every random choice. A relay starts from a
lobby, so it has to make the same choices the game makes. This spec is that procedure.

**Who needs it.** ShieldBattery creates a normal lobby in the background and lets the game make
these choices, so today nothing outside the game has to. Live observing will: an observer needs
the replay header while the game is still being played, before the game has saved one, and that
header holds the resolved players. The seed is known beforehand, because ShieldBattery's server
chooses it (from the current Unix time) and gives it to the relay.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*. **Witnessed** for the melee family (Melee, Free
For All, One on One, Top vs Bottom) by ShieldBattery replays, which record the seed, the races
straight after 4.1 in lobby order, the final players and the start order of 4.5
(`crates/broodling-lobby/tests/shieldbattery.rs`). The lobby itself is not recorded, so each game
is searched for a lobby (where each player sat, what each chose) that gives every recorded value:

- 2065 distinct games from the owner's replay folder and 4 from `broodrep`'s test data. Of the
  owner's, 2047 were searched (1299 Melee, 3 Free For All, 466 One on One, 279 Top vs Bottom);
  2045 of those and all 4 reproduce in full: the eight resolved races, every final player record
  and the eight-entry start order.
  The start order is the last eight draws, so it pins the draw count and values of every step
  before it; a wrong lobby matches it about one time in 40320.
- 57 of them have a human that ShieldBattery records as having picked random.
- The color step (4.3) is witnessed only as a draw count: 7 draws in 2043 games, 8 in one, none
  in one. Color values are not witnessed (section 7).
- Not reproduced: two games, and one game with a lone player. Not searched: 17 games (section
  7). Shared control games and Use Map Settings are not witnessed.

## 1. Contract

Input: the seed, the eight player slots as the lobby left them (occupant, race choice, force,
color choice), the game type, and the map's `OWNR` bytes and tileset.

Output: for each final slot, the player in it (which lobby slot it came from, its type, resolved
race and force), each slot's color, the race table straight after 4.1, and the start order.

Every client computes this itself. The host sends one lobby command, `0x48`: the seed and an
eight-byte player remap (`recv_lobby_game_init`). ShieldBattery always sends no
remap (eight `8`s). The command is copied into the replay header at offset 7
(`set_replay_save_data_command`), so the seed is at 0x08 and the remap at 0x0C.

The implementation is `broodling_lobby::resolve` (section 8).

## 2. What matters about the draws

The seed is set from the `0x48` command (`set_game_random_seed`) and the synced
generator is seeded with it. This procedure then runs, and the generator is seeded again with the
same value before the map is touched (`game-start.md` 2 step 5). So none of these draws reach the
simulation, and a replay, which skips the randomizing, reaches the same state at map
initialization. The witness shows the first race draw is the first draw from the seed.

Within the procedure the draws are sequential, so **every draw must be made even when its result
is unused**: skipping one shifts all the later ones.

- All draws use the synced generator through `rand_between_synced`: one step, then
  `(r * (max - min + 1)) >> 15 + min` in 32-bit arithmetic. A range with `min == max` still
  draws. A zero span (`max = min - 1`) gives `min`.
- The C runtime generator is not involved.

## 3. Slot types and races

| Type | Meaning |
|---|---|
| 0 | inactive |
| 1 | computer |
| 2 | human |
| 3 | rescuable |
| 5 | computer, as the lobby sets one |
| 6 | open |
| 7 | neutral |
| 8 | closed |

The binary only shows the numbers. Type 5 is the lobby's computer: the game turns it into 1 in
4.2, and ShieldBattery writes 5 for its computers *(its source names it `LOBBY_COMPUTER`)*.

Races: 0 Zerg, 1 Terran, 2 Protoss, 6 random, 7 unset.

Type predicates used below (all at 0x1403af7xx): *active* is 1, 2, 3, 4 or 7; *map slot* is 3 to
7; *computer* is 1 or 5.

## 4. The procedure

In this order (witnessed), all inside the obfuscated `init_game` path that the multiplayer start
reaches:

1. Seed the generator.
2. Resolve random races (4.1).
3. Cache each slot's type and race in the game struct (`cache_initial_player_types_and_races`,
   game +0xC4 and +0xD0). ShieldBattery records the race table as
   `starting_races`. It holds every slot's race after 4.1, empty slots included, and before 4.4.
4. `finalize_new_game_players`: normalize types (4.2), colors (4.3), slots (4.4),
   start order (4.5).
5. Seed the generator again.

### 4.1 Resolve random races

`resolve_random_player_races`. Its only static caller is the single-player start
(`set_local_player_race_and_resolve_random_races`); the multiplayer start reaches it
through obfuscated code. Slots are 0 to 7; observers are never touched.

**Pass 1**, slots 7 down to 0: the slot's race is recorded by its storm id (read only by
`format_player_filter_name_with_race`), a race of 7 becomes 6, on every slot including open and
closed ones. Let `R` be the number of race-6 slots whose type is 2 or 5.

**Pass 2**, slots 7 down to 0, race-6 slots only:

- **Type neither 2 nor 5** (open, closed, unused): the race is one draw over 0..=2, assigned at
  once. In a ShieldBattery lobby every empty slot has race 6, so every empty slot draws.
- **Type 2 or 5**: a value is taken from a "bag" and appended to a list `V`. The slot's race
  stays 6 for now. The bag starts with all three races and none used; `n` is the length of `V`
  before this slot.
  - **Three races left:** the value is one draw over 0..=2.
  - **Two left:** one draw over 0..=1 picks between the two unused races in ascending order.
    Then, only if `n == 1` and `R == 2`: one draw over 0..=7, and if it is 4, the value is
    replaced by a further draw over 0..=2.
  - After either case the value is marked used and the count of races left goes down by one,
    even if a replacement draw gave a race already used.
  - **One left:** the value is the first unused race of Zerg and Terran, else Protoss, with no
    draw. The bag then resets to three races, none used. But if (`n == 2` and `R == 3`) or
    (`n == 5` and `R == 6`), the value is replaced by a draw over 0..=2. Either way it is not
    marked used in the fresh bag.
- **Shared control games only** (`is_team_game`, the binary's name for it: multiplayer
  with a team count): after the slot is handled, if its type is computer (1 or 5), its race byte is
  copied to every slot 0 to 7 of the same force, itself included, overwriting races teammates chose.
  For a type-5 slot that byte is still 6.

**Shuffle**, only if `R > 0`: sixteen times, swap `V[a]` and `V[b]` where `a` and `b` are each a
draw over 0..=R-1. That is 32 draws.

**Pass 3**, slots 7 down to 0: each race-6 slot of type 2 or 5 takes the next value from `V`.
Outside shared control games this is exactly the `R` slots that filled `V`. In a shared control game
the copy can make more such slots than `V` holds, when a random type-5 computer sits above a
teammate already past. The races those slots get have no defined result, and `resolve` refuses
shared control games (8).

All draws in this step use source id 0x90.

### 4.2 Normalize types

Slots 11 down to 0: type 5 becomes 1; types 6 and 8 become 0 (`finalize_new_game_players`). No
draws.

When the lobby was set up (`init_game_network`), the map's lobby records were
prepared too: outside Use Map Settings `normalize_standard_map_lobby_slots` turns
types 3, 4, 5 and 7 into 6 and every force into 0, and for Top vs Bottom
`configure_team_or_top_vs_bottom_lobby_slots` then turns every type other than 0
into 6 and sets the forces. 4.4 restores slots from these records.

### 4.3 Colors

`randomize_player_colors`. Runs only for multiplayer, outside tournament mode
(game template byte, header 0x93) and without a matchmaker string. Colors do not affect the
simulation, but their draws shift everything after. ShieldBattery games run it.

Each slot has a color choice (game +0x1038A + slot): a palette index 0 to 21, 0x16 random, or
0x17 the map's own RGB. The map's `CRGB` section (`apply_chk_crgb_colors`) sets
each slot's starting choice: mode 0 random, mode 1 left to the player, mode 2 the map's RGB (the
slot is skipped below), and other modes a palette index that does not leave the pool when kept
*(modes above 2 read only in part)*.

The pool is the palette, 0 to 21, kept in index order.

- **Pass 1**, slots 0 to 7, skipping map-fixed slots: a choice that is not random is kept if it is
  still in the pool, and then removed from the pool unless the map set it. A choice no longer in
  the pool becomes random.
- **Pass 2**, slots 0 to 7, skipping map-fixed slots: each slot whose choice is random first
  removes from the pool a set of colors (`init_hash_map_and_add_player`):
  - 0x0E;
  - by tileset (`ERA & 7`): Space Platform and Ashworld 0x14 and 0x15, Desert 4, Arctic 6,
    Twilight 0x0D;
  - for each slot 0 to 7 of type 1, 2, 5 or 6 (after 4.2: the humans and computers) whose choice
    is not random, that choice and the colors like it (`build_player_id_vector_for_case`): {2, 8,
    0x0C}, {7, 9, 0x11} and {1, 0x0D, 0x12} are the three groups.

  Then it makes one draw over 0..=pool size - 1 (source 0x1C), takes that entry in index order,
  sets its choice to it and removes it from the pool. Empty slots draw too.

So there is one draw per slot left random after pass 1. A ShieldBattery game makes seven in 2043
of 2045 games *(its own source says the lobby gives slot 0 a color and leaves the rest random)*.
The pool cannot run dry: the exclusions and the other seven slots' colors never cover all 22
entries.

The resulting colors go to `rgb_colors`, which the replay's `CCLR` section records.

### 4.4 Assign slots

Exactly one of three branches. `finalize_new_game_players` chooses between the
first and the last by `game_uses_map_settings`, a test of the game template's victory
condition, starting units and tournament mode (`game-start.md` 2.1), not by the game type.

**Melee family and other games without map settings or teams**:
`randomize_players_across_starting_slots` with every slot 0 to 7 eligible. It does
nothing unless the game template's `use_fixed_position` is 0, random. The template
comes from data files at run time; the replay header records it (byte 0x8E). In 4948 replays
(the owner's and `broodrep`'s) Melee, Free For All, One on One, Top vs Bottom, Team Melee, Team Free For All and two other types
hold 0, and Use Map Settings 1.

1. Gather, in slot order 0 to 7, every slot of an active type (after 4.2, the humans and
   computers): its player record, its `rgb_colors` entry and its color choice.
2. Restore every slot 0 to 7 from the map's lobby record (`restore_lobby_player_slot_from_chk`).
3. Take the gathered players **last first**. For each: the candidates are the slots, in
   ascending order, whose type (restored, or a player's already placed) is a map slot type. One
   draw over the candidates (source 0x21) picks the slot. The player record and its `rgb_colors`
   entry move there and the record's id becomes the slot. So a player can land in a slot that was
   closed in the lobby. With no candidates left the game would write slot 0 (the candidate
   list's first byte is cleared); `resolve` refuses such a lobby.
4. Slots 0 to 7 whose type is not active become type 0. Their other bytes stay as the map's
   lobby record holds them.
5. The color choices are written back **compacted**: slots 0 to count-1 get the gathered
   choices in gather order and the rest 0x16, while `rgb_colors` moved with the players. Nothing
   in the simulation reads the choices *(inferred)*.

For the melee family the candidates are the slots whose `OWNR` byte is 3 to 7, and for Top vs
Bottom every slot whose `OWNR` byte is not 0 (4.2). Players keep their own force, so in Top vs
Bottom a top player can land in any slot.

**Top vs Bottom (type 0x0F) is not a shared control game** in the sense of the next branch: "team
count" is the game template's `num_teams` (`is_team_game`), which is 0 for it, so it
takes this branch like melee. Its sides come from the force byte instead: the lobby
(`configure_team_or_top_vs_bottom_lobby_slots`) gives the first `sub type` occupied map
slots one force and the rest another, and the replay records the result in each player's team field.
The game reads only whether two forces are equal (`map-init.md` 2.8); the 2v2 Fighting Spirit
capture records 1, 0, 0, 1 for slots 0 to 3.

**Shared control** (`is_team_game`): `remap_players_for_team_game`.

1. Slot types are restored from the map (`restore_original_chk_player_types`).
2. Each team's main player, teams 4 down to 1: `get_team_player_with_lowest_storm_id`
   scans slots 7 down to 0 for type 2 or 1 in that force and keeps the one with
   the lowest storm id, unsigned, a tie going to the lower slot. Computers have storm id
   0xFFFFFFFF, so a team's human beats its computers. None gives 0xFF.
3. For teams 1 to 4, each main player's record is saved and its slot restored from the map.
4. Slots 0 to 7 in order: an active slot of type 1 becomes type 0; any other active slot's record
   is saved for step 7.
5. The main player table (game +0xDC) is cleared to 0xFF and every slot restored from the map.
6. For each saved main player, teams 1 to 4: the candidates are the slots whose type is a map
   slot type. With random positions the slot is one draw over them (source 0x20); otherwise the
   first. The record moves there, and the team's main player entry becomes that slot.
7. Each saved other player goes to the first slot whose type is not active. No draw.
8. Network player mappings are rebuilt and slots 0 to 7 of an inactive type become 0.

Then, as for every game type, the start order (4.5).

**Use Map Settings** (a template that uses the map's settings): for each force 1 to 4 that the map marks as random start location, slots
that let the user pick a race and slots with a fixed race are shuffled separately (two calls of
the melee function with those slots eligible), so a player never moves between the two classes.
Not read further.

### 4.5 Start location order

`randomize_start_location_order`, the last step. When positions are random (or
forced, Use Map Settings only): a list holds 0 to 7; for `k` from 7 down to 0, one draw over
0..=k (source 0x1C) takes an entry out of the list and stores it at index `k`. Always eight
draws. The result is the u32 array at game +0x12C, which `capture_replay_header_game_data` copies
into the replay header at 0x251 (Binary Ninja names that argument `ai_player_names`). Witnessed in
every reproduced game.

## 5. What a replay records

- The header (0x279 bytes), captured after game initialization: the `0x48` command (seed at
  0x08), the game template from 0x81 (every field in `game-start.md` 2.1), twelve player records of 0x24 bytes from 0xA1 (id, storm id, type, race, force,
  name), and the start order at 0x251. The race byte is copied as is (`copy_replay_players`): an
  empty slot can hold 7 (Pole Star: slots 1 and 2), which broodrep's `Race` enum reads as Random
  (6), so the loader reads the raw byte.
- `CCLR`: `rgb_colors`, twelve 16-byte RGBA float entries, compressed.
- ShieldBattery's section: the race table cached in step 3 (`starting_races`), and from format 3
  which players picked random (`random_picks`, by final slot; computers only when all of them
  did).

It does not record the lobby: where each player sat before 4.4, or the color choices.

## 6. Differences

- **Single player** runs 4.1 from its own start screen with the local player's race set first,
  and no colors (not multiplayer). Not witnessed.
- **ShieldBattery** writes the lobby's player table itself (`setup_slots` in its
  `game_state.rs`): lobby slot `i` is its own slot `i` for non-UMS games, empty slots get race 6,
  and it never sends a remap. It then lets the game run all of the above. After game
  initialization it calls `randomize_player_colors` a second time with the generator saved and
  restored around it, over the compacted choices of 4.4 step 5, so its recorded `CCLR` colors
  are not this procedure's colors.

## 7. Open questions

- **Color values** are read but not witnessed. ShieldBattery's second color call (section 6)
  overwrites them, so a witness needs a game outside ShieldBattery, with its lobby colors known.
- **Two unreproduced games** (four replays), from one ShieldBattery build within half an hour: no
  slot shuffle ran in them (each empty slot keeps its resolved race instead of the map's), yet
  the start order matches seven color draws followed by the eight order draws. The stock path
  cannot produce that for these game types. A lone-player game from the same half hour does not
  reproduce either. Not explained.
- **17 games** with six or more players and no recorded picks were not searched (too many
  lobbies), so neither confirm nor refute.
- **Shared control games and Use Map Settings** are specified as far as read above and refused by
  `resolve`. A shared control game's random computer can leave 4.1 pass 3 more slots than `V`
  holds, whose races no implementation can know.
- **A full witness** needs the lobby recorded with the game. ShieldBattery has it at launch: for
  each of its slots in order, the occupant (user, computer or empty), the race choice, the team,
  and the color each slot starts with. Recording those, or keeping the launch setup alongside
  the replay, would turn the search into a direct check, and would cover computers' race choices,
  which `random_picks` reports only when all computers picked random.
- Resolved: start locations attach to slots through the map alone. Slot i starts at the map's
  start location entry owned by player i (`map-init.md` 2.7).

## 8. Design

`crates/broodling-lobby`, a crate with no dependencies, so a relay can resolve a lobby without
the engine and its tables, and changes to the engine do not rebuild it. It repeats the
generator's step (a test checks it against `broodling_core::rng`).

- `resolve(&Lobby) -> Result<Resolution, LobbyError>`. A `Lobby` is the seed, the game type, the
  eight slots (occupant, race choice, force, color choice) and the map's `OWNR` bytes and
  tileset, plus whether colors are randomized. A `Resolution` holds each final slot's player
  (lobby slot, type, race, force), the colors, the race table of step 3, the start order and
  the draw count.
- `initial_races(seed, &slots)` is 4.1 alone: ShieldBattery's `starting_races`.
- Melee, Free For All, One on One and Top vs Bottom are resolved. Use Map Settings, shared control
  games and game types no replay has shown are refused (`LobbyError`), as is a lobby with more
  players than start slots or a color choice past the palette.
- An inactive final slot is `None`: its record keeps the map's lobby bytes, which this does not
  decide and the engine does not read.
