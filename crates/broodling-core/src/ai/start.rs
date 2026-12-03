//! The AI at game start (`computer-ai.md` 2.3): `initialize_ai_state`, guard AI
//! for a computer's map units, and the computers' melee scripts
//! (`initialize_game_victory_triggers`).

use super::{AiState, GuardAi, UnitAi, flag};
use crate::game::Game;
use crate::geom::Point;
use crate::list::Slot;
use crate::setup::{GameSetup, player_kind, race};
use broodling_rules::aiscript::script_id;
use broodling_rules::generated::units;

/// units.dat AI flag 0x2: the unit takes no guard AI.
const NO_GUARD: u8 = 0x2;

impl Game {
    /// `initialize_ai_state` for a game with a computer player, before the map's units: every
    /// pool empty, each player's region array as long as the map's region list, and each
    /// player's available minerals and gas copied from its starting resources.
    ///
    /// The game keeps this state in every game; the engine only where it can be read. A neutral
    /// slot of 0 to 7 counts: Neutral (0xA2) makes it a computer once one of its units is
    /// attacked, and from then the AI steps its regions with the counters the game has advanced
    /// since the start (`death.md` 1.2).
    pub(crate) fn initialize_ai_state(&mut self, setup: &GameSetup) {
        let computers = setup.players[..8]
            .iter()
            .any(|p| matches!(p.kind, player_kind::COMPUTER | player_kind::NEUTRAL));
        if !computers {
            return;
        }
        let count = self
            .world
            .terrain()
            .map_or(0, |t| t.regions().regions().len() as u16);
        let mut ai = AiState::new(count);
        for (p, a) in ai.players.iter_mut().enumerate() {
            a.minerals_available = self.players.minerals[p];
            a.gas_available = self.players.gas[p];
        }
        self.ai = Some(Box::new(ai));
        if let (Some(t), Some(s)) = (self.world.terrain_arc(), self.searcher.as_deref_mut()) {
            s.chokes.reserve_for(t.regions());
        }
    }

    /// `add_guard_ai_to_unit` for a map unit: a computer's unit, unless its type
    /// takes none, keeps a guard record that remembers where it stood. A free record of its
    /// type at that place is reused; otherwise a new one heads the player's list.
    pub(crate) fn add_guard_ai_to_unit(&mut self, u: Slot) {
        let (p, id) = {
            let r = &self.units[u];
            (usize::from(r.player), r.unit_id)
        };
        if p >= 8 || self.players.kinds[p] != player_kind::COMPUTER {
            return;
        }
        if units::AI_INTERNAL[id.index()] & NO_GUARD != 0 {
            return;
        }
        let pos = self.units[u].flingy.position;
        let home = Point { x: pos.x, y: pos.y };
        let ai = self.ai_mut();
        let reuse = ai.guards.iter(ai.guard_lists[p]).find(|&g| {
            let r = &ai.guards.rec[usize::from(g)];
            r.parent.is_none() && r.unit_id == id.0 && r.other_home == home
        });
        let g = match reuse {
            Some(g) => g,
            None => {
                let mut head = ai.guard_lists[p];
                let Some(g) = ai.guards.alloc_front(&mut head) else {
                    return;
                };
                ai.guard_lists[p] = head;
                let r = &mut ai.guards.rec[usize::from(g)];
                r.ai_type = 1;
                r.unit_id = id.0;
                g
            }
        };
        let r: &mut GuardAi = &mut ai.guards.rec[usize::from(g)];
        r.parent = u;
        r.home = home;
        r.other_home = home;
        r.times_died = 0;
        self.units[u].held.ai = UnitAi::Guard(g);
    }

    /// The AI part of `initialize_game_victory_triggers`: a melee lobby (player types 1 or 3)
    /// starting a game that does not use map settings starts each computer's race script in a
    /// box of one pixel around its start location, in slot order; any other game marks every
    /// player's AI as not melee.
    pub(crate) fn start_computer_ai(&mut self, setup: &GameSetup) {
        if self.ai.is_none() {
            return;
        }
        let t = &setup.template;
        let melee_lobby = matches!(t.restrictions, 1 | 3);
        if !(melee_lobby && !t.uses_map_settings()) {
            for a in &mut self.ai_mut().players {
                a.flags |= flag::CAMPAIGN;
            }
            return;
        }
        for p in 0..8 {
            if self.players.kinds[p] != player_kind::COMPUTER {
                continue;
            }
            let bw = self.brood_war;
            let name = match (self.players.races[p], bw) {
                (race::ZERG, true) => *b"ZMCx",
                (race::TERRAN, true) => *b"TMCx",
                (race::PROTOSS, true) => *b"PMCx",
                (race::ZERG, false) => *b"ZMCu",
                (race::TERRAN, false) => *b"TMCu",
                (race::PROTOSS, false) => *b"PMCu",
                _ => continue,
            };
            let s = self.start_locations[p];
            let (x, y) = (i32::from(s.x), i32::from(s.y));
            self.start_ai_script(script_id(name), p, Some([x - 1, y - 1, x + 1, y + 1]));
        }
    }
}
