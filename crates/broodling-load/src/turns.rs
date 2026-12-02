//! A replay's commands as the turn stream that produced them (`docs/spec/live-play.md` 2), for
//! driving [`broodling_core::live::LiveGame`] from a recorded game.
//!
//! A client records each command as it runs, tagged with the frame counter of that moment, so a
//! replay batch tagged F holds, in order: chat the recording client injected before the step's
//! turns, the departures applied at the step that ran while the counter read F (each a 0x57 under
//! the leaver's storm id), then each slot's turn, storm ids 7 down to 0. Inverting that gives one
//! network step per frame, which is ShieldBattery's timing (turn rate 24 at Fastest). A replay
//! does not record empty turns, keep-alives, sync or pauses, so the stream has none: it is a turn
//! stream that produces the replay, not necessarily the one the game had.

use broodling_core::command::command_length;
use broodling_core::live::{DROPPED, Leave};

/// One frame's network step.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReplayStep {
    /// Chat (0x5C) the recording client ran before the step's turns: `(storm id, command)`.
    pub injected: Vec<(u8, Vec<u8>)>,
    pub leaves: Vec<Leave>,
    /// Each slot's turn, `(storm id, commands)`, storm ids descending.
    pub turns: Vec<(u8, Vec<u8>)>,
}

/// The departure reason a recorded 0x57 holds the low byte of: 6 is a drop (0x40000006), 3
/// Storm's default "left", any other byte the 0x400000xx reason it came from.
pub fn leave_reason(byte: u8) -> u32 {
    match byte {
        6 => DROPPED,
        3 => 3,
        b => 0x4000_0000 | u32::from(b),
    }
}

/// The steps by frame (index = frame; frames past the last batch have none), and every place the
/// batches break the rule, which a replay a live client recorded never does.
pub fn replay_turns(raw: &[u8]) -> Result<(Vec<ReplayStep>, Vec<String>), String> {
    let mut steps: Vec<ReplayStep> = Vec::new();
    let mut broken = Vec::new();
    // The batch being read: its frame, whether a turn command was seen, the last storm id.
    let mut last: Option<(u32, bool, u8)> = None;
    let mut at = 0;
    while at + 5 <= raw.len() {
        let frame = u32::from_le_bytes([raw[at], raw[at + 1], raw[at + 2], raw[at + 3]]);
        let size = usize::from(raw[at + 4]);
        let block = raw
            .get(at + 5..at + 5 + size)
            .ok_or(format!("the record at byte {at} is truncated"))?;
        let f = frame as usize;
        if steps.len() <= f {
            steps.resize_with(f + 1, ReplayStep::default);
        }
        let step = &mut steps[f];
        let mut pos = 0;
        while pos < block.len() {
            let storm = block[pos];
            let id = *block
                .get(pos + 1)
                .ok_or(format!("frame {frame}: a record ends in a storm id"))?;
            let len = command_length(id, block.get(pos + 2).copied())
                .ok_or(format!("frame {frame}: unknown command {id:#04x}"))?;
            let cmd = block.get(pos + 1..pos + 1 + len).ok_or(format!(
                "frame {frame}: command {id:#04x} overruns its record"
            ))?;
            pos += 1 + len;
            let (in_turns, prev) = match last {
                Some((lf, t, s)) if lf == frame => (t, Some(s)),
                _ => (false, None),
            };
            if id == 0x5c && !in_turns && step.leaves.is_empty() {
                step.injected.push((storm, cmd.to_vec()));
                continue;
            }
            if id == 0x57 && !in_turns {
                let reason = leave_reason(cmd.get(1).copied().unwrap_or(0));
                step.leaves.push(Leave {
                    slot: storm,
                    reason,
                });
                last = Some((frame, false, storm));
                continue;
            }
            match (in_turns, prev) {
                (true, Some(p)) if storm > p => {
                    broken.push(format!("frame {frame}: storm id {storm} after {p}"));
                }
                _ => {}
            }
            match step.turns.last_mut() {
                Some((s, bytes)) if *s == storm => bytes.extend_from_slice(cmd),
                _ => step.turns.push((storm, cmd.to_vec())),
            }
            last = Some((frame, true, storm));
        }
        at += 5 + size;
    }
    Ok((steps, broken))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_batch_inverts_into_chat_leaves_and_turns() {
        // Frame 3: chat from 1, storm 2 leaves (left), then turns of storm 1 and 0.
        let mut raw = Vec::new();
        let mut chat = vec![0x5c, 0x01];
        chat.resize(0x52, 0);
        let mut content = vec![1];
        content.extend_from_slice(&chat);
        content.extend_from_slice(&[2, 0x57, 3, 1, 0x1a, 0, 1, 0x36, 0, 0x2b, 1]);
        raw.extend_from_slice(&3u32.to_le_bytes());
        raw.push(content.len() as u8);
        raw.extend_from_slice(&content);
        let (steps, broken) = replay_turns(&raw).unwrap();
        assert!(broken.is_empty());
        let s = &steps[3];
        assert_eq!(s.injected, vec![(1, chat)]);
        assert_eq!(s.leaves, vec![Leave { slot: 2, reason: 3 }]);
        assert_eq!(s.turns, vec![(1, vec![0x1a, 0, 0x36]), (0, vec![0x2b, 1])]);
    }

    #[test]
    fn ascending_storm_ids_break_the_rule() {
        let raw = [5, 0, 0, 0, 6, 0, 0x36, 1, 0x36, 2, 0x36];
        let (_, broken) = replay_turns(&raw).unwrap();
        assert_eq!(broken.len(), 2);
    }
}
