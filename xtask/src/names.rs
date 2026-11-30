//! Entry names for the comment before each generated row, from the game's string tables.
//!
//! Only names that resolve through a documented index are emitted; anything else is left out.

use std::collections::HashMap;

use crate::schema::ParsedTable;

/// Where SC:R keeps the classic `stat_txt.tbl` strings, in table order.
pub const STAT_TXT: &str = "locales/enUS/Assets/rez/stat_txt.json";
/// The GRP path table.
pub const IMAGES_TBL: &str = "arr/images.tbl";

/// The string tables and the parsed dat tables names are resolved through.
pub struct Names {
    /// `stat_txt` strings in order; classic string index `n` (1-based) is `stat[n - 1]`.
    stat: Vec<String>,
    /// `images.tbl` paths; a grp id `n` (1-based) is `grp[n - 1]`.
    grp: Vec<String>,
}

impl Names {
    pub fn load(stat_txt_json: &[u8], images_tbl: &[u8]) -> Result<Self, String> {
        let text = std::str::from_utf8(stat_txt_json).map_err(|e| format!("stat_txt.json: {e}"))?;
        let objects = parse_flat_objects(text)?;
        let field = |o: &Vec<(String, String)>, key: &str| {
            o.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
        };
        let mut ids = Vec::new();
        let mut stat = Vec::new();
        for o in &objects {
            ids.push(field(o, "id").ok_or("stat_txt.json: object without id")?);
            stat.push(clean(
                &field(o, "Value").ok_or("stat_txt.json: object without Value")?,
            ));
        }
        // The anchors that prove the array is the classic table in order: units occupy the first
        // 228 strings and the first weapon label (229) is the marine's gun.
        let anchor = |at: usize, id: &str| {
            if ids.get(at).map(String::as_str) == Some(id) {
                Ok(())
            } else {
                Err(format!("stat_txt.json: expected {id} at position {at}"))
            }
        };
        anchor(0, "FIRST_UNIT_STRING")?;
        anchor(227, "LAST_UNIT_STRING")?;
        anchor(228, "STR_MARINE_GUN")?;
        Ok(Self {
            stat,
            grp: parse_tbl(images_tbl)?,
        })
    }

    fn stat(&self, one_based: u32) -> Option<String> {
        let at = usize::try_from(one_based.checked_sub(1)?).ok()?;
        self.stat.get(at).filter(|s| !s.is_empty()).cloned()
    }

    /// The raw `images.tbl` string for 1-based index `one_based`: a path relative to `unit\`.
    pub fn path(&self, one_based: u32) -> Option<&str> {
        let at = usize::try_from(one_based.checked_sub(1)?).ok()?;
        self.grp.get(at).map(String::as_str)
    }

    fn grp(&self, one_based: u32) -> Option<String> {
        let at = usize::try_from(one_based.checked_sub(1)?).ok()?;
        self.grp.get(at).map(|s| clean(s)).filter(|s| !s.is_empty())
    }

    /// Names for every entry of `module`. `tables` holds all parsed tables by module name.
    pub fn for_table(
        &self,
        module: &str,
        tables: &HashMap<&str, ParsedTable<'_>>,
    ) -> Vec<Option<String>> {
        let col = |m: &str, c: &str| tables[m].unsigned(c);
        // image id -> grp name
        let image_name = |image: u32| {
            let grp = col("images", "grp");
            self.grp(*grp.get(image as usize)?)
        };
        match module {
            "units" => (0..228).map(|i| self.stat(i + 1)).collect(),
            "weapons" | "techdata" | "upgrades" | "orders" => col(module, "label")
                .into_iter()
                .map(|l| self.stat(l))
                .collect(),
            "images" => col("images", "grp")
                .into_iter()
                .map(|g| self.grp(g))
                .collect(),
            "sprites" => col("sprites", "image")
                .into_iter()
                .map(image_name)
                .collect(),
            "flingy" => {
                let sprite_image = col("sprites", "image");
                col("flingy", "sprite")
                    .into_iter()
                    .map(|s| image_name(*sprite_image.get(s as usize)?))
                    .collect()
            }
            _ => Vec::new(),
        }
    }
}

/// Reduces a string to printable ASCII: cuts at the first NUL, turns line breaks into spaces and
/// drops control, colour-code and non-ASCII characters.
fn clean(raw: &str) -> String {
    let mut s = raw.replace("\\n", " ").replace('\n', " ");
    // The JSON double-escapes NUL separators, leaving a literal `\u0000`.
    if let Some(at) = s.find("\\u0000") {
        s.truncate(at);
    }
    if let Some(at) = s.find('\0') {
        s.truncate(at);
    }
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek() == Some(&'u') {
            // A literal colour-code escape such as `\u0003`.
            for _ in 0..5 {
                chars.next();
            }
        } else if c.is_ascii_graphic() || c == ' ' {
            out.push(c);
        }
    }
    out.trim().to_string()
}

/// Parses a TBL: `u16` count, `u16` offsets, NUL-terminated latin1 strings.
fn parse_tbl(bytes: &[u8]) -> Result<Vec<String>, String> {
    let u16_at = |at: usize| {
        bytes
            .get(at..at + 2)
            .map(|b| usize::from(u16::from_le_bytes([b[0], b[1]])))
            .ok_or("images.tbl: truncated")
    };
    let count = u16_at(0)?;
    (0..count)
        .map(|i| {
            let start = u16_at(2 + 2 * i)?;
            let tail = bytes.get(start..).ok_or("images.tbl: bad offset")?;
            let len = tail
                .iter()
                .position(|&b| b == 0)
                .ok_or("images.tbl: no NUL")?;
            Ok(tail[..len].iter().map(|&b| char::from(b)).collect())
        })
        .collect()
}

/// Parses a JSON array of flat string-to-string objects: all `stat_txt.json` needs.
fn parse_flat_objects(text: &str) -> Result<Vec<Vec<(String, String)>>, String> {
    let mut chars = text.chars().peekable();
    let mut objects = Vec::new();
    let mut current: Option<Vec<(String, String)>> = None;
    let mut key: Option<String> = None;
    while let Some(c) = chars.next() {
        match c {
            '{' => current = Some(Vec::new()),
            '}' => objects.extend(current.take()),
            '"' => {
                let mut s = String::new();
                loop {
                    match chars.next().ok_or("stat_txt.json: unterminated string")? {
                        '"' => break,
                        '\\' => match chars.next().ok_or("stat_txt.json: bad escape")? {
                            'n' => s.push('\n'),
                            't' => s.push('\t'),
                            'u' => {
                                let hex: String = chars.by_ref().take(4).collect();
                                let code = u32::from_str_radix(&hex, 16)
                                    .map_err(|e| format!("stat_txt.json: {e}"))?;
                                s.push(char::from_u32(code).unwrap_or('?'));
                            }
                            other => s.push(other),
                        },
                        other => s.push(other),
                    }
                }
                // A string after a colon is a value; otherwise it is the next key.
                match key.take() {
                    Some(k) => current
                        .as_mut()
                        .ok_or("stat_txt.json: value outside an object")?
                        .push((k, s)),
                    None => key = Some(s),
                }
            }
            _ => {}
        }
    }
    Ok(objects)
}
