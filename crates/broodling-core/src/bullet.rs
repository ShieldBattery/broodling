//! Bullets (`weapons.md` 1.3, 1.4, 2): the record, the pool with its free list, creation and the
//! bullet step.
//!
//! The free list is the game's: a bullet slot keeps its previous occupant's move target, which
//! decides flingy flag 0x1 at creation (`initialize_flingy`), so slot choice leaks into state.
//! Freed slots go to the second position of the free list, which starts `0, N-1, ..., 1`
//! (witnessed in the Pole Star captures). The active list's order is the step order.
//!
//! Of the bullet states only what the mining spark uses is built: the init state and the dying
//! state. The others mark the run inexact.

use crate::flingy::{Flingy, Target, flags as fflags};
use crate::game::{FlingyRef, Game, Inexact};
use crate::geom::Point;
use crate::list::{Link, List, Slot};
use crate::sprite::sprite_flags;
use broodling_rules::generated::{flingy, weapons};
use broodling_rules::iscript::Animation;
use broodling_rules::{FlingyId, SpriteId, WeaponId};

mod create;
mod motion;

/// Unit status 0x8000, "cannot attack" (the disruption web flag).
const CANNOT_ATTACK: u32 = 0x8000;
/// Weapons a unit under a disruption web still fires (`create_bullet`).
const WEB_EXEMPT: [u8; 23] = [
    0x06, 0x20, 0x21, 0x22, 0x32, 0x33, 0x36, 0x38, 0x39, 0x3a, 0x3b, 0x3c, 0x3d, 0x44, 0x45, 0x52,
    0x53, 0x54, 0x66, 0x69, 0x6a, 0x6b, 0x6c,
];
/// Halo Rockets, capped at 80% of the pool.
const HALO_ROCKETS: u8 = 0x67;
/// The 3x3-area spread offsets, subtracted from the target; the (0, 0) sentinel
/// after them ends the cycle.
const SPREAD: [(i32, i32); 15] = [
    (1, 1),
    (51, 31),
    (7, 12),
    (-36, -52),
    (-49, 25),
    (40, -46),
    (-4, -19),
    (28, 50),
    (50, -15),
    (-54, -13),
    (11, -53),
    (15, -9),
    (-19, 50),
    (-17, 8),
    (0, 0),
];

/// The spread table entry `i`; past the table reads as the sentinel.
fn spread_offset(i: u8) -> (i32, i32) {
    SPREAD.get(usize::from(i)).copied().unwrap_or((0, 0))
}

/// Bullet states (`weapons.md` 2.2).
pub mod state {
    pub const INIT: u8 = 0;
    pub const MOVE: u8 = 1;
    pub const FOLLOW: u8 = 2;
    pub const BOUNCE: u8 = 3;
    pub const PERSIST: u8 = 4;
    pub const DYING: u8 = 5;
    pub const NEAR_TARGET: u8 = 6;
}

/// One bullet (fields as the oracle's `BulletSnap`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bullet {
    pub flingy: Flingy,
    pub player: u8,
    /// Behaviour state (OpenBW `bullet_state`).
    pub state: u8,
    pub target: Target,
    pub weapon: WeaponId,
    /// The unit that fired it, or [`Slot::NONE`]. `SpriteOverlay` reads its type and player.
    pub parent: Slot,
    pub death_timer: u8,
    pub flags: u8,
    pub bounces_remaining: u8,
    pub previous_bounce_target: Slot,
    pub spread_seed: u8,
    /// Fields no built bullet behaviour writes (`crate::held`).
    pub held: crate::held::BulletHeld,
}

impl Default for Bullet {
    fn default() -> Self {
        Self {
            flingy: Flingy::default(),
            player: 0,
            state: 0,
            target: Target::default(),
            weapon: WeaponId(0),
            parent: Slot::NONE,
            death_timer: 0,
            flags: 0,
            bounces_remaining: 0,
            previous_bounce_target: Slot::NONE,
            spread_seed: 0,
            held: crate::held::BulletHeld::default(),
        }
    }
}

/// The bullet pool: records, the active and free lists over one link set, and the count.
#[derive(Clone, Debug)]
pub struct Bullets {
    pub records: Box<[Bullet]>,
    pub links: Box<[Link]>,
    /// In step order.
    pub active: List,
    pub free: List,
    /// Active bullets (`active_bullet_count`).
    pub count: u32,
    capacity: u32,
    /// The unit that last spun a bullet, and the side it took.
    pub last_spawner: Slot,
    pub last_side: u8,
}

impl Bullets {
    pub fn new(limit: u32) -> Self {
        let n = limit as usize;
        let mut links = vec![Link::UNLINKED; n].into_boxed_slice();
        let mut free = List::EMPTY;
        for i in 0..n {
            free.insert_second(&mut links, Slot::new(i));
        }
        Self {
            records: vec![Bullet::default(); n].into_boxed_slice(),
            links,
            active: List::EMPTY,
            free,
            count: 0,
            capacity: limit,
            last_spawner: Slot::NONE,
            last_side: 0,
        }
    }
}

impl core::ops::Index<Slot> for Bullets {
    type Output = Bullet;
    fn index(&self, slot: Slot) -> &Bullet {
        &self.records[slot.index()]
    }
}

impl core::ops::IndexMut<Slot> for Bullets {
    fn index_mut(&mut self, slot: Slot) -> &mut Bullet {
        &mut self.records[slot.index()]
    }
}

impl Game {
    /// `fire_weapon_at_order_target_position` (iscript `UseWeapon`): at the order
    /// target position, with the unit's player and facing, twice for a damage factor of 2.
    pub(crate) fn fire_weapon_at_order_target(&mut self, unit: Slot, w: WeaponId) {
        let Some(&fl) = weapons::FLINGY.get(w.index()) else {
            return self.mark_inexact(Inexact::NonStock("a weapon past the table"));
        };
        if fl == 0 {
            return;
        }
        let times = if weapons::PROJECTILE_COUNT[w.index()] == 2 {
            2
        } else {
            1
        };
        for _ in 0..times {
            let u = &self.units[unit];
            let (pos, player, facing) = (u.order_target.pos, u.player, u.flingy.facing);
            self.create_bullet(w, pos, player, facing, unit);
        }
    }

    /// `create_bullet` and `initialize_bullet`.
    pub(crate) fn create_bullet(
        &mut self,
        w: WeaponId,
        pos: Point,
        player: u8,
        direction: u8,
        firing: Slot,
    ) -> Option<Slot> {
        let slot = self.bullets.free.head().get()?;
        let cap = (self.bullets.capacity as f32 * 0.8) as u32;
        if w.0 == HALO_ROCKETS && self.bullets.count >= cap {
            return None;
        }
        if firing.is_some()
            && self.units[firing].status_flags & CANNOT_ATTACK != 0
            && !WEB_EXEMPT.contains(&w.0)
        {
            return None;
        }
        if !self.initialize_bullet_flingy(slot, w, pos, player, direction) {
            return None;
        }
        self.bullets.free.unlink(&mut self.bullets.links, slot);
        self.bullets
            .active
            .insert_second(&mut self.bullets.links, slot);
        self.bullets.count += 1;
        let b = &mut self.bullets[slot];
        b.weapon = w;
        b.flingy.flags |= fflags::NO_WALK_ANIM_OR_ATTACKING;
        b.death_timer = weapons::REMOVE_AFTER[w.index()];
        b.flags = 0;
        b.bounces_remaining = 0;
        // The unit-shaped fields read (0, 0, 0xE4, 0, cooldowns 0) on every live bullet of every
        // capture, whatever the slot held before, so creation writes them.
        b.held = crate::held::BulletHeld::default();
        b.state = state::INIT;
        b.target = Target::default();
        self.apply_launch_spin(slot, w, firing);
        let fu = &self.units[firing];
        let hallucination = fu.status_flags & crate::unit::status::HALLUCINATION != 0;
        let ot = fu.order_target;
        // A turret's bullet belongs to its base unit (the turret's subunit field).
        // A Scarab's belongs to its Reaver (none once orphaned).
        let parent = if crate::collision::is_subunit_type(fu.unit_id) {
            fu.subunit
        } else if fu.unit_id.0 == 0x55 {
            fu.hangar_parent
        } else {
            firing
        };
        let b = &mut self.bullets[slot];
        b.parent = parent;
        if hallucination {
            b.flags |= 0x2;
        }
        b.previous_bounce_target = Slot::NONE;
        let sprite = b.flingy.sprite;
        let (elevation_of, target) = match ot.unit.get() {
            Some(t) => (
                t,
                Target {
                    pos: self.unit_pos(t),
                    unit: t,
                },
            ),
            None => (
                firing,
                Target {
                    pos: ot.pos,
                    unit: Slot::NONE,
                },
            ),
        };
        self.bullets[slot].target = target;
        let base = self.sprites[self.units[elevation_of].flingy.sprite].elevation;
        self.set_sprite_elevation(sprite, base.wrapping_add(1));
        self.bullet_behaviour_on_create(slot, w, direction, firing);
        Some(slot)
    }

    /// `flingy_set_position` on a bullet: exact and pixel position, then the
    /// sprite, unconditionally.
    fn set_bullet_position(&mut self, bullet: Slot, p: Point) {
        let f = &mut self.bullets[bullet].flingy;
        f.exact_position = (i32::from(p.x) << 8, i32::from(p.y) << 8);
        f.position = p;
        let sprite = f.sprite;
        if sprite.is_some() {
            self.move_sprite(sprite, p);
        }
    }

    /// `initialize_flingy` for a bullet: movement state from the weapon's flingy, a move target
    /// reset (flag 0x1) only if the slot's stale move target differs, then the sprite.
    fn initialize_bullet_flingy(
        &mut self,
        slot: Slot,
        w: WeaponId,
        pos: Point,
        player: u8,
        direction: u8,
    ) -> bool {
        let fid = FlingyId(weapons::FLINGY[w.index()] as u8);
        let f = &mut self.bullets[slot].flingy;
        f.flingy_id = fid;
        f.flags = 0;
        f.next_speed = 0;
        f.top_speed = flingy::SPEED[fid.index()];
        f.acceleration = flingy::ACCELERATION[fid.index()];
        f.turn_rate = flingy::TURN_RADIUS[fid.index()];
        f.movement_type = flingy::MOVEMENT_CONTROL[fid.index()];
        f.position = pos;
        f.exact_position = (i32::from(pos.x) << 8, i32::from(pos.y) << 8);
        if f.move_target.pos != pos {
            f.move_target.pos = pos;
            f.next_waypoint = pos;
            f.move_target.unit = Slot::NONE;
            f.flags = 1;
        }
        f.facing_target = pos;
        f.facing = direction;
        f.movement_direction = direction;
        f.hp = 1;
        f.order_signal = 0;
        let sprite_id = SpriteId(flingy::SPRITE[fid.index()]);
        let Some(sprite) = self.create_sprite(sprite_id, pos.x.into(), pos.y.into(), player) else {
            return false;
        };
        self.bullets[slot].flingy.sprite = sprite;
        self.bullets[slot].player = player;
        self.sprite_set_facing_direction(sprite, direction);
        true
    }

    /// `step_bullets`: from the head, the next chosen before each step.
    pub(crate) fn step_bullets(&mut self) {
        let mut cur = self.bullets.active.head();
        while let Some(b) = cur.get() {
            cur = self.bullets.links[b.index()].next;
            self.context.flingy = FlingyRef::Bullet(b);
            self.context.bullet = b;
            let sprite = self.bullets[b].flingy.sprite;
            if sprite.is_some() {
                self.update_visibility_point(sprite);
                if self.step_sprite(sprite) != crate::sprite::SpriteStep::Alive {
                    self.bullets[b].flingy.sprite = Slot::NONE;
                }
            }
            self.step_bullet_frame(b);
        }
        // Both cleared after the walk. Left stale, the last bullet of
        // the frame would swap the next frame's unit `SpriteOverlay` to the halo trail when a
        // Goliath fired it (witnessed: `cv-f27400` 27447).
        self.context.flingy = FlingyRef::None;
        self.context.bullet = Slot::NONE;
    }

    /// `update_visibility_point`: a visible sprite's mask is the tile's visible
    /// bits.
    pub(crate) fn update_visibility_point(&mut self, sprite: Slot) {
        let s = &self.sprites[sprite];
        if s.flags & sprite_flags::HIDDEN != 0 {
            return;
        }
        let p = s.pos;
        if let Some(i) = self.world.tile_at(i32::from(p.x), i32::from(p.y)) {
            self.sprites[sprite].visibility = !(self.world.flags[i] as u8);
        }
    }

    /// `step_bullet_frame`.
    fn step_bullet_frame(&mut self, b: Slot) {
        match self.bullets[b].state {
            state::INIT => {
                if self.bullets[b].flingy.order_signal & 1 == 0 {
                    return;
                }
                self.bullets[b].flingy.order_signal &= !1;
                let behaviour = weapons::BULLET_TYPE[self.bullets[b].weapon.index()];
                self.bullet_leaves_init(b, behaviour);
            }
            state::MOVE => self.bullet_move(b),
            state::FOLLOW => self.bullet_follow(b),
            state::BOUNCE => self.bullet_bounce(b),
            state::PERSIST => self.bullet_persist(b),
            state::NEAR_TARGET => self.bullet_near_target(b),
            state::DYING => {
                if self.bullets[b].flingy.sprite.is_none() {
                    self.bullets.active.unlink(&mut self.bullets.links, b);
                    self.bullets.free.insert_second(&mut self.bullets.links, b);
                    self.bullets.count -= 1;
                }
            }
            _ => self.mark_inexact(Inexact::Unsupported("a bullet state")),
        }
    }

    /// A state change: state, and the target refreshed to its unit's position.
    fn set_bullet_state(&mut self, b: Slot, s: u8) {
        let t = self.bullets[b].target;
        let pos = match t.unit.get() {
            Some(u) if self.units[u].flingy.sprite.is_some() => self.unit_pos(u),
            _ => t.pos,
        };
        let r = &mut self.bullets[b];
        r.state = s;
        r.target.pos = pos;
    }

    /// `unit_set_iscript_animation` on a bullet's sprite, forced.
    fn bullet_animation(&mut self, b: Slot, anim: Animation) {
        let sprite = self.bullets[b].flingy.sprite;
        if sprite.is_some() {
            self.sprite_set_animation(sprite, anim, true);
        }
    }
}

impl crate::recopy::Recopy for Bullets {
    fn recopy(&mut self, src: &Self) {
        let Self {
            records,
            links,
            active,
            free,
            count,
            capacity,
            last_spawner,
            last_side,
        } = self;
        records.recopy(&src.records);
        links.recopy(&src.links);
        active.clone_from(&src.active);
        free.clone_from(&src.free);
        count.clone_from(&src.count);
        capacity.clone_from(&src.capacity);
        last_spawner.clone_from(&src.last_spawner);
        last_side.clone_from(&src.last_side);
    }
}

#[cfg(test)]
mod tests {
    use crate::game::FlingyRef;
    use crate::list::Slot;

    /// Witnessed on `cv-f27400` 27447: a stale Goliath missile would swap the next frame's
    /// `SpriteOverlay`.
    #[test]
    fn the_bullet_walk_leaves_no_context_bullet() {
        let mut g = crate::testkit::game();
        g.context.bullet = Slot::new(3);
        g.context.flingy = FlingyRef::Bullet(Slot::new(3));
        g.context.unit = Slot::new(5);
        g.step_bullets();
        assert!(g.context.bullet.is_none());
        assert_eq!(g.context.flingy, FlingyRef::None);
        assert_eq!(g.context.unit, Slot::new(5), "the unit stays as it was");
    }
}
