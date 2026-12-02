//! Run AI Script for players without a computer AI (`map-settings.md` 6): the scripts any
//! player may run (`broodling_rules::aiscript`), started by a trigger and run by the next
//! object step's `step_ai_scripts`, before the vision refresh and the units.

use crate::finder::Rect;
use crate::game::{Game, Inexact};
use crate::setup::player_kind;
use broodling_rules::aiscript::AiOp;

/// The script pool's size: past it a new script is dropped.
pub const POOL: usize = 100;
/// The one id a neutral player may run: "Rscu".
const RESCUE: u32 = u32::from_le_bytes(*b"Rscu");
/// The Corsair and Disruption Web's tech.
const CORSAIR: u16 = 0x3c;
const DISRUPTION_WEB: usize = 25;
/// The orders an idle unit sits in for `find_idle_unit_with_energy`: Guard, Computer AI, AI
/// Guard.
const IDLE_ORDERS: [u8; 3] = [0x02, 0x9c, 0xa0];

/// A started script waiting for the object step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct AiScriptRun {
    /// Its owner, the trigger's current player.
    pub player: u8,
    /// Its index in `broodling_rules::generated::aiscript::HUMAN_SCRIPTS`.
    pub script: u8,
    /// Run AI Script at Location's location rectangle (left, top, right, bottom); zero
    /// without one.
    pub area: [u32; 4],
}

/// The active scripts in creation order, at most [`POOL`]: a fixed array, so starting one
/// never allocates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AiScripts {
    runs: [AiScriptRun; POOL],
    len: u8,
}

impl Default for AiScripts {
    fn default() -> Self {
        Self {
            runs: [AiScriptRun::default(); POOL],
            len: 0,
        }
    }
}

impl AiScripts {
    /// The active scripts, oldest first.
    pub fn as_slice(&self) -> &[AiScriptRun] {
        &self.runs[..usize::from(self.len)]
    }

    /// Starts one, unless the pool is full.
    fn push(&mut self, run: AiScriptRun) {
        if usize::from(self.len) < POOL {
            self.runs[usize::from(self.len)] = run;
            self.len += 1;
        }
    }

    /// The newest.
    fn pop(&mut self) -> Option<AiScriptRun> {
        self.len = self.len.checked_sub(1)?;
        Some(self.runs[usize::from(self.len)])
    }
}

impl Game {
    /// `start_ai_script_by_id` for the trigger of player `cur`: a script any
    /// player may run is created (prepended to the active list; dropped when the pool is
    /// full). Any other script needs a computer player, or a neutral one for "Rscu".
    pub(super) fn start_ai_script(&mut self, id: u32, cur: usize, area: [u32; 4]) {
        let table = &broodling_rules::generated::aiscript::HUMAN_SCRIPTS;
        if let Some(i) = table.iter().position(|s| s.id == id) {
            self.triggers.ai_scripts.push(AiScriptRun {
                player: cur as u8,
                script: i as u8,
                area,
            });
            return;
        }
        let kind = self.players.kinds[cur];
        if kind == player_kind::COMPUTER || (kind == player_kind::NEUTRAL && id == RESCUE) {
            self.mark_inexact(Inexact::Unsupported("a computer AI script"));
        }
    }

    /// `step_ai_scripts`: every active script, newest first, runs to its `stop` (none of these
    /// waits) and returns to the pool.
    pub(crate) fn step_ai_scripts(&mut self) {
        while let Some(run) = self.triggers.ai_scripts.pop() {
            let script =
                &broodling_rules::generated::aiscript::HUMAN_SCRIPTS[usize::from(run.script)];
            for &op in script.ops {
                match op {
                    AiOp::Stop => break,
                    AiOp::SharedVisionOn(n) | AiOp::SharedVisionOff(n) => {
                        let Some(word) = self.players.shared_vision.get_mut(usize::from(n)) else {
                            self.mark_inexact(Inexact::NonStock("an AI script's vision player"));
                            continue;
                        };
                        let bit = 1u32 << (run.player & 31);
                        if matches!(op, AiOp::SharedVisionOn(_)) {
                            *word |= bit;
                        } else {
                            *word &= !bit;
                        }
                    }
                    AiOp::EnterBunker | AiOp::EnterTransport | AiOp::ExitTransport => {
                        self.ai_script_area_orders(run, op);
                    }
                    AiOp::DisruptionWeb => self.ai_script_disruption_web(run),
                }
            }
        }
    }

    /// The area opcodes walk `find_unit_borders_rect` over the script's area (its corners cut to
    /// 16 bits) for the owner's units, or its transports to unload. The orders they then give
    /// are not built; an area with no such unit, as plain Run AI Script's empty one, does
    /// nothing.
    fn ai_script_area_orders(&mut self, run: AiScriptRun, op: AiOp) {
        let [l, t, r, b] = run.area.map(|v| v as i16);
        let mut found = self.query.take();
        self.finder.border_query(Rect::new(l, t, r, b), &mut found);
        let acts = found.iter().any(|&u| {
            self.units[u].player == run.player
                && (op != AiOp::ExitTransport || self.can_transport_units(u))
        });
        found.clear();
        self.query.give(found);
        if acts {
            self.mark_inexact(Inexact::Unsupported("an AI script ordering units"));
        }
    }

    /// `disruption_web`: `find_idle_unit_with_energy` walks the owner's units for an idle
    /// Corsair with Disruption Web's energy. The web it then casts is not built.
    fn ai_script_disruption_web(&mut self, run: AiScriptRun) {
        let cost = self.tech_energy(DISRUPTION_WEB);
        let found = self.units.player_units(run.player).any(|u| {
            let unit = &self.units[u];
            unit.unit_id.0 == CORSAIR
                && (unit.energy >> 8) >= cost
                && IDLE_ORDERS.contains(&unit.order.0)
        });
        if found {
            self.mark_inexact(Inexact::Unsupported("an AI script casting Disruption Web"));
        }
    }
}
