//! The rest of the text form: the end of each unit line, the stale free records, then one section
//! line per game-wide table. Only non-default status effects and the views a unit has are shown.

use super::report::{Opt, Slots};
use super::{Snapshot, UnitSnap};
use std::fmt::{self, Display, Formatter};

/// The end of a unit line, after the worker, resource and building views.
pub(super) struct UnitRest<'a>(pub &'a UnitSnap);

impl Display for UnitRest<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let u = self.0;
        let loaded: Vec<String> = u
            .loaded_units
            .iter()
            .filter(|&&t| t != 0)
            .map(|t| format!("{t:#x}"))
            .collect();
        let c = u.clearance;
        write!(
            f,
            " qend={} attacker={} related={} highlight={} kills={} rank={} last_attacker={} \
             buttons={} oflags={:#x} overlay={} prev_hp={} loaded=[{}] cargo={} det={:#x} \
             inv={},{} path={} pframe={} pflags={} clear={},{},{},{} cycle={} strength={},{}",
            Opt(u.order_queue_end),
            Opt(u.previous_attacker),
            Opt(u.related),
            u.highlight_order_count,
            u.kills,
            u.rank,
            u.last_attacking_player,
            u.buttons,
            u.order_flags,
            u.building_overlay_state,
            u.previous_hp,
            loaded.join(","),
            u.carried_powerup_flags,
            u.detection_status,
            Opt(u.invisible_links.0),
            Opt(u.invisible_links.1),
            Opt(u.path),
            u.path_frame,
            u.pathing_flags,
            c[0],
            c[1],
            c[2],
            c[3],
            u.status.cycle,
            u.air_strength,
            u.ground_strength,
        )?;
        if let Some(r) = u.rally.filter(|r| *r != super::Target::default()) {
            write!(f, " rally={r}")?;
        }
        let st = u.status;
        let quiet = super::StatusSnap {
            cycle: st.cycle,
            ..Default::default()
        };
        if st != quiet {
            write!(f, " status={st:?}")?;
        }
        if let Some(h) = u.hangar {
            write!(f, " hangar={h:?}")?;
        }
        if let Some(h) = u.hangar_child {
            write!(f, " hangar_child={h:?}")?;
        }
        if let Some(m) = u.vulture_mines {
            write!(f, " mines={m}")?;
        }
        if let Some(n) = u.nydus_exit {
            write!(f, " nydus_exit={}", Opt(n))?;
        }
        if let Some(p) = u.powerup {
            write!(f, " powerup={p:?}")?;
        }
        if let Some(s) = u.nuke_silo {
            write!(f, " silo={s:?}")?;
        }
        if let Some(p) = u.pylon {
            write!(
                f,
                " pylon{{aura={} prev={} next={}}}",
                Opt(p.aura),
                Opt(p.prev),
                Opt(p.next)
            )?;
        }
        if let Some(w) = u.larva_weights {
            write!(f, " larva_weights={},{},{},{}", w[0], w[1], w[2], w[3])?;
        }
        Ok(())
    }
}

fn row<T: Display>(values: &[T]) -> String {
    let v: Vec<String> = values.iter().map(T::to_string).collect();
    v.join(",")
}

impl Snapshot {
    /// Game-wide tables, one line each, and the stale free records.
    pub(super) fn write_more(&self, f: &mut Formatter<'_>) -> fmt::Result {
        for u in &self.free_units {
            writeln!(f, "free {u}")?;
        }
        for b in &self.free_bullets {
            writeln!(f, "free {b}")?;
        }
        let p = &self.paths;
        writeln!(
            f,
            "paths first_free={} free={}",
            Opt(p.first_free),
            Slots(&p.free)
        )?;
        let t = &self.tiles;
        let d = &t.dcreep;
        writeln!(
            f,
            "tiles {}x{} tileset={} creep_originals={} dcreep sizes=[{}] free={} next_update={} \
             unit_next_update={}",
            t.width,
            t.height,
            t.tileset,
            t.creep_originals.iter().filter(|&&o| o != 0).count(),
            row(&d.sizes),
            d.free_count,
            d.next_update,
            d.unit_next_update,
        )?;
        let g = &self.game;
        for (i, pl) in g.players.iter().enumerate() {
            if pl.player_type == 0 {
                continue;
            }
            let techs: Vec<usize> = (0..g.tech_level[i].len())
                .filter(|&t| g.tech_level[i][t] != 0)
                .collect();
            let upgrades: Vec<String> = (0..g.upgrade_level[i].len())
                .filter(|&u| g.upgrade_level[i][u] != 0)
                .map(|u| format!("{u}:{}", g.upgrade_level[i][u]))
                .collect();
            writeln!(
                f,
                "player {i} name={:?} type={} race={} team={} minerals={} gas={} mined={},{} \
                 vision={:#x} alliances=[{}] techs={techs:?} upgrades=[{}] researching={:#x} \
                 upgrading={:#x} scores=[{}]",
                pl.name,
                pl.player_type,
                pl.race,
                pl.team,
                g.minerals[i],
                g.gas[i],
                g.cumulative_minerals[i],
                g.cumulative_gas[i],
                g.visions[i],
                row(&g.alliances[i]),
                upgrades.join(","),
                g.tech_in_progress[i],
                g.upgrade_in_progress[i],
                row(&g.scores.map(|k| k[i])),
            )?;
        }
        writeln!(
            f,
            "game elapsed={} countdown={} victory=[{}] pauses=[{}] forces=[{}] is_bw={}",
            g.elapsed_seconds,
            g.countdown_timer,
            row(&g.victory_state),
            row(&g.pauses_remaining),
            row(&g.player_forces),
            g.is_bw,
        )?;
        let tr = &self.triggers;
        let nodes: Vec<String> = tr
            .lists
            .iter()
            .enumerate()
            .filter(|(_, l)| !l.is_empty())
            .map(|(i, l)| {
                let first: Vec<String> = l
                    .iter()
                    .map(|n| format!("{}/{}", n.conditions[0].condition, n.actions[0].action))
                    .collect();
                format!("p{i}:{}", first.join(","))
            })
            .collect();
        writeln!(
            f,
            "triggers timer={} player={} tick={} result_check={} leaderboard={} victory=[{}] \
             wait=[{}] waits=[{}] active=[{}] lists={}",
            tr.execution_timer,
            tr.current_player,
            tr.elapsed_time_tick_timer,
            tr.result_check_timer,
            tr.leaderboard_refresh_timer,
            row(&tr.victory_states),
            row(&tr.wait_active),
            row(&tr.wait_timers),
            row(&tr.active),
            nodes.join(" "),
        )?;
        let m = &self.misc;
        let hits = m
            .lurker_hits
            .iter()
            .flatten()
            .filter(|h| h.lurker.is_some());
        writeln!(
            f,
            "misc lurker_row={} lurker_fill={} lurker_hits={} spawner={} spin={} repulse_set={} \
             pylons={} pylon_refresh={} invisible={} paused={} vision_updated={} \
             path_ignored={} cursor={} areas={} areas_update={}",
            m.lurker_row,
            m.lurker_fill,
            hits.count(),
            Opt(m.last_bullet_spawner),
            m.last_bullet_spin_direction,
            m.repulse.iter().filter(|&&b| b != 0).count(),
            Slots(&m.pylons),
            m.pylon_refresh,
            Slots(&m.invisible),
            m.is_paused,
            m.vision_updated,
            Opt(m.pathing_ignored_unit),
            m.draw_cursor_marker,
            m.resource_areas.used_count,
            m.resource_areas.frames_till_update,
        )
    }
}
