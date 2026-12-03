//! Locations and triggers in a scenario description, and their `MRGN` and `TRIG` records.
//!
//! ```text
//! location door 700 200 800 300         # name, left, top, right, bottom in pixels
//! trigger 0                             # owner: a player 0 to 7, `all`, `force1` to `force4`,
//!                                       # or `current` (byte 13, which no player is given)
//! if 22                                 # a condition by id: Always
//! do 42 location=door player=17 unit=0xcd mod=5   # an action by id, with its fields
//! end
//! ```
//!
//! Condition fields: `location`, `player`, `amount`, `unit`, `cmp`, `kind`. Action fields:
//! `location`, `time`, `player`, `param`, `unit`, `mod`. A location is named, or `anywhere`
//! (64); `param` takes a location name too, for the actions whose parameter is a location.

/// The location every map has: the whole map, number 64.
pub const ANYWHERE: u32 = 64;

/// A named location, numbered from 1 in file order, 64 skipped.
#[derive(Clone, Debug)]
pub struct LocationSpec {
    pub name: String,
    pub rect: [u32; 4],
}

/// One trigger: the owner byte it sets (0 to 7, 13 for Current Player, 17 for all players, 18 to
/// 21 for a force), its conditions and actions, each a type and its named fields.
#[derive(Clone, Debug, Default)]
pub struct TriggerSpec {
    pub owner: u8,
    pub conditions: Vec<(u8, Vec<(String, String)>)>,
    pub actions: Vec<(u8, Vec<(String, String)>)>,
}

/// The number of each location by name.
pub fn location_numbers(locations: &[LocationSpec]) -> Vec<(String, u32)> {
    let mut n = 0;
    locations
        .iter()
        .map(|l| {
            n += 1;
            if n == ANYWHERE {
                n += 1;
            }
            (l.name.clone(), n)
        })
        .collect()
}

/// A field's value: a number, or a location's number.
fn value(v: &str, locations: &[(String, u32)]) -> Result<u32, String> {
    if v == "anywhere" {
        return Ok(ANYWHERE);
    }
    if let Some(&(_, n)) = locations.iter().find(|(name, _)| name == v) {
        return Ok(n);
    }
    crate::scenario::number(v)
}

/// The `TRIG` record of a trigger (2400 bytes).
pub fn record(t: &TriggerSpec, locations: &[(String, u32)]) -> Result<Vec<u8>, String> {
    let mut r = vec![0u8; 2400];
    if t.conditions.len() > 16 || t.actions.len() > 64 {
        return Err("a trigger holds at most 16 conditions and 64 actions".into());
    }
    for (i, (id, fields)) in t.conditions.iter().enumerate() {
        let c = &mut r[i * 20..i * 20 + 20];
        c[15] = *id;
        for (k, v) in fields {
            let v = value(v, locations)?;
            match k.as_str() {
                "location" => c[0..4].copy_from_slice(&v.to_le_bytes()),
                "player" => c[4..8].copy_from_slice(&v.to_le_bytes()),
                "amount" => c[8..12].copy_from_slice(&v.to_le_bytes()),
                "unit" => c[12..14].copy_from_slice(&(v as u16).to_le_bytes()),
                "cmp" => c[14] = v as u8,
                "kind" => c[16] = v as u8,
                _ => return Err(format!("unknown condition field `{k}`")),
            }
        }
    }
    for (i, (id, fields)) in t.actions.iter().enumerate() {
        let a = &mut r[320 + i * 32..320 + i * 32 + 32];
        a[26] = *id;
        for (k, v) in fields {
            let v = value(v, locations)?;
            match k.as_str() {
                "location" => a[0..4].copy_from_slice(&v.to_le_bytes()),
                "time" => a[12..16].copy_from_slice(&v.to_le_bytes()),
                "player" => a[16..20].copy_from_slice(&v.to_le_bytes()),
                "param" => a[20..24].copy_from_slice(&v.to_le_bytes()),
                "unit" => a[24..26].copy_from_slice(&(v as u16).to_le_bytes()),
                "mod" => a[27] = v as u8,
                _ => return Err(format!("unknown action field `{k}`")),
            }
        }
    }
    r[2372 + usize::from(t.owner)] = 1;
    Ok(r)
}

/// `MRGN`: 255 locations, the scenario's and Anywhere (string 4).
pub fn locations(w: u16, h: u16, list: &[LocationSpec]) -> Vec<u8> {
    let mut d = vec![0; 255 * 20];
    let mut put = |n: u32, rect: [u32; 4], string: u16| {
        let at = (n as usize - 1) * 20;
        for (k, v) in rect.iter().enumerate() {
            d[at + 4 * k..at + 4 * k + 4].copy_from_slice(&v.to_le_bytes());
        }
        d[at + 16..at + 18].copy_from_slice(&string.to_le_bytes());
    };
    put(ANYWHERE, [0, 0, u32::from(w) * 32, u32::from(h) * 32], 4);
    for (l, (_, n)) in list.iter().zip(location_numbers(list)) {
        put(n, l.rect, 0);
    }
    d
}

/// Reads `key=value` words.
pub fn fields(words: &[&str]) -> Result<Vec<(String, String)>, String> {
    words
        .iter()
        .map(|w| {
            w.split_once('=')
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .ok_or_else(|| format!("`{w}` is not key=value"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trigger_record_holds_its_fields_where_the_game_reads_them() {
        let l = [LocationSpec {
            name: "here".into(),
            rect: [1, 2, 3, 4],
        }];
        let numbers = location_numbers(&l);
        let f = |k: &str, v: &str| (k.to_string(), v.to_string());
        let t = TriggerSpec {
            owner: 17,
            conditions: vec![(12, vec![f("amount", "4"), f("cmp", "0")])],
            actions: vec![(
                39,
                vec![f("location", "here"), f("param", "anywhere"), f("mod", "2")],
            )],
        };
        let r = record(&t, &numbers).unwrap();
        let word = |at: usize| u32::from_le_bytes(r[at..at + 4].try_into().unwrap());
        assert_eq!((r[15], word(8), r[14]), (12, 4, 0));
        assert_eq!(
            (r[320 + 26], word(320), word(320 + 20), r[320 + 27]),
            (39, 1, 64, 2)
        );
        assert_eq!((r[2372 + 17], r.len()), (1, 2400));
        let m = locations(64, 64, &l);
        assert_eq!(word_at(&m, 0), 1);
        assert_eq!(word_at(&m, 63 * 20 + 8), 64 * 32);
    }

    #[test]
    fn a_force_owner_sets_its_byte_alone() {
        let t = TriggerSpec {
            owner: 19,
            ..Default::default()
        };
        let r = record(&t, &[]).unwrap();
        let owners: Vec<usize> = (0..27).filter(|&i| r[2372 + i] != 0).collect();
        assert_eq!(owners, [19]);
    }

    fn word_at(d: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(d[at..at + 4].try_into().unwrap())
    }
}
