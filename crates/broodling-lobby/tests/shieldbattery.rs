//! Lobby resolution against ShieldBattery replays (`lobby.md`, Status).
//!
//! A ShieldBattery replay records the seed, the final players, the start location order and,
//! in ShieldBattery's own section, the races right after resolution in lobby order. It does not
//! record the lobby: where each player sat before being dealt a start slot, or what each chose.
//! So each game is searched for: every placement of its players in the lobby and every race
//! choice the section allows, filtered by the recorded races, then resolved in full. A game is
//! reproduced when some lobby gives every recorded value.
//!
//! The replays read are `broodrep`'s test data and, when present, the standard StarCraft replay
//! folder of the current Windows user. Both are skipped when absent. Only aggregate counts are
//! printed: nothing that names a game or a player.

use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use broodling_lobby::{
    ColorChoice, GameType, Lobby, Map, Occupant, RaceChoice, SLOTS, Slot, initial_races, resolve,
};
use broodrep::{Replay, ReplaySection};

/// What a replay records about its lobby.
struct Recorded {
    seed: u32,
    game_type: GameType,
    /// Final records 0 to 7: (type, race, force).
    records: [(u8, u8, u8); SLOTS],
    start_order: [u8; SLOTS],
    initial_races: [u8; SLOTS],
    /// Per final slot, whether the player picked random, when the replay says.
    picks: Option<[bool; SLOTS]>,
    map: Map,
}

fn read(bytes: &[u8]) -> Option<Recorded> {
    let mut replay = Replay::new(Cursor::new(bytes.to_vec())).ok()?;
    let h = replay.read_raw_section(ReplaySection::Header).ok()??;
    let sb = replay.get_shieldbattery_section().ok()??;
    let chk = replay.read_raw_section(ReplaySection::MapData).ok()??;
    if h.len() < 0x279 || h[0x91] != 0 {
        return None;
    }
    let word = |at: usize| u32::from_le_bytes(h[at..at + 4].try_into().unwrap());
    let game_type = GameType::try_from(u16::from_le_bytes([h[0x3c], h[0x3d]])).ok()?;
    let chk = broodmap::Chk::from_bytes(chk, None).ok()?;
    let owners = chk.player_types().ok()?;
    Some(Recorded {
        seed: word(0x08),
        game_type,
        records: core::array::from_fn(|i| {
            let r = 0xa1 + i * 0x24;
            (h[r + 8], h[r + 9], h[r + 10])
        }),
        start_order: core::array::from_fn(|i| word(0x251 + 4 * i) as u8),
        initial_races: core::array::from_fn(|i| sb.starting_races[i] as u8),
        picks: sb.random_picks,
        map: Map {
            owners: core::array::from_fn(|i| u8::from(owners[i])),
            tileset: chk.tileset() as u8,
        },
    })
}

/// A lobby slot to try for one final player.
#[derive(Clone, Copy)]
struct Seat {
    lobby_slot: usize,
    random: bool,
}

/// Every lobby that gives the recorded initial races, as one seat per final player.
fn lobbies(rec: &Recorded, players: &[usize]) -> Vec<Vec<Seat>> {
    let mut found = Vec::new();
    let mut seats = Vec::new();
    search(rec, players, &mut seats, &mut found);
    found
}

fn search(rec: &Recorded, players: &[usize], seats: &mut Vec<Seat>, found: &mut Vec<Vec<Seat>>) {
    let Some(&player) = players.get(seats.len()) else {
        if races_match(rec, players, seats) {
            found.push(seats.clone());
        }
        return;
    };
    let (kind, race, _) = rec.records[player];
    // A human's pick is recorded when the section is new enough; a computer's never reliably.
    let choices: &[bool] = match rec.picks {
        Some(p) if kind == 2 => {
            if p[player] {
                &[true]
            } else {
                &[false]
            }
        }
        _ => &[false, true],
    };
    for lobby_slot in 0..SLOTS {
        if seats.iter().any(|s| s.lobby_slot == lobby_slot) {
            continue;
        }
        // The recorded races are resolved ones, and a player keeps its race when dealt a slot.
        if rec.initial_races[lobby_slot] != race {
            continue;
        }
        for &random in choices {
            seats.push(Seat { lobby_slot, random });
            search(rec, players, seats, found);
            seats.pop();
        }
    }
}

fn lobby_slots(rec: &Recorded, players: &[usize], seats: &[Seat]) -> [Slot; SLOTS] {
    let mut slots = [Slot::EMPTY; SLOTS];
    for (&player, seat) in players.iter().zip(seats) {
        let (kind, race, force) = rec.records[player];
        slots[seat.lobby_slot] = Slot {
            occupant: if kind == 1 {
                Occupant::Computer
            } else {
                Occupant::Human
            },
            race: match (seat.random, race) {
                (true, _) => RaceChoice::Random,
                (false, 0) => RaceChoice::Zerg,
                (false, 1) => RaceChoice::Terran,
                _ => RaceChoice::Protoss,
            },
            force,
            color: ColorChoice::Random,
        };
    }
    slots
}

fn races_match(rec: &Recorded, players: &[usize], seats: &[Seat]) -> bool {
    let races = initial_races(rec.seed, &lobby_slots(rec, players, seats));
    races.iter().map(|r| r.id()).eq(rec.initial_races)
}

/// Kept colours to try, ShieldBattery's usual one first. Which slots keep theirs does not
/// change any recorded value, only how many draw.
const KEPT_COLORS: [usize; 9] = [1, 0, 2, 3, 4, 5, 6, 7, 8];

/// Whether this lobby, with `kept` slots keeping their colour, gives every recorded value.
fn reproduces(rec: &Recorded, players: &[usize], seats: &[Seat], kept: usize) -> bool {
    let mut slots = lobby_slots(rec, players, seats);
    for (i, s) in slots.iter_mut().enumerate().take(kept) {
        s.color = ColorChoice::Chosen(i as u8);
    }
    let lobby = Lobby {
        seed: rec.seed,
        game_type: rec.game_type,
        slots,
        map: rec.map,
        randomize_colors: true,
    };
    let Ok(out) = resolve(&lobby) else {
        return false;
    };
    let players_match = out.players.iter().zip(&rec.records).all(|(p, r)| match p {
        Some(p) => (p.kind_id(), p.race.id(), p.force) == *r,
        None => r.0 == 0,
    });
    players_match && out.start_order == rec.start_order
}

#[derive(Default)]
struct Tally {
    games: usize,
    reproduced: usize,
    known_random: usize,
    lone: usize,
    unshuffled: usize,
    too_many_lobbies: usize,
    kept_colors: BTreeMap<usize, usize>,
    by_type: BTreeMap<u16, usize>,
    failed: Vec<String>,
}

fn check(tally: &mut Tally, rec: &Recorded) {
    let players: Vec<usize> = (0..SLOTS)
        .filter(|&i| matches!(rec.records[i].0, 1 | 2))
        .collect();
    if players.len() < 2 {
        // A lone player is not a lobby this covers; the one such game seen does not reproduce
        // (`lobby.md` 7).
        tally.lone += 1;
        return;
    }
    if rec.picks.is_none() && players.len() > 5 {
        tally.too_many_lobbies += 1;
        return;
    }
    tally.games += 1;
    *tally.by_type.entry(rec.game_type.id()).or_default() += 1;
    if let Some(p) = rec.picks
        && players.iter().any(|&i| rec.records[i].0 == 2 && p[i])
    {
        tally.known_random += 1;
    }
    let found = lobbies(rec, &players);
    let kept = KEPT_COLORS.into_iter().find(|&kept| {
        found
            .iter()
            .any(|seats| reproduces(rec, &players, seats, kept))
    });
    match kept {
        Some(k) => {
            tally.reproduced += 1;
            *tally.kept_colors.entry(k).or_default() += 1;
        }
        // The shuffle restores every slot from the map, so a game whose empty slots all still
        // hold their resolved races is one where no shuffle ran (`lobby.md` 7).
        None if (0..SLOTS)
            .filter(|&i| rec.records[i].0 == 0)
            .all(|i| rec.records[i].1 == rec.initial_races[i]) =>
        {
            tally.unshuffled += 1;
        }
        None => tally.failed.push(format!(
            "type {} with {} players",
            rec.game_type.id(),
            players.len()
        )),
    }
}

fn replays_in(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            replays_in(&path, out);
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("rep"))
        {
            out.push(path);
        }
    }
}

fn run(dir: &Path) -> Option<Tally> {
    if !dir.is_dir() {
        eprintln!("skipped: no replay folder");
        return None;
    }
    let mut files = Vec::new();
    replays_in(dir, &mut files);
    files.sort();
    let mut seeds = std::collections::BTreeSet::new();
    let mut tally = Tally::default();
    for file in files {
        let Some(rec) = std::fs::read(&file).ok().and_then(|b| read(&b)) else {
            continue;
        };
        // Each player's copy of a game holds the same lobby.
        if seeds.insert(rec.seed) {
            check(&mut tally, &rec);
        }
    }
    eprintln!(
        "{} games reproduced of {} ({:?} by type), {} not because no shuffle ran; {} with a human known to have picked \
         random; kept colours {:?}; skipped {} lone-player and {} unsearched",
        tally.reproduced,
        tally.games,
        tally.by_type,
        tally.unshuffled,
        tally.known_random,
        tally.kept_colors,
        tally.lone,
        tally.too_many_lobbies,
    );
    Some(tally)
}

#[test]
fn broodrep_test_replays() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../broodrep/broodrep/testdata");
    if let Some(tally) = run(&dir) {
        assert!(tally.games > 0);
        assert!(tally.failed.is_empty(), "{:?}", tally.failed);
    }
}

#[test]
fn personal_replays() {
    let Some(home) = std::env::var_os("USERPROFILE") else {
        eprintln!("skipped: no user profile");
        return;
    };
    let dir = Path::new(&home).join("Documents/StarCraft/Maps/Replays");
    if let Some(tally) = run(&dir) {
        assert!(tally.failed.is_empty(), "{:?}", tally.failed);
    }
}
