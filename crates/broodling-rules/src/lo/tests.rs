use super::*;
use crate::generated::{images, lo};

// Byte values below are quoted from a hex dump of the extracted files in
// `assets/casc-extracted/unit/`.

#[test]
fn pillbox_attack_matches_the_file() {
    // terran\pillbox.loa: 2 frames of 8 entries, both frames at byte 16:
    //   ff e5 0c e9 13 f2 11 f7 00 f9 ef f7 eb f3 f1 ea
    let attack = |frame, index| overlay_offset(ImageId(304), LoKind::Attack, frame, index);
    assert_eq!(attack(0, 0), Some((-1, -27)));
    assert_eq!(attack(1, 2), Some((19, -14)));
    assert_eq!(attack(1, 7), Some((-15, -22)));
    assert_eq!(attack(2, 0), None);
    assert_eq!(attack(0, 8), None);
}

#[test]
fn tank_turret_special_matches_the_file() {
    // terran\stankt.loa: 102 frames of 1 entry. Frames 0 and 1 are at 416 and 418 (`ff d9`),
    // frame 5 at 426 (`16 e1`), frame 101 at 458 (`ff d9`).
    let special = |frame| overlay_offset(ImageId(254), LoKind::Special, frame, 0);
    assert_eq!(special(0), Some((-1, -39)));
    assert_eq!(special(1), Some((-1, -39)));
    assert_eq!(special(5), Some((22, -31)));
    assert_eq!(special(101), Some((-1, -39)));
    assert_eq!(special(102), None);
}

#[test]
fn shield_frames_share_one_block() {
    // protoss\lshield.los (image 179): 17 frames of 32 entries, every frame at byte 0x4c:
    //   e8 d6 eb d6 ... e1 d6 e4 d6
    for frame in [0, 7, 16] {
        assert_eq!(shield_offset(ImageId(179), frame, 0), Some((-24, -42)));
        assert_eq!(shield_offset(ImageId(179), frame, 1), Some((-21, -42)));
        assert_eq!(shield_offset(ImageId(179), frame, 31), Some((-28, -42)));
    }
    assert_eq!(shield_offset(ImageId(179), 17, 0), None);
    assert_eq!(shield_offset(ImageId(179), 0, 32), None);
    // protoss\sshield.los (image 116) shares the same way: `00 f6 03 f6` at 0x4c.
    assert_eq!(shield_offset(ImageId(116), 9, 0), Some((0, -10)));
    assert_eq!(shield_offset(ImageId(116), 9, 1), Some((3, -10)));
}

#[test]
fn shield_regular_file_matches() {
    // protoss\mshield.los (image 0): frames at 0x4c and 0x8c, 0x40 bytes apart.
    assert_eq!(shield_offset(ImageId(0), 0, 0), Some((0, -18)));
    assert_eq!(shield_offset(ImageId(0), 0, 1), Some((3, -18)));
    assert_eq!(shield_offset(ImageId(0), 1, 31), Some((-4, -18)));
    assert_eq!(shield_offset(ImageId(0), 4, 0), Some((0, -18)));
}

#[test]
fn kinds_use_the_games_numbering() {
    assert_eq!(LoKind::Attack as u8, 0);
    assert_eq!(LoKind::Damage as u8, 1);
    assert_eq!(LoKind::Special as u8, 2);
    assert_eq!(LoKind::LandingDust as u8, 3);
    assert_eq!(LoKind::LiftOffDust as u8, 4);
}

#[test]
fn tables_match_the_images_columns() {
    let columns: [(&[Option<&Lo>], &[u32]); 6] = [
        (&lo::ATTACK, &images::ATTACK_OVERLAY),
        (&lo::DAMAGE, &images::DAMAGE_OVERLAY),
        (&lo::SPECIAL, &images::SPECIAL_OVERLAY),
        (&lo::LANDING_DUST, &images::LANDING_DUST_OVERLAY),
        (&lo::LIFT_OFF_DUST, &images::LIFT_OFF_DUST_OVERLAY),
        (&lo::SHIELD, &images::SHIELD_OVERLAY),
    ];
    for (tables, raw) in columns {
        assert_eq!(tables.len(), images::COUNT);
        for (table, &value) in tables.iter().zip(raw) {
            assert_eq!(table.is_some(), value != 0);
        }
    }
}

#[test]
fn every_table_is_complete() {
    let columns = [
        &lo::ATTACK,
        &lo::DAMAGE,
        &lo::SPECIAL,
        &lo::LANDING_DUST,
        &lo::LIFT_OFF_DUST,
        &lo::SHIELD,
    ];
    for table in columns.iter().flat_map(|c| c.iter().flatten()) {
        assert_eq!(
            table.offsets.len(),
            (table.frames * table.per_frame) as usize
        );
    }
}

#[test]
fn unknown_images_have_no_overlay() {
    assert_eq!(overlay_offset(ImageId(5000), LoKind::Attack, 0, 0), None);
    assert_eq!(shield_offset(ImageId(5000), 0, 0), None);
}

#[test]
fn grp_headers_match_the_files() {
    // avenger.grp `55 00 30 00 30 00`, marine.grp `e5 00 40 00 40 00`, scv.grp
    // `33 00 48 00 48 00`.
    let header = |image: usize| {
        (
            images::GRP_FRAMES[image],
            images::GRP_WIDTH[image],
            images::GRP_HEIGHT[image],
        )
    };
    assert_eq!(header(0), (85, 48, 48));
    assert_eq!(header(239), (229, 64, 64));
    assert_eq!(header(247), (51, 72, 72));
    assert_eq!(header(248), (51, 72, 72));
}

#[test]
fn every_image_has_a_grp() {
    assert!(images::GRP_FRAMES.iter().all(|&f| f > 0));
    assert!(images::GRP_WIDTH.iter().all(|&w| w > 0));
    assert!(images::GRP_HEIGHT.iter().all(|&h| h > 0));
}
