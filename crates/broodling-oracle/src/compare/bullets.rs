//! The active bullets in list order, with their sprites.
//!
//! Bullets are matched by list position. Their slots are compared too: a bullet slot keeps the
//! previous occupant's move target, which decides flingy flag 0x1 at creation, so slot choice
//! leaks into state.

use super::Comparison;
use super::units::{flingy, opt, target};
use crate::snapshot::Snapshot;
use broodling_core::Game;
use broodling_core::list::Slot;

pub(super) fn compare(c: &mut Comparison, g: &Game, s: &Snapshot) {
    let b = &g.bullets;
    let ours: Vec<Slot> = b.active.iter(&b.links).collect();
    c.check("bullet.count", "bullets", s.bullets.len(), ours.len());
    c.check(
        "bullet.slots",
        "bullets",
        s.bullets.iter().map(|r| r.slot).collect::<Vec<_>>(),
        ours.iter().map(|o| o.index()).collect::<Vec<_>>(),
    );
    c.check(
        "bullet.free list",
        "bullets",
        s.bullet_free_list.clone(),
        b.free.iter(&b.links).map(|o| o.index()).collect::<Vec<_>>(),
    );
    for (i, (r, &o)) in s.bullets.iter().zip(&ours).enumerate() {
        let m = &b[o];
        let at = format!("bullet {i} (weapon {})", r.weapon_id);
        c.check("bullet.weapon", &at, r.weapon_id, m.weapon.0);
        c.check("bullet.player", &at, r.player, m.player);
        c.check("bullet.state", &at, r.state, m.state);
        c.check("bullet.target", &at, r.target, target(m.target));
        c.check("bullet.parent", &at, r.parent, opt(m.parent));
        c.check("bullet.death timer", &at, r.death_timer, m.death_timer);
        c.check("bullet.flags", &at, r.flags, m.flags);
        c.check(
            "bullet.bounces",
            &at,
            r.bounces_remaining,
            m.bounces_remaining,
        );
        c.check(
            "bullet.previous bounce",
            &at,
            r.previous_bounce_target,
            opt(m.previous_bounce_target),
        );
        c.check("bullet.spread", &at, r.spread_seed, m.spread_seed);
        c.check("bullet.hp", &at, r.hp, m.flingy.hp);
        flingy(c, &format!("{at} flingy"), &m.flingy, &r.flingy);
        let rs = r.sprite.and_then(|i| s.sprite(i));
        c.check(
            "bullet.has sprite",
            &at,
            rs.is_some(),
            m.flingy.sprite.is_some(),
        );
        if let Some(rs) = rs
            && m.flingy.sprite.is_some()
        {
            super::sprites::sprite(c, g, s, &format!("{at} sprite"), m.flingy.sprite, rs);
        }
    }
}
