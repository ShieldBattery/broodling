//! Selections, hotkey groups and stamps, resources, supply, unit counters and the trigger step's
//! state.

use super::Comparison;
use crate::snapshot::{Globals, Snapshot};
use broodling_core::Game;
use broodling_core::list::Slot;

/// Supply max per race in melee, in half supply.
const SUPPLY_MAX: i32 = 400;

pub(super) fn compare(c: &mut Comparison, g: &Game, s: &Snapshot) {
    let Some(r) = &s.globals else {
        c.check("globals.decoded", "dump", true, false);
        return;
    };
    selections(c, g, r);
    let p = &g.players;
    for i in 0..12 {
        let at = format!("player {i}");
        c.check("player.minerals", &at, r.minerals[i], p.minerals[i]);
        c.check("player.gas", &at, r.gas[i], p.gas[i]);
        c.check(
            "player.cumulative",
            &at,
            (r.cumulative_minerals[i], r.cumulative_gas[i]),
            (p.cumulative_minerals[i], p.cumulative_gas[i]),
        );
        for race in 0..3 {
            let ours = [
                p.completed.supply[race][i],
                p.all.supply[race][i],
                SUPPLY_MAX,
            ];
            let theirs = r.supply[race].map(|k| k[i] as i32);
            c.check("player.supply", &format!("{at} race {race}"), theirs, ours);
        }
    }
    for t in 0..r.all_by_type.len() {
        let all: [i32; 12] = r.all_by_type[t].map(|v| v as i32);
        let done: [i32; 12] = r.completed_by_type[t].map(|v| v as i32);
        c.check(
            "counter.all",
            &format!("type {t:#x}"),
            all,
            p.all.by_type[t],
        );
        c.check(
            "counter.completed",
            &format!("type {t:#x}"),
            done,
            p.completed.by_type[t],
        );
    }
    let t = &g.triggers;
    c.check(
        "trigger.timers",
        "game",
        (
            r.trigger_execution_timer,
            r.elapsed_tick_timer,
            r.leaderboard_timer,
        ),
        (t.execution_timer, t.tick_timer, t.leaderboard_timer),
    );
    c.check(
        "trigger.elapsed seconds",
        "game",
        r.elapsed_seconds,
        t.elapsed_seconds,
    );
    c.check("trigger.results", "game", r.results, t.results);
}

fn selections(c: &mut Comparison, g: &Game, r: &Globals) {
    let sel = &g.selections;
    for p in 0..8 {
        let ours: Vec<usize> = sel.units[p]
            .iter()
            .take_while(|s| s.is_some())
            .map(|s: &Slot| s.index())
            .collect();
        let at = format!("player {p}");
        c.check("selection.units", &at, r.selections[p].clone(), ours);
        c.check("selection.stamps", &at, r.stamps[p], sel.stamps[p]);
    }
    for (i, (theirs, ours)) in r.hotkeys.iter().zip(sel.groups.iter()).enumerate() {
        c.check(
            "selection.hotkeys",
            &format!("player {} group {}", i / 18, i % 18),
            theirs,
            ours,
        );
    }
}
