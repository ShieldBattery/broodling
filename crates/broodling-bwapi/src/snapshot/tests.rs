use super::*;

#[test]
fn completed_type_change_does_not_retrigger_unit_complete() {
    // Siege/unsiege changes type while remaining completed: must not emit UnitComplete.
    let siege = effective_morph_completion(0, true, true);
    assert!(siege.completed);
    assert!(!siege.just_completed(true));
    // Finishing a Zerg morph transitions completed from false -> true: emits UnitComplete.
    let morphing = effective_morph_completion(41, true, true);
    assert!(!morphing.completed);
    let finished = effective_morph_completion(0, true, true);
    assert!(finished.just_completed(morphing.completed));
}

#[test]
fn dead_unit_tags_are_pruned_so_pool_wraparound_never_reuses_ids() {
    use broodling_core::limits::PoolLimits;
    use broodling_core::ruleset::{ClientBuild, GameSource};
    use broodling_core::setup::{
        Dispatch, GameSetup, GameTemplate, LogicVersion, MapSetup, PlayerSetup, player_kind,
    };

    let info = MatchViewInfo {
        game_type: 2,
        map_name: String::new(),
        map_file_name: String::new(),
        map_path_name: String::new(),
        map_hash: String::new(),
        player_names: std::array::from_fn(|_| String::new()),
        player_colors: [0; 12],
        lobby_races: [None; 12],
        latency_frames: 2,
        allow_complete_map_info: false,
        initial_complete_map_info: false,
    };
    let mut view = PlayerView::new(0, 1, info);
    let tag = 0x0801u32;
    view.ids.insert(tag, 0);
    view.units.push(TrackedUnit {
        native_tag: tag,
        accessible: true,
        kind: 37,
        owner: 0,
        completed: true,
        visible: true,
        announced: true,
        prev: UnitPrevState::default(),
    });

    let setup = GameSetup {
        seed: 1,
        limits: PoolLimits::LEGACY,
        source: GameSource::Live,
        template: GameTemplate::melee(2, 0),
        players: [PlayerSetup {
            kind: player_kind::INACTIVE,
            race: 0,
            force: 0,
            storm_id: 0xff,
        }; 12],
        map: MapSetup {
            width: 64,
            height: 64,
            tiles: vec![0; 64 * 64],
            ..MapSetup::default()
        },
        multiplayer: true,
        shared_control: None,
        dispatch: Dispatch::ShieldBattery,
        logic: LogicVersion {
            version: 0,
            disabled: 0,
        },
        rules_overrides: None,
        ums: None,
        client: ClientBuild::Bits64,
    };
    let game = Game::start(&setup).expect("empty game starts");
    let mut data = GameData::boxed_zeroed();
    view.started = true;
    view.update_units(&game, &mut data, wire::MAX_EVENTS);

    assert_eq!(view.units.len(), 1);
    assert!(!view.units[0].accessible);
    assert!(
        !view.ids.contains_key(&tag),
        "pruned tag must not resolve to tombstone unit 0"
    );
}
