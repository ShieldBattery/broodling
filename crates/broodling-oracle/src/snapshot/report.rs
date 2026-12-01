//! The text form of a snapshot: one line per object, `key=value` fields, slots as plain numbers
//! (prefixed `u`, `s`, `i`, `l`, `f`, `b`, `o` at the start of a line), `-` for none. Stable
//! order throughout so two reports diff line by line.
//!
//! Lists compress runs of three or more consecutive slots: `3141..3399` counts up, `3140..1`
//! counts down, both ends included.

use super::{
    BuildingSnap, BulletSnap, Flingy, ImageSnap, LoneSpriteSnap, OrderSnap, Point, ResourceSnap,
    Snapshot, SpriteSnap, Target, UnitSnap, WorkerSnap,
};
use std::fmt::{self, Display, Formatter};

/// An optional slot: the number or `-`.
pub(super) struct Opt(pub Option<usize>);

impl Display for Opt {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(s) => write!(f, "{s}"),
            None => f.write_str("-"),
        }
    }
}

/// A slot list with runs compressed.
pub struct Slots<'a>(pub &'a [usize]);

impl Display for Slots<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str("[")?;
        let s = self.0;
        let mut i = 0;
        while i < s.len() {
            if i > 0 {
                f.write_str(" ")?;
            }
            let step = |a: usize, b: usize, up: bool| if up { a + 1 == b } else { b + 1 == a };
            let run = |up: bool| {
                s[i..]
                    .windows(2)
                    .take_while(|w| step(w[0], w[1], up))
                    .count()
            };
            let (up, down) = (run(true), run(false));
            let len = up.max(down);
            if len >= 2 {
                write!(f, "{}..{}", s[i], s[i + len])?;
                i += len + 1;
            } else {
                write!(f, "{}", s[i])?;
                i += 1;
            }
        }
        f.write_str("]")
    }
}

impl Display for Point {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{},{}", self.x, self.y)
    }
}

impl Display for Target {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.pos, Opt(self.unit))
    }
}

impl Display for Flingy {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "pos={} exact={},{} flingy={} ffl={:#04x} face={} turn={} mdir={} mtype={} ndir={} \
             tdir={} top={} speed={}/{} vel={},{} acc={} mt={} wp={} fwp={}",
            self.position,
            self.exact_position.0,
            self.exact_position.1,
            self.flingy_id,
            self.flags,
            self.facing,
            self.turn_rate,
            self.movement_direction,
            self.movement_type,
            self.new_direction,
            self.target_direction,
            self.top_speed,
            self.current_speed,
            self.next_speed,
            self.velocity.0,
            self.velocity.1,
            self.acceleration,
            self.move_target,
            self.next_waypoint,
            self.final_waypoint,
        )
    }
}

impl Display for WorkerSnap {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "worker{{powerup={} hpos={} cur={} repair={} harvesting={} carried={} target={} \
             await={}<>{}}}",
            Opt(self.powerup),
            self.harvest_target_pos,
            Opt(self.current_harvest_target),
            self.repair_timer,
            self.is_harvesting,
            self.carried_resources,
            Opt(self.harvest_target),
            Opt(self.prev_awaiting),
            Opt(self.next_awaiting),
        )
    }
}

impl Display for ResourceSnap {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "resource{{amount={} anim={} awaiting={}/{} area={}}}",
            self.amount,
            self.iscript_anim,
            self.has_awaiting_workers,
            Opt(self.first_awaiting_worker),
            self.resource_area,
        )
    }
}

impl Display for BuildingSnap {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "building{{tech={} upgrade={} addon={}/{} research={} larva={} creep={} level={}}}",
            self.tech,
            self.upgrade,
            Opt(self.addon),
            self.addon_type,
            self.research_time,
            self.larva_timer,
            self.creep_timer,
            self.upgrade_level,
        )
    }
}

impl Display for UnitSnap {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let bq: Vec<String> = self.build_queue.iter().map(u16::to_string).collect();
        let search = self.position_search.map_or("-".into(), |ps| {
            format!("{},{},{},{}", ps[0], ps[1], ps[2], ps[3])
        });
        write!(
            f,
            "u{} type={} player={} hp={} shields={} energy={} flags={:#010x} sprite={} use={} \
             sub={} {} mstate={} order={} ostate={} osignal={} ofow={} otimer={} owait={} otgt={} \
             queue={} sorder={} sostate={} swait={} invis={} det={:#x} stgt={} cd={},{},{} bq=[{}] bslot={} \
             btime={} bgain={},{} prev_type={} wireframe={} mtimer={} death={} search={} \
             repulse={},{} chunk={},{}",
            self.slot,
            self.unit_id,
            self.player,
            self.hp,
            self.shields,
            self.energy,
            self.flags,
            Opt(self.sprite),
            self.use_counter,
            Opt(self.subunit),
            self.flingy,
            self.movement_state,
            self.order,
            self.order_state,
            self.order_signal,
            self.order_fow_unit,
            self.order_timer,
            self.order_wait,
            self.order_target,
            Slots(&self.order_queue),
            self.secondary_order,
            self.secondary_order_state,
            self.secondary_order_wait,
            self.invisibility_effects,
            self.detection_status,
            self.secondary_order_target,
            self.cooldowns[0],
            self.cooldowns[1],
            self.cooldowns[2],
            bq.join(","),
            self.current_build_slot,
            self.remaining_build_time,
            self.build_gain.0,
            self.build_gain.1,
            self.previous_unit_id,
            self.wireframe_seed,
            self.move_target_update_timer,
            self.death_timer,
            search,
            self.repulse.0,
            self.repulse.1,
            self.repulse_chunk.0,
            self.repulse_chunk.1,
        )?;
        if let Some(w) = &self.worker {
            write!(f, " {w}")?;
        }
        if let Some(r) = &self.resource {
            write!(f, " {r}")?;
        }
        if let Some(b) = &self.building {
            write!(f, " {b}")?;
        }
        write!(f, "{}", super::report_more::UnitRest(self))
    }
}

impl Display for SpriteSnap {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "s{} id={} player={} pos={} vis={:#04x} elev={} flags={:#04x} sel={} index={} \
             size={}x{} main={} images={} last={}{}",
            self.slot,
            self.sprite_id,
            self.player,
            self.position,
            self.visibility_mask,
            self.elevation,
            self.flags,
            self.selection_index,
            self.index,
            self.size.0,
            self.size.1,
            Opt(self.main_image),
            Slots(&self.images),
            Opt(self.last_image),
            if self.fog { " fog" } else { "" },
        )
    }
}

impl Display for ImageSnap {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let is = &self.iscript;
        write!(
            f,
            "i{} id={} sprite={} flags={:#06x} drawfunc={} dir={} offset={},{} frameset={} \
             frame={} iscript=header:{},pos:{},ret:{},anim:{},wait:{} param={:#x}{}",
            self.slot,
            self.image_id,
            Opt(self.parent),
            self.flags,
            self.drawfunc,
            self.direction,
            self.offset.0,
            self.offset.1,
            self.frameset,
            self.frame,
            is.header,
            is.pos,
            is.return_pos,
            is.animation,
            is.wait,
            self.drawfunc_param,
            if self.has_grp { "" } else { " no_grp" },
        )
    }
}

impl Display for LoneSpriteSnap {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "value={} sprite={}", self.value, Opt(self.sprite))
    }
}

impl Display for BulletSnap {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "b{} weapon={} player={} state={} parent={} target={} hp={} sprite={} {} death={} \
             flags={:#04x} bounces={} prev_bounce={} spread={}",
            self.slot,
            self.weapon_id,
            self.player,
            self.state,
            Opt(self.parent),
            self.target,
            self.hp,
            Opt(self.sprite),
            self.flingy,
            self.death_timer,
            self.flags,
            self.bounces_remaining,
            Opt(self.previous_bounce_target),
            self.spread_seed,
        )
    }
}

impl Display for OrderSnap {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "o{} id={} fow={} target={}",
            self.slot, self.order_id, self.fow_unit, self.target
        )
    }
}

impl Snapshot {
    /// Write a sprite and its images, the images indented beneath it.
    fn write_sprite(&self, f: &mut Formatter<'_>, sprite: &SpriteSnap) -> fmt::Result {
        writeln!(f, "{sprite}")?;
        for &i in &sprite.images {
            if let Some(image) = self.image(i) {
                writeln!(f, "  {image}")?;
            }
        }
        Ok(())
    }
}

impl Display for Snapshot {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "frame={} seed={:#010x} unit_count={} order_timer_reset={} \
             secondary_order_timer_reset={} vision_update_counter={} orders_allocated={} \
             bullets_active={} map={}x{}",
            self.frame,
            self.rng_seed,
            self.unit_count,
            self.order_timer_reset,
            self.secondary_order_timer_reset,
            self.vision_update_counter,
            self.allocated_order_count,
            self.active_bullet_count,
            self.map_tiles.0,
            self.map_tiles.1,
        )?;
        let fc = &self.free;
        writeln!(
            f,
            "free sprites={} images={} orders={} bullets={} lone_sprites={} fow_sprites={}",
            fc.sprites, fc.images, fc.orders, fc.bullets, fc.lone_sprites, fc.fow_sprites
        )?;
        let ul = &self.unit_lists;
        for (name, list) in [
            ("active", &ul.active),
            ("hidden", &ul.hidden),
            ("dying", &ul.dying),
            ("revealers", &ul.revealers),
            ("free", &ul.free),
        ] {
            writeln!(f, "units {name} {}", Slots(list))?;
        }
        for (i, list) in ul.players.iter().enumerate() {
            writeln!(f, "units player{i} {}", Slots(list))?;
        }
        for unit in &self.units {
            writeln!(f, "{unit}")?;
        }
        for line in &self.sprite_lines {
            writeln!(f, "line {} {}", line.row, Slots(&line.sprites))?;
        }
        for sprite in &self.sprites {
            self.write_sprite(f, sprite)?;
        }
        for lone in &self.lone_sprites {
            writeln!(f, "l{} {lone}", lone.slot)?;
        }
        for fow in &self.fow_sprites {
            writeln!(f, "f{} {fow}", fow.slot)?;
        }
        for bullet in &self.bullets {
            writeln!(f, "{bullet}")?;
        }
        for order in &self.orders {
            writeln!(f, "{order}")?;
        }
        self.write_more(f)
    }
}
