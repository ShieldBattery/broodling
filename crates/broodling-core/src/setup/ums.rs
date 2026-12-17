//! What a Use Map Settings game takes from its map besides the melee sections
//! (`docs/spec/map-settings.md`): forces, the fog mask, per-player tables, unit properties,
//! locations and triggers. The rules fields a map overwrites travel separately, as
//! [`crate::rules_overrides::RulesOverrides`].

use crate::triggers::program::Program;

/// Unit types, upgrades and techs the per-player tables cover.
pub const UNIT_TYPES: usize = 228;
pub const UPGRADES: usize = 61;
pub const TECHS: usize = 44;

/// One `MRGN` location (20 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Location {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
    pub string: u16,
    /// Elevation flags: which heights the location excludes.
    pub flags: u16,
}

/// One per-player upgrade section (`UPGR`, 46 upgrades, or `PUPx`, 61), resolved: each value is
/// the player's own unless the player uses the section's global default.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpgradeSettings {
    /// Upgrades the section covers.
    pub count: usize,
    pub max_level: Box<[[u8; UPGRADES]; 12]>,
    pub start_level: Box<[[u8; UPGRADES]; 12]>,
}

/// One per-player tech section (`PTEC`, 24 techs, or `PTEx`, 44), resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TechSettings {
    /// Techs the section covers.
    pub count: usize,
    pub available: Box<[[u8; TECHS]; 12]>,
    pub researched: Box<[[u8; TECHS]; 12]>,
}

/// A Use Map Settings map's data for its game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UmsSetup {
    /// `ums_user_select_slots`: the slots whose race the user picks (a replay's header records
    /// them). They get melee starting units and only the map's neutral-flagged units.
    pub user_select: [bool; 8],
    /// Game +0xE4C8: each force's flags: 1 random start, 2 allied, 4 allied victory, 8 shared
    /// vision.
    pub force_flags: [u8; 4],
    /// The `MASK` bytes in tile order (fog: the explored and visible bits of each tile); tiles
    /// past it keep 0xFF.
    pub mask: Vec<u8>,
    /// `PUNI` resolved: `[player][unit]` availability.
    pub unit_available: Box<[[u8; UNIT_TYPES]; 12]>,
    /// The per-player upgrade sections in the order the game applies them.
    pub upgrades: Vec<UpgradeSettings>,
    /// The per-player tech sections in the order the game applies them.
    pub techs: Vec<TechSettings>,
    /// `UPRP`: the unit property sets Create Unit with Properties reads, 20 bytes each.
    pub unit_properties: Box<[[u8; 20]; 64]>,
    /// `MRGN`: 255 locations (64 for the oldest format, the rest zero).
    pub locations: Box<[Location; 255]>,
    /// `TRIG`: every record, in file order.
    pub triggers: Program,
    /// A `TRIG` record reads or writes death counters out of range, the mark of a map made for
    /// SC:R's EUD emulator (`read_chk_trig_section`'s classification).
    pub eud: bool,
    /// The milliseconds each frame counts the trigger waits down by
    /// (`get_current_game_speed_frame_delay`). Live, the lobby speed's frame time
    /// ([`crate::triggers::frame_ms`]) or a speed tag's from the game's name, and the same under
    /// ShieldBattery playback. Under stock playback the viewer's: its local speed setting's,
    /// divided by the replay speed multiplier (`map-settings.md` 6). There a replay that waits
    /// plays out differently at different viewing speeds, so this is an input, not part of the
    /// replay.
    pub trigger_frame_ms: u32,
}
