//! Hallucination (`spells-protoss.md` 1.8): the High Templar's order 0x94 and the copies it
//! makes.

use crate::events::Spell;
use crate::game::Game;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::{ImageId, OrderId};

const HALLUCINATION: u8 = 0x14;
/// `unit_get_default_death_timer` for a hallucination.
const HALLUCINATION_TIMER: u16 = 0x546;
const HALLUCINATED: OrderId = OrderId(0x95);
/// The flash over the hallucinated unit.
const FLASH: ImageId = ImageId(0x221);

impl Game {
    /// 0x94 Hallucination (`order_hallucination`), gated: within sight range and
    /// facing the target, two copies of it, each placed near it; the energy is spent whether or
    /// not a copy was made.
    pub(super) fn order_hallucination(&mut self, unit: Slot) {
        let range = u32::from(self.get_sight_range(unit, true)) << 5;
        if !self.prepare_targeted_tech_cast(unit, HALLUCINATION, range) {
            return;
        }
        let t = self.units[unit].order_target.unit;
        let player = self.units[unit].player;
        self.event_spell(unit, Spell::Tech(HALLUCINATION));
        self.event_tech_hit(t, unit, Spell::Tech(HALLUCINATION));
        for _ in 0..2 {
            let Some(copy) = self.create_hallucination_copy(t, player) else {
                break;
            };
            let origin = self.unit_pos(copy);
            let Some(p) = self.find_placement_near_point(copy, origin, false) else {
                self.destroy_unit(copy);
                break;
            };
            self.move_unit(copy, p);
            if self.units[copy].status_flags & status::CAN_TURN != 0 {
                // `rand_between_synced(0, 32)`, source 0x1E.
                let i = self.rng.draw_range(0, 32) as u8;
                let sprite = self.units[copy].flingy.sprite;
                self.sprite_set_direction_index(sprite, i);
                self.set_unit_direction(copy, i.wrapping_shl(3));
            }
            self.show_unit(copy);
        }
        // `unit_spend_energy`: prepare checked the cost; the sound is local.
        let cost = self.tech_energy(usize::from(HALLUCINATION));
        self.spend_energy(unit, cost << 8);
        let t = self.units[unit].order_target.unit;
        self.add_top_overlay_to_subunit_or_self(t, FLASH);
        self.begin_next_queued_or_idle_order(unit);
    }

    /// `create_hallucination_copy(source, player)`: a new unit of the source's
    /// type at its position, made a hallucination, with 1350 frames to live. A Reaver's copy
    /// takes a copy of each of its Scarabs, inside then in flight, each into its own hangar (so
    /// in reverse); then the copy is given computer AI as a trained unit would be.
    fn create_hallucination_copy(&mut self, source: Slot, player: u8) -> Option<Slot> {
        let id = self.units[source].unit_id;
        let p = self.unit_pos(source);
        // A failure shows an error to the player and nothing else.
        let copy = self.create_unit(id, p.x, p.y, player)?;
        self.event_created_by(copy, source);
        self.initialize_new_hallucination(copy);
        self.shorten_death_timer(copy, HALLUCINATION_TIMER);
        if matches!(id.0, 0x51 | 0x53) {
            for outside in [false, true] {
                let list = if outside {
                    self.units[source].hangar_outside
                } else {
                    self.units[source].hangar_inside
                };
                let mut cur = list.head();
                while let Some(child) = cur.get() {
                    cur = self.units.hangar_links[child.index()].next;
                    let player = self.units[copy].player;
                    if let Some(f) = self.create_hallucination_copy(child, player) {
                        self.units[f].hangar_parent = copy;
                        self.add_fighter_to_hangar(copy, f);
                    }
                }
            }
        }
        self.add_ai_to_trained_unit(copy, copy);
        Some(copy)
    }

    /// `initialize_new_hallucination`, on the unit and then each subunit (the
    /// last steps stop at a subunit type): out of the counts, the hallucination button card,
    /// hallucinated and completed, full hit points, its human idle order, hallucination drawing
    /// (always in a replay), its strength and the Hallucination secondary order.
    fn initialize_new_hallucination(&mut self, unit: Slot) {
        let mut cur = unit;
        while cur.is_some() {
            self.count_unit(cur, -1);
            self.set_buttons(cur, 0xf4);
            let id = self.units[cur].unit_id;
            let hp = self.unit_hit_points(id.index());
            let u = &mut self.units[cur];
            u.status_flags |= status::HALLUCINATION | status::COMPLETED;
            u.flingy.hp = hp;
            // The counters are skipped for a hallucination.
            let idle = OrderId(units::HUMAN_AI_IDLE[id.index()]);
            self.issue_immediate_order_without_target(cur, idle);
            let sprite = self.units[cur].flingy.sprite;
            if sprite.is_some() {
                self.set_hallucination_draw_mode(sprite);
            }
            if crate::collision::is_subunit_type(id) {
                break;
            }
            self.update_strength(cur);
            self.set_secondary_order(cur, HALLUCINATED);
            cur = self.units[cur].subunit;
        }
    }
}
