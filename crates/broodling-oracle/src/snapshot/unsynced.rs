//! What in a snapshot is not simulation state, by rule.
//!
//! Three mechanisms, one per shape of unsynced state:
//! - **[`Local`]** wraps every whole field that is viewer-local or rendering state. It is decoded
//!   and printed, but `==` and `Hash` ignore it, so two snapshots of the same game state compare
//!   equal whatever the viewer did (a test over two runs of one replay checks exactly that), and
//!   a comparison that walks the synced fields never sees it.
//! - **Predicates** for values that sit inside synced fields: [`is_local_image`],
//!   [`synced_tile_flags`], [`synced_tile_id`], [`SPRITE_FLAGS_LOCAL`].
//! - **Tags** on records that are synced in shape but owned by local vision: `fog` on
//!   [`SpriteSnap`](super::SpriteSnap) and [`ImageSnap`](super::ImageSnap).
//!
//! [`UNSYNCED`] lists all of it, with the reason and the evidence.

use std::fmt;
use std::hash::{Hash, Hasher};

/// Viewer-local or rendering state: kept for completeness, invisible to `==` and `Hash`.
#[derive(Clone, Copy, Default)]
pub struct Local<T>(pub T);

impl<T> PartialEq for Local<T> {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl<T> Eq for Local<T> {}

impl<T> Hash for Local<T> {
    fn hash<H: Hasher>(&self, _: &mut H) {}
}

impl<T: fmt::Debug> fmt::Debug for Local<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Local({:?})", self.0)
    }
}

/// `images.dat` ids of the health bar (0x230) and the selection circles (0x231..=0x244, solid
/// then dashed): every image running iscript 0x121 (`sprites.md` 8.1). They come from pools of
/// their own that the dumps do not hold (`init_images`: 12 health bars, 80 circles),
/// so the snapshot leaves them out of a sprite's image list: `Pool::walk_both` passes them. A
/// stock capture never has one, since the capturing viewer selects nothing; a ShieldBattery-mode
/// capture of a shared control game does, where a teammate's selection gives the viewer's view a
/// dashed circle (`add_shared_team_selection_visual`, only under `is_team_game`). The
/// predicate is for code that walks an image list built some other way.
pub const fn is_local_image(image_id: u16) -> bool {
    matches!(image_id, 0x230..=0x244)
}

/// Sprite flag bits owned by selection display: 0x1 (has a selection circle, `sprites.md` 2.2)
/// and, by OpenBW's numbering, 0x2..0x8 (dashed circle, health bar). Never set in a dump, since
/// the capturing viewer selects nothing.
pub const SPRITE_FLAGS_LOCAL: u8 = 0x0f;

/// Image flag bit owned by rendering: 0x1, redraw (`sprites.md` 2.1). It differs between two runs
/// of one replay at the same frame.
pub const IMAGE_FLAGS_LOCAL: u16 = 0x1;

/// Tile flag bit owned by local vision: 0x4000_0000, creep as this client draws it (`creep.md`
/// 2.5, `map-init.md` 2.4).
pub const TILE_FLAGS_LOCAL: u32 = 0x4000_0000;

/// A tile's flag word without its local bit.
pub const fn synced_tile_flags(flags: u32) -> u32 {
    flags & !TILE_FLAGS_LOCAL
}

/// A tile id as the simulation sees it: a creep tile (cv5 group 1, ids 0x10..=0x1c) loses its
/// subtile, which the unsynced C runtime generator picks (`creep.md` 2.6).
pub const fn synced_tile_id(id: u16) -> u16 {
    if id & 0x7ff0 == 0x10 { id & !0xf } else { id }
}

/// Draw function whose parameter is a pointer to a remap table, not state.
pub const DRAWFUNC_REMAP: u8 = 9;

/// Every piece of unsynced state the snapshot holds or deliberately leaves out: what, then why.
pub const UNSYNCED: &[(&str, &str)] = &[
    (
        "ImageSnap.local (map and screen position, GRP bounds, redraw flag)",
        "rendering state; map_position, screen_position, grp_bounds and flag 0x1 differ between \
         runA and runB at the same frame (sprites.md 2.1, 9)",
    ),
    (
        "ImageSnap.local.remap_table (drawfunc_param of draw function 9)",
        "a heap pointer to a remap table: differs between runA and runB; the synced \
         drawfunc_param reads 0 for such an image",
    ),
    (
        "SpriteSnap.local (selection flash timer, stored position words), \
         SpriteSnap.selection_index, SpriteSnap.flags & SPRITE_FLAGS_LOCAL",
        "UI selection state (sprites.md 2.2), zero in every dump; the stored position words \
         depend on a per-process key (position.rs), the decoded position does not",
    ),
    (
        "SpriteSnap.fog / ImageSnap.fog",
        "fog sprites are created and removed by the viewer's vision (sprites.md 7.2, 8.2); their \
         slots still come from the shared pools",
    ),
    (
        "UnitSnap.local (minimap draw counter and color)",
        "minimap drawing; zero in every dump",
    ),
    (
        "is_local_image: images 0x230..=0x244",
        "health bars and selection circles, own pools, never read (sprites.md 8.1)",
    ),
    (
        "TileState.flags bit 0x4000_0000",
        "creep as the local client draws it (creep.md 2.5)",
    ),
    (
        "TileState.tile_ids low 4 bits of a creep tile",
        "the subtile comes from the unsynced C runtime generator (creep.md 2.6)",
    ),
    (
        "TileState.megatiles (vx4_map_tiles), TileState.creep_borders",
        "display only: rewritten only where the local player sees (creep.md 2.5)",
    ),
    (
        "MiscState.pylon_auras_visible",
        "whether the local UI shows pylon auras (sprites.md 7.3)",
    ),
    (
        "MiscState.turn_timer_accumulator",
        "network turn pacing: decides which steps run a turn (ShieldBattery rollback \
         ranges.rs), not game state; 1000 in every dump",
    ),
    (
        "not decoded: local_selection, game screen position, saved screen positions, chat \
         recipient, foliage_state, sprite_draw_heap/order",
        "brooddump excludes them as viewer-local or draw-only",
    ),
    (
        "not decoded: replay_data, sprite_position_key, fs_30",
        "replay playback and process state (replay_data differs between runA and runB)",
    ),
    (
        "not decoded: unit_query_scratch_marks, unit_query_results, air_splash_candidates",
        "per-query scratch, rebuilt by every query (unit-finder.md, weapons.md 2.4); differs \
         between runA and runB",
    ),
    (
        "not decoded: sync_data, sync_check_kinds and the sync cursors, \
         current_sync_vision_bytes/state_byte/check_hash, captured_minimap_*",
        "the desync checksum ring: derived from state, never read by the simulation",
    ),
    (
        "not decoded: pathing_dynamic_state",
        "path search scratch (heap pointers); differs between runA and runB",
    ),
    (
        "AI pool records off every list (snapshot/ai.rs, compare/ai.rs)",
        "stale records no list reaches; the lists, the player data, the regions and the counters \
         are decoded and compared where a computer plays",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_values_never_differ() {
        assert_eq!(Local(1), Local(2));
        let hash = |v: Local<u32>| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            v.hash(&mut h);
            h.finish()
        };
        assert_eq!(hash(Local(1)), hash(Local(2)));
    }

    #[test]
    fn creep_tiles_lose_only_their_subtile() {
        assert_eq!(synced_tile_id(0x1c), 0x10);
        assert_eq!(synced_tile_id(0x10), 0x10);
        assert_eq!(synced_tile_id(0x0f), 0x0f);
        assert_eq!(synced_tile_id(0x123), 0x123);
        assert_eq!(synced_tile_flags(0x4040_0001), 0x0040_0001);
    }

    #[test]
    fn local_images_are_iscript_0x121() {
        use broodling_rules::generated::images::ISCRIPT;
        for (id, &script) in ISCRIPT.iter().enumerate() {
            assert_eq!(is_local_image(id as u16), script == 0x121, "image {id}");
        }
    }
}
