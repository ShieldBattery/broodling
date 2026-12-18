//! `Game::export`: the [`StateImage`] of a game, the inverse of `Game::import`.
//!
//! Sprites are described in a canonical order (each unit's sprite and pylon aura by unit slot,
//! then each bullet's by bullet slot, then the lone sprites in list order, then any other live
//! sprite), so two games in the same state export equal descriptions even when their sprite
//! slots differ.

use super::{
    BulletsImage, EndedMain, FinderImage, SpriteImage, StateImage, TilesImage, UnitImage,
    UnitListsImage,
};
use crate::game::Game;
use crate::list::{Link, List, Slot};
use crate::sprite::MainRecord;

/// Sprite arena slots in description order, with the reverse map.
struct SpriteOrder {
    order: Vec<Slot>,
    index: Vec<Option<usize>>,
}

impl SpriteOrder {
    fn add(&mut self, slot: Slot) {
        if let Some(i) = slot.get().map(Slot::index)
            && self.index[i].is_none()
        {
            self.index[i] = Some(self.order.len());
            self.order.push(slot);
        }
    }

    /// The description index of a sprite slot, as a slot.
    fn of(&self, slot: Slot) -> Slot {
        slot.get()
            .and_then(|s| self.index[s.index()])
            .map_or(Slot::NONE, Slot::new)
    }
}

fn walk(list: List, links: &[Link]) -> Vec<Slot> {
    list.iter(links).collect()
}

impl Game {
    /// Describe this game's state.
    pub fn export(&self) -> StateImage {
        let u = &self.units;
        let cap = u.pool.capacity() as usize;
        let mut sprites = SpriteOrder {
            order: Vec::new(),
            index: vec![None; self.limits().sprites as usize],
        };
        // The use counter wraps to 0 on a slot's 32nd unit, so a slot that has held one is told
        // by its record too. A busy slot gets there: a freed slot goes second on the free list.
        let blank = crate::unit::Unit::default();
        let used: Vec<Slot> = (0..cap)
            .map(Slot::new)
            .filter(|&s| u.pool.counter(s) != 0 || u[s] != blank)
            .collect();
        for &s in &used {
            sprites.add(u[s].flingy.sprite);
            sprites.add(self.pylons.auras[s.index()]);
        }
        let b = &self.bullets;
        let mut bullet_slots: Vec<Slot> = walk(b.active, &b.links);
        let free_bullets = walk(b.free, &b.links);
        bullet_slots.sort_by_key(|s| s.index());
        for &s in &bullet_slots {
            sprites.add(b[s].flingy.sprite);
        }
        let lone: Vec<Slot> = self.lone_sprites().collect();
        for &s in &lone {
            sprites.add(s);
        }
        for (s, _) in self.sprites.iter_live() {
            sprites.add(s);
        }
        let units = used
            .iter()
            .map(|&s| {
                let mut unit = u[s].clone();
                let bs = u.body_state[s.index()];
                if crate::unit::is_parked_body(bs) {
                    crate::unit::apply_parked_dt_to_copy(&mut unit, bs, u.deep_dt_for(s));
                }
                unit.flingy.sprite = sprites.of(unit.flingy.sprite);
                unit.nuke_dot = sprites.of(unit.nuke_dot);
                unit.order_queue = List::EMPTY;
                unit.hangar_inside = List::EMPTY;
                unit.hangar_outside = List::EMPTY;
                let hangar = (
                    walk(u[s].hangar_inside, &u.hangar_links),
                    walk(u[s].hangar_outside, &u.hangar_links),
                );
                UnitImage {
                    slot: s,
                    use_counter: u.pool.counter(s),
                    pylon_aura: sprites.of(self.pylons.auras[s.index()]),
                    unit,
                    queue: self.order_queue(s).collect(),
                    hangar,
                }
            })
            .collect();
        let sprite_images = sprites
            .order
            .iter()
            .map(|&s| {
                let images: Vec<Slot> = self.sprite_images(s).collect();
                let record = self.sprites[s];
                // A record taken by one of the sprite's own images reads as that image, as
                // the game's dump shows it.
                let record_main = match self.ended_main_record(s) {
                    None => record.main_image,
                    Some(MainRecord::Taken(o)) if self.images[o].parent == s => o,
                    Some(_) => Slot::NONE,
                };
                let main = images.iter().position(|&i| i == record_main);
                let mut sprite = record;
                sprite.images = List::EMPTY;
                sprite.main_image = Slot::NONE;
                sprite.main_image_ended = false;
                let ended = match self.ended_main_record(s) {
                    _ if main.is_some() => EndedMain::Unknown,
                    Some(MainRecord::Free {
                        position,
                        draw_function,
                        draw_param,
                    }) => EndedMain::Free {
                        position,
                        draw_function,
                        draw_param,
                    },
                    Some(MainRecord::Taken(o)) => {
                        let parent = self.images[o].parent;
                        let image = self.sprite_images(parent).position(|i| i == o);
                        EndedMain::Taken {
                            sprite: sprites.of(parent).index(),
                            image: image.expect("a taken record is a live image"),
                        }
                    }
                    Some(MainRecord::Unknown) | None => EndedMain::Unknown,
                };
                SpriteImage {
                    sprite,
                    images: images
                        .iter()
                        .map(|&i| {
                            let mut image = self.image(i);
                            image.parent = Slot::NONE;
                            image
                        })
                        .collect(),
                    main,
                    ended,
                }
            })
            .collect();
        let mut records: Vec<_> = bullet_slots.iter().chain(&free_bullets).copied().collect();
        records.sort_by_key(|s| s.index());
        let bullets = BulletsImage {
            records: records
                .iter()
                .map(|&s| {
                    let mut bullet = b[s];
                    bullet.flingy.sprite = sprites.of(bullet.flingy.sprite);
                    (s, bullet)
                })
                .collect(),
            active: walk(b.active, &b.links),
            free: free_bullets,
            last_spawner: b.last_spawner,
            last_side: b.last_side,
        };
        let f = &self.finder;
        let finder = FinderImage {
            x: f.x_entries().collect(),
            y: f.y_entries().collect(),
            indices: (0..cap)
                .map(Slot::new)
                .filter_map(|s| f.edge_indices(s).map(|i| (s, i)))
                .collect(),
        };
        let w = &self.world;
        StateImage {
            frame: self.frame,
            rng_seed: self.rng.seed(),
            rng_draws: (self.rng.draws(), self.rng.source_draws()),
            game_seed: self.game_seed,
            countdowns: self.countdowns,
            units,
            lists: UnitListsImage {
                active: walk(u.active, &u.links),
                hidden: walk(u.hidden, &u.links),
                dying: walk(u.dying, &u.links),
                revealers: walk(u.revealers, &u.links),
                free: walk(*u.pool.free_list(), &u.links),
                players: core::array::from_fn(|p| walk(u.players[p], &u.player_links)),
                invisible: walk(u.invisible, &u.invisible_links),
                pylons: walk(self.pylons.list, &self.pylons.links),
            },
            sprites: sprite_images,
            lone_sprites: lone.iter().map(|&s| sprites.of(s).index()).collect(),
            bullets,
            paths: self.paths.clone(),
            finder,
            tiles: TilesImage {
                flags: w.tile_flags(),
                tile_ids: w.tile_ids.to_vec(),
                creep_originals: w.creep_originals.to_vec(),
            },
            players: self.players.clone(),
            selections: self.selections.clone(),
            triggers: self.triggers.clone(),
            scripts: self.scripts.clone(),
            ai: self.ai.as_deref().cloned(),
            repulse: self.repulse.cells().to_vec(),
            receding: {
                let r = &w.receding;
                (
                    core::array::from_fn(|n| r.list(n).collect()),
                    r.recede_timer,
                    r.retry_timer,
                )
            },
            lurker_ring: {
                let (rows, row, fill) = self.lurker_ring.parts();
                (*rows, row, fill)
            },
            start_locations: self.start_locations,
            pylon_refresh: self.pylon_refresh,
            fog_sprites_possible: self.fog_sprites_possible,
            pathing_exempt: self.pathing_exempt,
            context: self.context,
            shared_control: self.shared_control,
            live: self.live,
            held: self.held.clone(),
        }
    }
}

/// FNV-1a over everything written to it.
struct Fnv(u64);

impl core::fmt::Write for Fnv {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for b in s.bytes() {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
        Ok(())
    }
}

impl Game {
    /// A digest of the whole exported state ([`Self::export`]) and the frame: equal games give
    /// equal digests, and it depends on nothing but the state (no addresses, no hash seeds).
    /// Costs an export and its formatting, so it is for checks, not for every step.
    ///
    /// It hashes the export's derived `Debug` text, which holds only field and type names and
    /// integers in decimal, so it is the same on every platform: no byte order, pointer width or
    /// layout reaches it. It changes with a field's name or order, and would with std's struct,
    /// list and `Option` forms, which the test below pins along with that character set (no
    /// float, string or pointer, whose formatting std does not fix).
    pub fn digest(&self) -> u64 {
        use core::fmt::Write as _;
        let mut h = Fnv(0xcbf2_9ce4_8422_2325);
        let _ = write!(h, "{} {:?}", self.frame, self.export());
        h.0
    }
}

#[cfg(test)]
mod tests {
    use super::Fnv;
    use core::fmt::Write as _;

    #[test]
    fn the_digest_hashes_only_names_and_integers_in_fixed_forms() {
        let mut g = crate::testkit::island_game();
        crate::testkit::ai_unit(&mut g, 0x00, 400, 400);
        for _ in 0..30 {
            g.step_frame(&[]);
        }
        let text = format!("{:?}", g.export());
        let odd: String = text
            .chars()
            .filter(|c| !c.is_ascii_alphanumeric() && !" (),-:[]_{}".contains(*c))
            .collect();
        assert!(odd.is_empty(), "the export's text holds {odd:?}");

        // The forms the text is made of: tuple and named structs, unit and struct variants,
        // `Option`, arrays, lists, tuples, signed integers and `bool`.
        use crate::import::EndedMain;
        use crate::list::Slot;
        let forms = (
            -1i8,
            Slot::new(3),
            None::<u16>,
            [crate::geom::Point::new(-6, 7)],
            vec![(true, EndedMain::Unknown)],
            Some(EndedMain::Taken {
                sprite: 1,
                image: 2,
            }),
        );
        assert_eq!(
            format!("{forms:?}"),
            "(-1, Slot(3), None, [Point { x: -6, y: 7 }], [(true, Unknown)], \
             Some(Taken { sprite: 1, image: 2 }))"
        );
        // FNV-1a's published 64-bit value for "a".
        let mut h = Fnv(0xcbf2_9ce4_8422_2325);
        let _ = write!(h, "a");
        assert_eq!(h.0, 0xaf63_dc4c_8601_ec8c);
    }
}
