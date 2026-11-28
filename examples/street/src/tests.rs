use super::*;

#[test]
fn silent_walkthrough_and_playable_street_share_registered_cues() {
    let handle = SaveHandle::new();
    let (scene, game) = create(handle.clone()).unwrap();
    let config = game_config(scene, game, handle).unwrap();
    assert_eq!(
        config.audio_output_settings().policy,
        AudioOutputPolicy::Disabled
    );
    assert!(config.footstep_sound_path().is_none());
    let bindings = config.sound_effects().to_vec();
    for cue in [FOOTSTEP, CRATE_IMPACT] {
        assert!(
            bindings
                .iter()
                .any(|(name, path)| name == cue && path == Path::new(FOOTSTEP_CLIP))
        );
    }
    let playable = config.with_audio_output(Default::default());
    assert_eq!(
        playable.audio_output_settings().policy,
        AudioOutputPolicy::Optional
    );
    assert_eq!(playable.sound_effects(), bindings);
}

#[test]
fn saved_street_roles_rules_and_supply_conservation_reject_inconsistent_candidates() {
    let (mut scene, game) = create(SaveHandle::new()).unwrap();
    let original = game.state;
    original.validate(&scene).unwrap();
    let before = scene.to_document().unwrap();
    let mut value = original.clone();
    value.player = value.npc.clone();
    assert!(value.validate(&scene).unwrap_err().contains("distinct"));
    let mut value = original.clone();
    value.carried = 1;
    assert!(value.validate(&scene).unwrap_err().contains("conserved"));
    let mut value = original.clone();
    value.door_open = true;
    assert!(value.validate(&scene).unwrap_err().contains("motor"));
    let mut value = original.clone();
    value.following = true;
    assert!(value.validate(&scene).unwrap_err().contains("navigation"));
    let mut value = original.clone();
    value.waypoint = GOALS.len();
    assert!(value.validate(&scene).is_err());
    assert_eq!(scene.to_document().unwrap(), before);
    let trigger = original.trigger.resolved(&scene).unwrap();
    let mut profile = scene.collision_profile(trigger).unwrap();
    profile.sensor = false;
    scene.set_collision_profile(trigger, profile).unwrap();
    assert!(original.validate(&scene).unwrap_err().contains("trigger"));
}
#[test]
fn saved_street_requires_dynamic_crates_and_conservative_closed_door_intent() {
    let (mut scene, game) = create(SaveHandle::new()).unwrap();
    let crate_body = game.state.crate_body.resolved(&scene).unwrap();
    let mut body = scene.rigid_body(crate_body).unwrap();
    body.kind = BodyKind::Static;
    scene.try_set_rigid_body(crate_body, Some(body)).unwrap();
    assert!(game.state.validate(&scene).unwrap_err().contains("dynamic"));
    let (mut scene, game) = create(SaveHandle::new()).unwrap();
    let e = game.state.blocker.resolved(&scene).unwrap();
    let mut blocker = *scene.nav_obstacle(e).unwrap();
    blocker.enabled = false;
    scene.try_set_nav_obstacle(e, Some(blocker)).unwrap();
    assert!(game.state.validate(&scene).unwrap_err().contains("closed"));
}

#[test]
fn legacy_follow_and_stopped_follow_intent_remain_loadable_without_mutating_candidates() {
    use engine::save_runtime::ViewState;
    for following in [false, true] {
        let (mut scene, mut game) = create(SaveHandle::new()).unwrap();
        game.state.following = following;
        let e = game.state.npc.resolved(&scene).unwrap();
        let mut intent = *scene.nav_agent(e).unwrap();
        intent.goal = Some([4., 0., 4.]);
        scene.try_set_nav_agent(e, Some(intent)).unwrap();
        assert!(game.state.validate(&scene).is_err());
        let player = game.state.player.resolved(&scene).unwrap();
        let character = scene.actor(player).unwrap().character;
        let motor = scene.actor_motor(player).unwrap();
        let position = scene.world_matrix(player).unwrap()[3];
        let session = SessionState {
            seed: 0,
            completed_tick: 0,
            rng_version: 1,
            fixed_step_nanos: 16_666_667,
            character,
            motor: CharacterState {
                position: [position[0], position[1], position[2]],
                stance: motor.stance,
                vertical_velocity: motor.vertical_velocity,
                grounded: motor.grounded,
            },
            physics_events: Default::default(),
            player_actor: Some(game.state.player.clone()),
            camera: CameraConfig::default(),
            view: ViewState {
                yaw: 0.,
                pitch: 0.,
                mode: CameraMode::ThirdPerson,
                sprint_energy: character.sprint_energy_capacity,
                sprinting: false,
            },
        };
        let saved = GameSaveState {
            version: 1,
            bytes: serde_json::to_vec(&game.state).unwrap(),
        };
        let before = scene.to_document().unwrap();
        let factory = Factory {
            handle: SaveHandle::new(),
        };
        let prepared = factory.prepare(&saved, &scene, &session).unwrap();
        let retained = prepared.save_state().unwrap();
        assert_eq!(retained.version, 1);
        assert_eq!(retained.bytes, saved.bytes);
        assert_eq!(scene.to_document().unwrap(), before);
        assert!(
            factory
                .prepare(
                    &GameSaveState {
                        version: 2,
                        bytes: saved.bytes.clone()
                    },
                    &scene,
                    &session
                )
                .is_err()
        );
        assert!(
            factory
                .prepare(
                    &GameSaveState {
                        version: 3,
                        bytes: saved.bytes.clone()
                    },
                    &scene,
                    &session
                )
                .is_err()
        );
        let mut corrupt = game.state.clone();
        corrupt.carried = 1;
        assert!(
            factory
                .prepare(
                    &GameSaveState {
                        version: 1,
                        bytes: serde_json::to_vec(&corrupt).unwrap()
                    },
                    &scene,
                    &session
                )
                .is_err()
        );
    }
}

#[test]
fn street_hints_and_target_prompt_follow_the_live_bindings() {
    let (_, mut game) = create(SaveHandle::new()).unwrap();
    game.prompt = StreetPrompt::Door;
    assert_eq!(game.hud().prompt, "E: Open door");
    let mut map = input_map().unwrap();
    map.rebind(DOOR, InputBinding::Key(InputKey::Q)).unwrap();
    map.rebind(SAVE, InputBinding::Key(InputKey::F8)).unwrap();
    let hud = game.hud_with_input(&map);
    assert_eq!(hud.prompt, "Q: Open door");
    let controls = hud.panels[0].lines.join("\n");
    assert!(
        controls.contains("Q interact")
            && controls.contains("F8 save")
            && !controls.contains("F6 save")
    );
    map.rebind_in(engine::input::contexts::GAMEPLAY, DOOR, vec![])
        .unwrap();
    game.prompt = StreetPrompt::Collect;
    assert_eq!(game.hud_with_input(&map).prompt, "R: Collect supply");
    map.rebind_in(engine::input::contexts::GAMEPLAY, LOOT, vec![])
        .unwrap();
    assert_eq!(game.hud_with_input(&map).prompt, "Unbound: Collect supply");
}
