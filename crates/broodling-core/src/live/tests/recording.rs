//! A client's replay, grouped by the frames on which commands ran (live-play.md 2).

use super::*;
use proptest::prelude::*;
use std::cell::RefCell;

#[derive(Clone, Copy, Debug)]
enum Input {
    Pause,
    Resume,
    Ping,
    Stops(u8),
    Idle,
}

impl Input {
    fn bytes(self) -> Vec<u8> {
        match self {
            Self::Pause => vec![0x10],
            Self::Resume => vec![0x11],
            Self::Ping => vec![0x58, 4, 0, 5, 0],
            Self::Stops(n) => [0x1a, 0].repeat(n.into()),
            Self::Idle => vec![0x05],
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Op {
    Chat(u8),
    Turn([Input; 2]),
    Save,
    Restore,
}

#[derive(Clone, Default)]
struct Model {
    frame: u32,
    turns: u32,
    paused: bool,
    pauses_used: [u8; 2],
    records: Vec<(u32, Vec<u8>)>,
}

impl Model {
    fn record(&mut self, storm: u8, cmd: &[u8]) {
        if let Some((frame, bytes)) = self.records.last_mut()
            && *frame == self.frame
            && bytes.len() + 1 + cmd.len() <= 254
        {
            bytes.push(storm);
            bytes.extend_from_slice(cmd);
        } else {
            self.records
                .push((self.frame, [&[storm][..], cmd].concat()));
        }
    }

    fn turn(&mut self, inputs: [Input; 2], prelude: u32, duration: u32) {
        for i in [1, 0] {
            match inputs[i] {
                Input::Pause if !self.paused && self.pauses_used[i] < 3 => {
                    self.pauses_used[i] += 1;
                    self.paused = true;
                }
                Input::Resume => self.paused = false,
                Input::Ping => self.record(i as u8, &inputs[i].bytes()),
                Input::Stops(n) => {
                    for _ in 0..n {
                        self.record(i as u8, &[0x1a, 0]);
                    }
                }
                Input::Idle | Input::Pause => {}
            }
        }
        // The fractional part carries through pauses. The lockstep prelude takes no time.
        let elapsed = |n: u32| (n.saturating_sub(prelude) * duration).div_ceil(1000);
        if !self.paused {
            self.frame += elapsed(self.turns + 1) - elapsed(self.turns);
        }
        self.turns += 1;
    }
}

fn check(g: &mut LiveGame, snap: &mut LiveSnapshot, ops: &[Op], prelude: u32, duration: u32) {
    let mut model = Model::default();
    let mut saved = None;
    for &op in ops {
        let first = model.records.len().saturating_sub(1);
        match op {
            Op::Chat(storm) => {
                let mut chat = [0; 82];
                chat[..3].copy_from_slice(&[0x5c, storm, b'a']);
                g.inject(storm, &chat);
                model.record(storm, &chat);
            }
            Op::Turn(inputs) => {
                let [a, b] = inputs.map(Input::bytes);
                g.step_turn(&[], &[turn(0, &a), turn(1, &b)]);
                model.turn(inputs, prelude, duration);
            }
            Op::Save => {
                g.snapshot(snap);
                saved = Some(model.clone());
                continue;
            }
            Op::Restore => {
                let Some(old) = &saved else { continue };
                g.restore(snap);
                model.clone_from(old);
                assert!(g.replay_records().is_empty());
            }
        }
        assert_eq!(g.game().frame, model.frame);
        assert_eq!(g.paused(), model.paused);
        let open = model.records.last().map(|(f, b)| (*f, b.as_slice()));
        assert_eq!(g.replay_open_record(), open);
        if !matches!(op, Op::Restore) {
            let mut closed = Vec::new();
            for (frame, bytes) in &model.records[first..model.records.len().saturating_sub(1)] {
                closed.extend_from_slice(&frame.to_le_bytes());
                closed.push(bytes.len() as u8);
                closed.extend_from_slice(bytes);
            }
            assert_eq!(g.replay_records(), closed);
        }
    }
}

#[test]
fn replay_batches_follow_the_simulation_clock() {
    let input = prop_oneof![
        Just(Input::Pause),
        Just(Input::Resume),
        Just(Input::Idle),
        Just(Input::Ping),
        (1u8..=26).prop_map(Input::Stops),
    ];
    let op = prop_oneof![
        6 => prop::array::uniform2(input).prop_map(Op::Turn),
        3 => (0u8..=1).prop_map(Op::Chat),
        1 => Just(Op::Save),
        1 => Just(Op::Restore),
    ];
    for (netcode, prelude, duration) in [(Netcode::Lockstep, 1, 1190), (Netcode::Rollback, 0, 1000)]
    {
        // An empty melee map would eliminate both players and take away their pauses.
        let mut setup = setup(2);
        setup.template.victory_condition = crate::setup::victory::MAP_DEFAULT;
        let g = LiveGame::start(
            &setup,
            TurnTiming {
                turn_duration: duration,
            },
            netcode,
        )
        .unwrap();
        let start = g.snapshot_buffer();
        let snap = RefCell::new(g.snapshot_buffer());
        let g = RefCell::new(g);
        let run = |ops: &[Op]| {
            let mut g = g.borrow_mut();
            g.restore(&start);
            check(&mut g, &mut snap.borrow_mut(), ops, prelude, duration);
        };
        // Three chats take 249 bytes. A ping (six more) must start another record.
        for n in 0..=3 {
            for last in [Input::Idle, Input::Ping, Input::Stops(1), Input::Stops(2)] {
                let mut ops = vec![Op::Chat(0); n];
                ops.extend([
                    Op::Save,
                    Op::Turn([last, Input::Pause]),
                    Op::Restore,
                    Op::Turn([Input::Resume, last]),
                ]);
                run(&ops);
            }
        }
        proptest!(|(ops in prop::collection::vec(op.clone(), 5..=24))| run(&ops));
    }
}
