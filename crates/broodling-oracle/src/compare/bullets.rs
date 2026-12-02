//! The active bullets in list order, with their sprites.
//!
//! Bullets are matched by list position. Their slots are compared too: a bullet slot keeps the
//! previous occupant's move target, which decides flingy flag 0x1 at creation, so slot choice
//! leaks into state.

use super::Comparison;
use crate::snapshot::Snapshot;
use broodling_core::Game;
use broodling_core::list::Slot;

pub(super) fn compare(c: &mut Comparison, g: &Game, s: &Snapshot) {
    let b = &g.bullets;
    let ours: Vec<Slot> = b.active.iter(&b.links).collect();
    c.check("bullet.count", "bullets", s.bullets.len(), ours.len());
    // The counter itself, which the Halo Rockets refusal reads (`kernel.md` 5.2).
    c.check(
        "bullet.active count",
        "bullets",
        s.active_bullet_count,
        b.count,
    );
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
        super::state::bullet(c, &at, r, m);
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
