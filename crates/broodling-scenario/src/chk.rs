//! The scenario's map: a Brood War (`VER` 205) Use Map Settings `CHK` with the base map's
//! terrain (`DIM`, `ERA`, `MTXM`, the doodads of `THG2`) and verification code (`VCOD`, which
//! must be the game's own), and everything else written here. The sections are those the game's
//! table for version 205 requires (`map-settings.md` 2): `VER`, `DIM`, `ERA`, `OWNR`, `SIDE`,
//! `STR`, `SPRP`, `FORC`, `VCOD` and `TRIG` in pass 1; `MTXM`, `THG2`, `MASK`, `UNIx`, `UPGx`,
//! `TECx`, `PUNI`, `PUPx`, `PTEx`, `UNIT`, `UPRP`, `MRGN` and `COLR` in pass 2.

use crate::scenario::Scenario;
use crate::triggers::{location_numbers, locations, record};
use broodling_rules::generated::{units, upgrades, weapons};

pub(crate) const UNIT_TYPES: usize = 228;
pub(crate) const UPGRADES: usize = 61;
pub(crate) const TECHS: usize = 44;
/// `OWNR` and `SIDE` values.
const HUMAN: u8 = 6;
const COMPUTER: u8 = 5;
const INACTIVE: u8 = 0;
const NO_RACE: u8 = 7;

/// The sections of a raw `CHK`, in order. A section whose length runs past the end is cut.
pub fn sections(chk: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = Vec::new();
    let mut at = 0usize;
    while at + 8 <= chk.len() {
        let tag: [u8; 4] = chk[at..at + 4].try_into().expect("four bytes");
        let len = i32::from_le_bytes(chk[at + 4..at + 8].try_into().expect("four bytes"));
        let start = at + 8;
        let Ok(len) = usize::try_from(len) else {
            break;
        };
        let end = (start + len).min(chk.len());
        out.push((tag, &chk[start..end]));
        at = end;
    }
    out
}

/// The last section with `tag`, as the game keeps it.
fn last<'a>(base: &[([u8; 4], &'a [u8])], tag: &[u8; 4]) -> Result<&'a [u8], String> {
    base.iter()
        .rev()
        .find(|(t, _)| t == tag)
        .map(|&(_, d)| d)
        .ok_or_else(|| format!("the base map has no `{}`", String::from_utf8_lossy(tag)))
}

/// The base map's tiles as one whole `MTXM` of `w` by `h`: each of its `MTXM` sections in turn
/// written over the start of the array, as the game loads them. A map that splits its tiles over
/// several sections, the last one short, then reaches the replay complete, and the replay holds
/// no short section, whose tail the engine could not know.
fn tiles(base: &[([u8; 4], &[u8])], w: u16, h: u16) -> Result<Vec<u8>, String> {
    let mut t = vec![0u8; usize::from(w) * usize::from(h) * 2];
    let mut any = false;
    for &(_, d) in base.iter().filter(|(tag, _)| tag == b"MTXM") {
        let n = d.len().min(t.len());
        t[..n].copy_from_slice(&d[..n]);
        any = true;
    }
    if any {
        Ok(t)
    } else {
        Err("the base map has no `MTXM`".into())
    }
}

/// The scenario's `CHK` on the base map's raw `CHK`.
pub fn build_chk(s: &Scenario, base: &[u8]) -> Result<Vec<u8>, String> {
    let base = sections(base);
    let dim = last(&base, b"DIM ")?;
    if dim.len() != 4 {
        return Err("the base map's `DIM ` is not 4 bytes".into());
    }
    let (w, h) = (
        u16::from_le_bytes([dim[0], dim[1]]),
        u16::from_le_bytes([dim[2], dim[3]]),
    );
    let mut out = Vec::new();
    let mut put = |tag: &[u8; 4], data: &[u8]| {
        out.extend_from_slice(tag);
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
    };
    put(b"VER ", &205u16.to_le_bytes());
    put(b"VCOD", last(&base, b"VCOD")?);
    put(b"OWNR", &owners(s));
    put(b"ERA ", last(&base, b"ERA ")?);
    put(b"DIM ", dim);
    put(b"SIDE", &sides(s));
    put(b"MTXM", &tiles(&base, w, h)?);
    put(b"PUNI", &unit_availability());
    put(b"UNIT", &units(s, last(&base, b"UNIT").unwrap_or(&[])));
    put(b"THG2", last(&base, b"THG2").unwrap_or(&[]));
    // Every tile fogged for every player.
    put(b"MASK", &vec![0xff; usize::from(w) * usize::from(h)]);
    put(
        b"STR ",
        &strings(&["broodling scenario", "", "Players", "Anywhere"]),
    );
    put(b"MRGN", &locations(w, h, &s.locations));
    put(b"SPRP", &[1, 0, 2, 0]);
    put(b"FORC", &forces(s));
    put(b"UNIx", &unit_settings(s));
    put(b"UPGx", &defaults(UPGRADES, 0x31a));
    put(b"TECx", &defaults(TECHS, 0x18c));
    put(b"PUPx", &player_upgrades(s));
    put(b"PTEx", &player_techs(s));
    put(b"COLR", &[0, 1, 2, 3, 4, 5, 6, 7]);
    put(b"UPRP", &unit_properties(s));
    // With no trigger, one record that no player gets: the section must hold one (a size of 0 is
    // not known to work), and no trigger runs.
    let numbers = location_numbers(&s.locations);
    let mut trig = Vec::new();
    for t in &s.triggers {
        trig.extend(record(t, &numbers)?);
    }
    if trig.is_empty() {
        trig.resize(2400, 0);
    }
    // `trigsplit <n>`: the first n triggers in one section, the rest in a second.
    match s.trig_split.map(|n| n * 2400).filter(|&at| at < trig.len()) {
        Some(at) => {
            put(b"TRIG", &trig[..at]);
            put(b"TRIG", &trig[at..]);
        }
        None => put(b"TRIG", &trig),
    }
    // `section` lines, raw and in order, after every section above.
    for (tag, data) in &s.sections {
        put(tag, data);
    }
    Ok(out)
}

/// `OWNR`: human, computer, rescuable or neutral for the scenario's players, inactive for every
/// other.
fn owners(s: &Scenario) -> [u8; 12] {
    let mut v = [INACTIVE; 12];
    for &(p, _) in &s.players {
        v[usize::from(p)] = if s.computers.contains(&p) {
            COMPUTER
        } else if let Some(&(_, t)) = s.passive.iter().find(|&&(q, _)| q == p) {
            t
        } else {
            HUMAN
        };
    }
    v
}

fn sides(s: &Scenario) -> [u8; 12] {
    let mut v = [NO_RACE; 12];
    for &(p, race) in &s.players {
        v[usize::from(p)] = race;
    }
    v
}

/// `PUNI`: every unit available to every player through the global column.
fn unit_availability() -> Vec<u8> {
    let mut d = vec![1; 12 * UNIT_TYPES + UNIT_TYPES + 12 * UNIT_TYPES];
    d[..12 * UNIT_TYPES].fill(0);
    d
}

/// A settings section with every entry using the game's defaults: `n` flag bytes of 1, the rest
/// 0.
fn defaults(n: usize, size: usize) -> Vec<u8> {
    let mut d = vec![0; size];
    d[..n].fill(1);
    d
}

/// `UNIx`: every type on units.dat's values (the use-default byte set) but the scenario's own,
/// whose fields are units.dat's with its costs and build time replaced. The weapon columns, read
/// for those types' weapons, hold weapons.dat's.
fn unit_settings(s: &Scenario) -> Vec<u8> {
    let mut d = defaults(UNIT_TYPES, 0x1048);
    for w in 0..weapons::COUNT {
        d[0xe40 + 2 * w..0xe42 + 2 * w].copy_from_slice(&weapons::DAMAGE_AMOUNT[w].to_le_bytes());
        d[0xf44 + 2 * w..0xf46 + 2 * w].copy_from_slice(&weapons::DAMAGE_BONUS[w].to_le_bytes());
    }
    for set in &s.settings {
        let u = usize::from(set.unit_type);
        d[u] = 0;
        let hp = units::HIT_POINTS[u] as u32;
        d[0xe4 + 4 * u..0xe8 + 4 * u].copy_from_slice(&hp.to_le_bytes());
        d[0x474 + 2 * u..0x476 + 2 * u].copy_from_slice(&units::SHIELD_AMOUNT[u].to_le_bytes());
        d[0x63c + u] = units::ARMOR[u];
        let time = set.time.unwrap_or(units::BUILD_TIME[u]);
        d[0x720 + 2 * u..0x722 + 2 * u].copy_from_slice(&time.to_le_bytes());
        let minerals = set.minerals.unwrap_or(units::MINERAL_COST[u]);
        d[0x8e8 + 2 * u..0x8ea + 2 * u].copy_from_slice(&minerals.to_le_bytes());
        let gas = set.gas.unwrap_or(units::VESPENE_COST[u]);
        d[0xab0 + 2 * u..0xab2 + 2 * u].copy_from_slice(&gas.to_le_bytes());
        let label = units::UNIT_MAP_STRING[u];
        d[0xc78 + 2 * u..0xc7a + 2 * u].copy_from_slice(&label.to_le_bytes());
    }
    d
}

/// `PUPx`: per player max and start levels, the global max (upgrades.dat) and start (0), then
/// the use-global flags. A scenario's upgrade gives its player its own column, at the global max
/// with the stated start level.
fn player_upgrades(s: &Scenario) -> Vec<u8> {
    let n = UPGRADES;
    let (start, gmax, def) = (12 * n, 24 * n, 24 * n + 2 * n);
    let mut d = vec![0; 38 * n];
    d[gmax..gmax + n].copy_from_slice(&upgrades::MAX_LEVEL);
    d[def..].fill(1);
    for &(p, u, level) in &s.upgrades {
        let p = usize::from(p);
        for i in 0..n {
            d[def + p * n + i] = 0;
            d[p * n + i] = upgrades::MAX_LEVEL[i];
        }
        d[start + p * n + usize::from(u)] = level;
    }
    d
}

/// `PTEx`: per player available and researched, the global columns (all available, none
/// researched), then the use-global flags. A scenario's tech gives its player its own column:
/// everything available, the stated techs researched.
fn player_techs(s: &Scenario) -> Vec<u8> {
    let n = TECHS;
    let (res, gav, def) = (12 * n, 24 * n, 24 * n + 2 * n);
    let mut d = vec![0; 38 * n];
    d[gav..gav + n].fill(1);
    d[def..].fill(1);
    for &(p, t) in &s.techs {
        let p = usize::from(p);
        for i in 0..n {
            d[def + p * n + i] = 0;
            d[p * n + i] = 1;
        }
        d[res + p * n + usize::from(t)] = 1;
    }
    d
}

/// `UPRP`: 64 records of 20 bytes, the scenario's `props` at their numbers, zero elsewhere.
fn unit_properties(s: &Scenario) -> Vec<u8> {
    let mut d = vec![0u8; 0x500];
    for (n, u) in &s.props {
        let e = &mut d[usize::from(*n - 1) * 20..][..20];
        e[0..2].copy_from_slice(&u.state.to_le_bytes());
        e[2..4].copy_from_slice(&u.elements.to_le_bytes());
        e[5] = u.hp;
        e[6] = u.shields;
        e[7] = u.energy;
        e[8..12].copy_from_slice(&u.resources.to_le_bytes());
        e[0xc..0xe].copy_from_slice(&u.hangar.to_le_bytes());
        e[0xe..0x10].copy_from_slice(&u.state.to_le_bytes());
    }
    d
}

/// `UNIT`: with `mapunits`, the base map's own entries as they are (whole entries only); then
/// the scenario's units in order, instance ids from 1 past the map's highest.
fn units(s: &Scenario, base: &[u8]) -> Vec<u8> {
    let mut d = Vec::new();
    let mut first = 1;
    if s.map_units {
        for e in base.as_chunks::<0x24>().0 {
            d.extend_from_slice(e);
            let id = u32::from_le_bytes([e[0], e[1], e[2], e[3]]);
            first = first.max(id.saturating_add(1));
        }
    }
    // A pair is linked both ways, as StarEdit writes it.
    let instance = |name: &str| {
        s.units
            .iter()
            .position(|u| u.name == name)
            .map(|i| first + i as u32)
    };
    for (i, u) in s.units.iter().enumerate() {
        let mut e = [0u8; 0x24];
        e[0..4].copy_from_slice(&(first + i as u32).to_le_bytes());
        e[4..6].copy_from_slice(&u.x.to_le_bytes());
        e[6..8].copy_from_slice(&u.y.to_le_bytes());
        e[8..10].copy_from_slice(&u.unit_type.to_le_bytes());
        e[0xc..0xe].copy_from_slice(&u.state.to_le_bytes());
        e[0xe..0x10].copy_from_slice(&u.elements.to_le_bytes());
        e[0x10] = u.owner;
        e[0x11] = u.hp;
        e[0x12] = u.shields;
        e[0x13] = u.energy;
        e[0x14..0x18].copy_from_slice(&u.resources.to_le_bytes());
        e[0x18..0x1a].copy_from_slice(&u.hangar.to_le_bytes());
        e[0x1a..0x1c].copy_from_slice(&u.state.to_le_bytes());
        let other = s
            .units
            .iter()
            .find(|o| o.link.as_deref() == Some(u.name.as_str()));
        let related = u
            .link
            .as_deref()
            .and_then(instance)
            .or(other.and_then(|o| instance(&o.name)));
        if let Some(r) = related {
            // Link flags: 0x200 for a Nydus Canal's pair, 0x400 for an add-on's.
            let flags: u16 = if u.unit_type == 0x86 { 0x200 } else { 0x400 };
            e[0xa..0xc].copy_from_slice(&flags.to_le_bytes());
            e[0x20..0x24].copy_from_slice(&r.to_le_bytes());
        }
        d.extend_from_slice(&e);
    }
    d
}

/// `STR `: a count, the offsets, then the strings; string `i + 1` is `list[i]`.
fn strings(list: &[&str]) -> Vec<u8> {
    let head = 2 + 2 * list.len();
    let mut d = (list.len() as u16).to_le_bytes().to_vec();
    let mut body = Vec::new();
    for s in list {
        d.extend_from_slice(&((head + body.len()) as u16).to_le_bytes());
        body.extend_from_slice(s.as_bytes());
        body.push(0);
    }
    d.extend_from_slice(&body);
    d
}

/// `FORC`: each player's force (0 for force 1), as the header's slots give it; force 1 named by
/// string 3; each force's flags as the scenario's `force` lines give them.
fn forces(s: &Scenario) -> [u8; 20] {
    let mut d = [0u8; 20];
    for &(p, f) in s.forces.iter().filter(|&&(p, _)| p < 8) {
        d[usize::from(p)] = f.saturating_sub(1);
    }
    d[8..10].copy_from_slice(&3u16.to_le_bytes());
    d[16..20].copy_from_slice(&s.force_flags);
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_section_sizes_are_the_games() {
        let s = Scenario {
            players: vec![(0, 1)],
            techs: vec![(0, 1)],
            upgrades: vec![(0, 2, 1)],
            ..Default::default()
        };
        assert_eq!(unit_availability().len(), 0x1644);
        assert_eq!(player_upgrades(&s).len(), 0x90e);
        assert_eq!(player_techs(&s).len(), 0x688);
        assert_eq!(locations(64, 64, &[]).len(), 0x13ec);
    }

    #[test]
    fn mapunits_keeps_the_maps_entries_ahead_of_the_scenarios() {
        let mut base = vec![0u8; 0x24 * 2];
        base[0] = 7;
        base[0x24] = 30;
        base[0x24 + 8] = 0xd6;
        let mut s = Scenario::parse(
            "map m\nend 9\nplayer 0 terran\nunit a 0x6a 0 64 64\nunit b 0x6b 0 128 64 link=a\n",
        )
        .unwrap();
        let alone = units(&s, &base);
        assert_eq!((alone.len(), alone[0], alone[0x24 + 0x20]), (0x48, 1, 1));
        s.map_units = true;
        let kept = units(&s, &base);
        assert_eq!(kept.len(), 0x24 * 4);
        assert_eq!(&kept[..0x48], &base[..]);
        // The scenario's ids follow the map's highest, and its link follows them.
        assert_eq!((kept[0x48], kept[0x6c], kept[0x6c + 0x20]), (31, 32, 31));
    }

    /// A map whose last `MTXM` is short (Gladiator 1.1's is 8192 bytes of 32768) reaches the
    /// replay whole, each section written over the start in turn.
    #[test]
    fn the_tiles_are_every_mtxm_section_in_turn() {
        let base = [
            (*b"MTXM", &[1u8, 1, 1, 1, 1, 1, 1, 1, 1, 1][..]),
            (*b"DIM ", &[2, 0, 2, 0][..]),
            (*b"MTXM", &[2, 2][..]),
        ];
        assert_eq!(tiles(&base, 2, 2), Ok(vec![2, 2, 1, 1, 1, 1, 1, 1]));
        assert_eq!(tiles(&base[2..], 2, 2), Ok(vec![2, 2, 0, 0, 0, 0, 0, 0]));
        assert!(tiles(&base[1..2], 2, 2).is_err());
    }

    #[test]
    fn trigsplit_and_raw_sections_come_after_the_tools_own() {
        let mut base = Vec::new();
        for (tag, data) in [
            (b"DIM ", &[4u8, 0, 4, 0][..]),
            (b"VCOD", &[0; 4][..]),
            (b"ERA ", &[1, 0][..]),
            (b"MTXM", &[0; 32][..]),
        ] {
            base.extend_from_slice(tag);
            base.extend_from_slice(&(data.len() as u32).to_le_bytes());
            base.extend_from_slice(data);
        }
        let s = Scenario::parse(
            "map m\nend 9\nplayer 0 terran\ntrigger 0\nif 22\nend\ntrigger 0\nif 22\nend\n\
             trigger 0\nif 22\nend\ntrigsplit 2\nsection TRIG 01 02 03\nsection STR\n",
        )
        .unwrap();
        let chk = build_chk(&s, &base).unwrap();
        let tail: Vec<([u8; 4], usize)> = sections(&chk)
            .into_iter()
            .skip_while(|(t, _)| t != b"TRIG")
            .map(|(t, d)| (t, d.len()))
            .collect();
        assert_eq!(
            tail,
            [
                (*b"TRIG", 4800),
                (*b"TRIG", 2400),
                (*b"TRIG", 3),
                (*b"STR ", 0)
            ]
        );
        for bad in ["section TOOLONG 00", "section TRIG 0g", "trigsplit x"] {
            assert!(Scenario::parse(&format!("map m\nend 9\nplayer 0 terran\n{bad}\n")).is_err());
        }
    }
}
