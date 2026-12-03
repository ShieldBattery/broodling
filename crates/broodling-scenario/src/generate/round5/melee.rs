//! Round 5's melee games (seeds 3001 to 3240): a melee template on a bundled melee map with the
//! map's own units (`mapunits`), 2 to 4 players of random races, at least one computer and at
//! least one human, run 6000 to 20000 frames so that a computer's script reaches its strength
//! updates, attack waves, expansions, guard requests and upgrades. The humans give no commands:
//! the computers play against each other and against bases that only stand.

use super::{Round5, frames, header};
use crate::generate::{RACES, Rng};
use std::fmt::Write as _;

/// Bundled melee maps and their slots: the classic maps, the ladder's, and Brood War's, islands
/// among them (Archipelago, Island Hop, Ice Floes).
const MAPS: [(&str, u32); 24] = [
    ("(2)Boxer.scm", 2),
    ("(2)Challenger.scm", 2),
    ("(2)Bottleneck.scm", 2),
    ("(3)Holy Ground.scm", 3),
    ("(3)Triumvirate.scm", 3),
    ("(4)Blood Bath.scm", 4),
    ("(4)Lost Civilization.scm", 4),
    ("(4)Dark Crystal.scm", 4),
    ("(4)Power Lines.scm", 4),
    ("(5)Island Hop.scm", 5),
    ("(6)Ground Zero.scm", 6),
    ("(8)Homeworld.scm", 8),
    ("(8)Killing Fields.scm", 8),
    ("ladder/(4)Lost Temple.scm", 4),
    ("ladder/(4)Proving Grounds.scm", 4),
    ("ladder/(4)Rivalry.scm", 4),
    ("ladder/2024Season1/(4)Fighting_Spirit_1.3.scx", 4),
    ("ladder/2024Season1/(2)Neo Dark Origin 2.1.scx", 2),
    ("ladder/2023Season1/(3)Apocalypse_1.32.scx", 3),
    ("ladder/2019Season2/(4)Gladiator1.1.scx", 4),
    ("ladder/2018Season1/(2)Heartbreak Ridge 2.1.scx", 2),
    ("BroodWar/(4)Archipelago.scm", 4),
    ("BroodWar/(2)Ice Floes.scx", 2),
    ("BroodWar/(4)Caldera.scm", 4),
];

/// The scenario text for a melee seed.
pub(super) fn scenario(seed: u64) -> String {
    let mut r = Rng::new(seed);
    let &(map, slots) = r.pick(&MAPS);
    let n = 2 + r.below(slots.min(4) - 1);
    let end = 6000 + r.below(14001);
    let humans = 1 + r.below(n - 1);
    // Which slots are human: `humans` of the `n`, drawn in turn.
    let mut human = vec![false; n as usize];
    let mut left = humans;
    while left > 0 {
        let p = r.below(n) as usize;
        if !human[p] {
            human[p] = true;
            left -= 1;
        }
    }
    let mut out = String::new();
    header(&mut out, seed, "melee.rs", Round5::Melee, map, end);
    out.push_str(&frames(end, false, 500));
    out.push_str("mapunits\n");
    out.push_str("template 2 subtype=1 victory=1 resources=1 units=2 minerals=50\n");
    for (p, &h) in human.iter().enumerate() {
        let race = RACES[r.below(3) as usize];
        let owner = if h { "" } else { " computer" };
        let _ = writeln!(out, "player {p} {race}{owner}");
    }
    out
}
