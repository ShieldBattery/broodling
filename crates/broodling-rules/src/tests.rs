use crate::generated::{flingy, images, orders, sprites, techdata, units, upgrades, weapons};

/// Asserts each listed column has exactly the table's entry count.
macro_rules! full_columns {
    ($table:ident: $($col:ident),+ $(,)?) => {
        $(assert_eq!(
            $table::$col.len(),
            $table::COUNT,
            concat!(stringify!($table), "::", stringify!($col))
        );)+
    };
}

/// Asserts a sub-range column ends exactly at entry `end` of the table.
macro_rules! part_column {
    ($table:ident::$col:ident, $first:ident, $end:expr) => {
        assert_eq!(
            $table::$first + $table::$col.len(),
            $end,
            concat!(stringify!($table), "::", stringify!($col))
        );
    };
}

#[test]
fn table_counts() {
    assert_eq!(units::COUNT, 228);
    assert_eq!(weapons::COUNT, 130);
    assert_eq!(flingy::COUNT, 209);
    assert_eq!(sprites::COUNT, 517);
    assert_eq!(images::COUNT, 999);
    assert_eq!(orders::COUNT, 189);
    assert_eq!(techdata::COUNT, 44);
    assert_eq!(upgrades::COUNT, 61);
}

#[test]
fn units_columns() {
    full_columns!(units: FLINGY, SUB_UNIT_1, SUB_UNIT_2, CONSTRUCTION_IMAGE, UNIT_DIRECTION,
        SHIELD_ENABLED, SHIELD_AMOUNT, HIT_POINTS, ELEVATION_LEVEL, UNKNOWN_0, SUB_LABEL,
        COMPUTER_AI_IDLE, HUMAN_AI_IDLE, RETURN_TO_IDLE, ATTACK_UNIT, ATTACK_MOVE, GROUND_WEAPON,
        MAX_GROUND_HITS, AIR_WEAPON, MAX_AIR_HITS, AI_INTERNAL, SPECIAL_ABILITY_FLAGS,
        TARGET_ACQUISITION_RANGE, SIGHT_RANGE, ARMOR_UPGRADE, UNIT_SIZE, ARMOR, RIGHT_CLICK_ACTION,
        WHAT_SOUND_START, WHAT_SOUND_END, PLACEBOX_SIZE, BOUNDS, PORTRAIT, MINERAL_COST,
        VESPENE_COST, BUILD_TIME, REQUIREMENT_INDEX, STAR_EDIT_GROUP_FLAGS, SUPPLY_PROVIDED,
        SUPPLY_REQUIRED, SPACE_REQUIRED, SPACE_PROVIDED, BUILD_SCORE, DESTROY_SCORE,
        UNIT_MAP_STRING, BROOD_WAR_UNIT_FLAG, STAR_EDIT_AVAILABILITY_FLAG);
    // Buildings are units 106..=201.
    part_column!(units::INFESTATION, INFESTATION_FIRST, 202);
    part_column!(units::ADDON_SIZE, ADDON_SIZE_FIRST, 202);
    assert_eq!(units::INFESTATION_FIRST, 106);
    // The sound columns cover the 106 unit entries.
    part_column!(units::READY_SOUND, READY_SOUND_FIRST, 106);
    part_column!(units::PISS_SOUND_START, PISS_SOUND_START_FIRST, 106);
    part_column!(units::PISS_SOUND_END, PISS_SOUND_END_FIRST, 106);
    part_column!(units::YES_SOUND_START, YES_SOUND_START_FIRST, 106);
    part_column!(units::YES_SOUND_END, YES_SOUND_END_FIRST, 106);
}

#[test]
fn weapons_columns() {
    full_columns!(weapons: LABEL, FLINGY, UNUSED, TARGET_FLAGS, MINIMUM_RANGE, MAXIMUM_RANGE,
        DAMAGE_UPGRADE, DAMAGE_TYPE, BULLET_TYPE, REMOVE_AFTER, HIT_TYPE, INNER_SPLASH_RADIUS,
        MEDIUM_SPLASH_RADIUS, OUTER_SPLASH_RADIUS, DAMAGE_AMOUNT, DAMAGE_BONUS, WEAPON_COOLDOWN,
        PROJECTILE_COUNT, ATTACK_ANGLE, LAUNCH_SPIN, FORWARD_OFFSET, UPWARD_OFFSET,
        TARGET_ERROR_MESSAGE, ICON);
}

#[test]
fn flingy_columns() {
    full_columns!(flingy: SPRITE, SPEED, ACCELERATION, HALT_DISTANCE, TURN_RADIUS, UNUSED,
        MOVEMENT_CONTROL);
}

#[test]
fn sprites_columns() {
    full_columns!(sprites: IMAGE, UNKNOWN_0, VISIBLE);
    part_column!(sprites::HEALTH_BAR, HEALTH_BAR_FIRST, sprites::COUNT);
    part_column!(
        sprites::SELECTION_CIRCLE,
        SELECTION_CIRCLE_FIRST,
        sprites::COUNT
    );
    part_column!(
        sprites::SELECTION_CIRCLE_OFFSET,
        SELECTION_CIRCLE_OFFSET_FIRST,
        sprites::COUNT
    );
    assert_eq!(sprites::HEALTH_BAR_FIRST, 130);
}

#[test]
fn images_columns() {
    full_columns!(images: GRP, HAS_DIRECTIONAL_FRAMES, CLICKABLE, USE_FULL_ISCRIPT, ALWAYS_VISIBLE,
        RENDER_STYLE, COLOR_SHIFT, ISCRIPT, SHIELD_OVERLAY, ATTACK_OVERLAY, DAMAGE_OVERLAY,
        SPECIAL_OVERLAY, LANDING_DUST_OVERLAY, LIFT_OFF_DUST_OVERLAY);
}

#[test]
fn orders_columns() {
    full_columns!(orders: LABEL, USE_WEAPON_TARGETING, UNKNOWN_2, UNKNOWN_3, UNKNOWN_4, UNKNOWN_5,
        INTERRUPTIBLE, UNKNOWN_7, QUEUEABLE, UNKNOWN_9, UNKNOWN_10, UNKNOWN_11, UNKNOWN_12, WEAPON,
        TECH, ANIMATION, HIGHLIGHT, REQUIREMENTS, OBSCURED_ORDER);
}

#[test]
fn techdata_columns() {
    full_columns!(techdata: MINERAL_COST, GAS_COST, RESEARCH_TIME, ENERGY_COST, UNKNOWN, ICON,
        LABEL, RACE, UNUSED, BROOD_WAR);
}

#[test]
fn upgrades_columns() {
    full_columns!(upgrades: MINERAL_COST_BASE, MINERAL_COST_FACTOR, GAS_COST_BASE,
        GAS_COST_FACTOR, RESEARCH_TIME_BASE, RESEARCH_TIME_FACTOR, UNKNOWN, ICON, LABEL, RACE,
        MAX_LEVEL, BROOD_WAR);
}

#[test]
fn marine_in_units() {
    // Terran Marine is unit 0; hit points are stored as 24.8 fixed point.
    assert_eq!(units::HIT_POINTS[0], 40 * 256);
    assert_eq!(units::MINERAL_COST[0], 50);
    assert_eq!(units::VESPENE_COST[0], 0);
    assert_eq!(units::BUILD_TIME[0], 360);
    assert_eq!(units::SIGHT_RANGE[0], 7);
    assert_eq!(units::SUPPLY_REQUIRED[0], 2); // half-supply units: 2 is one supply
    assert_eq!(units::FLINGY[0], 78);
    assert_eq!(units::GROUND_WEAPON[0], 0);
    assert_eq!(units::PLACEBOX_SIZE[0], [17, 20]);
    assert_eq!(units::BOUNDS[0], [8, 9, 8, 10]); // left, top, right, bottom
    assert_eq!(units::SPECIAL_ABILITY_FLAGS[0], 402_718_720);
}

#[test]
fn weapons_flingy_sprites_images() {
    // Weapon 0 is the marine's gauss rifle.
    assert_eq!(weapons::DAMAGE_AMOUNT[0], 6);
    assert_eq!(weapons::DAMAGE_BONUS[0], 1);
    assert_eq!(weapons::MAXIMUM_RANGE[0], 128);
    assert_eq!(weapons::WEAPON_COOLDOWN[0], 15);
    assert_eq!(weapons::FLINGY[0], 142);
    // Flingy 0 is the first unit flingy; speed and halt distance are 32-bit.
    assert_eq!(flingy::SPRITE[0], 130);
    assert_eq!(flingy::SPEED[0], 1707);
    assert_eq!(flingy::ACCELERATION[0], 107);
    assert_eq!(flingy::HALT_DISTANCE[0], 13616);
    assert_eq!(flingy::TURN_RADIUS[0], 40);
    // Entry 0 of the sprite sub-range columns is sprite 130.
    assert_eq!(sprites::IMAGE[sprites::HEALTH_BAR_FIRST], 0);
    assert_eq!(sprites::HEALTH_BAR[0], 19);
    assert_eq!(sprites::SELECTION_CIRCLE[0], 0);
    assert_eq!(sprites::SELECTION_CIRCLE_OFFSET[0], 6);
    // Image 1 has a 32-bit iscript id.
    assert_eq!(images::GRP[1], 1);
    assert_eq!(images::ISCRIPT[1], 275);
    // neobrood stores overlay ids minus one, so its 1 is the raw 2.
    assert_eq!(images::SHIELD_OVERLAY[1], 2);
}

#[test]
fn orders_techs_upgrades() {
    assert_eq!(orders::WEAPON[0], 130);
    assert_eq!(orders::TECH[0], 44);
    assert_eq!(orders::ANIMATION[0], 28);
    assert_eq!(orders::OBSCURED_ORDER[1], 1);
    // Tech 0 is Stim Packs.
    assert_eq!(techdata::MINERAL_COST[0], 100);
    assert_eq!(techdata::GAS_COST[0], 100);
    assert_eq!(techdata::RESEARCH_TIME[0], 1200);
    assert_eq!(techdata::ENERGY_COST[1], 100);
    // Upgrade 0 is Terran Infantry Armor.
    assert_eq!(upgrades::MINERAL_COST_BASE[0], 100);
    assert_eq!(upgrades::MAX_LEVEL[0], 3);
}
