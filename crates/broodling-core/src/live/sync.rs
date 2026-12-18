//! The native sync checksum (`record_turn_sync_slot`; `live-play.md` 3): the part of
//! command 0x37 that every client of agreeing games sends alike.
//!
//! Each network step records one slot of a 16-entry ring after its commands and the turn
//! counter's increment: the ring index advances, the kind index advances over the multiplayer
//! kinds `[1, 2]`, and the slot's 16-bit hash is
//!
//! ```text
//! X = 0x00010100 ^ M ^ H        hash = (X >> 16) ^ X, truncated to 16 bits
//! ```
//!
//! where H is the kind's hash (1: every active unit, 2: minerals, gas, the seed and the frame
//! counter), M the XOR fold of one row of the map's tile flags (`& 0xBFFFFFFF`) whose index
//! advances each record and wraps at the map height, and 0x00010100 the local vision term
//! `(minimap_mask ^ local_visions) << (8 - local_player_id)`, which for any playing client is
//! `((1 << (p + 8)) | (1 << p)) << (8 - p)` (`local_visions = 1 << p` and `minimap_mask =
//! local_visions << 8`, written once by `init_game`): the same on every client.
//! The command's bytes 4 to 6 carry vision and minimap checks built while drawing, which
//! depend on the sender's camera and player, and are not reproduced.

use crate::game::Game;

/// The kinds a multiplayer game cycles over (`sync_check_kinds`).
const KINDS: [u8; 2] = [1, 2];
/// The ring's length.
const RING: u8 = 16;
/// The local vision term of any playing client.
const VISION: u32 = 0x0001_0100;
/// Tile flag bit 30 is left out of the row term (`btr 30`).
const ROW_MASK: u32 = 0xbfff_ffff;

/// One recorded sync slot: what bytes 1 to 3 of a client's 0x37 for it carry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyncCheck {
    /// The ring index, 0 to 15.
    pub slot: u8,
    /// 1 (units) or 2 (economy, seed and frame).
    pub kind: u8,
    pub hash: u16,
}

impl SyncCheck {
    /// The client-independent bytes of the 0x37 command: the id, `kind | slot << 4` and the hash.
    pub fn command_bytes(&self) -> [u8; 4] {
        let [lo, hi] = self.hash.to_le_bytes();
        [0x37, self.kind | self.slot << 4, lo, hi]
    }
}

/// The ring's indices and the row counter, and the last slot recorded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SyncRing {
    slot: u8,
    kind_index: u8,
    row: u32,
    pub(crate) last: SyncCheck,
}

/// `rol(x, 3)`.
fn rol3(x: u32) -> u32 {
    x.rotate_left(3)
}

impl SyncRing {
    /// `record_turn_sync_slot`.
    pub(crate) fn record(&mut self, game: &Game) {
        self.slot = if self.slot + 1 >= RING {
            0
        } else {
            self.slot + 1
        };
        let next = usize::from(self.kind_index) + 1;
        self.kind_index = if next >= KINDS.len() { 0 } else { next as u8 };
        let kind = KINDS[usize::from(self.kind_index)];
        let h = match kind {
            1 => units_hash(game),
            _ => global_hash(game),
        };
        let m = row_hash(game, self.row);
        let height = u32::from(game.world().height());
        self.row = if self.row + 1 >= height {
            0
        } else {
            self.row + 1
        };
        let x = VISION ^ m ^ h;
        self.last = SyncCheck {
            slot: self.slot,
            kind,
            hash: ((x >> 16) ^ x) as u16,
        };
    }
}

/// Kind 1: every active unit in list order, `h = rol3(h ^ unit_hash)`.
pub fn units_hash(game: &Game) -> u32 {
    game.units
        .active
        .iter(&game.units.links)
        .fold(0, |h, u| rol3(h ^ unit_hash(game, u)))
}

/// `hash_unit_state_for_sync`: the unit id, shields, energy, the sprite's
/// position and the displayed hit points (`(hp + 0xff) >> 8`, arithmetic), each folded in with a
/// rotate by 3.
pub fn unit_hash(game: &Game, unit: crate::list::Slot) -> u32 {
    let u = &game.units[unit];
    let pos = game.sprite(u.flingy.sprite).pos;
    let hp_shown = (u.flingy.hp.wrapping_add(0xff) >> 8) as u32;
    let mut h = rol3(u32::from(u.unit_id.0));
    h = rol3(u.shields as u32 ^ h);
    h = rol3(u32::from(u.energy) ^ h);
    h = rol3(i32::from(pos.x) as u32 ^ h);
    h = rol3(i32::from(pos.y) as u32 ^ h);
    rol3(hp_shown ^ h)
}

/// Kind 2 (`hash_global_state_for_sync` and its caller): players 11 down to 0,
/// minerals then gas, then the seed and the frame counter.
pub fn global_hash(game: &Game) -> u32 {
    let p = &game.players;
    let g = (0..12)
        .rev()
        .fold(0, |g, i| rol3(rol3(g ^ p.minerals[i]) ^ p.gas[i]));
    rol3(rol3(game.rng.seed() ^ rol3(g)) ^ game.frame)
}

/// The row term: every tile flag word of row `row`, left to right, `m = rol3(m ^ (flags &
/// 0xBFFFFFFF))`.
pub fn row_hash(game: &Game, row: u32) -> u32 {
    let w = usize::from(game.world().width());
    let start = row as usize * w;
    let world = game.world();
    (start..start + w)
        .map_while(|i| world.tile_flag_checked(i))
        .fold(0, |m, f| rol3(m ^ (f & ROW_MASK)))
}
