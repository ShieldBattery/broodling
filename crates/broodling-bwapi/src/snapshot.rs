//! Per-player BWAPI 4.4 state snapshot and inbound command consumer over `broodling_core::Game`.

mod units;
mod world;

use std::collections::{BTreeMap, HashMap, HashSet};

use broodling_core::Game;
use broodling_core::list::Slot;
use broodling_core::sprite::sprite_flags;
use broodling_core::unit::status;
use broodling_rules::generated::units as unit_rules;

use crate::commands::{self, ActorInfo, TargetInfo, UnitCmd};
use crate::wire::{self, GameData, InboundBatch, event_kind, game_command_kind};
use units::{
    UnitFillCtx, UnitPrevState, augment_own_build_relationships, collect_dark_swarms,
    effective_morph_completion, fill_unit_data, normalized_unit_kind, unit_visibility,
};

/// Static map and lobby metadata shared across every player's BWAPI view in one match.
#[derive(Clone, Debug)]
pub struct MatchViewInfo {
    pub game_type: u16,
    pub map_name: String,
    pub map_file_name: String,
    pub map_path_name: String,
    pub map_hash: String,
    pub player_names: [String; 12],
    pub player_colors: [i32; 12],
    /// `Some(race_id)` when a player chose a fixed race in the lobby; `None` for Random.
    pub lobby_races: [Option<u8>; 12],
    pub latency_frames: u32,
    pub allow_complete_map_info: bool,
    pub initial_complete_map_info: bool,
}

/// Output produced by consuming one frame of client commands from shared memory.
#[derive(Clone, Debug, Default)]
pub struct ConsumedTurn {
    /// SC:R wire command bytes to submit for this player's turn.
    pub command_bytes: Vec<u8>,
    /// True if the bot called `Broodwar->leaveGame()`.
    pub requested_leave: bool,
    /// Chat / printf lines emitted by the bot this frame.
    pub messages: Vec<String>,
}

pub(super) struct TrackedUnit {
    native_tag: u32,
    pub(super) accessible: bool,
    kind: u16,
    owner: u8,
    completed: bool,
    visible: bool,
    announced: bool,
    prev: UnitPrevState,
}

/// Per-player BWAPI state tracker bridging `broodling_core::Game` and a client's [`GameData`].
pub struct PlayerView {
    local: u8,
    server_id: u32,
    info: MatchViewInfo,
    started: bool,
    exhausted: bool,
    end_published: bool,
    complete_map_info: bool,
    pub(super) force_count: i32,
    event_count: usize,
    seen_players: [bool; 12],
    left_announced: [bool; 8],
    pub(super) nuke_dots_prev: Vec<(i16, i16)>,
    pub(super) ids: HashMap<u32, usize>,
    pub(super) units: Vec<TrackedUnit>,
    pub(super) bullet_ids: [i32; wire::MAX_BULLETS],
    pub(super) bullet_active: [bool; wire::MAX_BULLETS],
    pub(super) next_bullet_id: i32,
    pub accepted_commands: u64,
    pub rejected_commands: u64,
    pub largest_command_batch: usize,
    pub rejection_reasons: BTreeMap<&'static str, u64>,
}

impl PlayerView {
    pub fn new(local: u8, server_id: u32, info: MatchViewInfo) -> Self {
        let complete = info.initial_complete_map_info;
        Self {
            local,
            server_id,
            info,
            started: false,
            exhausted: false,
            end_published: false,
            complete_map_info: complete,
            force_count: 2,
            event_count: 0,
            seen_players: [false; 12],
            left_announced: [false; 8],
            nuke_dots_prev: Vec::new(),
            ids: HashMap::new(),
            units: Vec::new(),
            bullet_ids: [-1; wire::MAX_BULLETS],
            bullet_active: [false; wire::MAX_BULLETS],
            next_bullet_id: 0,
            accepted_commands: 0,
            rejected_commands: 0,
            largest_command_batch: 0,
            rejection_reasons: BTreeMap::new(),
        }
    }

    fn reject_command(&mut self, reason: &'static str) {
        self.rejected_commands += 1;
        *self.rejection_reasons.entry(reason).or_default() += 1;
    }

    /// Records commands dropped because the per-bot turn-byte backlog cap was exceeded.
    pub fn record_turn_budget_drop(&mut self, count: u64) {
        if count > 0 {
            self.rejected_commands += count;
            *self
                .rejection_reasons
                .entry("turn_budget_exceeded")
                .or_default() += count;
        }
    }

    fn reset_events(&mut self, data: &mut GameData) {
        self.event_count = 0;
        data.event_count = 0;
        data.event_string_count = 0;
    }

    pub(super) fn push_event(&mut self, data: &mut GameData, kind: i32, value1: i32, value2: i32) {
        self.push_event_capped(data, wire::MAX_EVENTS, kind, value1, value2);
    }

    fn push_event_capped(
        &mut self,
        data: &mut GameData,
        limit: usize,
        kind: i32,
        value1: i32,
        value2: i32,
    ) {
        if self.event_count < limit {
            data.events[self.event_count] = wire::Event {
                kind,
                value1,
                value2,
            };
            self.event_count += 1;
            data.event_count = self.event_count as i32;
        }
    }

    pub const fn local_player(&self) -> u8 {
        self.local
    }

    pub const fn is_exhausted(&self) -> bool {
        self.exhausted
    }

    /// Writes the initial pre-match `MenuFrame` snapshot sent right after pipe connection.
    pub fn write_menu_frame(&mut self, data: &mut GameData) {
        data.clear_inbound();
        data.is_in_game = 0;
        self.reset_events(data);
        self.push_event(data, event_kind::MENU_FRAME, 0, 0);
    }

    /// Consumes inbound BWAPI commands written by an in-process client during its callback.
    pub fn consume_inbound(&mut self, game: &Game, data: &mut GameData) -> ConsumedTurn {
        let batch = data.take_inbound();
        self.consume_inbound_batch(game, batch)
    }

    /// Consumes a pre-copied, validated [`InboundBatch`] (used with volatile shared-memory reads).
    pub fn consume_inbound_batch(
        &mut self,
        game: &Game,
        inbound: Option<InboundBatch>,
    ) -> ConsumedTurn {
        let mut out = ConsumedTurn::default();
        if !self.started {
            return out;
        }

        let Some(batch) = inbound else {
            self.reject_command("invalid_inbound_counts");
            return out;
        };
        out.messages = batch.messages;

        // 1. Game-level commands (LeaveGame, SendText, EnableFlag, Pause, Alliances, Vision).
        let mut vision_mask: Option<u16> = None;
        let mut alliance_bits: Option<u32> = None;
        for cmd in &batch.commands {
            match cmd.kind {
                game_command_kind::LEAVE_GAME => out.requested_leave = true,
                game_command_kind::ENABLE_FLAG => {
                    if cmd.value1 == 0 && game.frame == 0 && self.info.allow_complete_map_info {
                        self.complete_map_info = true;
                    }
                }
                game_command_kind::PAUSE_GAME => {
                    commands::encode_pause(true, &mut out.command_bytes)
                }
                game_command_kind::RESUME_GAME => {
                    commands::encode_pause(false, &mut out.command_bytes);
                }
                game_command_kind::SET_VISION => {
                    let target_player = cmd.value1;
                    if (0..8).contains(&target_player) {
                        let mask = vision_mask.get_or_insert_with(|| {
                            game.players.shared_vision[usize::from(self.local)] as u16
                        });
                        if cmd.value2 != 0 {
                            *mask |= 1u16 << target_player;
                        } else {
                            *mask &= !(1u16 << target_player);
                        }
                    }
                }
                game_command_kind::SET_ALLIES => {
                    let target_player = cmd.value1;
                    if (0..8).contains(&target_player) && target_player != i32::from(self.local) {
                        let bits = alliance_bits.get_or_insert_with(|| {
                            let mut v = 0u32;
                            for (p, &ally) in game.players.alliances[usize::from(self.local)]
                                .iter()
                                .enumerate()
                            {
                                v |= u32::from(ally & 3) << (p * 2);
                            }
                            v
                        });
                        let shift = (target_player as u32) * 2;
                        let val = match cmd.value2 {
                            0 => 0u32,
                            1 => 1u32,
                            _ => 2u32,
                        };
                        *bits = (*bits & !(3u32 << shift)) | (val << shift);
                    }
                }
                // Local UI / speed / optimizer hints and chat (already extracted) have no sim effect.
                _ => {}
            }
        }
        if let Some(mask) = vision_mask {
            commands::encode_shared_vision(mask, &mut out.command_bytes);
        }
        if let Some(bits) = alliance_bits {
            commands::encode_alliance(bits, &mut out.command_bytes);
        }

        // 2. Unit commands: consume the complete validated batch up to `wire::MAX_UNIT_COMMANDS`.
        let map_tiles = (game.world().width(), game.world().height());
        self.largest_command_batch = self.largest_command_batch.max(batch.unit_commands.len());
        for raw in batch.unit_commands {
            let Some((actor_slot, actor_tag)) = self.resolve_live_unit(game, raw.unit_index) else {
                self.reject_command(self.missing_unit_reason(raw.unit_index, true));
                continue;
            };
            let actor_unit = &game.units[actor_slot];
            if actor_unit.player != self.local {
                self.reject_command("actor_not_owned");
                continue;
            }
            let actor = ActorInfo {
                tag: actor_tag,
                unit_type: actor_unit.unit_id.0,
                pos: (actor_unit.flingy.position.x, actor_unit.flingy.position.y),
                is_cloaked: actor_unit.status_flags & status::CLOAKED != 0,
                is_burrowed: actor_unit.status_flags & status::BURROWED != 0,
            };

            let mut target_reject: Option<&'static str> = None;
            let target = if raw.target_index >= 0 {
                match self.resolve_live_unit(game, raw.target_index) {
                    Some((tslot, ttag)) => {
                        let tu = &game.units[tslot];
                        let vis = unit_visibility(game, tslot, self.local, self.complete_map_info);
                        if tu.player == self.local || vis.detected || self.complete_map_info {
                            Some(TargetInfo {
                                tag: ttag,
                                unit_type: tu.unit_id.0,
                                pos: (tu.flingy.position.x, tu.flingy.position.y),
                            })
                        } else {
                            target_reject = Some("target_not_visible");
                            None
                        }
                    }
                    None => {
                        target_reject = Some(self.missing_unit_reason(raw.target_index, false));
                        None
                    }
                }
            } else {
                None
            };

            let cmd = UnitCmd {
                kind: raw.kind,
                x: raw.x,
                y: raw.y,
                extra: raw.extra,
            };
            if commands::encode_unit_command(cmd, actor, target, map_tiles, &mut out.command_bytes)
            {
                self.accepted_commands += 1;
            } else {
                self.reject_command(target_reject.unwrap_or("unsupported_or_malformed"));
            }
        }

        out
    }

    /// Writes a live frame snapshot (`MatchStart` + `MatchFrame` on first call, `MatchFrame` after).
    pub fn write_frame(
        &mut self,
        game: &Game,
        paused: bool,
        has_left: &[bool; 8],
        data: &mut GameData,
    ) {
        self.reset_events(data);

        if !self.started {
            self.write_static_map(game, data);
            self.push_event(data, event_kind::MATCH_START, 0, 0);
        }

        data.instance_id = self.server_id as i32;
        data.map_width = i32::from(game.world().width().min(256));
        data.map_height = i32::from(game.world().height().min(256));
        data.self_ = i32::from(self.local);
        data.neutral = 11;
        data.player_count = 12;
        data.is_in_game = 1;
        data.is_multiplayer = 1;
        data.is_battle_net = 0;
        data.is_paused = u8::from(paused);
        data.is_replay = 0;
        data.has_gui = 0;
        data.has_lat_com = 0;
        data.flags[0] = u8::from(self.complete_map_info);
        data.flags[1] = 1; // UserInput

        data.frame_count = game.frame as i32;
        data.elapsed_time = game.triggers.elapsed_seconds as i32;
        data.fps = 24;
        data.average_fps = 24.0;
        let lat = self.info.latency_frames.max(1) as i32;
        data.latency = if lat <= 1 { 2 } else { 5 }; // SinglePlayer vs LanLow
        data.latency_frames = lat;
        data.latency_time = lat * 42;
        data.remaining_latency_frames = lat;
        data.remaining_latency_time = lat * 42;

        data.unit_array.fill(-1);
        let mut sel_count = 0usize;
        for &slot in game.selections.units[usize::from(self.local)]
            .iter()
            .take_while(|s| s.is_some())
        {
            let tag = game.units.pool.tag_of(slot).raw();
            if let Some(&id) = self.ids.get(&tag)
                && sel_count < data.selected_units.len()
            {
                data.selected_units[sel_count] = id as i32;
                sel_count += 1;
            }
        }
        data.selected_unit_count = sel_count as i32;

        // Emit PlayerLeft events once per departed participating player.
        if self.started {
            for p in 0..8usize {
                if has_left[p] && !self.left_announced[p] {
                    self.left_announced[p] = true;
                    self.push_event(data, event_kind::PLAYER_LEFT, p as i32, 0);
                }
            }
        }

        self.update_players(game, has_left, data);
        self.update_tiles(game, data);
        self.update_units(game, data, wire::MAX_EVENTS);
        self.update_bullets(game, data);
        self.update_nuke_dots(game, data);

        // Refresh opponent races that became visible this frame.
        for (i, &seen) in self.seen_players.iter().enumerate().take(8) {
            if seen || self.complete_map_info {
                data.players[i].race = i32::from(game.players.races[i]);
            }
        }

        if self.exhausted || self.event_count >= wire::MAX_EVENTS {
            self.exhausted = true;
            self.reset_events(data);
            data.is_in_game = 0;
            return;
        }

        if !self.started {
            data.initial_unit_count = self.units.len() as i32;
            self.started = true;
        }

        self.push_event(data, event_kind::MATCH_FRAME, 0, 0);
    }

    /// Publishes `MatchEnd(won)` while `is_in_game` stays `1`, so clients execute `onEnd()`.
    pub fn write_match_end(
        &mut self,
        game: &Game,
        has_left: &[bool; 8],
        won: bool,
        data: &mut GameData,
    ) {
        data.clear_inbound();
        self.reset_events(data);
        if !self.started || self.end_published {
            data.is_in_game = 0;
            self.push_event(data, event_kind::MENU_FRAME, 0, 0);
            return;
        }
        data.unit_array.fill(-1);
        self.update_tiles(game, data);
        self.update_players(game, has_left, data);
        // Reserve 2 slots so `MATCH_FRAME` and `MATCH_END` are guaranteed to fit.
        self.update_units(game, data, wire::MAX_EVENTS - 2);
        data.frame_count = game.frame as i32;
        data.elapsed_time = game.triggers.elapsed_seconds as i32;
        data.is_in_game = 1;
        self.push_event(data, event_kind::MATCH_FRAME, 0, 0);
        self.push_event(data, event_kind::MATCH_END, i32::from(won), 0);
        self.end_published = true;
    }

    fn resolve_live_unit(&self, game: &Game, bwapi_index: i32) -> Option<(Slot, u32)> {
        let idx = usize::try_from(bwapi_index).ok()?;
        let tracked = self.units.get(idx)?;
        if !tracked.accessible {
            return None;
        }
        let slot = game.unit_from_command_tag(tracked.native_tag)?;
        Some((slot, tracked.native_tag))
    }

    fn missing_unit_reason(&self, bwapi_index: i32, is_actor: bool) -> &'static str {
        match usize::try_from(bwapi_index)
            .ok()
            .and_then(|i| self.units.get(i))
        {
            None if is_actor => "actor_index_invalid",
            None => "target_index_invalid",
            Some(u) if !u.accessible && is_actor => "actor_inaccessible",
            Some(u) if !u.accessible => "target_inaccessible",
            Some(_) if is_actor => "actor_native_missing",
            Some(_) => "target_native_missing",
        }
    }

    fn update_units(&mut self, game: &Game, data: &mut GameData, event_limit: usize) {
        let mut current: Vec<(usize, Slot, bool, bool, bool)> = Vec::new();
        let mut deaths: HashSet<usize> = HashSet::new();

        // Check dying units for visible death notifications.
        for slot in game.units.dying.iter(&game.units.links) {
            let tag = game.units.pool.tag_of(slot).raw();
            if let Some(&id) = self.ids.get(&tag) {
                let vis = unit_visibility(game, slot, self.local, self.complete_map_info);
                if vis.visible || game.units[slot].player == self.local || self.complete_map_info {
                    deaths.insert(id);
                }
            }
        }

        // Collect all live units across active, hidden, and revealer lists.
        let lists = [game.units.active, game.units.hidden, game.units.revealers];
        for list in lists {
            for slot in list.iter(&game.units.links) {
                let u = &game.units[slot];
                if u.flingy.sprite.is_none() || u.player >= 12 || u.unit_id.0 >= 228 {
                    continue;
                }
                let obs = unit_visibility(game, slot, self.local, self.complete_map_info);
                let visible = obs.visible;
                let prestart_neutral = !self.started && u.player == 11;
                let detected = u.player == self.local
                    || obs.detected
                    || prestart_neutral
                    || self.complete_map_info;
                let accessible =
                    u.player == self.local || visible || prestart_neutral || self.complete_map_info;

                let native_tag = game.units.pool.tag_of(slot).raw();
                let id = if let Some(&id) = self.ids.get(&native_tag) {
                    id
                } else if accessible {
                    if self.units.len() == data.units.len() {
                        self.exhausted = true;
                        return;
                    }
                    let id = self.units.len();
                    self.ids.insert(native_tag, id);
                    self.units.push(TrackedUnit {
                        native_tag,
                        accessible: false,
                        kind: normalized_unit_kind(u.unit_id.0),
                        owner: u.player,
                        completed: false,
                        visible: false,
                        announced: false,
                        prev: UnitPrevState::default(),
                    });
                    id
                } else {
                    continue;
                };
                current.push((id, slot, accessible, visible, detected));
            }
        }

        let dark_swarms = collect_dark_swarms(game);
        let mut seen = vec![false; self.units.len()];
        let mut accessible_now = vec![false; self.units.len()];
        let mut own_summaries: Vec<Option<units::OwnBuildSummary>> = vec![None; self.units.len()];

        // First mark accessibility so cross-unit references resolve consistently within the frame.
        for &(id, _, accessible, _, _) in &current {
            seen[id] = true;
            accessible_now[id] = accessible;
        }

        for &(id, slot, accessible, visible, detected) in &current {
            let u = &game.units[slot];
            if visible {
                self.seen_players[usize::from(u.player)] = true;
            }
            if !accessible {
                continue;
            }

            let old = &mut self.units[id];
            let was_accessible = old.accessible;
            let discovered = !was_accessible;
            let created = !old.announced
                && self.started
                && (u.player == self.local || self.complete_map_info);
            let shown = visible && !old.visible;
            let hidden = !visible && old.visible;
            old.announced = true;
            old.visible = visible;

            let kind = normalized_unit_kind(u.unit_id.0);
            let morphed = old.kind != kind;
            let renegade = old.owner != u.player;
            let morph = effective_morph_completion(
                u.order.0,
                u.status_flags & status::COMPLETED != 0,
                detected,
            );
            let completed = morph.just_completed(old.completed);

            old.accessible = true;
            old.kind = kind;
            old.owner = u.player;
            old.completed = morph.completed;
            let mut prev = old.prev;

            let ids = &self.ids;
            let resolve_slot = |target: Slot| -> i32 {
                let Some(ts) = target.get() else {
                    return -1;
                };
                let tag = game.units.pool.tag_of(ts).raw();
                ids.get(&tag)
                    .copied()
                    .filter(|&tid| accessible_now.get(tid).copied().unwrap_or(false))
                    .map_or(-1, |tid| tid as i32)
            };

            own_summaries[id] = fill_unit_data(
                game,
                UnitFillCtx {
                    slot,
                    bwapi_id: id,
                    local: self.local,
                    complete_map_info: self.complete_map_info,
                    visible,
                    detected,
                    completed: morph.completed,
                    morphing: morph.morphing,
                    was_accessible,
                    dark_swarms: &dark_swarms,
                    prev: &mut prev,
                },
                &mut data.units[id],
                resolve_slot,
            );
            self.units[id].prev = prev;

            if created {
                self.push_event_capped(data, event_limit, event_kind::UNIT_CREATE, id as i32, 0);
            }
            if discovered {
                self.push_event_capped(data, event_limit, event_kind::UNIT_DISCOVER, id as i32, 0);
            }
            if shown {
                self.push_event_capped(data, event_limit, event_kind::UNIT_SHOW, id as i32, 0);
            }
            if hidden {
                self.push_event_capped(data, event_limit, event_kind::UNIT_HIDE, id as i32, 0);
            }
            if morphed {
                self.push_event_capped(data, event_limit, event_kind::UNIT_MORPH, id as i32, 0);
            }
            if renegade {
                self.push_event_capped(data, event_limit, event_kind::UNIT_RENEGADE, id as i32, 0);
            }
            if completed {
                self.push_event_capped(data, event_limit, event_kind::UNIT_COMPLETE, id as i32, 0);
            }
        }

        // Handle units that left visibility or died, and prune tags of units no longer alive
        // so 5-bit pool generation wraparound never reuses a tombstone BWAPI unit ID.
        for id in 0..self.units.len() {
            let destroyed = deaths.contains(&id)
                || (!seen[id] && (self.units[id].owner == self.local || self.complete_map_info));
            if self.units[id].accessible && !accessible_now[id] {
                self.units[id].accessible = false;
                data.units[id].exists = 0;
                data.units[id].clearance_level = 0;
                data.units[id].is_visible.fill(0);
                if self.units[id].visible {
                    self.push_event_capped(data, event_limit, event_kind::UNIT_HIDE, id as i32, 0);
                }
                self.units[id].visible = false;
                self.push_event_capped(data, event_limit, event_kind::UNIT_EVADE, id as i32, 0);
                if destroyed {
                    self.push_event_capped(
                        data,
                        event_limit,
                        event_kind::UNIT_DESTROY,
                        id as i32,
                        0,
                    );
                }
            }
            if !seen[id] || deaths.contains(&id) {
                let tag = self.units[id].native_tag;
                if self.ids.get(&tag) == Some(&id) {
                    self.ids.remove(&tag);
                }
            }
        }

        augment_own_build_relationships(&mut data.units[..self.units.len()], &own_summaries);

        // Build unit search arrays and per-player visible/enemy unit counts without reading back
        // client-writable shared memory.
        let mut x_search = Vec::with_capacity(current.len() * 2);
        let mut y_search = Vec::with_capacity(current.len() * 2);
        let mut vis_counts = vec![[0i32; unit_rules::COUNT]; 12];
        let mut foe_all_counts = vec![[0i32; unit_rules::COUNT]; 12];
        let mut foe_done_counts = vec![[0i32; unit_rules::COUNT]; 12];
        for &(id, slot, accessible, visible, _) in &current {
            if !accessible {
                continue;
            }
            let u = &game.units[slot];
            let hidden_flag = game.sprite(u.flingy.sprite).flags & sprite_flags::HIDDEN != 0;
            if !hidden_flag && x_search.len() + 2 <= data.x_unit_search.len() {
                let [l, t, r, b] = unit_rules::BOUNDS[u.unit_id.index()].map(i32::from);
                let (x, y) = (
                    i32::from(u.flingy.position.x),
                    i32::from(u.flingy.position.y),
                );
                x_search.push(wire::UnitFinder {
                    unit_index: id as i32,
                    search_value: x - l,
                });
                x_search.push(wire::UnitFinder {
                    unit_index: id as i32,
                    search_value: x + r,
                });
                y_search.push(wire::UnitFinder {
                    unit_index: id as i32,
                    search_value: y - t,
                });
                y_search.push(wire::UnitFinder {
                    unit_index: id as i32,
                    search_value: y + b,
                });
            }

            let p = usize::from(u.player);
            let kind = usize::from(normalized_unit_kind(u.unit_id.0));
            vis_counts[p][kind] += i32::from(visible);
            if u.player != self.local && !self.complete_map_info {
                foe_all_counts[p][kind] += 1;
                foe_done_counts[p][kind] += i32::from(self.units[id].completed);
            }
            if slot.index() < data.unit_array.len() {
                data.unit_array[slot.index()] = id as i32;
            }
        }
        for p in 0..12 {
            data.players[p].visible_unit_count[..unit_rules::COUNT].copy_from_slice(&vis_counts[p]);
            if p != usize::from(self.local) && !self.complete_map_info {
                data.players[p].all_unit_count[..unit_rules::COUNT]
                    .copy_from_slice(&foe_all_counts[p]);
                data.players[p].completed_unit_count[..unit_rules::COUNT]
                    .copy_from_slice(&foe_done_counts[p]);
            }
        }
        x_search.sort_by_key(|e| e.search_value);
        y_search.sort_by_key(|e| e.search_value);
        data.unit_search_size = x_search.len() as i32;
        data.x_unit_search[..x_search.len()].copy_from_slice(&x_search);
        data.y_unit_search[..y_search.len()].copy_from_slice(&y_search);
    }
}

pub(super) fn copy_text(out: &mut [u8], input: &[u8]) {
    out.fill(0);
    let len = input
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(input.len())
        .min(out.len().saturating_sub(1));
    out[..len].copy_from_slice(&input[..len]);
}

#[cfg(test)]
mod tests;
