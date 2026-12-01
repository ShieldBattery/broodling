# Lobby resolution: from a lobby to resolved players

A replay records players after the game has resolved every random choice. A relay starts from a
lobby, so it has to make the same choices the game makes. This spec is that procedure.

**Who needs it.** ShieldBattery creates a normal lobby in the background and lets the game make
these choices, so today nothing outside the game has to. Live observing will: an observer needs
the replay header while the game is still being played, before the game has saved one, and that
header holds the resolved players. The seed is known beforehand, because ShieldBattery's server
chooses it (from the current Unix time) and gives it to the relay.

**Status.** Read from the 64-bit 1.23.10g (build 13515) executable, except where marked
*(inferred)*. Nothing here is witnessed yet. The cheapest witness is any game with both its lobby
and its replay on record: resolving the lobby with the replay's seed must give the replay's
players.

## 1. Contract

Input: the seed, the eight player slots as the lobby left them (type, race, force, colour
choice), the game type's settings, and the map's slot and force settings.

Output: for each slot, the resolved type, race and force, and which original player occupies it.

Every client computes this itself. In multiplayer the host sends only the seed and a player
remap table; no client receives resolved players.

## 2. What matters about the draws

The RNG is seeded, this procedure runs, and the RNG is seeded again with the same value before
the map is touched. So none of these draws reach the simulation. Within the procedure they are
sequential, though, so **every draw must be made even when its result is unused**: skipping one
shifts all the later ones.

- A ranged draw always advances the RNG once, including when `min == max`.
- All draws here use the synced RNG. The C runtime generator is not involved.

## 3. Slot types and races

| Type | Meaning |
|---|---|
| 0 | inactive |
| 1 | computer |
| 2 | human |
| 3 | rescuable |
| 5 | computer, as chosen in the lobby |
| 6 | open |
| 7 | neutral |
| 8 | closed |

The meanings are the usual ones for these values *(inferred; the binary only shows the numbers)*.

Races: 0 Zerg, 1 Terran, 2 Protoss, 6 random, 7 unset.

## 4. The procedure

### 4.1 Resolve random races

`resolve_random_player_races`. It also runs for replays, where it changes nothing
because no race is 6 or 7.

**Pass 1**, slots 7 down to 0: a race of 7 becomes 6, on every slot including open and closed
ones. Let `R` be the number of race-6 slots whose type is 2 or 5.

**Pass 2**, slots 7 down to 0, race-6 slots only:

- **Type neither 2 nor 5** (open, closed and so on): the race is one draw over 0..=2, assigned
  at once. These slots consume draws.
- **Type 2 or 5**: a value is taken from a "bag" and appended to a list `V`. The slot's race
  stays 6 for now. The bag starts with all three races and none used; `n` is the length of `V`
  before this slot.
  - **Three races left:** the value is one draw over 0..=2.
  - **Two left:** one draw over 0..=1 picks between the two unused races in ascending order.
    Then, only if `n == 1` and `R == 2`: one draw over 0..=7, and if it is 4, the value is
    replaced by a further draw over 0..=2.
  - After either case the value is marked used.
  - **One left:** the value is that race and no draw is made. The bag then resets. But if
    (`n == 2` and `R == 3`) or (`n == 5` and `R == 6`), the value is replaced by a draw over
    0..=2. Either way it is not marked used in the fresh bag.
- **Team games:** if the slot's type is 1 or 5, its race byte is copied to every slot in the
  same force. For a type-5 slot that byte is still 6 at this point.

**Shuffle**, only if `R > 0`: sixteen times, swap `V[a]` and `V[b]` where `a` and `b` are each a
draw over 0..=R-1. That is 32 draws.

**Pass 3**, slots 7 down to 0: each race-6 slot of type 2 or 5 takes the next value from `V`.
The team copy can create more such slots than `R` *(inferred)*; what happens then is not read.

All draws in this step use source id 0x90.

### 4.2 Normalise types

Slots 11 down to 0: type 5 becomes 1; types 6 and 8 become 0 (`finalize_new_game_players`,
to (unnamed)). Before it, in a game without map settings,
`init_game_network` calls `normalize_standard_map_lobby_slots`, which
turns every slot of type 3, 4, 5 or 7 into 6 (open). So in melee the neutral slot 11 ends as type
0 (`map-init.md` 2.8).

### 4.3 Colours

`randomize_player_colors`. Runs only in multiplayer, outside tournaments and
matchmaking. Colours do not affect the simulation, but their draws shift everything after.

- **Pass 1**, slots 0 to 7, skipping slots whose colour the map fixes: a slot's chosen colour is
  kept if it is still available; otherwise its choice becomes "random".
- **Pass 2**, slots 0 to 7: each slot not fixed by the map whose choice is "random" makes one
  draw over the remaining colours (source 0x1C). Empty slots default to "random" and draw too,
  so there are up to eight draws.

The pool of remaining colours is filtered by a set that was not decoded. That changes a draw's
range, not the number of draws.

### 4.4 Assign slots

Exactly one of three branches.

**Team game** (multiplayer with a team count): `remap_players_for_team_game`.

1. Slot types are restored from the map.
2. For each team 1 to 4 in order, a representative player (the one with the lowest network id,
   by the function's name; not checked) is placed. The candidates are slots of type 3 to 7. With
   random positions the slot is one draw over the candidates (source 0x20); with fixed positions
   it is the first candidate. Random positions cost one draw per team.
3. Other active human players go into the first inactive slot. No draw.
4. Type-1 computers become inactive.

"Team count" is the game template's `num_teams` (`is_team_game`). **Top vs Bottom
(type 0x0F) is not a team game in this sense**: its team count is 0, so it takes the branch below
like melee. Its sides come from the force byte instead: the lobby
(`configure_team_or_top_vs_bottom_lobby_slots`) gives the first `sub type` occupied
map slots one force and the rest another, and the replay records the result in each player's
team field. The game reads only whether two forces are equal (`map-init.md` 2.8); the 2v2
Fighting Spirit capture records 1, 0, 0, 1 for slots 0 to 3.

**Melee and other non-map-settings games**: `randomize_players_across_starting_slots`.
It does nothing unless the game type uses random positions.

1. Gather, in slot order 0 to 7, every eligible slot of type 1, 2, 3, 4 or 7.
2. Reset every eligible slot from the map.
3. Take the gathered players **last first**. For each: the candidates are the eligible slots, in
   ascending order, of type 3 to 7. One draw over the candidates (source 0x21) picks the slot,
   and the player moves there.
4. Slots left with a type outside 1, 2, 3, 4 and 7 become inactive.

**Use Map Settings**: for each force 1 to 4 that the map marks as random start location, slots
that let the user pick a race and slots with a fixed race are shuffled separately, so a player
never moves between the two classes.

### 4.5 Start location display order

`randomize_start_location_order` always makes eight draws when positions are
random. Its only reader is the score screen *(inferred)*, so the result is not simulation state.
It is the last step, so its draws shift nothing.

## 5. What a replay records

The header is captured right after game initialisation, so it holds the result of all of the
above: twelve player records, each with its final slot, type, resolved race, force and name,
plus the seed and the game type's settings.

## 6. Open questions

- Which game types use random positions. The settings are built at run time and their values
  were not read.
- The colour filter set in 4.3, needed for exact draw ranges.
- Pass 3 of 4.1 when the team copy creates more random slots than `R`.
- The exact team representative rule in 4.4.
- Resolved: start locations attach to slots through the map alone. This procedure moves players
  between slots, and slot i starts at the map's start location entry owned by player i
  (`map-init.md` 2.7).
