//! Synthetic state dumps for tests: a small model of the unit pool that serialises to the same
//! csv and bin layout the real dumps use.

use crate::dump::Dump;
use crate::view::{
    GAME_FRAME_COUNT, PLAYER_LISTS, UNIT_ID, UNIT_NEXT, UNIT_NEXT_PLAYER, UNIT_PLAYER, UNIT_PREV,
    UNIT_PREV_PLAYER, UNIT_SIZE, UNIT_SPRITE, UNIT_SUBUNIT, UNIT_USE_COUNTER,
};
use crate::witness::Loaded;

const STORAGE: u32 = 0x2000;
const HEADER: u32 = 0x1000;
/// The synthetic `game` object: pieces at `GAME..+0xe0` and `GAME+0xec..+0x9c`, with a gap
/// between them like the real dump. The frame counter (0x14c) is in the second piece.
const GAME: u32 = 0x5000;
const GAME_PIECE_2: u32 = 0xec;

/// Build csv text and bin bytes from `(name, start, bytes)` ranges, in the given order.
pub fn csv_and_bin(meta: &[(&str, &str)], ranges: &[(&str, u32, Vec<u8>)]) -> (String, Vec<u8>) {
    let mut csv = String::new();
    for (k, v) in meta {
        csv.push_str(&format!("{k},{v},0\n"));
    }
    csv.push_str("name,start,len\n");
    let mut bin = Vec::new();
    for (name, start, bytes) in ranges {
        csv.push_str(&format!("{name},{start:x},{:x}\n", bytes.len()));
        bin.extend_from_slice(bytes);
    }
    (csv, bin)
}

/// A unit pool plus the globals around it, as plain fields to edit before serialising.
#[derive(Clone, Debug)]
pub struct Model {
    pub cap: usize,
    pub prev: Vec<Option<usize>>,
    pub next: Vec<Option<usize>>,
    pub prev_player: Vec<Option<usize>>,
    pub next_player: Vec<Option<usize>>,
    pub subunit: Vec<Option<usize>>,
    pub counter: Vec<u8>,
    pub player: Vec<u8>,
    pub sprite: Vec<u32>,
    pub active: Option<usize>,
    pub hidden: Option<usize>,
    pub dying: Option<usize>,
    pub revealer: Option<usize>,
    pub free: Option<usize>,
    pub last_free: Option<usize>,
    pub last_active: Option<usize>,
    pub player_heads: [Option<usize>; PLAYER_LISTS],
    pub unit_count: u32,
    pub seed: u32,
    pub order_timer: u32,
    pub secondary_timer: u32,
    pub vision: u32,
    pub frame: u32,
    pub step: u32,
    pub boundary: &'static str,
}

fn ptr(slot: Option<usize>) -> u32 {
    slot.map_or(0, |s| STORAGE + s as u32 * UNIT_SIZE)
}

impl Model {
    /// A game just initialised with `k` units allocated, exactly as the kernel spec says: slots
    /// `0, N-1, N-2, ...` in use on the active list, counter 1, the rest free as
    /// `N-k, ..., 1`, units alternately owned by players 0 and 1.
    pub fn fresh(cap: usize, k: usize) -> Self {
        let mut m = Self {
            cap,
            prev: vec![None; cap],
            next: vec![None; cap],
            prev_player: vec![None; cap],
            next_player: vec![None; cap],
            subunit: vec![None; cap],
            counter: vec![0; cap],
            player: vec![0; cap],
            sprite: vec![0; cap],
            active: None,
            hidden: None,
            dying: None,
            revealer: None,
            free: None,
            last_free: None,
            last_active: None,
            player_heads: [None; PLAYER_LISTS],
            unit_count: k as u32,
            seed: 0x1234_5678,
            order_timer: 10,
            secondary_timer: 150,
            vision: 1,
            frame: 0,
            step: 0,
            boundary: "init",
        };
        let mut used = vec![0];
        used.extend(cap - (k - 1)..cap);
        let free: Vec<usize> = (1..=cap - k).rev().collect();
        for &s in &used {
            m.counter[s] = 1;
            m.sprite[s] = 0x9000 + s as u32;
            m.player[s] = (s % 2) as u8;
        }
        m.set_main(&used, |m| &mut m.active);
        m.last_active = used.last().copied();
        m.set_main(&free, |m| &mut m.free);
        m.last_free = free.last().copied();
        for p in 0..2 {
            let list: Vec<usize> = used.iter().copied().filter(|s| s % 2 == p).collect();
            m.set_players(p, &list);
        }
        m
    }

    /// Link `list` as a main list and point the head chosen by `head` at it.
    pub fn set_main(&mut self, list: &[usize], head: fn(&mut Self) -> &mut Option<usize>) {
        for (i, &s) in list.iter().enumerate() {
            self.prev[s] = i.checked_sub(1).map(|j| list[j]);
            self.next[s] = list.get(i + 1).copied();
        }
        *head(self) = list.first().copied();
    }

    /// Link `list` as player `p`'s list.
    pub fn set_players(&mut self, p: usize, list: &[usize]) {
        for (i, &s) in list.iter().enumerate() {
            self.prev_player[s] = i.checked_sub(1).map(|j| list[j]);
            self.next_player[s] = list.get(i + 1).copied();
        }
        self.player_heads[p] = list.first().copied();
    }

    /// The same state at another point in the step sequence.
    pub fn at(mut self, step: u32, boundary: &'static str) -> Self {
        self.step = step;
        self.frame = step.saturating_sub(2);
        self.boundary = boundary;
        self
    }

    fn unit_bytes(&self, s: usize) -> Vec<u8> {
        let mut b = vec![0u8; UNIT_SIZE as usize];
        let mut put32 = |off: u32, v: u32| {
            b[off as usize..off as usize + 4].copy_from_slice(&v.to_le_bytes());
        };
        put32(UNIT_PREV, ptr(self.prev[s]));
        put32(UNIT_NEXT, ptr(self.next[s]));
        put32(UNIT_PREV_PLAYER, ptr(self.prev_player[s]));
        put32(UNIT_NEXT_PLAYER, ptr(self.next_player[s]));
        put32(UNIT_SUBUNIT, ptr(self.subunit[s]));
        put32(UNIT_SPRITE, self.sprite[s]);
        b[UNIT_PLAYER as usize] = self.player[s];
        b[UNIT_USE_COUNTER as usize] = self.counter[s];
        b[UNIT_ID as usize..UNIT_ID as usize + 2].copy_from_slice(&36u16.to_le_bytes());
        b
    }

    /// Serialise to a parsed dump.
    pub fn build(&self) -> Dump {
        let word = |v: u32| v.to_le_bytes().to_vec();
        let mut header = Vec::new();
        for v in [STORAGE, self.cap as u32, self.cap as u32] {
            header.extend(v.to_le_bytes());
        }
        let storage: Vec<u8> = (0..self.cap).flat_map(|s| self.unit_bytes(s)).collect();
        let mut players = Vec::new();
        for h in self.player_heads {
            players.extend(ptr(h).to_le_bytes());
        }
        let mut seed = word(self.seed);
        seed.extend([0u8; 20]);
        let mut piece2 = vec![0u8; 0x9c];
        let at = (GAME_FRAME_COUNT - GAME_PIECE_2) as usize;
        piece2[at..at + 4].copy_from_slice(&self.frame.to_le_bytes());
        let ranges: Vec<(&str, u32, Vec<u8>)> = vec![
            ("first_active_unit", 0x100, word(ptr(self.active))),
            ("first_free_unit", 0x104, word(ptr(self.free))),
            ("last_free_unit", 0x108, word(ptr(self.last_free))),
            ("first_hidden_unit", 0x10c, word(ptr(self.hidden))),
            ("first_revealer", 0x110, word(ptr(self.revealer))),
            ("first_dying_unit", 0x114, word(ptr(self.dying))),
            ("last_active_unit", 0x118, word(ptr(self.last_active))),
            ("unit_count", 0x11c, word(self.unit_count)),
            ("order_timer_reset", 0x120, word(self.order_timer)),
            (
                "secondary_order_timer_reset",
                0x124,
                word(self.secondary_timer),
            ),
            ("vision_update_counter", 0x128, word(self.vision)),
            ("rng_seed", 0x130, seed),
            ("first_player_unit", 0x200, players),
            ("units", HEADER, header),
            ("units", STORAGE, storage),
            ("game", GAME, vec![0u8; 0xe0]),
            ("game", GAME + GAME_PIECE_2, piece2),
        ];
        let step = self.step.to_string();
        let frame = self.frame.to_string();
        let meta = [
            ("exe_base", "fc0000"),
            ("arch", "32"),
            ("sim_frame", frame.as_str()),
            ("boundary", self.boundary),
            ("step_index", step.as_str()),
            ("build", "13515"),
            ("dump", "state"),
        ];
        let (csv, bin) = csv_and_bin(&meta, &ranges);
        Dump::parse(&csv, bin).expect("the synthetic dump parses")
    }

    /// The dump labelled for the witness.
    pub fn loaded(&self, label: &str) -> Loaded {
        Loaded {
            label: label.to_string(),
            dump: self.build(),
        }
    }
}
