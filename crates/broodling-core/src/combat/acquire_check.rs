//! Debug checks of the finder keys target acquisition filters by (`combat-orders.md` 7): the key
//! and domain each unit is counted under, and the keyed scan's completeness against the plain
//! border query.

use super::FOREIGN_SPRITE;
use crate::finder::Rect;
use crate::game::Game;
use crate::list::Slot;
use crate::unit::status;

impl Game {
    /// `u`, in the finder, is counted under its [`Self::finder_key`], or under
    /// [`FOREIGN_SPRITE`] when that key is 11 (a player-11 unit whose foreign sprite has gone keeps
    /// it), and under its current `status::FLYING` domain.
    fn assert_finder_key(&self, u: Slot) {
        let (k, want) = (self.finder.key(u), self.finder_key(u));
        assert!(
            k == want || (k == FOREIGN_SPRITE && want == 11),
            "unit {u:?} keyed {k}, should be {want}"
        );
        assert_eq!(
            self.finder.key_flying(u),
            self.units[u].status_flags & status::FLYING != 0,
            "unit {u:?} flying domain mismatch"
        );
    }

    /// [`Self::assert_finder_key`] for every unit in the finder.
    pub(crate) fn assert_finder_keys(&self) {
        for (u, _) in self.finder.keys() {
            self.assert_finder_key(u);
        }
    }

    /// With the generation window closed, acquisition for `unit` over `rect` looks only at the
    /// units whose stored key is in `active` (0 when the occupancy counts ruled out every one).
    /// Over the unkeyed border query of `rect`: every unit is keyed as
    /// [`Self::assert_finder_key`] requires, and no enemy `can_attack_unit` accepts has a stored
    /// key outside `active`. Reads only.
    pub(super) fn assert_acquisition_scan_complete(&self, unit: Slot, rect: Rect, active: u16) {
        debug_assert!(!self.finder.generation_window_open());
        self.finder.border_each(rect, |c| {
            self.assert_finder_key(c);
            let k = self.finder.key(c);
            if c != unit && (active >> k) & 1 == 0 && self.units_are_enemies(unit, c) {
                assert!(
                    !self.can_attack_unit(unit, c, true),
                    "keyed acquisition dropped attackable {c:?} (stored key {k}) for {unit:?}"
                );
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use crate::game::Game;
    use crate::list::Slot;
    use broodling_rules::UnitId;

    /// A completed, visible Marine of `player` at `(x, 1000)`.
    fn marine(g: &mut Game, player: u8, x: i16) -> Slot {
        let u = g.create_unit(UnitId(0), x, 1000, player).expect("created");
        g.complete_unit_without_placement(u);
        let sprite = g.units[u].flingy.sprite;
        g.sprites[sprite].visibility = 0xff;
        u
    }

    /// Player 0's Marine with player 1's Marines `a` and `b` in range; player 2 is player 0's
    /// ally. The generation window is closed.
    fn setup() -> (Game, Slot, Slot, Slot) {
        let mut g = crate::testkit::game();
        let m = marine(&mut g, 0, 1000);
        let a = marine(&mut g, 1, 1040);
        let b = marine(&mut g, 1, 1060);
        g.players.alliances[0][2] = 1;
        g.finder.close_generation_window();
        (g, m, a, b)
    }

    #[test]
    fn correctly_keyed_units_pass() {
        let (mut g, m, a, b) = setup();
        let t = g.pick_auto_target(m);
        assert!(t == Some(a) || t == Some(b), "{t:?}");
    }

    /// `b` counted under its ally's key is dropped by the keyed scan though `a`, keyed right,
    /// keeps the scan running.
    #[test]
    #[should_panic(expected = "keyed 2, should be 1")]
    fn a_stale_key_is_caught() {
        let (mut g, m, _, b) = setup();
        g.finder.set_key_with_domain(b, 2, false);
        g.pick_auto_target(m);
    }

    /// `b` recorded in the wrong domain.
    #[test]
    #[should_panic(expected = "flying domain mismatch")]
    fn a_stale_domain_is_caught() {
        let (mut g, m, _, b) = setup();
        g.finder.set_key_with_domain(b, 1, true);
        g.pick_auto_target(m);
    }
}
