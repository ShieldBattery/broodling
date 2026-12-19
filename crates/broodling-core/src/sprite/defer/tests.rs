use super::*;
use proptest::prelude::*;

// Two independent periodic scripts: the main alternates frames, while the other image
// overwrites its frame and orientation from the main image on every run.
fn check(walks: u32, main_wait: u8, other_wait: u8, main_first: bool) {
    let instrs = [
        Instr::PlayFrame(17),
        Instr::Wait(2),
        Instr::PlayFrame(34),
        Instr::Wait(3),
        Instr::Goto(0),
        Instr::EngineSet(0),
        Instr::Wait(1),
        Instr::EngineFrame(9),
        Instr::Wait(2),
        Instr::Goto(5),
    ];
    let runs = DrawRuns::build(&instrs);
    let replay = Replay::new(&runs, &instrs, 0);
    assert!(runs.entry(5).overwrites());
    let mut main = Image::default();
    main.iscript.wait = main_wait;
    main.direction = 3;
    main.frame = 3;
    main.flags = image_flags::FLIPPED;
    let mut other = Image::default();
    other.iscript.pos = 5;
    other.iscript.wait = other_wait;
    let mut expected_main = main;
    let mut expected_other = other;
    for _ in 0..walks {
        if main_first {
            eager_main(&mut expected_main);
            eager_other(&mut expected_other, &expected_main);
        } else {
            eager_other(&mut expected_other, &expected_main);
            eager_main(&mut expected_main);
        }
    }
    let before = main;
    replay.alone(&mut main, walks);
    assert_eq!(main, expected_main);
    // A read replays from scratch. Waking the sprite can reuse the advanced main image.
    if walks > u32::from(other_wait) {
        for after in [None, Some(&main)] {
            let mut actual = other;
            replay.replay_overwrites(&mut actual, &before, after, main_first, walks);
            assert_eq!(
                actual, expected_other,
                "walks={walks}, main_first={main_first}"
            );
        }
    }
}

fn eager_main(image: &mut Image) {
    if image.iscript.wait > 0 {
        image.iscript.wait -= 1;
        return;
    }
    let (frame, next, wait) = match image.iscript.pos {
        0 | 5 => (17, 2, 1),
        2 => (34, 4, 2),
        4 => (17, 2, 1),
        pos => panic!("unexpected main position {pos}"),
    };
    image.frameset = frame;
    image.frame = frame + u16::from(image.direction);
    image.iscript.pos = next;
    image.iscript.wait = wait;
}

fn eager_other(image: &mut Image, main: &Image) {
    if image.iscript.wait > 0 {
        image.iscript.wait -= 1;
        return;
    }
    let (frame, next, wait) = match image.iscript.pos {
        5 | 9 => (main.frameset, 7, 0),
        7 => (9, 9, 1),
        pos => panic!("unexpected other position {pos}"),
    };
    image.frameset = frame;
    image.direction = main.direction;
    image.flags = (image.flags & !image_flags::FLIPPED) | (main.flags & image_flags::FLIPPED);
    image.frame = frame + u16::from(image.direction);
    image.iscript.pos = next;
    image.iscript.wait = wait;
}

#[test]
fn overwrite_replay_matches_each_eager_walk_small_scope() {
    for walks in 0..=30 {
        for main_wait in 0..=3 {
            for other_wait in 0..=3 {
                for main_first in [false, true] {
                    check(walks, main_wait, other_wait, main_first);
                }
            }
        }
    }
}

proptest! {
    #[test]
    fn overwrite_replay_matches_each_eager_walk_long(
        walks in 0u32..4096,
        main_wait in 0u8..16,
        other_wait in 0u8..16,
        main_first in any::<bool>(),
    ) {
        check(walks, main_wait, other_wait, main_first);
    }
}
