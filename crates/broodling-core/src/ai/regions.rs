//! The AI's regions (`computer-ai.md` 5): each player's view of every pathing region, its
//! state machine and the region step.

use crate::game::Game;
use crate::list::Slot;

impl Game {
    /// `activate_ai_regions_around_town`, from a new town out to `depth`.
    pub(super) fn activate_ai_regions_around_town(&mut self, p: u8, x: i16, y: i16, depth: u8) {
        let _ = (p, x, y, depth);
        self.ai_unbuilt("activate_ai_regions_around_town");
    }

    /// `initialize_ai_town_choke_regions`.
    pub(super) fn initialize_ai_town_choke_regions(&mut self, p: u8, x: i16, y: i16) {
        let _ = (p, x, y);
        self.ai_unbuilt("initialize_ai_town_choke_regions");
    }

    /// `mark_ai_region_for_town_unit`: the unit's region becomes state 5, or 6 for a town hall.
    pub(super) fn mark_ai_region_for_town_unit(&mut self, p: u8, u: Slot) {
        let _ = (p, u);
        self.ai_unbuilt("mark_ai_region_for_town_unit");
    }

    /// `ai_step_region`: one region's state machine, for a computer player.
    pub(super) fn ai_step_region(&mut self, p: u8, r: u16) {
        let _ = (p, r);
        self.ai_unbuilt("ai_step_region");
    }
}
