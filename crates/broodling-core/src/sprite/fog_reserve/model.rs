//! Keep a record for every landing, including the ones too small to count today.

use super::FogReserve;
use proptest::prelude::*;

#[derive(Clone, Copy, Debug)]
enum Event {
    Link(u16),
    End,
    ToggleLanding,
    Reuse,
}

#[derive(Default)]
struct Sprite {
    images: u32,
    peak: u32,
    landing: Option<usize>,
}

fn check(limit: usize, events: &[(usize, Event)]) {
    let mut reserve = FogReserve::new(limit as u32, 3);
    let mut sprites = [Sprite::default(), Sprite::default(), Sprite::default()];
    let mut copies = Vec::new();
    for &(slot, event) in events {
        let sprite = &mut sprites[slot];
        match event {
            Event::Link(n) => {
                for _ in 0..n {
                    reserve.image_linked(slot);
                }
                sprite.images += u32::from(n);
                sprite.peak = sprite.peak.max(sprite.images);
            }
            Event::End if sprite.images > 0 => {
                reserve.image_ended(slot);
                sprite.images -= 1;
            }
            Event::End => continue,
            Event::ToggleLanding if sprite.landing.is_some() => {
                reserve.lifted(slot);
                sprite.landing = None;
            }
            Event::ToggleLanding => {
                reserve.landed(Some(slot));
                sprite.landing = Some(copies.len());
                copies.push(sprite.peak);
            }
            Event::Reuse => {
                reserve.sprite_created(slot);
                *sprite = Sprite::default();
            }
        }
        if let Some(i) = sprite.landing {
            copies[i] = sprite.peak;
        }
        let mut sorted = copies.clone();
        sorted.sort_unstable();
        let sum: u32 = sorted.iter().rev().take(limit).sum();
        assert_eq!(reserve.sprites() as usize, copies.len().min(limit));
        assert_eq!(reserve.images(), sum, "limit={limit}, copies={copies:?}");
    }
}

#[test]
fn short_landing_histories() {
    use Event::*;
    let ops = [
        (0, Link(1)),
        (0, ToggleLanding),
        (1, Link(2)),
        (1, ToggleLanding),
        (0, Reuse),
    ];
    for limit in 0..=2 {
        for a in ops {
            for b in ops {
                for c in ops {
                    for d in ops {
                        check(limit, &[a, b, c, d]);
                    }
                }
            }
        }
    }
}

proptest! {
    #[test]
    fn reserve_matches_all_landings(
        limit in 0usize..=5,
        events in prop::collection::vec((0usize..3, prop_oneof![
            4 => (1u16..=5).prop_map(Event::Link),
            1 => (253u16..=257).prop_map(Event::Link),
            2 => Just(Event::End),
            4 => Just(Event::ToggleLanding),
            1 => Just(Event::Reuse),
        ]), 1..50),
    ) {
        check(limit, &events);
    }
}
