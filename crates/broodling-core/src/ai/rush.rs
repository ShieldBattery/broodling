//! The `rush` opcode (0x49): an attack is prepared from the script's center and,
//! when one is staged, the enemy nearest its target is sized up by the rush kind's thresholds
//! (`ai_attack_find_nearest_enemy_building`).

use crate::game::Game;
use crate::geom::approximate_distance;

/// Within this of the target's center, a building of the player already nearest ends the
/// search.
const NEAR: u32 = 0x140;

impl Game {
    /// Whether the rush goes ahead: false makes `rush` jump. True only when an attack was
    /// staged, an enemy building exists, and that enemy is weak enough for kind `b` (0 to 13;
    /// any other kind is never weak); the attack is cleared, with its time, once an enemy is
    /// found.
    pub(super) fn ai_rush(&mut self, p: usize, b: u8, at: (i32, i32)) -> bool {
        if self.ai_attack_prepare(p as u8, at, false, false) {
            return false;
        }
        let staged = self.ai().players[p].attack_grouping_region.wrapping_sub(1);
        let target = self.ai().region(p as u8, staged).target_region;
        let c = self.region_center(target);
        let mut enemy = None;
        let mut best = 99_999_999u32;
        for u in self.units.walk(self.units.active) {
            if self.removed_or_dying(u)
                || !self.unit_is_building(u)
                || !self.player_is_enemy_of_unit(p, u)
            {
                continue;
            }
            let q = self.units[u].flingy.position;
            let d = approximate_distance(
                i32::from(q.x) - i32::from(c.x),
                i32::from(q.y) - i32::from(c.y),
            ) as u32;
            let owner = self.units[u].player;
            if d <= NEAR && enemy == Some(owner) {
                break;
            }
            if d <= best {
                enemy = Some(owner);
                best = d;
            }
        }
        let Some(e) = enemy else {
            return false;
        };
        self.ai_attack_clear(p, true);
        self.rush_target_is_weak(e, b)
    }

    /// The kinds' thresholds on the enemy's completed units (all units for kind 0).
    fn rush_target_is_weak(&self, e: u8, b: u8) -> bool {
        let e = usize::from(e);
        let done = |id: usize| self.players.completed.by_type[id][e] as u32;
        let all = |id: usize| self.players.all.by_type[id][e] as u32;
        // `get_player_marine_bunker_score`: Marines, plus four a Bunker up to the Marines.
        let marines = done(0x00);
        let marine = marines.wrapping_add((done(0x7d) << 2).min(marines));
        // `get_player_zerg_ground_defense_score`, `get_player_zerg_anti_air_score`.
        let ground = done(0x26).wrapping_add(done(0x92) << 1);
        let air = done(0x26)
            .wrapping_add(done(0x2b))
            .wrapping_add(done(0x90) << 1);
        let zealots = done(0x41);
        let goons_scouts = done(0x46).wrapping_add(done(0x42));
        match b {
            0 => all(0x6f) == 0 && all(0x8e) == 0 && all(0xa0) == 0,
            1 => marine <= 16 && ground <= 10 && zealots <= 6,
            2 => marine <= 24 && air <= 10,
            3 => marine <= 5 && ground <= 2 && done(0x87) == 0 && zealots <= 1,
            4 => marine <= 16 && ground <= 10 && zealots <= 8,
            5 => marine <= 6 && ground <= 6 && zealots <= 3,
            6 => marine <= 12 && done(0x92) <= 1 && done(0x42) <= 1,
            7 => done(0x05) == 0 && done(0x2d) == 0 && zealots <= 6,
            8 => marine <= 5 && ground <= 2 && zealots <= 1,
            9 => marine <= 9 && ground <= 4 && zealots <= 5,
            10 => marine <= 4 && ground <= 4 && zealots <= 2,
            11 => marine <= 10 && ground <= 10 && zealots <= 5,
            12 => marine <= 16 && air <= 5 && goons_scouts <= 2,
            13 => marine <= 24 && air <= 10 && goons_scouts <= 7,
            _ => false,
        }
    }
}
