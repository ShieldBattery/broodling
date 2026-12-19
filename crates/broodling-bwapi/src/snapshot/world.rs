//! Static map, per-frame tile, and per-player snapshot writers for [`super::PlayerView`].

use std::f64::consts::TAU;

use broodling_core::Game;
use broodling_core::list::Slot;
use broodling_core::scores::row as score_row;
use broodling_core::setup::player_kind;
use broodling_core::terrain::flags::{CREEP_ID_BIT, bit as tile_bit};
use broodling_core::terrain::regions::class as region_class;
use broodling_rules::generated::units as unit_rules;
use broodling_tiles::minitile;

use super::units::{self, normalized_unit_kind, tile_visible};
use super::{PlayerView, copy_text};
use crate::wire::{self, GameData, event_kind};

/// Tile flag bit set on tiles that have active Zerg creep (alongside `tile_bit::CREEP`).
const TILE_ACTIVE_CREEP: u32 = 0x4000_0000;

impl PlayerView {
    pub(super) fn write_static_map(&mut self, game: &Game, data: &mut GameData) {
        data.self_ = i32::from(self.local);
        data.neutral = 11;
        data.enemy = (0..8)
            .find(|&p| {
                p != usize::from(self.local)
                    && matches!(
                        game.players.kinds[p],
                        player_kind::COMPUTER | player_kind::HUMAN
                    )
                    && game.players.alliances[usize::from(self.local)][p] == 0
            })
            .map_or(-1, |p| p as i32);
        data.player_count = 12;
        let max_force = game.players.forces[..8]
            .iter()
            .copied()
            .max()
            .unwrap_or(1)
            .clamp(1, (wire::MAX_FORCES - 1) as u8);
        self.force_count = i32::from(max_force) + 1;
        data.force_count = self.force_count;
        copy_text(&mut data.forces[0].name, b"Neutral");
        for (f, force) in data
            .forces
            .iter_mut()
            .enumerate()
            .take(usize::from(max_force) + 1)
            .skip(1)
        {
            let label = format!("Force {f}");
            copy_text(&mut force.name, label.as_bytes());
        }

        data.game_kind = i32::from(self.info.game_type);
        data.random_seed = game.game_seed;
        data.map_width = i32::from(game.world().width().min(256));
        data.map_height = i32::from(game.world().height().min(256));
        copy_text(&mut data.map_name, self.info.map_name.as_bytes());
        copy_text(&mut data.map_file_name, self.info.map_file_name.as_bytes());
        copy_text(&mut data.map_path_name, self.info.map_path_name.as_bytes());
        copy_text(&mut data.map_hash, self.info.map_hash.as_bytes());

        let (mw, mh) = (game.world().width(), game.world().height());
        let mut start_count = 0usize;
        for pos in &game.start_locations {
            if pos.x > 0
                && pos.y > 0
                && (pos.x as u16) < mw * 32
                && (pos.y as u16) < mh * 32
                && start_count < wire::MAX_START_LOCATIONS
            {
                let out = &mut data.start_locations[start_count];
                out.x = i32::from(pos.x / 32) - 2;
                out.y = i32::from(pos.y / 32) - 1;
                start_count += 1;
            }
        }
        data.start_location_count = start_count as i32;

        let Some(terrain) = game.world().terrain() else {
            return;
        };
        let regions = terrain.regions();
        let region_count = regions.regions().len().min(wire::MAX_REGIONS);
        data.region_count = region_count as i32;
        for (i, (r, out)) in regions
            .regions()
            .iter()
            .zip(data.regions.iter_mut())
            .take(region_count)
            .enumerate()
        {
            out.id = i as i32;
            out.island_id = i32::from(r.group);
            out.center_x = (r.center[0] >> 8) as i32;
            out.center_y = (r.center[1] >> 8) as i32;
            out.priority = i32::from(r.priority & 0x7f);
            out.left_most = i32::from(r.area.left);
            out.right_most = i32::from(r.area.right);
            out.top_most = i32::from(r.area.top);
            out.bottom_most = i32::from(r.area.bottom);
            out.is_accessible = u8::from(r.class != region_class::UNWALKABLE);
            out.is_higher_ground = u8::from(r.class == region_class::MIDDLE);
            let nbrs = regions.neighbors(i as u16);
            let count = nbrs.len().min(out.neighbors.len());
            out.neighbor_count = count as i32;
            for (dst, &n) in out.neighbors.iter_mut().zip(nbrs.iter()).take(count) {
                *dst = i32::from(n);
            }
        }
        for (i, split) in regions.splits().iter().take(wire::MAX_REGIONS).enumerate() {
            data.map_split_tiles_mini_tile_mask[i] = split.mask;
            data.map_split_tiles_region1[i] = split.walkable;
            data.map_split_tiles_region2[i] = split.unwalkable;
        }

        let w = usize::from(mw.min(256));
        let h = usize::from(mh.min(256));
        let ww = w * 4;
        let wh = h * 4;
        let tileset = terrain.tileset();
        let megatiles = terrain.megatiles();
        for ty in 0..h {
            for tx in 0..w {
                data.map_tile_region_id[tx][ty] = regions.tile_entry(tx, ty);
                let mega = megatiles[ty * usize::from(mw) + tx] & !CREEP_ID_BIT;
                let minis = tileset.megatile_minitiles(mega);
                for dy in 0..4 {
                    for dx in 0..4 {
                        let wx = tx * 4 + dx;
                        let wy = ty * 4 + dy;
                        let console = wh >= 8
                            && (wy >= wh - 4
                                || (wy >= wh - 8 && (wx < 20 || (ww >= 20 && wx >= ww - 20))));
                        data.is_walkable[wx][wy] =
                            u8::from(!console && minis[dy * 4 + dx] & minitile::WALKABLE != 0);
                    }
                }
            }
        }
    }

    pub(super) fn update_tiles(&self, game: &Game, data: &mut GameData) {
        let w = usize::from(game.world().width().min(256));
        let h = usize::from(game.world().height().min(256));
        let stride = usize::from(game.world().width());
        let mask = 1u32 << self.local;
        let explore_mask = mask << 8;
        for ty in 0..h {
            for tx in 0..w {
                let f = game.world().tile_flag(ty * stride + tx);
                let visible = (f & mask == 0) || self.complete_map_info;
                let explored = (f & explore_mask == 0) || self.complete_map_info;
                data.is_visible[tx][ty] = u8::from(visible);
                data.is_explored[tx][ty] = u8::from(explored);
                data.has_creep[tx][ty] =
                    u8::from(visible && f & (tile_bit::CREEP | TILE_ACTIVE_CREEP) != 0);
                data.is_occupied[tx][ty] = u8::from(visible && f & tile_bit::OCCUPIED != 0);
                data.is_buildable[tx][ty] =
                    u8::from(f & (tile_bit::UNBUILDABLE | tile_bit::UNWALKABLE) == 0);
                data.ground_height[tx][ty] = ((f >> 24) & 7) as i32;
            }
        }
    }

    pub(super) fn update_players(&self, game: &Game, has_left: &[bool; 8], data: &mut GameData) {
        let local = usize::from(self.local);
        for i in 0..12usize {
            let out = &mut data.players[i];
            *out = wire::PlayerData::default();
            copy_text(&mut out.name, self.info.player_names[i].as_bytes());
            out.race = if i < 8 && i != local && !self.complete_map_info {
                self.info.lobby_races[i].map(i32::from).unwrap_or_else(|| {
                    if self.seen_players[i] {
                        i32::from(game.players.races[i])
                    } else {
                        8 // Races::Unknown
                    }
                })
            } else {
                i32::from(game.players.races[i])
            };
            out.kind = i32::from(game.players.kinds[i]);
            let max_force = (self.force_count - 1).max(1);
            out.force = if i < 8 {
                i32::from(game.players.forces[i]).clamp(1, max_force)
            } else {
                0
            };
            out.color = self.info.player_colors[i];
            out.is_neutral = u8::from(i == 11);
            let participating = i < 8
                && matches!(
                    game.players.kinds[i],
                    player_kind::COMPUTER | player_kind::HUMAN
                );
            out.is_participating = u8::from(participating);

            out.start_location_x = 1000;
            out.start_location_y = 1001; // TilePositions::None
            if i < 8 {
                let pos = game.start_locations[i];
                if pos.x > 0 && pos.y > 0 {
                    let allied = game.players.alliances[local][i] != 0;
                    if i != local && !allied && !self.complete_map_info {
                        out.start_location_y = 1002; // TilePositions::Unknown
                    } else {
                        out.start_location_x = i32::from(pos.x / 32) - 2;
                        out.start_location_y = i32::from(pos.y / 32) - 1;
                    }
                }
            }

            for j in 0..12usize {
                let j_part = j < 8
                    && matches!(
                        game.players.kinds[j],
                        player_kind::COMPUTER | player_kind::HUMAN
                    );
                let both = participating && j_part;
                let allied = game.players.alliances[i][j] != 0;
                out.is_ally[j] = u8::from(both && allied);
                out.is_enemy[j] = u8::from(both && i != j && !allied);
            }

            if i < 8 {
                let result = game.triggers.results[i];
                out.is_victorious = u8::from(result == 3);
                out.is_defeated = u8::from(matches!(result, 1 | 2));
                out.left_game = u8::from(has_left[i] || result == 1);
            }

            let show_details = i == local || self.complete_map_info;
            if !show_details {
                continue;
            }

            out.minerals = game.players.minerals[i] as i32;
            out.gas = game.players.gas[i] as i32;
            out.gathered_minerals = game.players.cumulative_minerals[i] as i32;
            out.gathered_gas = game.players.cumulative_gas[i] as i32;
            for r in 0..3 {
                out.supply_total[r] =
                    game.players.completed.supply[r][i].min(game.players.supply_max[r][i]);
                out.supply_used[r] = game.players.all.supply[r][i];
            }
            let mut all_counts = [0i32; unit_rules::COUNT];
            let mut completed_counts = [0i32; unit_rules::COUNT];
            let mut dead_counts = [0i32; unit_rules::COUNT];
            let mut killed_counts = [0i32; unit_rules::COUNT];
            for kind in 0..unit_rules::COUNT {
                let pub_kind = usize::from(normalized_unit_kind(kind as u16));
                all_counts[pub_kind] += game.players.all.by_type[kind][i];
                completed_counts[pub_kind] += game.players.completed.by_type[kind][i];
                dead_counts[pub_kind] += game.players.scores.deaths[kind][i] as i32;
                killed_counts[pub_kind] += game.players.scores.kills[kind][i] as i32;
                out.is_unit_available[kind] = game.players.unit_available[i][kind];
            }
            out.all_unit_count[..unit_rules::COUNT].copy_from_slice(&all_counts);
            out.completed_unit_count[..unit_rules::COUNT].copy_from_slice(&completed_counts);
            out.dead_unit_count[..unit_rules::COUNT].copy_from_slice(&dead_counts);
            out.killed_unit_count[..unit_rules::COUNT].copy_from_slice(&killed_counts);
            for t in 0..44 {
                out.has_researched[t] = game.players.tech_researched[i][t];
                out.is_researching[t] = u8::from((game.players.researching[i] >> t) & 1 != 0);
                out.is_research_available[t] = game.players.tech_available[i][t];
            }
            for u in 0..61 {
                out.upgrade_level[u] = i32::from(game.players.upgrade_level[i][u]);
                out.max_upgrade_level[u] = i32::from(game.players.upgrade_max[i][u]);
                out.is_upgrading[u] = u8::from((game.players.upgrading[i] >> u) & 1 != 0);
            }
            out.total_unit_score = game.players.scores.rows[score_row::UNIT_SCORE][i] as i32;
            out.total_kill_score = game.players.scores.rows[score_row::KILL_SCORE][i] as i32;
            out.total_building_score =
                game.players.scores.rows[score_row::BUILDING_SCORE][i] as i32;
            out.total_razing_score = game.players.scores.rows[score_row::RAZING_SCORE][i] as i32;
        }
    }

    pub(super) fn update_bullets(&mut self, game: &Game, data: &mut GameData) {
        let mut active_now = [false; wire::MAX_BULLETS];
        for slot in game.bullets.active.iter(&game.bullets.links) {
            if slot.index() < wire::MAX_BULLETS {
                active_now[slot.index()] = true;
            }
        }

        for idx in 0..wire::MAX_BULLETS {
            let out = &mut data.bullets[idx];
            if !active_now[idx] {
                self.bullet_active[idx] = false;
                self.bullet_ids[idx] = -1;
                reset_bullet(out);
                continue;
            }
            if !self.bullet_active[idx] {
                self.bullet_active[idx] = true;
                self.bullet_ids[idx] = self.next_bullet_id;
                self.next_bullet_id += 1;
            }

            let b = &game.bullets.records[idx];
            let tx = i32::from(b.flingy.position.x) / 32;
            let ty = i32::from(b.flingy.position.y) / 32;
            let visible = tile_visible(game, self.local, self.complete_map_info, tx, ty);

            if !visible {
                reset_bullet(out);
                continue;
            }

            let resolve = |s: Slot| -> i32 {
                let Some(slot) = s.get() else {
                    return -1;
                };
                let tag = game.units.pool.tag_of(slot).raw();
                self.ids
                    .get(&tag)
                    .copied()
                    .filter(|&id| self.units[id].accessible)
                    .map_or(-1, |id| id as i32)
            };

            out.id = self.bullet_ids[idx];
            out.player = if b.player < 12 {
                i32::from(b.player)
            } else {
                -1
            };
            out.kind = i32::from(b.flingy.flingy_id.0);
            out.source = resolve(b.parent);
            out.position_x = i32::from(b.flingy.position.x);
            out.position_y = i32::from(b.flingy.position.y);
            out.angle = f64::from(b.flingy.facing.wrapping_sub(64)) * TAU / 256.0;
            out.velocity_x = f64::from(b.flingy.velocity.0) / 256.0;
            out.velocity_y = f64::from(b.flingy.velocity.1) / 256.0;
            out.target = resolve(b.target.unit);
            out.target_position_x = i32::from(b.target.pos.x);
            out.target_position_y = i32::from(b.target.pos.y);
            out.remove_timer = i32::from(b.death_timer);
            out.exists = 1;
            out.is_visible.fill(0);
            out.is_visible[usize::from(self.local)] = 1;
        }
    }

    pub(super) fn update_nuke_dots(&mut self, game: &Game, data: &mut GameData) {
        let mut dot_count = 0usize;
        let mut current = Vec::new();
        for slot in game.units.active.iter(&game.units.links) {
            let dot = game.units[slot].nuke_dot;
            let Some(sprite_slot) = dot.get() else {
                continue;
            };
            let pos = game.sprite(sprite_slot).pos;
            let tx = i32::from(pos.x) / 32;
            let ty = i32::from(pos.y) / 32;
            let visible = tile_visible(game, self.local, self.complete_map_info, tx, ty);
            current.push((pos.x, pos.y));
            if visible && dot_count < wire::MAX_NUKE_DOTS {
                data.nuke_dots[dot_count] = wire::Position {
                    x: i32::from(pos.x),
                    y: i32::from(pos.y),
                };
                dot_count += 1;
            }
            if !self.nuke_dots_prev.contains(&(pos.x, pos.y)) {
                let (ex, ey) = if visible {
                    (i32::from(pos.x), i32::from(pos.y))
                } else {
                    (units::UNKNOWN_POSITION_X, units::UNKNOWN_POSITION_Y)
                };
                self.push_event(data, event_kind::NUKE_DETECT, ex, ey);
            }
        }
        data.nuke_dot_count = dot_count as i32;
        self.nuke_dots_prev = current;
    }
}

fn reset_bullet(out: &mut wire::BulletData) {
    *out = wire::BulletData {
        id: -1,
        player: -1,
        kind: 210, // BulletTypes::Unknown
        source: -1,
        position_x: units::UNKNOWN_POSITION_X,
        position_y: units::UNKNOWN_POSITION_Y,
        target: -1,
        target_position_x: units::UNKNOWN_POSITION_X,
        target_position_y: units::UNKNOWN_POSITION_Y,
        ..Default::default()
    };
}
