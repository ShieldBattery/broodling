//! Copying one game's state over another's of the same set-up without allocating: what a
//! snapshot, a restore and a fork are (`live-play.md` 6).
//!
//! `Clone::clone_from` on a derived `Clone` drops the destination and clones the source, which
//! allocates every pool again. [`Recopy`] instead copies each pool into the buffer the
//! destination already owns. Every implementation destructures its type without `..`, so a field
//! added later fails to compile until it is copied too. A field with no heap behind it is copied
//! with `clone_from`, which then allocates nothing either.
//!
//! The destination must have been made from the same set-up (same pool limits and map): a pool
//! of another length is cloned whole, which allocates. A `Vec` grows only past its capacity,
//! and a destination cloned from the source and given the source's capacities
//! ([`Recopy::reserve_like`]) never has to.

/// A clone of `v` with `v`'s capacity, for scratch buffers reserved once: a derived `Clone`
/// gives a vector only its length, so a copied game would allocate where the original did not.
pub(crate) fn clone_keeping_capacity<T: Clone>(v: &Vec<T>) -> Vec<T> {
    let mut out = Vec::with_capacity(v.capacity());
    out.extend_from_slice(v);
    out
}

/// Copy `src` over `self`, reusing `self`'s buffers.
pub(crate) trait Recopy {
    fn recopy(&mut self, src: &Self);

    /// Give every growable buffer at least `src`'s capacity, so that later copies from a state
    /// that grew no further than `src` can allocate nothing.
    fn reserve_like(&mut self, _src: &Self) {}
}

impl<T: Clone> Recopy for Box<[T]> {
    fn recopy(&mut self, src: &Self) {
        if self.len() == src.len() {
            self.clone_from_slice(src);
        } else {
            *self = src.clone();
        }
    }
}

impl<T: Clone, const N: usize> Recopy for Box<[T; N]> {
    fn recopy(&mut self, src: &Self) {
        self.clone_from_slice(&src[..]);
    }
}

impl<T: Clone> Recopy for Vec<T> {
    fn recopy(&mut self, src: &Self) {
        self.clone_from(src);
    }

    fn reserve_like(&mut self, src: &Self) {
        if self.capacity() < src.capacity() {
            self.reserve_exact(src.capacity() - self.len());
        }
    }
}

impl Recopy for crate::players::Counters {
    fn recopy(&mut self, src: &Self) {
        let Self {
            by_type,
            supply,
            men,
            buildings,
            factories,
        } = self;
        by_type.recopy(&src.by_type);
        supply.clone_from(&src.supply);
        men.clone_from(&src.men);
        buildings.clone_from(&src.buildings);
        factories.clone_from(&src.factories);
    }
}

impl Recopy for crate::scores::Scores {
    fn recopy(&mut self, src: &Self) {
        let Self {
            rows,
            kills,
            deaths,
        } = self;
        rows.clone_from(&src.rows);
        kills.recopy(&src.kills);
        deaths.recopy(&src.deaths);
    }
}

impl Recopy for crate::players::Players {
    fn recopy(&mut self, src: &Self) {
        let Self {
            kinds,
            races,
            forces,
            storm_ids,
            minerals,
            gas,
            cumulative_minerals,
            cumulative_gas,
            alliances,
            shared_vision,
            unit_available,
            tech_available,
            tech_researched,
            upgrade_max,
            upgrade_level,
            researching,
            upgrading,
            all,
            completed,
            supply_max,
            scores,
            cheat_flags,
        } = self;
        kinds.clone_from(&src.kinds);
        races.clone_from(&src.races);
        forces.clone_from(&src.forces);
        storm_ids.clone_from(&src.storm_ids);
        minerals.clone_from(&src.minerals);
        gas.clone_from(&src.gas);
        cumulative_minerals.clone_from(&src.cumulative_minerals);
        cumulative_gas.clone_from(&src.cumulative_gas);
        alliances.clone_from(&src.alliances);
        shared_vision.clone_from(&src.shared_vision);
        unit_available.recopy(&src.unit_available);
        tech_available.clone_from(&src.tech_available);
        tech_researched.clone_from(&src.tech_researched);
        upgrade_max.clone_from(&src.upgrade_max);
        upgrade_level.clone_from(&src.upgrade_level);
        researching.clone_from(&src.researching);
        upgrading.clone_from(&src.upgrading);
        all.recopy(&src.all);
        completed.recopy(&src.completed);
        supply_max.clone_from(&src.supply_max);
        scores.recopy(&src.scores);
        *cheat_flags = src.cheat_flags;
    }
}

impl Recopy for crate::triggers::Triggers {
    fn recopy(&mut self, src: &Self) {
        let Self {
            execution_timer,
            tick_timer,
            leaderboard_timer,
            elapsed_seconds,
            results,
            current_player,
            result_check_timer,
            victory_states,
            program,
            lists,
            started_active,
            all_units_cache,
            completed_units_cache,
            category_cache,
            cache,
            wait_active,
            wait_timers,
            frame_ms,
            switches,
            countdown,
            countdown_paused,
            custom_score,
            leaderboard,
            mission_objectives,
            locations,
            unit_properties,
        } = self;
        execution_timer.clone_from(&src.execution_timer);
        tick_timer.clone_from(&src.tick_timer);
        leaderboard_timer.clone_from(&src.leaderboard_timer);
        elapsed_seconds.clone_from(&src.elapsed_seconds);
        results.clone_from(&src.results);
        current_player.clone_from(&src.current_player);
        result_check_timer.clone_from(&src.result_check_timer);
        victory_states.clone_from(&src.victory_states);
        // Shared and immutable: one copy of the map's triggers.
        program.clone_from(&src.program);
        for (l, s) in lists.iter_mut().zip(&src.lists) {
            l.recopy(s);
        }
        started_active.clone_from(&src.started_active);
        all_units_cache.recopy(&src.all_units_cache);
        completed_units_cache.recopy(&src.completed_units_cache);
        category_cache.clone_from(&src.category_cache);
        cache.clone_from(&src.cache);
        wait_active.clone_from(&src.wait_active);
        wait_timers.clone_from(&src.wait_timers);
        frame_ms.clone_from(&src.frame_ms);
        switches.clone_from(&src.switches);
        countdown.clone_from(&src.countdown);
        countdown_paused.clone_from(&src.countdown_paused);
        custom_score.clone_from(&src.custom_score);
        leaderboard.clone_from(&src.leaderboard);
        mission_objectives.clone_from(&src.mission_objectives);
        // Sized by the map at set-up: the same length in every copy of one game.
        locations.recopy(&src.locations);
        unit_properties.recopy(&src.unit_properties);
    }

    fn reserve_like(&mut self, src: &Self) {
        for (l, s) in self.lists.iter_mut().zip(&src.lists) {
            l.reserve_like(s);
        }
    }
}

impl Recopy for crate::held::Held {
    fn recopy(&mut self, src: &Self) {
        let Self {
            player_forces,
            force_flags,
            player_randomization,
            player_records,
            draw_cursor_marker,
        } = self;
        player_forces.clone_from(&src.player_forces);
        force_flags.clone_from(&src.force_flags);
        player_randomization.clone_from(&src.player_randomization);
        player_records.recopy(&src.player_records);
        draw_cursor_marker.clone_from(&src.draw_cursor_marker);
    }

    fn reserve_like(&mut self, src: &Self) {
        self.player_records.reserve_like(&src.player_records);
    }
}

impl Recopy for crate::power::Pylons {
    fn recopy(&mut self, src: &Self) {
        let Self { list, links, auras } = self;
        list.clone_from(&src.list);
        links.recopy(&src.links);
        auras.recopy(&src.auras);
    }
}

impl Recopy for crate::unit::Units {
    fn recopy(&mut self, src: &Self) {
        let Self {
            records,
            links,
            pool,
            active,
            hidden,
            dying,
            revealers,
            player_links,
            players,
            invisible,
            invisible_links,
            hangar_links,
            kind_bits,
            queued_unit_targets,
            ref_hints,
            dormant,
            active_version,
            active_movers: _,
            mover_links: _,
            mover_state: _,
            inert_blocks: _,
            inert_nonempty: _,
            inert_block: _,
            movers_dirty,
            pass8_full_needed,
            active_body,
            deep_sleepers,
            detached_deep,
            body_links,
            body_state,
            deep_park_step,
            deep_wake_step,
            body_step,
            next_deep_wake,
            body_dirty,
            in_pass9,
            pass9_cur,
            pass9_saved_next,
            pass9_fallback,
            #[cfg(debug_assertions)]
                dormant_check: _,
            #[cfg(debug_assertions)]
            deep_park_fields,
        } = self;
        if records.len() == src.records.len() {
            // Slot 0 and the run from `written_from` up; below it the source holds fresh
            // records, so only what this copy wrote there is reset.
            let (theirs, ours) = (src.pool.written_from(), pool.written_from());
            let zero = records.len().min(1);
            debug_assert!(
                {
                    let fresh = crate::unit::Unit::default();
                    let end = theirs.min(records.len());
                    src.records[zero.min(end)..end].iter().all(|u| *u == fresh)
                },
                "a unit slot never handed out was written"
            );
            records[..zero].clone_from_slice(&src.records[..zero]);
            if theirs < records.len() {
                records[theirs..].clone_from_slice(&src.records[theirs..]);
            }
            if ours < theirs {
                records[ours.max(zero)..theirs].fill(crate::unit::Unit::default());
            }
        } else {
            records.recopy(&src.records);
        }
        links.recopy(&src.links);
        pool.recopy(&src.pool);
        active.clone_from(&src.active);
        hidden.clone_from(&src.hidden);
        dying.clone_from(&src.dying);
        revealers.clone_from(&src.revealers);
        player_links.recopy(&src.player_links);
        players.clone_from(&src.players);
        invisible.clone_from(&src.invisible);
        invisible_links.recopy(&src.invisible_links);
        hangar_links.recopy(&src.hangar_links);
        for (b, s) in kind_bits.iter_mut().zip(&src.kind_bits) {
            b.recopy(s);
        }
        queued_unit_targets.recopy(&src.queued_unit_targets);
        ref_hints.recopy(&src.ref_hints);
        dormant.recopy(&src.dormant);
        *movers_dirty = true;
        *pass8_full_needed = true;
        *active_version = src.active_version;
        active_body.clone_from(&src.active_body);
        deep_sleepers.clone_from(&src.deep_sleepers);
        detached_deep.clone_from(&src.detached_deep);
        body_links.recopy(&src.body_links);
        body_state.recopy(&src.body_state);
        deep_park_step.recopy(&src.deep_park_step);
        deep_wake_step.recopy(&src.deep_wake_step);
        *body_step = src.body_step;
        *next_deep_wake = src.next_deep_wake;
        *body_dirty = src.body_dirty;
        *in_pass9 = src.in_pass9;
        *pass9_cur = src.pass9_cur;
        *pass9_saved_next = src.pass9_saved_next;
        *pass9_fallback = src.pass9_fallback;
        #[cfg(debug_assertions)]
        deep_park_fields.recopy(&src.deep_park_fields);
    }
}
