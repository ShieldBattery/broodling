//! The victory trigger files (`triggers/*.trg`): `TRIG` records the start gives every player
//! for a melee-family victory condition (`docs/spec/game-start.md` 2.1). The generated data keeps
//! each record's non-empty conditions and actions with their slots; the rest are zero.

/// One condition of a record, at slot `index` (the 20-byte `TRIG` layout).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrgCondition {
    pub index: u8,
    pub location: u32,
    pub player: u32,
    pub amount: u32,
    pub unit_id: u16,
    pub comparison: u8,
    pub condition: u8,
    pub kind: u8,
    pub flags: u8,
    pub mask: u16,
}

/// One action of a record, at slot `index` (the 32-byte `TRIG` layout).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrgAction {
    pub index: u8,
    pub location: u32,
    pub string: u32,
    pub sound: u32,
    pub time: u32,
    pub player: u32,
    pub param: u32,
    pub unit_id: u16,
    pub action: u8,
    pub modifier: u8,
    pub flags: u8,
    pub padding: u8,
    pub mask: u16,
}

/// One 2400-byte record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrgRecord {
    pub conditions: &'static [TrgCondition],
    pub actions: &'static [TrgAction],
    pub flags: u32,
    pub players: [u8; 27],
    pub current_action: u8,
}

/// A trigger file by its name in the game's data, lower case (`melee.trg`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrgFile {
    pub name: &'static str,
    pub records: &'static [TrgRecord],
}

/// The file of that name, if the game's data has one.
pub fn file(name: &str) -> Option<&'static TrgFile> {
    crate::generated::trg::FILES
        .iter()
        .find(|f| f.name.eq_ignore_ascii_case(name))
}
