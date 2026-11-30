//! The object step (`kernel.md` 3.1, 3.2; binary `step_objects` and `step_units`),
//!each pass with its walk discipline (`kernel.md` 3.3), and the two early object
//! steps a game makes before its first frame (`game-start.md` 4).
//!
//! **The frame counter** is not advanced here. The game's frame loop increments it before each
//! object step except the two early ones, so after the Nth object step it reads N - 2; the
//! step-counted countdowns (`crate::cadence`) count object steps.

use crate::game::{FlingyRef, Game, Inexact};
use crate::list::{ChooseAfter, ChooseBefore, Slot};
use crate::unit::status;
use crate::vision::TileVision;
use broodling_rules::generated::units;
use broodling_rules::iscript::Animation;

/// units.dat special ability flag: the building needs psi.
const REQUIRES_PSI: u32 = 0x8_0000;
/// units.dat group flags.
const ZERG: u8 = 0x1;
const PROTOSS: u8 = 0x4;
/// The Disruption Web unit and the Pylon.
const DISRUPTION_WEB: u16 = 0x69;
const PYLON: u16 = 0x9c;

impl Game {
    /// The two object steps `init_game`'s caller makes before the frame loop,
    /// with the frame counter at 0 and no commands.
    pub fn run_early_steps(&mut self) {
        self.step_objects();
        self.step_objects();
    }

    /// `step_objects` (kernel spec 3.1).
    pub fn step_objects(&mut self) {
        // 1. `update_dcreep_lists`: with no receding creep (recession is not built) it only
        //    counts down its own recede timer, which nothing else reads.
        // 2. `step_ai_frame`: with no computer players it writes no unit, sprite or RNG state;
        //    its periodic clear of unit flag 0x80 has nothing to clear, since only the computer
        //    AI sets that flag.
        self.vision_refresh = self.countdowns.vision.step();
        if self.vision_refresh {
            // `refresh_visible_terrain_tiles` is local display only.
            let (w, h) = (self.world.width(), self.world.height());
            TileVision::new(&mut self.world.flags, w, h).reset_visibility();
        }
        self.step_units();
        if !self.bullets.active.is_empty() {
            self.mark_inexact(Inexact::Unsupported("stepping bullets"));
        }
        // Non-unit flingies are created only by iscript opcode 0x12, which reports itself.
        self.step_lone_sprites();
        // Fog sprites follow the local player's vision and are not simulated (kernel 5.1).
        self.vision_refresh = false;
    }

    /// `step_units` (kernel spec 3.2).
    fn step_units(&mut self) {
        if self.countdowns.main_order.step() {
            self.restagger(8, |u, w| u.order_wait = w);
        }
        if self.countdowns.secondary_order.step() {
            self.restagger(30, |u, w| u.secondary_order_wait = w);
        }
        self.clear_web_flags();
        self.apply_disruption_webs();
        self.step_dying_units();
        let mut walk = ChooseAfter::new(&self.units.active);
        while let Some(u) = walk.advance(&self.units.links) {
            self.step_active_unit_frame(u);
        }
        if self.vision_refresh {
            let mut walk = ChooseBefore::new(&self.units.revealers);
            while let Some(u) = walk.advance(&self.units.links) {
                self.reveal_unit_area(u);
            }
        }
        let mut walk = ChooseAfter::new(&self.units.active);
        while let Some(u) = walk.advance(&self.units.links) {
            self.update_unit_visibility(u);
            if self.units[u].status_flags & status::INVISIBILITY != 0 {
                self.step_cloak_wait(u);
            }
        }
        let mut walk = ChooseBefore::new(&self.units.active);
        while let Some(u) = walk.advance(&self.units.links) {
            self.set_unit_context(u);
            self.step_active_unit_body(u);
        }
        let mut walk = ChooseBefore::new(&self.units.hidden);
        while let Some(u) = walk.advance(&self.units.links) {
            if self.units[u].status_flags & status::INVISIBILITY != 0 {
                self.units[u].invisibility_effects = 0;
            }
            self.set_unit_context(u);
            self.step_hidden_unit_frame(u);
        }
        // 11. The invisible list: no unit can gain an invisibility effect yet (cloaking reports
        //     itself), so it is always empty.
        self.update_protoss_building_power();
        // 13. The lurker hit ring advances one frame; no lurker exists yet (its attack reports
        //     itself), so the ring is always empty.
        let mut walk = ChooseBefore::new(&self.units.revealers);
        while let Some(u) = walk.advance(&self.units.links) {
            self.set_unit_context(u);
            self.step_active_unit_body(u);
        }
        self.context.unit = Slot::NONE;
        self.context.flingy = FlingyRef::None;
    }

    /// The iscript unit and flingy context for a unit's step.
    fn set_unit_context(&mut self, unit: Slot) {
        self.context.unit = unit;
        self.context.flingy = FlingyRef::Unit(unit);
    }

    /// A timer walk (kernel spec 3.7): waits `0, 1, ..., period - 1, 0, ...` in active-list
    /// order. The walk changes no list.
    fn restagger(&mut self, period: u8, set: impl Fn(&mut crate::unit::Unit, u8)) {
        let mut w = 0;
        let mut walk = ChooseAfter::new(&self.units.active);
        while let Some(u) = walk.advance(&self.units.links) {
            set(&mut self.units[u], w);
            w = (w + 1) % period;
        }
    }

    /// Pass 3: clear the disruption web flag on every active ground unit and every unit that has
    /// it, with its subunit (a transport's passengers instead; none can be loaded yet).
    fn clear_web_flags(&mut self) {
        let mut walk = ChooseAfter::new(&self.units.active);
        while let Some(u) = walk.advance(&self.units.links) {
            let r = &mut self.units[u];
            if r.status_flags & status::FLYING != 0
                && r.status_flags & crate::orders::UNDER_WEB == 0
            {
                continue;
            }
            r.status_flags &= !crate::orders::UNDER_WEB;
            let sub = r.subunit;
            if sub.is_some() {
                self.units[sub].status_flags &= !crate::orders::UNDER_WEB;
            }
        }
    }

    /// Pass 4: player 11's disruption webs.
    fn apply_disruption_webs(&mut self) {
        if self
            .units
            .player_units(11)
            .any(|u| self.units[u].unit_id.0 == DISRUPTION_WEB)
        {
            self.mark_inexact(Inexact::Unsupported("disruption web"));
        }
    }

    /// Pass 5, the dying list (`death.md` 1.12). Nothing can die yet: `order_die` reports itself.
    fn step_dying_units(&mut self) {
        if !self.units.dying.is_empty() {
            self.mark_inexact(Inexact::Unsupported("the dying-unit pass"));
        }
    }

    /// Pass 8's invisibility work: the effect count zeroed, then the secondary order wait.
    fn step_cloak_wait(&mut self, unit: Slot) {
        let u = &mut self.units[unit];
        u.invisibility_effects = 0;
        if u.secondary_order_wait == 0 {
            u.secondary_order_wait = 30;
            // later: `update_cloak_state(unit, false)` (vision.md 1.8).
            self.mark_inexact(Inexact::Unsupported("detection"));
        } else {
            u.secondary_order_wait -= 1;
        }
    }

    /// `step_active_unit_body` (orders spec 1.5).
    fn step_active_unit_body(&mut self, unit: Slot) {
        self.step_unit_timers(unit);
        self.step_order(unit);
        self.step_secondary_order(unit);
        let sub = self.units[unit].subunit;
        if sub.is_some() && !crate::collision::is_subunit_type(self.units[unit].unit_id) {
            self.context.unit = sub;
            self.step_active_unit_body(sub);
            self.context.unit = unit;
        }
        self.step_unit_sprite(unit);
    }

    /// Pass 12, `update_protoss_building_power`, when flagged: with no pylon, a
    /// landed Protoss building that needs psi is disabled and one that does not is enabled.
    fn update_protoss_building_power(&mut self) {
        if !self.pylon_refresh {
            return;
        }
        let pylons = self
            .units
            .walk(self.units.active)
            .any(|u| self.units[u].unit_id.0 == PYLON);
        if pylons {
            self.mark_inexact(Inexact::Unsupported("pylon power fields"));
        }
        let mut walk = ChooseAfter::new(&self.units.active);
        while let Some(u) = walk.advance(&self.units.links) {
            let r = &self.units[u];
            let g = units::STAR_EDIT_GROUP_FLAGS[r.unit_id.index()];
            let kind = self.players.kinds[usize::from(r.player)];
            if r.status_flags & status::GROUNDED_BUILDING == 0
                || g & PROTOSS == 0
                || g & ZERG != 0
                || kind == 3
            {
                continue;
            }
            let was_disabled = r.status_flags & status::DISABLED != 0;
            let completed = r.status_flags & status::COMPLETED != 0;
            if units::SPECIAL_ABILITY_FLAGS[r.unit_id.index()] & REQUIRES_PSI == 0 {
                self.units[u].status_flags &= !status::DISABLED;
                if completed && was_disabled {
                    self.unit_set_animation(u, Animation::Enable, false);
                    // later: Working again for a building that is constructing or upgrading.
                }
            } else {
                self.units[u].status_flags |= status::DISABLED;
                self.reset_unbreakable_iscript(u);
                if completed && !was_disabled {
                    self.unit_set_animation(u, Animation::Disable, false);
                }
            }
        }
        self.pylon_refresh = false;
    }
}
