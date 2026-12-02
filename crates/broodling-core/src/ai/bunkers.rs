//! The computer's Bunkers and Missile Turrets (`computer-ai-placement.md` 5): the opcodes that
//! flag the regions wanting one, the oldest town's requests for them, where a worker puts one,
//! and the upkeep that fills a Bunker with Marines or Firebats.

use super::Context;
use super::regions::rflag;
use crate::game::Game;
use crate::geom::Point;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::UnitId;
use broodling_rules::generated::units;

const MARINE: u16 = 0x00;
const FIREBAT: u16 = 0x20;
const TURRET: u16 = 0x7c;
const BUNKER: u16 = 0x7d;
/// The upkeep's request priority while it stops at the first request.
const UPKEEP: u32 = 0x64;

impl Game {
    /// `build_bunkers` and `build_turrets` (`mark_ai_regions_missing_bunkers`,
    /// `mark_ai_regions_missing_missile_turrets`): in region order, each owned
    /// region (for a Bunker, one also holding a worker or building of the player) without the
    /// player's unit of the type standing in it is flagged, up to three Bunkers or six Turrets.
    pub(super) fn mark_ai_regions_missing(&mut self, p: u8, bunker: bool) {
        let (id, bit, most) = if bunker {
            (BUNKER, rflag::BUNKER, 3)
        } else {
            (TURRET, rflag::TURRET, 6)
        };
        let mut n = 0;
        for r in 1..self.ai().region_count {
            if self.ai().region(p, r).flags & rflag::OWNED == 0
                || (bunker && !self.has_worker_or_building(p, r))
                || self.player_unit_in_region(p, r, |g, u| g.units[u].unit_id.0 == id)
            {
                continue;
            }
            self.ai_mut().region_mut(p, r).flags |= bit;
            n += 1;
            if n == most {
                return;
            }
        }
    }

    /// `wait_bunkers` and `wait_turrets`: no region flagged.
    pub(super) fn ai_no_region_flagged(&self, p: u8, bit: u8) -> bool {
        self.ai_first_flagged_region(p, bit).is_none()
    }

    fn ai_first_flagged_region(&self, p: u8, bit: u8) -> Option<u16> {
        let ai = self.ai();
        (1..ai.region_count).find(|&r| ai.region(p, r).flags & bit != 0)
    }

    /// The tail of `step_ai_towns` on the oldest town: `ai_maintain_bunkers`,
    /// then `ai_request_missile_turret_if_needed`, whose one request at 0x50 is
    /// made while any region is flagged for a Turret.
    pub(super) fn ai_town_defences(&mut self, p: usize, t: u16) {
        self.ai_maintain_bunkers(p, t);
        if !self.ai_no_region_flagged(p as u8, rflag::TURRET) {
            self.enqueue_town_request(p, t, 0, TURRET, 0x50);
        }
    }

    /// `ai_maintain_bunkers(town, p)`: a Bunker requested at 0x50 while any region is flagged
    /// for one; then, in the player's unit list, each completed Bunker with room asks for a
    /// Firebat (when `defenseuse_gg` lists one, it holds none, and the player has fewer
    /// completed Firebats than Bunkers) or else a Marine (when listed; neither listed ends the
    /// walk). A unit of the type found elsewhere joins the Bunker's region; failing that one
    /// is requested for the region, which ends the walk unless the priority is a campaign
    /// AI's 0x14 for a Bunker already holding someone.
    fn ai_maintain_bunkers(&mut self, p: usize, t: u16) {
        let pl = p as u8;
        if !self.ai_no_region_flagged(pl, rflag::BUNKER) {
            self.enqueue_town_request(p, t, 0, BUNKER, 0x50);
        }
        let mut u = self.units.players[p].head();
        while let Some(b) = u.get() {
            if !self.ai_bunker_fill(p, b) {
                return;
            }
            u = crate::list::next_of(&self.units.player_links, b);
        }
    }

    /// One unit of `ai_maintain_bunkers`' walk; false ends it.
    fn ai_bunker_fill(&mut self, p: usize, b: Slot) -> bool {
        let x = &self.units[b];
        if self.removed_or_dying(b)
            || x.unit_id.0 != BUNKER
            || x.status_flags & status::COMPLETED == 0
            || self.transport_used_space(b) >= u32::from(units::SPACE_PROVIDED[x.unit_id.index()])
        {
            return true;
        }
        let firebat = self.ai_use_gg_lists(p, FIREBAT)
            && !(0..4).any(|i| {
                let s = self.passenger(b, i);
                s.is_some() && self.units[s].unit_id.0 == FIREBAT
            })
            && (self.ai_completed(p, FIREBAT) as u32) < self.ai_completed(p, BUNKER) as u32;
        let id = if firebat {
            FIREBAT
        } else if self.ai_use_gg_lists(p, MARINE) {
            MARINE
        } else {
            return false;
        };
        let r = self.unit_region(b);
        let pl = p as u8;
        let priority = if self.campaign(pl) && self.transport_used_space(b) != 0 {
            // Built, without a witness.
            self.ai_unbuilt("a campaign AI's bunker upkeep");
            0x14
        } else {
            UPKEEP
        };
        if self.ai_add_military_to_region(pl, r, id, priority) {
            return true;
        }
        self.ai_request_unit(p, Context::Region(pl, r), id, priority as u8, true, true);
        priority != UPKEEP
    }

    /// `ai_defensebuild_gg_contains_unit` (named for the wrong list): the
    /// `defenseuse_gg` list holds `id`, read up to its first 0 as the game reads it (a full list
    /// runs on into the next).
    fn ai_use_gg_lists(&mut self, p: usize, id: u16) -> bool {
        for k in 0.. {
            match self.defence_entry(p, 4, k) {
                Some(0) => return false,
                Some(e) if e == id + 1 => return true,
                Some(_) => {}
                None => {
                    self.ai_unbuilt("an AI defence list past its end");
                    return false;
                }
            }
        }
        false
    }

    /// The completed count of a type (`get_player_unit_count_5cf4`).
    fn ai_completed(&self, p: usize, id: u16) -> i32 {
        self.players.completed.by_type[usize::from(id)][p]
    }

    /// `ai_worker_try_start_town_building`'s Bunker and Turret: the centre of
    /// the first region flagged for one, the flag taken (`take_ai_bunker_region_position`,
    ///`take_ai_turret_region_position`), else the town's position.
    /// A Bunker first refreshes the choke list toward the enemies, one choke each, and a
    /// Bunker placed activates its region as important.
    pub(super) fn ai_place_town_defence(
        &mut self,
        w: Slot,
        id: UnitId,
        town_at: Point,
    ) -> Option<Point> {
        let p = self.units[w].player;
        let bit = if id.0 == BUNKER {
            rflag::BUNKER
        } else {
            rflag::TURRET
        };
        let at = match self.ai_first_flagged_region(p, bit) {
            Some(r) => {
                self.ai_mut().region_mut(p, r).flags &= !bit;
                self.region_centre(r)
            }
            None => town_at,
        };
        if id.0 != BUNKER {
            return self.ai_place_building_near(w, id, at, true, 0x40);
        }
        let r = self.region_at_point(at);
        self.ai_calculate_chokes_for_placement(p, r, 1);
        let out = self.ai_place_building_near(w, id, at, true, 0x40)?;
        let r = self.region_at_point(out);
        self.activate_ai_region_for_player(p, r, true);
        Some(out)
    }
}
