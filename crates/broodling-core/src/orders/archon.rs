//! Archon and Dark Archon merges (`commands.md` 4.11; `spells-protoss.md` 1.10): the pairing
//! command, the two templars' approach and merge (0x69, 0xB7) and the summoning (0x6A).

use crate::flingy::Target;
use crate::game::Game;
use crate::geom::{Point, approximate_distance};
use crate::list::Slot;
use crate::orders::id;
use crate::sprite::sprite_flags;
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::iscript::Animation;
use broodling_rules::{OrderId, UnitId};

const HIGH_TEMPLAR: u16 = 0x43;
const DARK_TEMPLAR: u16 = 0x3d;
const ARCHON_WARP: OrderId = OrderId(0x69);
const DARK_ARCHON_MELD: OrderId = OrderId(0xb7);
const ARCHON_SUMMON: OrderId = OrderId(0x6a);

/// What differs between the two merges.
struct Merge {
    order: OrderId,
    /// Merge when the distance is at most this.
    merge: i32,
    /// Head for the midpoint when the distance is at most this.
    midpoint: i32,
    into: UnitId,
    dark: bool,
}

const ARCHON: Merge = Merge {
    order: ARCHON_WARP,
    merge: 2,
    midpoint: 10,
    into: UnitId(0x44),
    dark: false,
};
const DARK_ARCHON: Merge = Merge {
    order: DARK_ARCHON_MELD,
    merge: 20,
    midpoint: 19,
    into: UnitId(0x3f),
    dark: true,
};

impl Game {
    /// Merge Archon (0x2a) and Merge Dark Archon (0x5a, `recv_merge_dark_archon`):
    /// the first selected unit must pass the tech check; then each templar of the
    /// selection, in order, pairs with the nearest later one still unpaired
    /// (`take_nearest_unit_candidate`) and both get the merge order at once.
    pub(crate) fn command_merge_archon(&mut self, player: u8, dark: bool) {
        let (sel, n) = self.command_selection();
        let Some(&first) = sel[..n].first() else {
            return;
        };
        let (tech, templar, order) = if dark {
            (0x1c, DARK_TEMPLAR, DARK_ARCHON_MELD)
        } else {
            (0x17, HIGH_TEMPLAR, ARCHON_WARP)
        };
        if !self.check_tech_use_requirements(tech, player, first) {
            return;
        }
        let mut list = [Slot::NONE; crate::select::SELECTION_SIZE];
        let mut count = 0;
        for &u in &sel[..n] {
            if self.units[u].unit_id.0 == templar {
                list[count] = u;
                count += 1;
            }
        }
        for i in 0..count.saturating_sub(1) {
            let a = list[i];
            if a.is_none() {
                continue;
            }
            let Some(b) = self.take_nearest(a, &mut list[i + 1..count]) else {
                continue;
            };
            self.issue_immediate_order_targeting(a, order, b);
            self.issue_immediate_order_targeting(b, order, a);
        }
    }

    /// `take_nearest_unit_candidate`: the nearest candidate by squared distance (unsigned, ties
    /// to the first) leaves the list, and each better find puts the previous best back in its
    /// place.
    fn take_nearest(&self, reference: Slot, candidates: &mut [Slot]) -> Option<Slot> {
        let at = self.units[reference].flingy.position;
        let mut best = Slot::NONE;
        let mut best_d = 0x7fff_ffff_u32;
        for c in candidates.iter_mut() {
            if c.is_none() {
                continue;
            }
            let p = self.units[*c].flingy.position;
            let (dx, dy) = (
                i32::from(p.x) - i32::from(at.x),
                i32::from(p.y) - i32::from(at.y),
            );
            let d = dy.wrapping_mul(dy).wrapping_add(dx.wrapping_mul(dx)) as u32;
            if d < best_d {
                core::mem::swap(c, &mut best);
                best_d = d;
            }
        }
        best.get()
    }

    /// `issue_immediate_order_targeting_unit`: no target is the point (0, 0).
    pub(crate) fn issue_immediate_order_targeting(
        &mut self,
        unit: Slot,
        order: OrderId,
        target: Slot,
    ) {
        let pos = if target.is_some() {
            self.unit_pos(target)
        } else {
            crate::geom::Point::default()
        };
        self.issue_immediate_order(
            unit,
            order,
            Target { pos, unit: target },
            crate::orders::NO_FOW,
        );
    }

    /// `order_archon_warp` (0x69).
    pub(crate) fn order_archon_warp(&mut self, unit: Slot) {
        self.order_merge(unit, &ARCHON);
    }

    /// `order_dark_archon_meld` (0xB7).
    pub(crate) fn order_dark_archon_meld(&mut self, unit: Slot) {
        self.order_merge(unit, &DARK_ARCHON);
    }

    fn order_merge(&mut self, unit: Slot, m: &Merge) {
        let p = self.units[unit].order_target.unit;
        let paired = p.is_some() && {
            let (u, pu) = (&self.units[unit], &self.units[p]);
            pu.player == u.player && pu.order == m.order && pu.order_target.unit == unit
        };
        if !paired {
            self.stop_moving_and_reset_target_waypoint(unit);
            return self.begin_next_queued_or_idle_order(unit);
        }
        let u = &self.units[unit];
        if u.status_flags & status::GROUND_UNIT != 0
            && self.units_within(unit, p, (u.flingy.next_speed * 2) >> 8)
        {
            self.units[unit].status_flags &= !status::GROUND_UNIT;
            self.prepend_order(unit, id::RESET_COLLISION, Target::default());
        }
        let (a, b) = (self.unit_pos(unit), self.unit_pos(p));
        let d = approximate_distance(
            i32::from(a.x) - i32::from(b.x),
            i32::from(a.y) - i32::from(b.y),
        );
        if d <= m.merge {
            return self.merge_templars(unit, p, m);
        }
        if self.units[unit].order_state != 0 && self.reached(unit) == 2 {
            self.stop_moving_and_reset_target_waypoint(unit);
            return self.begin_next_queued_or_idle_order(unit);
        }
        self.units[unit].order_state = 1;
        if self.units[unit].move_target_update_timer.0 == 0 {
            let to = if d <= m.midpoint {
                Point::new(
                    ((i32::from(a.x) + i32::from(b.x)) / 2) as i16,
                    ((i32::from(a.y) + i32::from(b.y)) / 2) as i16,
                )
            } else {
                b
            };
            self.update_move_target_position(unit, to);
        }
    }

    /// The merge: `unit` becomes the archon and its partner is removed.
    fn merge_templars(&mut self, unit: Slot, p: Slot, m: &Merge) {
        self.merge_status_effects(unit, p);
        self.transform_unit(unit, m.into);
        if m.dark {
            self.decloak_unit(unit);
        }
        let sprite = self.units[unit].flingy.sprite;
        self.sprites[sprite].flags &= !sprite_flags::NO_BREAK;
        self.unit_set_animation(unit, Animation::SpecialState1, true);
        // The card 0xE4 and the partner's kills, u8 wrapping.
        self.set_buttons(unit, 0xe4);
        let kills = self.units[p].kills;
        self.units[unit].kills = self.units[unit].kills.wrapping_add(kills);
        if m.dark {
            self.units[unit].energy = 0x3200;
        }
        self.event_cause(p, crate::events::Cause::Merged);
        self.kill_without_death_animation(p);
        self.units[unit].status_flags &= !status::CAN_MOVE;
        self.reset_unit_movement(unit);
        self.issue_immediate_order_without_target(unit, ARCHON_SUMMON);
    }

    /// `unit_merge_status_effects(U, P)`: each timer the larger, the masks OR-ed,
    /// the acid spores copied from `P`.
    fn merge_status_effects(&mut self, unit: Slot, p: Slot) {
        let (pu, pe) = (&self.units[p], self.units[p].effects);
        let (stim, ensnare, parasites, blind) =
            (pu.stim_timer, pu.ensnare_timer, pu.parasites, pu.blind);
        let u = &mut self.units[unit];
        let e = &mut u.effects;
        let mut noted = Slot::NONE;
        if pe.irradiate > e.irradiate {
            e.irradiated_by = pe.irradiated_by;
            e.irradiate_player = pe.irradiate_player;
            noted = pe.irradiated_by;
        }
        e.matrix_absorb = e.matrix_absorb.max(pe.matrix_absorb);
        e.matrix = e.matrix.max(pe.matrix);
        e.lockdown = e.lockdown.max(pe.lockdown);
        e.maelstrom = e.maelstrom.max(pe.maelstrom);
        e.stasis = e.stasis.max(pe.stasis);
        e.plague = e.plague.max(pe.plague);
        e.irradiate = e.irradiate.max(pe.irradiate);
        e.acid_spore_count = pe.acid_spore_count;
        e.acid_spores = pe.acid_spores;
        u.stim_timer = u.stim_timer.max(stim);
        u.ensnare_timer = u.ensnare_timer.max(ensnare);
        u.parasites |= parasites;
        u.blind |= blind;
        self.units.note_ref(noted);
    }

    /// `order_archon_summon` (0x6A): the build time runs out, the Init animation
    /// plays, and on its order signal 4 the archon can move and goes idle.
    pub(crate) fn order_archon_summon(&mut self, unit: Slot) {
        match self.units[unit].order_state {
            0 => {
                // `step_remaining_build_time`.
                let step = self.build_time_step();
                let u = &mut self.units[unit];
                if u.remaining_build_time != 0 {
                    u.remaining_build_time = u.remaining_build_time.saturating_sub(step);
                    return;
                }
                let sprite = u.flingy.sprite;
                self.sprites[sprite].flags &= !sprite_flags::NO_BREAK;
                self.unit_set_animation(unit, Animation::Init, true);
                self.units[unit].order_state = 1;
            }
            1 => {
                let u = &mut self.units[unit];
                if u.flingy.order_signal & 4 == 0 {
                    return;
                }
                u.status_flags |= status::CAN_MOVE;
                u.flingy.order_signal &= !4;
                self.reset_unit_movement(unit);
                // The card goes back to the type.
                self.set_buttons(unit, self.units[unit].unit_id.0);
                let idle = OrderId(units::HUMAN_AI_IDLE[self.units[unit].unit_id.index()]);
                self.issue_order_without_target(unit, idle, false);
                self.begin_next_clearing(unit);
            }
            _ => {}
        }
    }
}
