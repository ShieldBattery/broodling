//! Where a sprite's ended main image went (sprites spec 3.4).
//!
//! The game never reassigns a sprite's main image, so after it ends the pointer names a record
//! on the image free list, and later whatever image takes that record. The engine does not keep
//! the game's free-list order (`kernel.md` 4), but it does not need it: `End` puts the record at
//! the free list's second position (the head if the list was empty), and from there every
//! allocation (which takes the head) and every free (which goes in second) moves it by a rule
//! that needs only the record's position. So each dangling pointer is followed from its own
//! `End` on.
//!
//! That holds while every image allocation and free is synced. Fog sprites (sprites spec 8.2)
//! take and free image slots by the local player's vision, so once one may exist a followed
//! record is given up as [`MainRecord::Unknown`] at the next point where fog sprites change.

use super::{DrawParam, Image};
use crate::list::Slot;

/// The record behind a sprite's ended main image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MainRecord {
    /// On the image free list at `position` (1 is the head), holding the draw function and
    /// parameter of the image that last ended there. Freeing does not touch them.
    Free {
        position: u32,
        draw_function: u8,
        draw_param: DrawParam,
    },
    /// Taken by this live image.
    Taken(Slot),
    /// Not followed: imported without the free list, or fog sprites may have moved it.
    Unknown,
}

/// How many sprites are followed at once. A sprite is followed from its main image's `End` to
/// its last image's, a few frames for a dying unit: the most at once in the bench replays is 32,
/// in an eight-player game. A sprite beyond this is not followed, so a read of it is reported as
/// [`MainRecord::Unknown`] would be.
const CAPACITY: usize = 128;

/// The sprites whose main image ended, each with its record, in a fixed table: 12 bytes an entry,
/// inside the game, so stepping and copying never allocate.
#[derive(Clone, Debug)]
pub struct DanglingMains {
    entries: [(Slot, MainRecord); CAPACITY],
    len: usize,
}

impl Default for DanglingMains {
    fn default() -> Self {
        Self {
            entries: [(Slot::NONE, MainRecord::Unknown); CAPACITY],
            len: 0,
        }
    }
}

impl DanglingMains {
    fn live(&self) -> &[(Slot, MainRecord)] {
        &self.entries[..self.len]
    }

    fn live_mut(&mut self) -> &mut [(Slot, MainRecord)] {
        &mut self.entries[..self.len]
    }

    /// The record behind `sprite`'s main image, if it ended and is followed.
    pub fn get(&self, sprite: Slot) -> Option<MainRecord> {
        self.live()
            .iter()
            .find(|e| e.0 == sprite)
            .map(|&(_, record)| record)
    }

    /// Follow `sprite`'s main image from now on (replacing any earlier entry), if there is room.
    pub fn insert(&mut self, sprite: Slot, record: MainRecord) {
        self.remove(sprite);
        if self.len < CAPACITY {
            self.entries[self.len] = (sprite, record);
            self.len += 1;
        }
    }

    /// Stop following `sprite` (freed, or given a new main image).
    pub fn remove(&mut self, sprite: Slot) {
        if let Some(i) = self.live().iter().position(|e| e.0 == sprite) {
            self.len -= 1;
            self.entries[i] = self.entries[self.len];
        }
    }

    /// An image allocation took the free list's head, `new`.
    pub fn on_alloc(&mut self, new: Slot) {
        for (_, record) in self.live_mut() {
            if let MainRecord::Free { position, .. } = record {
                if *position == 1 {
                    *record = MainRecord::Taken(new);
                } else {
                    *position -= 1;
                }
            }
        }
    }

    /// `freed` (whose record is `image`) went in at the second position of a free list that
    /// held `free_before` images. Returns the record a main image ending here would leave.
    pub fn on_free(&mut self, freed: Slot, image: &Image, free_before: u32) -> MainRecord {
        let left = MainRecord::Free {
            position: if free_before == 0 { 1 } else { 2 },
            draw_function: image.draw_function,
            draw_param: image.draw_param,
        };
        for (_, record) in self.live_mut() {
            match record {
                MainRecord::Taken(o) if *o == freed => *record = left,
                MainRecord::Free { position, .. } if *position >= 2 => *position += 1,
                _ => {}
            }
        }
        left
    }

    /// Fog sprites may have taken (`from` 1) or freed (`from` 2) image slots: give up every
    /// record on the free list at `from` or later. A fog sprite's allocation can take any free
    /// record, its free moves only those behind the head, and neither touches a taken record.
    pub fn forget_free(&mut self, from: u32) {
        for (_, record) in self.live_mut() {
            if matches!(record, MainRecord::Free { position, .. } if *position >= from) {
                *record = MainRecord::Unknown;
            }
        }
    }
}

impl crate::recopy::Recopy for DanglingMains {
    /// Copies only the entries in use.
    fn recopy(&mut self, src: &Self) {
        self.entries[..src.len].copy_from_slice(src.live());
        self.len = src.len;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn free(position: u32) -> MainRecord {
        MainRecord::Free {
            position,
            draw_function: 7,
            draw_param: DrawParam::default(),
        }
    }

    #[test]
    fn the_record_is_taken_by_the_second_allocation_after_its_end() {
        let mut d = DanglingMains::default();
        let (sprite, main) = (Slot::new(1), Slot::new(9));
        let image = Image {
            draw_function: 7,
            ..Image::default()
        };
        let left = d.on_free(main, &image, 10);
        d.insert(sprite, left);
        assert_eq!(d.get(sprite), Some(free(2)));
        d.on_alloc(Slot::new(3));
        assert_eq!(d.get(sprite), Some(free(1)));
        // A free behind the head leaves the record at the head.
        d.on_free(Slot::new(4), &Image::default(), 10);
        assert_eq!(d.get(sprite), Some(free(1)));
        d.on_alloc(Slot::new(5));
        assert_eq!(d.get(sprite), Some(MainRecord::Taken(Slot::new(5))));
        // Its occupant ending puts it back in second place with the occupant's draw state.
        d.on_free(Slot::new(5), &Image::default(), 10);
        assert_eq!(
            d.get(sprite),
            Some(MainRecord::Free {
                position: 2,
                draw_function: 0,
                draw_param: DrawParam::default()
            })
        );
    }

    #[test]
    fn frees_before_the_next_allocation_push_the_record_back() {
        let mut d = DanglingMains::default();
        for i in 0..=CAPACITY {
            d.insert(Slot::new(i), free(2));
        }
        // Past the table's room a sprite is not followed; removing one makes room again.
        assert_eq!(d.get(Slot::new(CAPACITY)), None);
        d.remove(Slot::new(0));
        assert_eq!(d.get(Slot::new(CAPACITY - 1)), Some(free(2)));
        d.insert(Slot::new(CAPACITY), free(3));
        assert_eq!(d.get(Slot::new(CAPACITY)), Some(free(3)));
        let mut d = DanglingMains::default();
        let sprite = Slot::new(1);
        let left = d.on_free(Slot::new(9), &Image::default(), 10);
        d.insert(sprite, left);
        d.on_free(Slot::new(4), &Image::default(), 10);
        d.on_free(Slot::new(6), &Image::default(), 10);
        assert!(matches!(
            d.get(sprite),
            Some(MainRecord::Free { position: 4, .. })
        ));
        // Into an empty free list the record becomes the head.
        let left = d.on_free(Slot::new(9), &Image::default(), 0);
        assert!(matches!(left, MainRecord::Free { position: 1, .. }));
    }
}
