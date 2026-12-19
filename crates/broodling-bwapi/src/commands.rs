//! Translation from BWAPI 4.4 `UnitCommand` records into SC:R network command bytes.
//!
//! Every encoded unit command begins with an extended selection record (`0x63`) naming the
//! acting unit(s), followed by the corresponding SC:R action record. The resulting bytes are
//! fed straight into `broodling_core::live::LiveGame::step_turn` (or decoded for `Game::step_frame`).

mod ids;
#[cfg(test)]
mod tests;

use broodling_rules::generated::units;
use broodling_rules::special_ability;

use ids::*;

/// A BWAPI 4.4 `UnitCommand` without its shared-memory unit indices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnitCmd {
    pub kind: i32,
    pub x: i32,
    pub y: i32,
    pub extra: i32,
}

/// Actor metadata needed to translate a BWAPI command into SC:R bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActorInfo {
    /// SC:R native unit tag (`UnitTag::raw()`).
    pub tag: u32,
    /// Native unit type ID (`0..228`).
    pub unit_type: u16,
    /// Current pixel position.
    pub pos: (i16, i16),
    /// Whether the actor is currently cloaked (`status::CLOAKED`).
    pub is_cloaked: bool,
    /// Whether the actor is currently burrowed (`status::BURROWED`).
    pub is_burrowed: bool,
}

/// Target metadata needed when a command targets another unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetInfo {
    /// SC:R native unit tag (`UnitTag::raw()`).
    pub tag: u32,
    /// Native unit type ID (`0..228`).
    pub unit_type: u16,
    /// Current pixel position.
    pub pos: (i16, i16),
}

/// BWAPI 4.4 `UnitCommandTypes::Enum` values (`0..=43`).
pub mod kind {
    pub const ATTACK_MOVE: i32 = 0;
    pub const ATTACK_UNIT: i32 = 1;
    pub const BUILD: i32 = 2;
    pub const BUILD_ADDON: i32 = 3;
    pub const TRAIN: i32 = 4;
    pub const MORPH: i32 = 5;
    pub const RESEARCH: i32 = 6;
    pub const UPGRADE: i32 = 7;
    pub const SET_RALLY_POSITION: i32 = 8;
    pub const SET_RALLY_UNIT: i32 = 9;
    pub const MOVE: i32 = 10;
    pub const PATROL: i32 = 11;
    pub const HOLD_POSITION: i32 = 12;
    pub const STOP: i32 = 13;
    pub const FOLLOW: i32 = 14;
    pub const GATHER: i32 = 15;
    pub const RETURN_CARGO: i32 = 16;
    pub const REPAIR: i32 = 17;
    pub const BURROW: i32 = 18;
    pub const UNBURROW: i32 = 19;
    pub const CLOAK: i32 = 20;
    pub const DECLOAK: i32 = 21;
    pub const SIEGE: i32 = 22;
    pub const UNSIEGE: i32 = 23;
    pub const LIFT: i32 = 24;
    pub const LAND: i32 = 25;
    pub const LOAD: i32 = 26;
    pub const UNLOAD: i32 = 27;
    pub const UNLOAD_ALL: i32 = 28;
    pub const UNLOAD_ALL_POSITION: i32 = 29;
    pub const RIGHT_CLICK_POSITION: i32 = 30;
    pub const RIGHT_CLICK_UNIT: i32 = 31;
    pub const HALT_CONSTRUCTION: i32 = 32;
    pub const CANCEL_CONSTRUCTION: i32 = 33;
    pub const CANCEL_ADDON: i32 = 34;
    pub const CANCEL_TRAIN: i32 = 35;
    pub const CANCEL_TRAIN_SLOT: i32 = 36;
    pub const CANCEL_MORPH: i32 = 37;
    pub const CANCEL_RESEARCH: i32 = 38;
    pub const CANCEL_UPGRADE: i32 = 39;
    pub const USE_TECH: i32 = 40;
    pub const USE_TECH_POSITION: i32 = 41;
    pub const USE_TECH_UNIT: i32 = 42;
    pub const PLACE_COP: i32 = 43;
}

/// Appends the SC:R network command records for one BWAPI [`UnitCmd`] onto `out`.
///
/// Returns `true` if the command was valid and encoded, `false` if unsupported or malformed.
pub fn encode_unit_command(
    cmd: UnitCmd,
    actor: ActorInfo,
    target: Option<TargetInfo>,
    map_tiles: (u16, u16),
    out: &mut Vec<u8>,
) -> bool {
    if actor.tag == 0 || actor.unit_type > MAX_UNIT_TYPE || map_tiles.0 == 0 || map_tiles.1 == 0 {
        return false;
    }

    let queued = cmd.extra != 0;
    let start = out.len();

    // Archon Warp and Dark Archon Meld require both templars in the selection.
    if cmd.kind == kind::USE_TECH_UNIT
        && matches!(cmd.extra, TECH_ARCHON_WARP | TECH_DARK_ARCHON_MELD)
    {
        let Some(t) = target.filter(|t| t.tag != 0 && t.tag != actor.tag) else {
            return false;
        };
        push_select(out, &[actor.tag, t.tag]);
        out.push(if cmd.extra == TECH_ARCHON_WARP {
            CMD_MERGE_ARCHON
        } else {
            CMD_MERGE_DARK_ARCHON
        });
        return true;
    }

    push_select(out, &[actor.tag]);

    let ok = match cmd.kind {
        kind::ATTACK_MOVE => {
            if let Some((x, y)) = clamp_pixel(cmd.x, cmd.y, map_tiles) {
                let order = if actor.unit_type == ZERG_INFESTED_TERRAN {
                    ORDER_ATTACK1
                } else {
                    ORDER_ATTACK_MOVE
                };
                push_targeted_order(out, x, y, 0, order, queued);
                true
            } else {
                false
            }
        }
        kind::ATTACK_UNIT => {
            if let Some(t) = target.filter(|t| t.tag != 0)
                && let Some((x, y)) = clamp_pixel(i32::from(t.pos.0), i32::from(t.pos.1), map_tiles)
            {
                push_targeted_order(out, x, y, t.tag, attack_unit_order(actor.unit_type), queued);
                true
            } else {
                false
            }
        }
        kind::BUILD => {
            if let Some((tx, ty)) = tile_position(cmd.x, cmd.y, map_tiles)
                && let Some(ut) = unit_type(cmd.extra)
            {
                let order = if actor.unit_type == ZERG_NYDUS_CANAL && ut == ZERG_NYDUS_CANAL {
                    ORDER_BUILD_NYDUS_EXIT
                } else if is_addon(ut) {
                    ORDER_PLACE_ADDON
                } else {
                    match race_of_unit(ut) {
                        Some(0) => ORDER_DRONE_START_BUILD,
                        Some(1) => ORDER_PLACE_BUILDING,
                        Some(2) => ORDER_PLACE_PROTOSS_BUILDING,
                        _ => return rollback(out, start),
                    }
                };
                push_build(out, order, tx, ty, ut);
                true
            } else {
                false
            }
        }
        kind::BUILD_ADDON => {
            if let Some(addon_type) = unit_type(cmd.extra)
                && is_addon(addon_type)
            {
                let (px, py) = parent_top_left_tile(actor.pos, actor.unit_type);
                if let Some((tx, ty)) = tile_position(px + 4, py + 1, map_tiles) {
                    push_build(out, ORDER_PLACE_ADDON, tx, ty, addon_type);
                    true
                } else {
                    false
                }
            } else {
                false
            }
        }
        kind::TRAIN => {
            if let Some(ut) = unit_type(cmd.extra) {
                match actor.unit_type {
                    PROTOSS_CARRIER | HERO_GANTRITHOR | PROTOSS_REAVER | HERO_WARBRINGER => {
                        out.push(CMD_TRAIN_FIGHTER);
                    }
                    ZERG_LARVA | ZERG_MUTALISK | ZERG_HYDRALISK => {
                        push_u16_cmd(out, CMD_UNIT_MORPH, ut);
                    }
                    ZERG_HATCHERY | ZERG_LAIR | ZERG_SPIRE | ZERG_CREEP_COLONY => {
                        push_u16_cmd(out, CMD_BUILDING_MORPH, ut);
                    }
                    _ => push_u16_cmd(out, CMD_TRAIN, ut),
                }
                true
            } else {
                false
            }
        }
        kind::MORPH => {
            if let Some(ut) = unit_type(cmd.extra) {
                let id = if is_building(ut) {
                    CMD_BUILDING_MORPH
                } else {
                    CMD_UNIT_MORPH
                };
                push_u16_cmd(out, id, ut);
                true
            } else {
                false
            }
        }
        kind::RESEARCH => {
            if let Some(tech) = tech_type(cmd.extra) {
                out.extend_from_slice(&[CMD_RESEARCH, tech]);
                true
            } else {
                false
            }
        }
        kind::UPGRADE => {
            if let Some(up) = upgrade_type(cmd.extra) {
                out.extend_from_slice(&[CMD_UPGRADE, up]);
                true
            } else {
                false
            }
        }
        kind::SET_RALLY_POSITION => {
            if let Some((x, y)) = clamp_pixel(cmd.x, cmd.y, map_tiles) {
                push_targeted_order(out, x, y, 0, ORDER_RALLY_TILE, false);
                true
            } else {
                false
            }
        }
        kind::SET_RALLY_UNIT => {
            if let Some(t) = target.filter(|t| t.tag != 0)
                && let Some((x, y)) = clamp_pixel(i32::from(t.pos.0), i32::from(t.pos.1), map_tiles)
            {
                push_targeted_order(out, x, y, t.tag, ORDER_RALLY_UNIT, false);
                true
            } else {
                false
            }
        }
        kind::MOVE => {
            if let Some((x, y)) = clamp_pixel(cmd.x, cmd.y, map_tiles) {
                push_targeted_order(out, x, y, 0, ORDER_MOVE, queued);
                true
            } else {
                false
            }
        }
        kind::PATROL => {
            if let Some((x, y)) = clamp_pixel(cmd.x, cmd.y, map_tiles) {
                push_targeted_order(out, x, y, 0, ORDER_PATROL, queued);
                true
            } else {
                false
            }
        }
        kind::HOLD_POSITION => {
            out.extend_from_slice(&[CMD_HOLD_POSITION, u8::from(queued)]);
            true
        }
        kind::STOP => {
            match actor.unit_type {
                PROTOSS_REAVER | HERO_WARBRINGER => out.push(CMD_REAVER_STOP),
                PROTOSS_CARRIER | HERO_GANTRITHOR => out.push(CMD_CARRIER_STOP),
                _ => out.extend_from_slice(&[CMD_STOP, u8::from(queued)]),
            }
            true
        }
        kind::FOLLOW => {
            if let Some(t) = target.filter(|t| t.tag != 0)
                && let Some((x, y)) = clamp_pixel(i32::from(t.pos.0), i32::from(t.pos.1), map_tiles)
            {
                push_targeted_order(out, x, y, t.tag, ORDER_FOLLOW, queued);
                true
            } else {
                false
            }
        }
        kind::GATHER => {
            if let Some(t) = target.filter(|t| t.tag != 0)
                && let Some((x, y)) = clamp_pixel(i32::from(t.pos.0), i32::from(t.pos.1), map_tiles)
            {
                push_targeted_order(out, x, y, t.tag, ORDER_HARVEST1, queued);
                true
            } else {
                false
            }
        }
        kind::RETURN_CARGO => {
            out.extend_from_slice(&[CMD_RETURN_CARGO, u8::from(queued)]);
            true
        }
        kind::REPAIR => {
            if let Some(t) = target.filter(|t| t.tag != 0)
                && let Some((x, y)) = clamp_pixel(i32::from(t.pos.0), i32::from(t.pos.1), map_tiles)
            {
                push_targeted_order(out, x, y, t.tag, ORDER_REPAIR, queued);
                true
            } else {
                false
            }
        }
        kind::BURROW => {
            out.extend_from_slice(&[CMD_BURROW, 0]);
            true
        }
        kind::UNBURROW => {
            out.extend_from_slice(&[CMD_UNBURROW, 0]);
            true
        }
        kind::CLOAK => {
            out.extend_from_slice(&[CMD_CLOAK, 0]);
            true
        }
        kind::DECLOAK => {
            out.extend_from_slice(&[CMD_DECLOAK, 0]);
            true
        }
        kind::SIEGE => {
            out.extend_from_slice(&[CMD_SIEGE, 0]);
            true
        }
        kind::UNSIEGE => {
            out.extend_from_slice(&[CMD_UNSIEGE, 0]);
            true
        }
        kind::LIFT => {
            if is_flying_building(actor.unit_type) {
                out.push(CMD_LIFT_OFF);
                out.extend_from_slice(&actor.pos.0.to_le_bytes());
                out.extend_from_slice(&actor.pos.1.to_le_bytes());
                true
            } else {
                false
            }
        }
        kind::LAND => {
            if is_flying_building(actor.unit_type)
                && let Some((tx, ty)) = tile_position(cmd.x, cmd.y, map_tiles)
            {
                push_build(out, ORDER_BUILDING_LAND, tx, ty, actor.unit_type);
                true
            } else {
                false
            }
        }
        kind::LOAD => {
            if let Some(t) = target.filter(|t| t.tag != 0)
                && let Some((x, y)) = clamp_pixel(i32::from(t.pos.0), i32::from(t.pos.1), map_tiles)
            {
                if actor.unit_type == TERRAN_BUNKER {
                    push_targeted_order(out, x, y, t.tag, ORDER_PICKUP_BUNKER, queued);
                    true
                } else if is_transport(actor.unit_type) {
                    push_targeted_order(out, x, y, t.tag, ORDER_PICKUP_TRANSPORT, queued);
                    true
                } else if t.unit_type == TERRAN_BUNKER || is_transport(t.unit_type) {
                    push_right_click(out, x, y, t.tag, queued);
                    true
                } else {
                    false
                }
            } else {
                false
            }
        }
        kind::UNLOAD => {
            if let Some(t) = target.filter(|t| t.tag != 0) {
                out.push(CMD_UNLOAD_EXT);
                out.extend_from_slice(&t.tag.to_le_bytes());
                true
            } else {
                false
            }
        }
        kind::UNLOAD_ALL => {
            if actor.unit_type == TERRAN_BUNKER {
                out.extend_from_slice(&[CMD_UNLOAD_ALL, u8::from(queued)]);
                true
            } else if let Some((x, y)) =
                clamp_pixel(i32::from(actor.pos.0), i32::from(actor.pos.1), map_tiles)
            {
                push_targeted_order(out, x, y, 0, ORDER_MOVE_UNLOAD, queued);
                true
            } else {
                false
            }
        }
        kind::UNLOAD_ALL_POSITION => {
            if let Some((x, y)) = clamp_pixel(cmd.x, cmd.y, map_tiles) {
                push_targeted_order(out, x, y, 0, ORDER_MOVE_UNLOAD, queued);
                true
            } else {
                false
            }
        }
        kind::RIGHT_CLICK_POSITION => {
            if let Some((x, y)) = clamp_pixel(cmd.x, cmd.y, map_tiles) {
                push_right_click(out, x, y, 0, queued);
                true
            } else {
                false
            }
        }
        kind::RIGHT_CLICK_UNIT => {
            if let Some(t) = target.filter(|t| t.tag != 0)
                && let Some((x, y)) = clamp_pixel(i32::from(t.pos.0), i32::from(t.pos.1), map_tiles)
            {
                push_right_click(out, x, y, t.tag, queued);
                true
            } else {
                false
            }
        }
        kind::HALT_CONSTRUCTION => {
            out.extend_from_slice(&[CMD_STOP, 0]);
            true
        }
        kind::CANCEL_CONSTRUCTION => {
            out.push(CMD_CANCEL_CONSTRUCTION);
            true
        }
        kind::CANCEL_ADDON => {
            out.push(CMD_CANCEL_ADDON);
            true
        }
        kind::CANCEL_TRAIN => {
            if cmd.extra <= 0 {
                push_u16_cmd(out, CMD_CANCEL_TRAIN, CANCEL_TRAIN_LAST);
                true
            } else {
                false
            }
        }
        kind::CANCEL_TRAIN_SLOT => {
            if let Ok(slot) = u16::try_from(cmd.extra)
                && slot < 5
            {
                push_u16_cmd(out, CMD_CANCEL_TRAIN, slot);
                true
            } else {
                false
            }
        }
        kind::CANCEL_MORPH => {
            out.push(if is_building(actor.unit_type) {
                CMD_CANCEL_CONSTRUCTION
            } else {
                CMD_CANCEL_MORPH
            });
            true
        }
        kind::CANCEL_RESEARCH => {
            out.push(CMD_CANCEL_RESEARCH);
            true
        }
        kind::CANCEL_UPGRADE => {
            out.push(CMD_CANCEL_UPGRADE);
            true
        }
        kind::USE_TECH => match cmd.extra {
            TECH_STIM_PACKS => {
                out.push(CMD_STIM_PACK);
                true
            }
            TECH_TANK_SIEGE_MODE => {
                let id = if matches!(actor.unit_type, TERRAN_SIEGE_TANK_SIEGE | HERO_DUKE_SIEGE) {
                    CMD_UNSIEGE
                } else {
                    CMD_SIEGE
                };
                out.extend_from_slice(&[id, 0]);
                true
            }
            TECH_CLOAKING_FIELD | TECH_PERSONNEL_CLOAKING => {
                let id = if actor.is_cloaked {
                    CMD_DECLOAK
                } else {
                    CMD_CLOAK
                };
                out.extend_from_slice(&[id, 0]);
                true
            }
            TECH_BURROWING => {
                let id = if actor.is_burrowed {
                    CMD_UNBURROW
                } else {
                    CMD_BURROW
                };
                out.extend_from_slice(&[id, 0]);
                true
            }
            _ => false,
        },
        kind::USE_TECH_POSITION => {
            if let Some((x, y)) = clamp_pixel(cmd.x, cmd.y, map_tiles)
                && let Some(order) = tech_position_order(cmd.extra)
            {
                push_targeted_order(out, x, y, 0, order, false);
                true
            } else {
                false
            }
        }
        kind::USE_TECH_UNIT => {
            if let Some(t) = target.filter(|t| t.tag != 0)
                && let Some((x, y)) = clamp_pixel(i32::from(t.pos.0), i32::from(t.pos.1), map_tiles)
                && let Some(order) = tech_unit_order(cmd.extra)
            {
                push_targeted_order(out, x, y, t.tag, order, false);
                true
            } else {
                false
            }
        }
        kind::PLACE_COP => {
            if let Some((tx, ty)) = tile_position(cmd.x, cmd.y, map_tiles) {
                push_build(out, ORDER_CTF_COP_INIT, tx, ty, actor.unit_type);
                true
            } else {
                false
            }
        }
        _ => false,
    };

    if !ok {
        out.truncate(start);
    }
    ok
}

/// Encodes a SC:R pause (`0x10`) or resume (`0x11`) command.
pub fn encode_pause(pause: bool, out: &mut Vec<u8>) {
    out.push(if pause { CMD_PAUSE } else { CMD_RESUME });
}

/// Encodes a SC:R shared-vision (`0x0d`) command.
pub fn encode_shared_vision(mask: u16, out: &mut Vec<u8>) {
    out.push(CMD_SHARED_VISION);
    out.extend_from_slice(&mask.to_le_bytes());
}

/// Encodes a SC:R alliance (`0x0e`) command.
pub fn encode_alliance(values: u32, out: &mut Vec<u8>) {
    out.push(CMD_ALLIANCE);
    out.extend_from_slice(&values.to_le_bytes());
}

fn rollback(out: &mut Vec<u8>, start: usize) -> bool {
    out.truncate(start);
    false
}

fn push_select(out: &mut Vec<u8>, tags: &[u32]) {
    out.push(CMD_SELECT_EXT);
    out.push(tags.len() as u8);
    for &tag in tags {
        out.extend_from_slice(&tag.to_le_bytes());
    }
}

fn push_targeted_order(out: &mut Vec<u8>, x: u16, y: u16, target: u32, order: u8, queued: bool) {
    out.push(CMD_TARGETED_ORDER_EXT);
    out.extend_from_slice(&x.to_le_bytes());
    out.extend_from_slice(&y.to_le_bytes());
    out.extend_from_slice(&target.to_le_bytes());
    out.extend_from_slice(&NO_FOW_TARGET.to_le_bytes());
    out.push(order);
    out.push(u8::from(queued));
}

fn push_right_click(out: &mut Vec<u8>, x: u16, y: u16, target: u32, queued: bool) {
    out.push(CMD_RIGHT_CLICK_EXT);
    out.extend_from_slice(&x.to_le_bytes());
    out.extend_from_slice(&y.to_le_bytes());
    out.extend_from_slice(&target.to_le_bytes());
    out.extend_from_slice(&NO_FOW_TARGET.to_le_bytes());
    out.push(u8::from(queued));
}

fn push_build(out: &mut Vec<u8>, order: u8, tx: u16, ty: u16, unit_type: u16) {
    out.push(CMD_BUILD);
    out.push(order);
    out.extend_from_slice(&tx.to_le_bytes());
    out.extend_from_slice(&ty.to_le_bytes());
    out.extend_from_slice(&unit_type.to_le_bytes());
}

fn push_u16_cmd(out: &mut Vec<u8>, id: u8, value: u16) {
    out.push(id);
    out.extend_from_slice(&value.to_le_bytes());
}

fn attack_unit_order(actor_type: u16) -> u8 {
    match actor_type {
        PROTOSS_CARRIER | HERO_GANTRITHOR => ORDER_CARRIER_ATTACK,
        PROTOSS_REAVER | HERO_WARBRINGER => ORDER_REAVER_ATTACK,
        _ if is_building(actor_type) => ORDER_TOWER_ATTACK,
        _ => ORDER_ATTACK1,
    }
}

fn is_building(unit_type: u16) -> bool {
    units::SPECIAL_ABILITY_FLAGS
        .get(usize::from(unit_type))
        .is_some_and(|&f| f & special_ability::BUILDING != 0)
}

fn is_flying_building(unit_type: u16) -> bool {
    units::SPECIAL_ABILITY_FLAGS
        .get(usize::from(unit_type))
        .is_some_and(|&f| f & special_ability::FLYING_BUILDING != 0)
}

fn is_addon(unit_type: u16) -> bool {
    units::SPECIAL_ABILITY_FLAGS
        .get(usize::from(unit_type))
        .is_some_and(|&f| f & special_ability::ADDON != 0)
}

fn is_transport(unit_type: u16) -> bool {
    matches!(
        unit_type,
        TERRAN_DROPSHIP | PROTOSS_SHUTTLE | ZERG_OVERLORD | HERO_YGGDRASILL
    )
}

fn race_of_unit(unit_type: u16) -> Option<u8> {
    let g = *units::STAR_EDIT_GROUP_FLAGS.get(usize::from(unit_type))?;
    if g & 0x01 != 0 {
        Some(0)
    } else if g & 0x02 != 0 {
        Some(1)
    } else if g & 0x04 != 0 {
        Some(2)
    } else {
        None
    }
}

fn parent_top_left_tile(pos: (i16, i16), unit_type: u16) -> (i32, i32) {
    let [pw, ph] = units::PLACEBOX_SIZE[usize::from(unit_type)];
    (
        (i32::from(pos.0) - i32::from(pw) / 2).abs() / 32,
        (i32::from(pos.1) - i32::from(ph) / 2).abs() / 32,
    )
}

fn unit_type(extra: i32) -> Option<u16> {
    (0..=i32::from(MAX_UNIT_TYPE))
        .contains(&extra)
        .then_some(extra as u16)
}

fn tech_type(extra: i32) -> Option<u8> {
    (0..44).contains(&extra).then_some(extra as u8)
}

fn upgrade_type(extra: i32) -> Option<u8> {
    (0..61).contains(&extra).then_some(extra as u8)
}

/// Clamps a pixel position into the map bounds (as BWAPI `Position::makeValid()` does).
fn clamp_pixel(x: i32, y: i32, map_tiles: (u16, u16)) -> Option<(u16, u16)> {
    let max_x = i32::from(map_tiles.0) * 32 - 1;
    let max_y = i32::from(map_tiles.1) * 32 - 1;
    if max_x < 0 || max_y < 0 {
        return None;
    }
    let cx = x.clamp(0, max_x) as u16;
    let cy = y.clamp(0, max_y) as u16;
    Some((cx, cy))
}

fn tile_position(x: i32, y: i32, map_tiles: (u16, u16)) -> Option<(u16, u16)> {
    let x = u16::try_from(x).ok()?;
    let y = u16::try_from(y).ok()?;
    (x < map_tiles.0 && y < map_tiles.1).then_some((x, y))
}
