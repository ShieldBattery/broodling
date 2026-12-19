//! The sprite and image slots a viewer's fog sprites could be holding (sprites spec 8.2).
//!
//! Fog sprites take slots from the shared sprite and image pools by the local player's vision,
//! and ShieldBattery's `startingFog` setting makes one for every neutral landed building at the
//! start; the engine holds none. A client holding them fails a creation that many slots before
//! the engine would, so a creation that leaves fewer free slots than a client could be holding
//! is viewer-dependent and is reported as the pool running out.
//!
//! The bound, kept as the game goes:
//! - **Fog sprites possible.** Each landed building, trap or door can hold one fog sprite per
//!   landing, which outlives it until its place is seen again: one possible fog sprite per
//!   creation or landing of such a unit. A viewer holds at most the fog pool's records of them.
//! - **Their images.** A fog sprite clones its building's images as they are when it is fogged
//!   (bars and selection circles aside, which the engine does not hold). Each sprite keeps the
//!   most images it has held since it was created (its mark). A possible fog sprite counts its
//!   sprite's mark, rising with it while the building stays landed and frozen once it lifts or
//!   dies, since a frozen copy keeps what it had.
//! - **The reserve** is as many sprites as the fog pool has records (or fewer possible ones), and
//!   the images of that many of the largest marks.
//!
//! Per creation the test is one compare; per image linked or ended, one counter and one compare.
//! Only a landing or a rise of a mark can change the sum. Every array is sized once.

/// The slots held in reserve for fog sprites.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FogReserve {
    /// One mark per fog pool record, largest first, padded with zeros.
    largest: Box<[u16]>,
    /// Possible fog sprites, capped by the pool size.
    sprites: u32,
    /// The sum of `largest`.
    images: u32,
    /// Per sprite slot: images now in its list. The whole image pool fits in u16.
    count: Box<[u16]>,
    /// Per sprite slot: the most images it has held since it was created.
    mark: Box<[u16]>,
    /// Per sprite slot: its unit is landed, so its possible fog sprite rises with its mark.
    landed: Box<[bool]>,
}

impl Default for FogReserve {
    fn default() -> Self {
        Self::new(0, 0)
    }
}

impl FogReserve {
    /// Nothing reserved yet, with a fog pool of `limit` records, for a sprite pool of `sprites`.
    pub fn new(limit: u32, sprites: u32) -> Self {
        let n = sprites as usize;
        Self {
            largest: vec![0; limit as usize].into_boxed_slice(),
            sprites: 0,
            images: 0,
            count: vec![0; n].into_boxed_slice(),
            mark: vec![0; n].into_boxed_slice(),
            landed: vec![false; n].into_boxed_slice(),
        }
    }

    /// Marks never fall. A rise replaces the old mark if it was among the largest,
    /// otherwise it can only displace the smallest one kept. Ties are interchangeable.
    fn raise(&mut self, old: u16, new: u16) {
        let Some(&smallest) = self.largest.last() else {
            return;
        };
        if new <= smallest {
            return;
        }
        let displaced = old.max(smallest);
        let remove = self.largest.partition_point(|&m| m > displaced);
        let insert = self.largest[..remove].partition_point(|&m| m >= new);
        self.largest.copy_within(insert..remove, insert + 1);
        self.largest[insert] = new;
        self.images += u32::from(new - displaced);
    }

    /// A sprite was created: no images yet and no mark.
    pub fn sprite_created(&mut self, sprite: usize) {
        self.count[sprite] = 0;
        self.mark[sprite] = 0;
        self.landed[sprite] = false;
    }

    /// An image joined `sprite`'s list.
    pub fn image_linked(&mut self, sprite: usize) {
        let c = self.count[sprite].saturating_add(1);
        self.count[sprite] = c;
        let old = self.mark[sprite];
        if c > old {
            self.mark[sprite] = c;
            if self.landed[sprite] {
                self.raise(old, c);
            }
        }
    }

    /// An image left `sprite`'s list.
    pub fn image_ended(&mut self, sprite: usize) {
        self.count[sprite] = self.count[sprite].saturating_sub(1);
    }

    /// A unit was created as, or landed as, a landed building, trap or door with `sprite`: one
    /// more fog sprite it could leave, with as many images as the sprite's mark.
    pub fn landed(&mut self, sprite: Option<usize>) {
        self.sprites = (self.sprites + 1).min(self.largest.len() as u32);
        let m = sprite.map_or(0, |s| {
            self.landed[s] = true;
            self.mark[s]
        });
        self.raise(0, m);
    }

    /// `sprite`'s unit lifted off: its possible fog sprite keeps the mark it has.
    pub fn lifted(&mut self, sprite: usize) {
        self.landed[sprite] = false;
    }

    /// Sprite slots a viewer's fog sprites could hold.
    pub fn sprites(&self) -> u32 {
        self.sprites
    }

    /// Image slots a viewer's fog sprites could hold.
    pub const fn images(&self) -> u32 {
        self.images
    }
}

impl crate::recopy::Recopy for FogReserve {
    fn recopy(&mut self, src: &Self) {
        self.largest.recopy(&src.largest);
        self.sprites = src.sprites;
        self.images = src.images;
        self.count.recopy(&src.count);
        self.mark.recopy(&src.mark);
        self.landed.recopy(&src.landed);
    }
}

#[cfg(test)]
mod model;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reserve_is_the_largest_marks_the_fog_pool_can_hold() {
        let mut r = FogReserve::new(2, 4);
        r.sprite_created(0);
        r.image_linked(0);
        r.image_linked(0);
        assert_eq!((r.sprites(), r.images()), (0, 0));
        r.landed(Some(0));
        assert_eq!((r.sprites(), r.images()), (1, 2));
        // An overlay while landed rises the mark; dropping it gives nothing back.
        r.image_linked(0);
        r.image_ended(0);
        assert_eq!(r.images(), 3);
        // Lifted, the possible fog sprite keeps 3; landed again with a mark of 4, another.
        r.lifted(0);
        r.image_linked(0);
        r.image_linked(0);
        assert_eq!(r.images(), 3);
        r.landed(Some(0));
        assert_eq!((r.sprites(), r.images()), (2, 7));
        // A third possible fog sprite of 2 images: the pool holds two, the largest two count.
        r.sprite_created(1);
        r.image_linked(1);
        r.image_linked(1);
        r.landed(Some(1));
        assert_eq!((r.sprites(), r.images()), (2, 7));
    }
}
