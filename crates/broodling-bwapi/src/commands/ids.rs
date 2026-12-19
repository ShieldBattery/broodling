//! Numeric protocol IDs shared by the BWAPI command encoder: SC:R command IDs, order IDs,
//! special unit type IDs, and BWAPI `TechTypes::Enum` values.

// SC:R wire command IDs.
pub(super) const CMD_BUILD: u8 = 0x0c;
pub(super) const CMD_SHARED_VISION: u8 = 0x0d;
pub(super) const CMD_ALLIANCE: u8 = 0x0e;
pub(super) const CMD_PAUSE: u8 = 0x10;
pub(super) const CMD_RESUME: u8 = 0x11;
pub(super) const CMD_CANCEL_CONSTRUCTION: u8 = 0x18;
pub(super) const CMD_CANCEL_MORPH: u8 = 0x19;
pub(super) const CMD_STOP: u8 = 0x1a;
pub(super) const CMD_CARRIER_STOP: u8 = 0x1b;
pub(super) const CMD_REAVER_STOP: u8 = 0x1c;
pub(super) const CMD_RETURN_CARGO: u8 = 0x1e;
pub(super) const CMD_TRAIN: u8 = 0x1f;
pub(super) const CMD_CANCEL_TRAIN: u8 = 0x20;
pub(super) const CMD_CLOAK: u8 = 0x21;
pub(super) const CMD_DECLOAK: u8 = 0x22;
pub(super) const CMD_UNIT_MORPH: u8 = 0x23;
pub(super) const CMD_UNSIEGE: u8 = 0x25;
pub(super) const CMD_SIEGE: u8 = 0x26;
pub(super) const CMD_TRAIN_FIGHTER: u8 = 0x27;
pub(super) const CMD_UNLOAD_ALL: u8 = 0x28;
pub(super) const CMD_MERGE_ARCHON: u8 = 0x2a;
pub(super) const CMD_HOLD_POSITION: u8 = 0x2b;
pub(super) const CMD_BURROW: u8 = 0x2c;
pub(super) const CMD_UNBURROW: u8 = 0x2d;
pub(super) const CMD_LIFT_OFF: u8 = 0x2f;
pub(super) const CMD_RESEARCH: u8 = 0x30;
pub(super) const CMD_CANCEL_RESEARCH: u8 = 0x31;
pub(super) const CMD_UPGRADE: u8 = 0x32;
pub(super) const CMD_CANCEL_UPGRADE: u8 = 0x33;
pub(super) const CMD_CANCEL_ADDON: u8 = 0x34;
pub(super) const CMD_BUILDING_MORPH: u8 = 0x35;
pub(super) const CMD_STIM_PACK: u8 = 0x36;
pub(super) const CMD_MERGE_DARK_ARCHON: u8 = 0x5a;
pub(super) const CMD_RIGHT_CLICK_EXT: u8 = 0x60;
pub(super) const CMD_TARGETED_ORDER_EXT: u8 = 0x61;
pub(super) const CMD_UNLOAD_EXT: u8 = 0x62;
pub(super) const CMD_SELECT_EXT: u8 = 0x63;

pub(super) const NO_FOW_TARGET: u16 = 0x00e4;
pub(super) const MAX_UNIT_TYPE: u16 = 227;
pub(super) const CANCEL_TRAIN_LAST: u16 = 0x00fe;

// SC:R order IDs used in targeted orders and build records.
pub(super) const ORDER_MOVE: u8 = 6;
pub(super) const ORDER_ATTACK1: u8 = 8;
pub(super) const ORDER_ATTACK_MOVE: u8 = 14;
pub(super) const ORDER_TOWER_ATTACK: u8 = 19;
pub(super) const ORDER_DRONE_START_BUILD: u8 = 25;
pub(super) const ORDER_CAST_INFESTATION: u8 = 27;
pub(super) const ORDER_PLACE_BUILDING: u8 = 30;
pub(super) const ORDER_PLACE_PROTOSS_BUILDING: u8 = 31;
pub(super) const ORDER_REPAIR: u8 = 34;
pub(super) const ORDER_PLACE_ADDON: u8 = 36;
pub(super) const ORDER_RALLY_UNIT: u8 = 39;
pub(super) const ORDER_RALLY_TILE: u8 = 40;
pub(super) const ORDER_BUILD_NYDUS_EXIT: u8 = 46;
pub(super) const ORDER_FOLLOW: u8 = 49;
pub(super) const ORDER_CARRIER_ATTACK: u8 = 53;
pub(super) const ORDER_REAVER_ATTACK: u8 = 59;
pub(super) const ORDER_BUILDING_LAND: u8 = 71;
pub(super) const ORDER_HARVEST1: u8 = 79;
pub(super) const ORDER_PICKUP_TRANSPORT: u8 = 94;
pub(super) const ORDER_PICKUP_BUNKER: u8 = 95;
pub(super) const ORDER_MOVE_UNLOAD: u8 = 112;
pub(super) const ORDER_FIRE_YAMATO_GUN: u8 = 113;
pub(super) const ORDER_CAST_LOCKDOWN: u8 = 115;
pub(super) const ORDER_CAST_DARK_SWARM: u8 = 119;
pub(super) const ORDER_CAST_PARASITE: u8 = 120;
pub(super) const ORDER_CAST_SPAWN_BROODLINGS: u8 = 121;
pub(super) const ORDER_CAST_EMP_SHOCKWAVE: u8 = 122;
pub(super) const ORDER_NUKE_PAINT: u8 = 126;
pub(super) const ORDER_PLACE_MINE: u8 = 132;
pub(super) const ORDER_CAST_RECALL: u8 = 137;
pub(super) const ORDER_CAST_SCANNER_SWEEP: u8 = 139;
pub(super) const ORDER_CAST_DEFENSIVE_MATRIX: u8 = 141;
pub(super) const ORDER_CAST_PSIONIC_STORM: u8 = 142;
pub(super) const ORDER_CAST_IRRADIATE: u8 = 143;
pub(super) const ORDER_CAST_PLAGUE: u8 = 144;
pub(super) const ORDER_CAST_CONSUME: u8 = 145;
pub(super) const ORDER_CAST_ENSNARE: u8 = 146;
pub(super) const ORDER_CAST_STASIS_FIELD: u8 = 147;
pub(super) const ORDER_CAST_HALLUCINATION: u8 = 148;
pub(super) const ORDER_PATROL: u8 = 152;
pub(super) const ORDER_CTF_COP_INIT: u8 = 153;
pub(super) const ORDER_MEDIC_HEAL: u8 = 176;
pub(super) const ORDER_HEAL_MOVE: u8 = 177;
pub(super) const ORDER_CAST_RESTORATION: u8 = 180;
pub(super) const ORDER_CAST_DISRUPTION_WEB: u8 = 181;
pub(super) const ORDER_CAST_MIND_CONTROL: u8 = 182;
pub(super) const ORDER_CAST_FEEDBACK: u8 = 184;
pub(super) const ORDER_CAST_OPTICAL_FLARE: u8 = 185;
pub(super) const ORDER_CAST_MAELSTROM: u8 = 186;

// Unit type IDs with special command dispatch rules.
pub(super) const TERRAN_DROPSHIP: u16 = 11;
pub(super) const HERO_DUKE_SIEGE: u16 = 25;
pub(super) const TERRAN_SIEGE_TANK_SIEGE: u16 = 30;
pub(super) const ZERG_LARVA: u16 = 35;
pub(super) const ZERG_HYDRALISK: u16 = 38;
pub(super) const ZERG_OVERLORD: u16 = 42;
pub(super) const ZERG_MUTALISK: u16 = 43;
pub(super) const ZERG_INFESTED_TERRAN: u16 = 50;
pub(super) const HERO_YGGDRASILL: u16 = 55;
pub(super) const PROTOSS_SHUTTLE: u16 = 69;
pub(super) const PROTOSS_CARRIER: u16 = 72;
pub(super) const HERO_WARBRINGER: u16 = 81;
pub(super) const HERO_GANTRITHOR: u16 = 82;
pub(super) const PROTOSS_REAVER: u16 = 83;
pub(super) const TERRAN_BUNKER: u16 = 125;
pub(super) const ZERG_HATCHERY: u16 = 131;
pub(super) const ZERG_LAIR: u16 = 132;
pub(super) const ZERG_NYDUS_CANAL: u16 = 134;
pub(super) const ZERG_SPIRE: u16 = 141;
pub(super) const ZERG_CREEP_COLONY: u16 = 143;

// BWAPI `TechTypes::Enum` values.
pub(super) const TECH_STIM_PACKS: i32 = 0;
pub(super) const TECH_TANK_SIEGE_MODE: i32 = 5;
pub(super) const TECH_CLOAKING_FIELD: i32 = 9;
pub(super) const TECH_PERSONNEL_CLOAKING: i32 = 10;
pub(super) const TECH_BURROWING: i32 = 11;
pub(super) const TECH_ARCHON_WARP: i32 = 23;
pub(super) const TECH_DARK_ARCHON_MELD: i32 = 28;
pub(super) const TECH_HEALING: i32 = 34;

pub(super) fn tech_position_order(tech: i32) -> Option<u8> {
    Some(match tech {
        2 => ORDER_CAST_EMP_SHOCKWAVE,
        3 => ORDER_PLACE_MINE,
        4 => ORDER_CAST_SCANNER_SWEEP,
        14 => ORDER_CAST_DARK_SWARM,
        15 => ORDER_CAST_PLAGUE,
        17 => ORDER_CAST_ENSNARE,
        19 => ORDER_CAST_PSIONIC_STORM,
        21 => ORDER_CAST_RECALL,
        22 => ORDER_CAST_STASIS_FIELD,
        25 => ORDER_CAST_DISRUPTION_WEB,
        31 => ORDER_CAST_MAELSTROM,
        TECH_HEALING => ORDER_HEAL_MOVE,
        45 => ORDER_NUKE_PAINT,
        _ => return None,
    })
}

pub(super) fn tech_unit_order(tech: i32) -> Option<u8> {
    Some(match tech {
        1 => ORDER_CAST_LOCKDOWN,
        2 => ORDER_CAST_EMP_SHOCKWAVE,
        4 => ORDER_CAST_SCANNER_SWEEP,
        6 => ORDER_CAST_DEFENSIVE_MATRIX,
        7 => ORDER_CAST_IRRADIATE,
        8 => ORDER_FIRE_YAMATO_GUN,
        12 => ORDER_CAST_INFESTATION,
        13 => ORDER_CAST_SPAWN_BROODLINGS,
        14 => ORDER_CAST_DARK_SWARM,
        15 => ORDER_CAST_PLAGUE,
        16 => ORDER_CAST_CONSUME,
        17 => ORDER_CAST_ENSNARE,
        18 => ORDER_CAST_PARASITE,
        19 => ORDER_CAST_PSIONIC_STORM,
        20 => ORDER_CAST_HALLUCINATION,
        21 => ORDER_CAST_RECALL,
        22 => ORDER_CAST_STASIS_FIELD,
        24 => ORDER_CAST_RESTORATION,
        25 => ORDER_CAST_DISRUPTION_WEB,
        27 => ORDER_CAST_MIND_CONTROL,
        29 => ORDER_CAST_FEEDBACK,
        30 => ORDER_CAST_OPTICAL_FLARE,
        31 => ORDER_CAST_MAELSTROM,
        TECH_HEALING => ORDER_MEDIC_HEAL,
        45 => ORDER_NUKE_PAINT,
        _ => return None,
    })
}
