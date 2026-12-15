//! The sections a Use Map Settings game reads beyond melee's (`docs/spec/map-settings.md`): the
//! pass-2 table of the map's version, in table order, each handler once per section of its tag
//! in file order; and from pass 1 the user-select slots (`SIDE`), the force flags (`FORC`) and
//! the EUD mark (`TRIG`).

use broodling_core::rules_overrides::RulesOverrides;
use broodling_core::setup::ums::{
    Location, TECHS, TechSettings, UNIT_TYPES, UPGRADES, UmsSetup, UpgradeSettings,
};
use broodling_core::triggers::program::{RECORD_SIZE, TriggerBody};
use broodling_rules::generated::units;
use broodmap::Chk;

use crate::LoadError;
use crate::map::sections;

/// A pass-2 table entry: the tag and whether the map must have it.
type Entry = (&'static [u8; 4], bool);

/// The Use Map Settings pass-2 tables (one per entry, the entry's UMS table). The
/// melee sections among them (`MTXM`, `THG2`, `UNIT`, the strings) are read by `map.rs`; only
/// their presence is checked here.
fn table(version: u16) -> Option<&'static [Entry]> {
    const OLD: &[Entry] = &[
        (b"STR ", true),
        (b"MTXM", true),
        (b"THG2", true),
        (b"MASK", true),
        (b"UNIS", true),
        (b"UPGS", true),
        (b"TECS", true),
        (b"PUNI", true),
        (b"UPGR", true),
        (b"PTEC", true),
        (b"UNIx", false),
        (b"UPGx", false),
        (b"TECx", false),
        (b"PUPx", false),
        (b"PTEx", false),
        (b"UNIT", true),
        (b"UPRP", true),
        (b"MRGN", true),
        (b"TRIG", true),
    ];
    const V40: &[Entry] = &[
        (b"STR ", false),
        (b"STRx", false),
        (b"MTXM", true),
        (b"THG2", true),
        (b"MASK", true),
        (b"UNIS", true),
        (b"UPGS", true),
        (b"TECS", true),
        (b"PUNI", true),
        (b"UPGR", true),
        (b"PTEC", true),
        (b"UNIx", false),
        (b"UPGx", false),
        (b"TECx", false),
        (b"PUPx", false),
        (b"PTEx", false),
        (b"UNIT", true),
        (b"UPRP", true),
        (b"MRGN", true),
        (b"TRIG", true),
    ];
    const CD: &[Entry] = &[
        (b"STR ", true),
        (b"MTXM", true),
        (b"THG2", true),
        (b"MASK", true),
        (b"UNIx", true),
        (b"UPGx", true),
        (b"TECx", true),
        (b"PUNI", true),
        (b"PUPx", true),
        (b"PTEx", true),
        (b"UNIT", true),
        (b"UPRP", true),
        (b"MRGN", true),
        (b"TRIG", true),
        (b"COLR", true),
    ];
    const CE: &[Entry] = &[
        (b"STR ", false),
        (b"STRx", false),
        (b"MTXM", true),
        (b"THG2", true),
        (b"MASK", true),
        (b"UNIx", true),
        (b"UPGx", true),
        (b"TECx", true),
        (b"PUNI", true),
        (b"PUPx", true),
        (b"PTEx", true),
        (b"UNIT", true),
        (b"UPRP", true),
        (b"MRGN", true),
        (b"TRIG", true),
        (b"COLR", true),
    ];
    match version {
        0x3b | 0x3f => Some(OLD),
        0x40 => Some(V40),
        0xcd => Some(CD),
        0xce => Some(CE),
        _ => None,
    }
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn exact(tag: &'static str, data: &[u8], size: usize) -> Result<(), LoadError> {
    if data.len() == size {
        Ok(())
    } else {
        Err(LoadError::BadSectionSize {
            tag,
            size: data.len(),
            rule: "not the size the game requires",
        })
    }
}

/// `UNIS` (100 weapons) or `UNIx` (130): units whose use-default flag
/// is clear overwrite their stats, descending, and the weapons of the unit's first subunit (or
/// its own) take the section's damage and bonus.
fn unit_settings(
    o: &mut RulesOverrides,
    d: &[u8],
    weapons: usize,
    bonus_at: usize,
) -> Result<(), LoadError> {
    for u in (0..UNIT_TYPES).rev() {
        if d[u] != 0 {
            continue;
        }
        o.unit_hit_points[u] = u32_at(d, 0xe4 + 4 * u) as i32;
        o.unit_shields[u] = u16_at(d, 0x474 + 2 * u);
        o.unit_armor[u] = d[0x63c + u];
        o.unit_build_time[u] = u16_at(d, 0x720 + 2 * u);
        o.unit_minerals[u] = u16_at(d, 0x8e8 + 2 * u);
        o.unit_gas[u] = u16_at(d, 0xab0 + 2 * u);
        let sub = units::SUB_UNIT_1[u];
        let s = if sub == 0xe4 { u } else { usize::from(sub) };
        for w in [units::GROUND_WEAPON[s], units::AIR_WEAPON[s]] {
            let w = usize::from(w);
            if w == 0x82 {
                continue;
            }
            if w >= weapons {
                // A weapon past the section's arrays (UNIS's 100) has values no file holds, so the
                // engine cannot know them.
                return Err(LoadError::Refused(
                    "a UNIS unit whose weapon is past the section's",
                ));
            }
            o.weapon_damage[w] = u16_at(d, 0xe40 + 2 * w);
            o.weapon_bonus[w] = u16_at(d, bonus_at + 2 * w);
        }
    }
    Ok(())
}

/// `UPGS` (46 upgrades) or `UPGx` (61): six u16 arrays after the flags.
fn upgrade_settings(o: &mut RulesOverrides, d: &[u8], n: usize, arrays: usize) {
    let field = |k: usize, i: usize| u16_at(d, arrays + k * 2 * n + 2 * i);
    for i in 0..n {
        if d[i] != 0 {
            continue;
        }
        o.upgrade_mineral_base[i] = field(0, i);
        o.upgrade_mineral_factor[i] = field(1, i);
        o.upgrade_gas_base[i] = field(2, i);
        o.upgrade_gas_factor[i] = field(3, i);
        o.upgrade_time_base[i] = field(4, i);
        o.upgrade_time_factor[i] = field(5, i);
    }
}

/// `TECS` (24 techs) or `TECx` (44): four u16 arrays after the flags.
fn tech_settings(o: &mut RulesOverrides, d: &[u8], n: usize) {
    let field = |k: usize, i: usize| u16_at(d, n + k * 2 * n + 2 * i);
    for i in 0..n {
        if d[i] != 0 {
            continue;
        }
        o.tech_minerals[i] = field(0, i);
        o.tech_gas[i] = field(1, i);
        o.tech_time[i] = field(2, i);
        o.tech_energy[i] = field(3, i);
    }
}

/// A per-player section's value: the player's own unless its use-default byte is set, then the
/// section's global column.
fn resolve(
    d: &[u8],
    own: usize,
    global: usize,
    defaults: usize,
    n: usize,
    p: usize,
    i: usize,
) -> u8 {
    if d[defaults + p * n + i] == 0 {
        d[own + p * n + i]
    } else {
        d[global + i]
    }
}

/// The EUD classification of one record: a Deaths
/// condition whose comparison is below 12, or a Set Deaths action whose modifier is below 12,
/// whose player is 27 or more, or 12, or whose unit is 0xE9 or more. Every slot is tested, a
/// disabled one or one past a type 0 included.
fn is_eud(t: &TriggerBody) -> bool {
    let out_of_range = |player: u32, unit: u16| player >= 0x1b || player == 12 || unit >= 0xe9;
    t.conditions
        .iter()
        .any(|c| c.condition == 0x0f && c.comparison < 12 && out_of_range(c.player, c.unit_id))
        || t.actions
            .iter()
            .any(|a| a.action == 0x2d && a.modifier < 12 && out_of_range(a.player, a.unit_id))
}

/// Reads a Use Map Settings map's own sections.
pub fn read_ums(
    chk: &Chk,
    raw: &[u8],
) -> Result<(Box<UmsSetup>, Option<Box<RulesOverrides>>), LoadError> {
    let version = sections(chk, raw, b"VER ")
        .last()
        .filter(|d| d.len() == 2)
        .map(|d| u16_at(d, 0))
        .ok_or_else(|| LoadError::MissingSection("VER ".into()))?;
    let table = table(version).ok_or(LoadError::Refused(
        "a map version with no map-settings table",
    ))?;
    for &(tag, required) in table {
        if required && sections(chk, raw, tag).is_empty() {
            return Err(LoadError::MissingSection(
                String::from_utf8_lossy(tag).into_owned(),
            ));
        }
    }

    // Pass 1: the user-select slots and the force flags. `SIDE` race 5 marks the slots a lobby
    // lets the user pick (`init_map_from_path`); a replay overrides them with the
    // ones its header recorded.
    let mut user_select = [false; 8];
    for d in sections(chk, raw, b"SIDE") {
        if d.len() >= 8 {
            user_select = core::array::from_fn(|p| d[p] == 5);
        }
    }
    let mut force_flags = [0; 4];
    for d in sections(chk, raw, b"FORC") {
        let mut f = [0u8; 20];
        let n = d.len().min(20);
        f[..n].copy_from_slice(&d[..n]);
        force_flags.copy_from_slice(&f[16..20]);
    }

    let mut overrides = RulesOverrides::baked();
    let mut mask = Vec::new();
    let mut unit_available = Box::new([[0u8; UNIT_TYPES]; 12]);
    let mut upgrades = Vec::new();
    let mut techs = Vec::new();
    let mut unit_properties = Box::new([[0u8; 20]; 64]);
    let mut locations = Box::new([Location::default(); 255]);
    let mut records = Vec::new();
    let mut eud = false;
    for &(tag, _) in table {
        for d in sections(chk, raw, tag) {
            match tag {
                b"MASK" => {
                    let n = d.len().min(0x10000);
                    if mask.len() < n {
                        mask.resize(n, 0xff);
                    }
                    mask[..n].copy_from_slice(&d[..n]);
                }
                b"UNIx" => {
                    exact("UNIx", d, 0x1048)?;
                    unit_settings(&mut overrides, d, 130, 0xf44)?;
                }
                b"UNIS" => {
                    exact("UNIS", d, 0xfd0)?;
                    unit_settings(&mut overrides, d, 100, 0xf08)?;
                }
                b"UPGx" => {
                    exact("UPGx", d, 0x31a)?;
                    upgrade_settings(&mut overrides, d, 61, 0x3e);
                }
                b"UPGS" => {
                    exact("UPGS", d, 0x256)?;
                    upgrade_settings(&mut overrides, d, 46, 0x2e);
                }
                b"TECx" => {
                    exact("TECx", d, 0x18c)?;
                    tech_settings(&mut overrides, d, 44);
                }
                b"TECS" => {
                    exact("TECS", d, 0xd8)?;
                    tech_settings(&mut overrides, d, 24);
                }
                b"PUNI" => {
                    exact("PUNI", d, 0x1644)?;
                    for (p, row) in unit_available.iter_mut().enumerate() {
                        for (u, v) in row.iter_mut().enumerate() {
                            *v = resolve(d, 0, 0xab0, 0xb94, UNIT_TYPES, p, u);
                        }
                    }
                }
                b"PUPx" | b"UPGR" => {
                    let (n, start, gmax, gstart, def) = if tag == b"PUPx" {
                        exact("PUPx", d, 0x90e)?;
                        (61, 0x2dc, 0x5b8, 0x5f5, 0x632)
                    } else {
                        exact("UPGR", d, 0x6d4)?;
                        (46, 0x228, 0x450, 0x47e, 0x4ac)
                    };
                    let mut s = UpgradeSettings {
                        count: n,
                        max_level: Box::new([[0; UPGRADES]; 12]),
                        start_level: Box::new([[0; UPGRADES]; 12]),
                    };
                    for p in 0..12 {
                        for i in 0..n {
                            s.max_level[p][i] = resolve(d, 0, gmax, def, n, p, i);
                            s.start_level[p][i] = resolve(d, start, gstart, def, n, p, i);
                        }
                    }
                    upgrades.push(s);
                }
                b"PTEx" | b"PTEC" => {
                    let (n, res, gav, gres, def) = if tag == b"PTEx" {
                        exact("PTEx", d, 0x688)?;
                        (44, 0x210, 0x420, 0x44c, 0x478)
                    } else {
                        exact("PTEC", d, 0x390)?;
                        (24, 0x120, 0x240, 0x258, 0x270)
                    };
                    let mut s = TechSettings {
                        count: n,
                        available: Box::new([[0; TECHS]; 12]),
                        researched: Box::new([[0; TECHS]; 12]),
                    };
                    for p in 0..12 {
                        for i in 0..n {
                            s.available[p][i] = resolve(d, 0, gav, def, n, p, i);
                            s.researched[p][i] = resolve(d, res, gres, def, n, p, i);
                        }
                    }
                    techs.push(s);
                }
                b"UPRP" => {
                    exact("UPRP", d, 0x500)?;
                    for (i, r) in unit_properties.iter_mut().enumerate() {
                        r.copy_from_slice(&d[i * 20..i * 20 + 20]);
                    }
                }
                b"MRGN" => {
                    let count = if version == 0x3b { 64 } else { 255 };
                    exact("MRGN", d, count * 20)?;
                    for (i, l) in locations.iter_mut().take(count).enumerate() {
                        let b = &d[i * 20..i * 20 + 20];
                        *l = Location {
                            left: u32_at(b, 0),
                            top: u32_at(b, 4),
                            right: u32_at(b, 8),
                            bottom: u32_at(b, 12),
                            string: u16_at(b, 16),
                            flags: u16_at(b, 18),
                        };
                    }
                }
                b"TRIG" => {
                    let (rows, rest) = d.as_chunks::<RECORD_SIZE>();
                    if !rest.is_empty() {
                        return Err(LoadError::BadSectionSize {
                            tag: "TRIG",
                            size: d.len(),
                            rule: "not a multiple of 2400 bytes",
                        });
                    }
                    for r in rows {
                        let t = TriggerBody::decode(r);
                        eud |= is_eud(&t);
                        records.push(t);
                    }
                }
                b"COLR" => exact("COLR", d, 8)?,
                _ => {}
            }
        }
    }
    let overrides = (overrides != RulesOverrides::baked()).then(|| Box::new(overrides));
    let ums = UmsSetup {
        user_select,
        force_flags,
        mask,
        unit_available,
        upgrades,
        techs,
        unit_properties,
        locations,
        triggers: records.into(),
        eud,
        trigger_frame_ms: broodling_core::triggers::frame_ms(6),
    };
    Ok((Box::new(ums), overrides))
}

#[cfg(test)]
mod tests {
    use super::is_eud;
    use broodling_core::triggers::program::{RECORD_SIZE, TriggerBody};

    /// A record with condition 0 a Deaths and action 0 a Set Deaths, each of player 27.
    fn record(comparison: u8, modifier: u8, deaths: bool, set_deaths: bool) -> TriggerBody {
        let mut r = [0u8; RECORD_SIZE];
        if deaths {
            r[4] = 27;
            r[14] = comparison;
            r[15] = 0x0f;
        }
        if set_deaths {
            r[320 + 16] = 27;
            r[320 + 26] = 0x2d;
            r[320 + 27] = modifier;
        }
        TriggerBody::decode(&r)
    }

    #[test]
    fn only_a_comparison_or_modifier_below_12_makes_a_map_eud() {
        assert!(is_eud(&record(11, 0, true, false)));
        assert!(!is_eud(&record(12, 0, true, false)));
        assert!(!is_eud(&record(0xff, 0, true, false)));
        assert!(is_eud(&record(0, 11, false, true)));
        assert!(!is_eud(&record(0, 12, false, true)));
        assert!(is_eud(&record(12, 7, true, true)));
    }
}
