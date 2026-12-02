//! Spending (`computer-ai.md` 4.3): the heap of requests a player's turn fills, and how its
//! units act on the top request.

use crate::game::Game;
use crate::list::Slot;

impl Game {
    /// What a building's AI does with the heap's top request (`ai_try_progress_spending_request`
    /// after its unit-type branches): true to wait 45 frames, false 3.
    pub(super) fn ai_progress_request(&mut self, u: Slot) -> bool {
        let _ = u;
        self.ai_unbuilt("ai_try_progress_spending_request");
        true
    }

    /// `ai_worker_try_start_town_building(town, worker)`.
    pub(super) fn ai_worker_try_start_town_building(&mut self, t: u16, u: Slot) -> bool {
        let _ = (t, u);
        false
    }
}
