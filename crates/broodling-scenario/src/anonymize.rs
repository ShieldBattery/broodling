//! A replay with what names its players taken out, for a game that is to be published: the
//! names of its human players and of whoever made the game, the game's name, the text of every
//! chat message, and ShieldBattery's id of the game and of each user.
//!
//! What plays the game is kept as it is: the seed, the settings, the map and every command. A
//! chat message keeps its place and length in the command section and loses only its text, so
//! every command batch is the size it was.

use crate::container::StoredReplay;
use broodling_core::command::command_length;

/// The header's game name, and within it SC:R's speed tag (`#X1` to `#X5`), which sets how a
/// game's trigger waits count down and is kept.
const GAME_NAME: core::ops::Range<usize> = 0x18..0x30;
/// The header's name of the player who made the game.
const CREATOR: core::ops::Range<usize> = 0x48..0x60;
/// The header's twelve player slots: 0x24 bytes each, the type at +8 and the name from +11.
const SLOTS: usize = 0xa1;
const SLOT_SIZE: usize = 0x24;
const SLOT_TYPE: usize = 8;
const SLOT_NAME: usize = 11;
const COMPUTER: u8 = 1;
/// The names block: twelve names of 0x60 bytes, in slot order.
const LONG_NAME_SIZE: usize = 0x60;
/// Chat: the id, the sender, then the text to the command's end.
const CHAT: u8 = 0x5c;
const CHAT_TEXT: usize = 2;
/// ShieldBattery's section holds the game's id and then eight user ids.
const SBAT_IDS: core::ops::Range<usize> = 0x26..0x56;

/// The replay in `file`, anonymized. A replay already anonymized comes back the same.
pub fn anonymize(file: &[u8]) -> Result<Vec<u8>, String> {
    let mut replay = StoredReplay::read(file)?;
    names(&mut replay);
    chat(&mut replay.commands)?;
    for (tag, stored) in &mut replay.tagged {
        if tag == b"Sbat" {
            let end = SBAT_IDS.end.min(stored.len());
            if let Some(ids) = stored.get_mut(SBAT_IDS.start..end) {
                ids.fill(0);
            }
        }
    }
    Ok(replay.write())
}

/// Each slot's name, but a computer's or an empty one, becomes `Player <slot + 1>` in the header
/// and the names block; the maker's name becomes that of the slot it was, and the game's name
/// `Game`.
fn names(replay: &mut StoredReplay) {
    let header = &mut replay.header;
    let creator = text(&header[CREATOR]).to_vec();
    let mut new_creator = "Player".to_string();
    for i in 0..12 {
        let slot = &mut header[SLOTS + i * SLOT_SIZE..SLOTS + (i + 1) * SLOT_SIZE];
        let long = &mut replay.names[i * LONG_NAME_SIZE..(i + 1) * LONG_NAME_SIZE];
        let named = !text(&slot[SLOT_NAME..]).is_empty() || !text(long).is_empty();
        if slot[SLOT_TYPE] == COMPUTER || !named {
            continue;
        }
        let new = format!("Player {}", i + 1);
        if text(&slot[SLOT_NAME..]) == creator || text(long) == creator {
            new_creator.clone_from(&new);
        }
        put(&mut slot[SLOT_NAME..], &new);
        put(long, &new);
    }
    if !creator.is_empty() {
        put(&mut header[CREATOR], &new_creator);
    }
    let name = text(&header[GAME_NAME]);
    let tag = name
        .iter()
        .position(|&b| b == b'#')
        .and_then(|at| name.get(at..at + 3))
        .filter(|t| matches!(t, [_, b'X' | b'x', b'1'..=b'5']))
        .map(|t| String::from_utf8_lossy(t).into_owned());
    let game = match tag {
        Some(tag) => format!("Game {tag}"),
        None => "Game".to_string(),
    };
    put(&mut header[GAME_NAME], &game);
}

/// The bytes of a fixed-size text field up to its first zero.
fn text(field: &[u8]) -> &[u8] {
    field.split(|&b| b == 0).next().unwrap_or_default()
}

/// Fills a fixed-size text field with `value` and zeros.
fn put(field: &mut [u8], value: &str) {
    field.fill(0);
    field[..value.len()].copy_from_slice(value.as_bytes());
}

/// Zeros the text of every chat message in a command section: records of a frame, a size and
/// that many bytes of commands, each command after the byte of the user who gave it.
fn chat(commands: &mut [u8]) -> Result<(), String> {
    let mut at = 0;
    while at < commands.len() {
        let size = commands.get(at + 4).copied().map(usize::from);
        let end = size
            .map(|size| at + 5 + size)
            .filter(|&e| e <= commands.len());
        let end = end.ok_or(format!("the command record at byte {at} is cut short"))?;
        let mut pos = at + 5;
        while pos < end {
            let id = *commands
                .get(pos + 1)
                .ok_or("a command record ends in a user byte")?;
            let next = command_length(id, commands.get(pos + 2).copied())
                .map(|len| pos + 1 + len)
                .filter(|&next| next <= end)
                .ok_or(format!(
                    "command {id:#04x} at byte {pos} is not one a replay holds"
                ))?;
            if id == CHAT {
                commands[pos + 1 + CHAT_TEXT..next].fill(0);
            }
            pos = next;
        }
        at = end;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::container::{HEADER_SIZE, NAMES_SIZE, ReplayParts, write_replay};

    /// A replay of two humans (slots 0 and 3) and a computer (slot 1), with chat and ids.
    fn replay(game_name: &str) -> Vec<u8> {
        let mut header = [0u8; HEADER_SIZE];
        let mut names = [0u8; NAMES_SIZE];
        put(&mut header[GAME_NAME], game_name);
        put(&mut header[CREATOR], "bob");
        for (i, ty, name) in [(0, 2, "alice"), (1, COMPUTER, "Antiga"), (3, 2, "bob")] {
            let slot = &mut header[SLOTS + i * SLOT_SIZE..SLOTS + (i + 1) * SLOT_SIZE];
            slot[SLOT_TYPE] = ty;
            put(&mut slot[SLOT_NAME..], name);
            put(
                &mut names[i * LONG_NAME_SIZE..(i + 1) * LONG_NAME_SIZE],
                name,
            );
        }
        // Frame 7: user 1 selects a unit whose tag holds the chat id, then chats; user 0 stops.
        let mut batch = vec![1, 0x09, 1, CHAT, 0, 1, CHAT, 3];
        batch.extend_from_slice(&[b'h'; 80]);
        batch.extend_from_slice(&[0, 0x1a, 0]);
        let mut commands = vec![7, 0, 0, 0, batch.len() as u8];
        commands.extend_from_slice(&batch);
        let mut sbat = vec![0xee; 0x5d];
        sbat[..2].copy_from_slice(&[3, 0]);
        write_replay(&ReplayParts {
            header: &header,
            commands: &commands,
            chk: b"VER \x02\0\0\0\xcd\0",
            names: &names,
            tagged: &[(*b"LMTS", vec![1; 28]), (*b"Sbat", sbat)],
        })
    }

    #[test]
    fn names_chat_and_ids_go_and_the_game_stays() {
        let before = StoredReplay::read(&replay("bob's 1v1 #X3 no noobs")).unwrap();
        let file = anonymize(&replay("bob's 1v1 #X3 no noobs")).unwrap();
        let after = StoredReplay::read(&file).unwrap();

        let h = &after.header;
        assert_eq!(text(&h[GAME_NAME]), b"Game #X3");
        assert_eq!(text(&h[CREATOR]), b"Player 4");
        let name =
            |i: usize| text(&h[SLOTS + i * SLOT_SIZE + SLOT_NAME..SLOTS + (i + 1) * SLOT_SIZE]);
        let long = |i: usize| text(&after.names[i * LONG_NAME_SIZE..(i + 1) * LONG_NAME_SIZE]);
        for (i, want) in [(0, "Player 1"), (1, "Antiga"), (2, ""), (3, "Player 4")] {
            assert_eq!(name(i), want.as_bytes());
            assert_eq!(long(i), want.as_bytes());
        }
        for word in ["alice", "bob", "noobs"] {
            let found = |hay: &[u8]| hay.windows(word.len()).any(|w| w == word.as_bytes());
            assert!(!found(h) && !found(&after.names), "{word} is still there");
        }

        // Only the chat's text differs: the select before it, with the chat id in its tag, the
        // sender and the command after it are as they were.
        assert_eq!(after.commands.len(), before.commands.len());
        let text_at = 5 + 8;
        assert_eq!(after.commands[..text_at], before.commands[..text_at]);
        assert_eq!(after.commands[text_at..text_at + 80], [0; 80]);
        assert_eq!(
            after.commands[text_at + 80..],
            before.commands[text_at + 80..]
        );

        assert_eq!(after.chk, before.chk);
        assert_eq!(after.tagged[0], before.tagged[0]);
        let (sbat, was) = (&after.tagged[1].1, &before.tagged[1].1);
        assert_eq!(sbat[SBAT_IDS], [0; 0x30]);
        assert_eq!(sbat[..SBAT_IDS.start], was[..SBAT_IDS.start]);
        assert_eq!(sbat[SBAT_IDS.end..], was[SBAT_IDS.end..]);

        assert_eq!(anonymize(&file).unwrap(), file);
    }

    #[test]
    fn a_game_name_without_a_speed_tag_is_dropped_whole() {
        let file = anonymize(&replay("bob #1 ladder")).unwrap();
        let after = StoredReplay::read(&file).unwrap();
        assert_eq!(text(&after.header[GAME_NAME]), b"Game");
    }

    #[test]
    fn a_command_no_replay_holds_is_refused() {
        let mut stored = StoredReplay::read(&replay("x")).unwrap();
        stored.commands = vec![0, 0, 0, 0, 2, 0, 0xff];
        assert!(anonymize(&stored.write()).is_err());
    }
}
