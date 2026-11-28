use super::*;
use crate::{
    GameFeedback,
    input::{InputMap, InputSystem},
    movement_audio::FootstepCadence,
};
use engine_scene::{BoxCollider, Component, EntityRef, Transform};
use std::{path::PathBuf, time::Duration};

#[derive(Clone, Serialize, Deserialize)]
struct Container {
    target: EntityRef,
    items: u64,
}
impl Component for Container {
    const TYPE_NAME: &'static str = "save.runtime.container.v1";
}
#[derive(Clone)]
struct HookMark;
impl Component for HookMark {
    const TYPE_NAME: &'static str = "save.runtime.hook.runtime";
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct GameData {
    owner: EntityRef,
    counter: u64,
}
struct Game {
    data: GameData,
    hook_calls: u32,
    occupy: bool,
}
impl GamePlugin for Game {
    fn save_state(&self) -> Result<GameSaveState, String> {
        Ok(GameSaveState {
            version: 1,
            bytes: serde_json::to_vec(&self.data).unwrap(),
        })
    }
    fn playtest_state(&self) -> Option<String> {
        Some(format!("{}:{}", self.data.counter, self.hook_calls))
    }
    fn fixed_update(&mut self, scene: &mut Scene, _: Duration, _: PlayerSnapshot) -> GameFeedback {
        self.data.counter += 1;
        let owner = self.data.owner.resolve(scene).unwrap();
        scene.component_mut::<Container>(owner).unwrap().items += 1;
        GameFeedback::default()
    }
    fn on_scene_replaced(&mut self, scene: &mut Scene) {
        self.hook_calls += 1;
        let owner = self.data.owner.resolve(scene).unwrap();
        scene.insert_runtime_component(owner, HookMark).unwrap();
        if self.occupy {
            let wall = scene.spawn(Transform::default().with_translation([0., 4., 0.]));
            scene.set_collider(wall, Some(BoxCollider::new([10.; 3]).unwrap()));
        }
    }
}
struct Factory {
    reject: bool,
    occupy: bool,
}
impl GameSaveFactory for Factory {
    fn prepare(
        &self,
        state: &GameSaveState,
        scene: &Scene,
        _: &SessionState,
    ) -> Result<Box<dyn GamePlugin>, String> {
        if self.reject || state.version != 1 {
            return Err("unsupported/rejected game state".into());
        }
        let mut data: GameData = serde_json::from_slice(&state.bytes).map_err(|e| e.to_string())?;
        let owner = data
            .owner
            .resolve(scene)
            .ok_or("missing saved game owner")?;
        if scene.component::<Container>(owner).is_none() {
            return Err("owner component missing".into());
        }
        Ok(Box::new(Game {
            data,
            hook_calls: 0,
            occupy: self.occupy,
        }))
    }
}
fn registry() -> Arc<ComponentRegistry> {
    let mut r = ComponentRegistry::new();
    r.register_serde::<Container>(Default::default(), |_| Ok(()))
        .unwrap();
    Arc::new(r)
}
fn session() -> SessionState {
    SessionState {
        physics_events: Default::default(),
        player_actor: None,
        seed: 42,
        completed_tick: 73,
        rng_version: crate::SimulationTick::ALGORITHM_VERSION,
        fixed_step_nanos: crate::simulation::SIMULATION_STEP.as_nanos() as u64,
        character: CharacterConfig::default(),
        motor: CharacterState {
            position: [0., 4., 0.],
            stance: PlayerStance::Standing,
            vertical_velocity: 3.,
            grounded: false,
        },
        camera: CameraConfig::default(),
        view: ViewState {
            yaw: 0.5,
            pitch: -0.2,
            mode: CameraMode::ThirdPerson,
            sprint_energy: 47.,
            sprinting: false,
        },
    }
}

#[test]
fn session_restores_an_animated_actor_and_repeats_its_next_sixty_ticks() {
    use engine_assets::{
        AssetRoot,
        rig::{load_animated_gltf, playback::*},
    };
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../engine_assets/tests/fixtures");
    let model = load_animated_gltf(
        &AssetRoot::discover(Some(&folder)).unwrap(),
        "two-skins.gltf",
    )
    .unwrap();
    let registry = registry();
    let mut scene = Scene::with_component_registry(registry.clone());
    let actor = scene.spawn(Transform::default());
    scene.set_model(
        actor,
        Some(engine_scene::ModelReference::new("two-skins.gltf").unwrap()),
    );
    let mut state = Animator::new(Playback::clip("Reach", PlaybackMode::Loop));
    let mut destination = Playback::clip("Reach", PlaybackMode::Once);
    destination.phase = 0.79;
    state.crossfade(destination, 0.7).unwrap();
    state
        .crossfade(Playback::clip("Reach", PlaybackMode::Loop), 0.2)
        .unwrap();
    state.layer = Some(AnimationLayer {
        root: "Spacer".into(),
        track: Playback::clip("Reach", PlaybackMode::Loop),
        weight: 0.25,
    });
    let session = session();
    let dt = Duration::from_nanos(session.fixed_step_nanos).as_secs_f64();
    for _ in 0..7 {
        model.step_animator(&mut state, dt).unwrap();
    }
    scene.try_set_animator(actor, Some(state.clone())).unwrap();
    let bytes = SaveSnapshot::capture(&scene, session, None)
        .unwrap()
        .encode()
        .unwrap();
    let restored = SaveSnapshot::decode(&bytes)
        .unwrap()
        .prepare(registry.clone(), &PrefabLibrary::new(registry), None)
        .unwrap();
    let scene = restored.simulation.scene();
    let (actor, saved) = scene.animators().next().unwrap();
    assert_eq!(scene.model(actor).unwrap().as_str(), "two-skins.gltf");
    assert_eq!(saved, &state);
    let mut replay = saved.clone();
    let hand = model.geometry().graph.node_named("Hand").unwrap();
    let mut completions = 0;
    for _ in 0..60 {
        let expected = model.step_animator(&mut state, dt).unwrap();
        let actual = model.step_animator(&mut replay, dt).unwrap();
        assert_eq!(state, replay);
        assert_eq!(actual.completions, expected.completions);
        completions += actual.completions.len();
        assert_eq!(
            actual.pose(&model, 0.5).unwrap().node_world(hand),
            expected.pose(&model, 0.5).unwrap().node_world(hand)
        );
    }
    assert_eq!(completions, 1);
}

#[test]
fn session_v1_v2_migrate_to_explicit_v3_binding_and_required_history_stays_strict() {
    let (snapshot, _) = snapshot();
    let original: serde_json::Value = serde_json::from_slice(&snapshot.encode().unwrap()).unwrap();
    assert_eq!(original["version"], 3);
    assert!(original["session"]["player_actor"].is_null());
    for version in [1, 2] {
        let mut wire = original.clone();
        wire["version"] = version.into();
        wire["session"]
            .as_object_mut()
            .unwrap()
            .remove("player_actor");
        if version == 1 {
            wire["session"]
                .as_object_mut()
                .unwrap()
                .remove("physics_events");
        }
        let migrated = SaveSnapshot::decode(&serde_json::to_vec(&wire).unwrap()).unwrap();
        assert_eq!(migrated.session.physics_events, Default::default());
        assert!(migrated.session.player_actor.is_none());
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&migrated.encode().unwrap()).unwrap()["version"],
            3
        );
    }
    for version in [1, 2, 3] {
        let mut wire = original.clone();
        wire["version"] = version.into();
        if version != 3 {
            assert!(SaveSnapshot::decode(&serde_json::to_vec(&wire).unwrap()).is_err());
        }
        wire["session"]
            .as_object_mut()
            .unwrap()
            .remove("player_actor");
        if version == 3 {
            assert!(SaveSnapshot::decode(&serde_json::to_vec(&wire).unwrap()).is_err());
        }
        wire["session"]["physics_events"] = serde_json::Value::Null;
        assert!(SaveSnapshot::decode(&serde_json::to_vec(&wire).unwrap()).is_err());
    }
}

#[test]
fn session_migration_preserves_duplicate_field_rejection_in_clock_view_and_event_history() {
    let (snapshot, _) = snapshot();
    let wire = String::from_utf8(snapshot.encode().unwrap()).unwrap();
    for (original, duplicate) in [
        (
            "\"player_actor\":null",
            "\"player_actor\":null,\"player_actor\":null",
        ),
        ("\"seed\":42", "\"seed\":7,\"seed\":42"),
        ("\"yaw\":0.5", "\"yaw\":0.2,\"yaw\":0.5"),
        (
            "\"contact_force_threshold\":null",
            "\"contact_force_threshold\":1.0,\"contact_force_threshold\":null",
        ),
    ] {
        assert!(wire.contains(original));
        assert!(
            SaveSnapshot::decode(wire.replacen(original, duplicate, 1).as_bytes()).is_err(),
            "accepted duplicated {original}"
        );
    }
}

#[test]
fn complete_session_preserves_pending_events_and_cold_overlap_without_duplicate_enter() {
    use engine_physics::PhysicsEventKind;
    use engine_scene::{BoxCollider, CollisionProfile};
    let registry = Arc::new(ComponentRegistry::new());
    let mut s = Scene::with_component_registry(registry.clone());
    let a = s.spawn(Transform::default().with_translation([4., 3., 0.]));
    let b = s.spawn(Transform::default().with_translation([4., 3., 0.]));
    for e in [a, b] {
        s.try_set_collider(e, Some(BoxCollider::new([0.5; 3]).unwrap()))
            .unwrap();
    }
    s.set_collision_profile(
        a,
        CollisionProfile {
            sensor: true,
            ..Default::default()
        },
    )
    .unwrap();
    let mut state = session();
    let mut physics = PhysicsWorld::from_character_state(&s, state.motor, state.character).unwrap();
    let step = std::time::Duration::from_nanos(state.fixed_step_nanos);
    physics.step_dynamics(&mut s, step).unwrap();
    state.physics_events = physics.event_state();
    assert_eq!(state.physics_events.pending().len(), 1);
    let snapshot = SaveSnapshot::capture(&s, state.clone(), None).unwrap();
    let bytes = snapshot.encode().unwrap();
    let mut prepared = SaveSnapshot::decode(&bytes)
        .unwrap()
        .prepare(registry.clone(), &PrefabLibrary::new(registry), None)
        .unwrap();
    assert_eq!(prepared.physics.event_state(), state.physics_events);
    let events = prepared.physics.take_events();
    assert_eq!(events[0].kind, PhysicsEventKind::TriggerEntered);
    prepared
        .physics
        .step_dynamics(prepared.simulation.scene_mut(), step)
        .unwrap();
    assert!(prepared.physics.take_events().is_empty());
    prepared.simulation.scene_mut().despawn(b);
    let changes = prepared.simulation.scene_mut().take_physics_changes();
    prepared.physics.sync(prepared.simulation.scene(), changes);
    prepared
        .physics
        .step_dynamics(prepared.simulation.scene_mut(), step)
        .unwrap();
    assert_eq!(
        prepared.physics.take_events()[0].kind,
        PhysicsEventKind::TriggerExited
    );
    let mut wire: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let pair = wire["session"]["physics_events"]["pairs"][0].clone();
    wire["session"]["physics_events"]["pairs"]
        .as_array_mut()
        .unwrap()
        .push(pair);
    assert!(SaveSnapshot::decode(&serde_json::to_vec(&wire).unwrap()).is_err());
}
fn snapshot() -> (SaveSnapshot, Arc<ComponentRegistry>) {
    let registry = registry();
    let mut scene = Scene::with_component_registry(registry.clone());
    let owner = scene.spawn(Transform::default());
    let target = scene.spawn(Transform::default().with_translation([1., 0., 0.]));
    scene.set_parent(target, Some(owner)).unwrap();
    scene
        .insert_component(
            owner,
            Container {
                target: scene.entity_ref(target).unwrap(),
                items: 10,
            },
        )
        .unwrap();
    let game = Game {
        data: GameData {
            owner: scene.entity_ref(owner).unwrap(),
            counter: 21,
        },
        hook_calls: 0,
        occupy: false,
    };
    (
        SaveSnapshot::capture(&scene, session(), Some(&game)).unwrap(),
        registry,
    )
}
fn prepare(snapshot: SaveSnapshot, registry: Arc<ComponentRegistry>) -> PreparedGameSession {
    snapshot
        .prepare(
            registry.clone(),
            &PrefabLibrary::new(registry),
            Some(&Factory {
                reject: false,
                occupy: false,
            }),
        )
        .unwrap()
}
struct Driver {
    input: InputSystem,
    assets: crate::asset_runtime::RuntimeAssets,
    sounds: crate::audio_runtime::RuntimeAudio,
    audio: Option<engine_audio::AudioOutput>,
    footsteps: FootstepCadence,
}
impl Driver {
    fn new() -> Self {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../artifacts/phase-4")
            .canonicalize()
            .unwrap();
        let root = base.join(format!(
            "saved-session-{}",
            engine_assets::AssetId::random().unwrap()
        ));
        std::fs::create_dir(&root).unwrap();
        let config = crate::AppConfig::new("saved session CPU proof").without_audio();
        let mut assets = crate::asset_runtime::RuntimeAssets::new(
            engine_assets::AssetRoot::discover(Some(&root)).unwrap(),
            Default::default(),
            config.asset_server_config().clone(),
        )
        .unwrap();
        let sounds = crate::audio_runtime::RuntimeAudio::new(&config, &mut assets.server).unwrap();
        Self {
            input: InputSystem::new(InputMap::default()).unwrap(),
            assets,
            sounds,
            audio: None,
            footsteps: Default::default(),
        }
    }
    fn tick(&mut self, game: &mut PreparedGameSession) {
        let result = crate::gameplay_step::advance(
            &mut game.simulation,
            None,
            crate::gameplay_step::World {
                viewport_aspect: 1.0,
                layers: &Default::default(),
                physics: &mut game.physics,
                camera: &mut game.camera,
                input: &mut self.input,
                plugin: &mut game.plugin,
                services: &mut crate::gameplay_context::GameplayServices::default(),
                audio: &self.audio,
                sounds: &mut self.sounds,
                assets: &mut self.assets,
                footsteps: &mut self.footsteps,
                seed: game.seed,
                scripted: None,
                saves: None,
            },
            crate::simulation::SIMULATION_STEP,
        )
        .unwrap();
        assert_eq!(result.steps, 1);
    }
}
#[test]
fn complete_snapshot_restores_private_game_scene_motor_and_clock_then_matches_actual_gameplay_ticks()
 {
    let (snapshot, registry) = snapshot();
    let mut original = prepare(snapshot, registry.clone());
    let mut first = Driver::new();
    for _ in 0..5 {
        first.tick(&mut original);
    }
    let saved = SaveSnapshot::capture(
        original.scene(),
        original.session().unwrap(),
        original.game(),
    )
    .unwrap();
    let bytes = saved.encode().unwrap();
    let mut loaded = prepare(SaveSnapshot::decode(&bytes).unwrap(), registry);
    assert_eq!(loaded.session().unwrap(), original.session().unwrap());
    assert_eq!(
        loaded.scene().to_document().unwrap(),
        original.scene().to_document().unwrap()
    );
    assert_eq!(
        loaded.game().unwrap().save_state().unwrap(),
        original.game().unwrap().save_state().unwrap()
    );
    assert_eq!(loaded.simulation.interpolation_alpha(), 0.);
    assert_eq!(
        loaded.camera.render_camera(0.).position(),
        loaded.camera.render_camera(1.).position()
    );
    let mut second = Driver::new();
    for _ in 0..20 {
        first.tick(&mut original);
        second.tick(&mut loaded);
        assert_eq!(loaded.session().unwrap(), original.session().unwrap());
        assert_eq!(
            loaded.scene().to_document().unwrap(),
            original.scene().to_document().unwrap()
        );
        assert_eq!(
            loaded.game().unwrap().save_state().unwrap(),
            original.game().unwrap().save_state().unwrap()
        );
    }
    assert_eq!(loaded.simulation.completed_tick(), 98);
    assert_eq!(
        crate::SimulationTick::new(loaded.seed, 98).sample(7),
        crate::SimulationTick::new(42, 98).sample(7)
    );
}
#[test]
fn every_camera_and_stance_restore_snaps_presentation_and_omits_pending_controls() {
    for mode in [
        CameraMode::FirstPerson,
        CameraMode::ThirdPerson,
        CameraMode::TopDown,
    ] {
        for stance in [
            PlayerStance::Standing,
            PlayerStance::Crouching,
            PlayerStance::Prone,
        ] {
            let (mut s, r) = snapshot();
            s.session.motor.stance = stance;
            s.session.motor.vertical_velocity = 0.;
            s.session.motor.grounded = true;
            s.session.view.mode = mode;
            let mut loaded = prepare(s, r.clone());
            let mut transient = InputSystem::new(InputMap::default()).unwrap();
            transient.key(engine_platform::Key::Space, true, false);
            loaded.camera.apply_actions(&transient.consume());
            let captured =
                SaveSnapshot::capture(loaded.scene(), loaded.session().unwrap(), loaded.game())
                    .unwrap();
            let mut loaded = prepare(
                SaveSnapshot::decode(&captured.encode().unwrap()).unwrap(),
                r,
            );
            assert_eq!(loaded.player().camera_mode, mode);
            assert_eq!(loaded.player().stance, stance);
            assert_eq!(
                loaded.camera.render_camera(0.).position(),
                loaded.camera.authoritative_camera().position()
            );
            let before = loaded.player();
            let mut driver = Driver::new();
            driver.tick(&mut loaded);
            let after = loaded.player();
            assert_eq!(after.yaw, before.yaw);
            assert_eq!(after.pitch, before.pitch);
            assert_eq!(after.position[0], before.position[0]);
            assert_eq!(after.position[2], before.position[2]);
            assert_eq!(after.stance, stance);
            assert!(!after.sprinting);
            assert!(after.sprint_energy > before.sprint_energy);
            assert!(
                after.position[1] < before.position[1],
                "a queued pre-save jump must not replay"
            );
        }
    }
}
#[test]
fn candidate_factory_callback_schema_and_geometry_failures_leave_working_session_exact() {
    let (s, r) = snapshot();
    let mut active = prepare(s, r.clone());
    Driver::new().tick(&mut active);
    let before = SaveSnapshot::capture(active.scene(), active.session().unwrap(), active.game())
        .unwrap()
        .encode()
        .unwrap();
    for factory in [
        Factory {
            reject: true,
            occupy: false,
        },
        Factory {
            reject: false,
            occupy: true,
        },
    ] {
        let candidate = SaveSnapshot::decode(&before).unwrap();
        assert!(
            candidate
                .prepare(r.clone(), &PrefabLibrary::new(r.clone()), Some(&factory))
                .is_err()
        );
        assert_eq!(
            SaveSnapshot::capture(active.scene(), active.session().unwrap(), active.game())
                .unwrap()
                .encode()
                .unwrap(),
            before
        );
    }
    let bad_schema = SaveSnapshot::decode(&before).unwrap();
    assert!(
        bad_schema
            .prepare(
                Arc::default(),
                &PrefabLibrary::new(Arc::default()),
                Some(&Factory {
                    reject: false,
                    occupy: false
                })
            )
            .is_err()
    );
    assert!(
        SaveSnapshot::decode(&before)
            .unwrap()
            .prepare(r.clone(), &PrefabLibrary::new(r), None)
            .is_err()
    );
    assert_eq!(
        SaveSnapshot::capture(active.scene(), active.session().unwrap(), active.game())
            .unwrap()
            .encode()
            .unwrap(),
        before
    );
}
#[test]
fn malformed_versions_limits_and_unimplemented_game_saves_reject_without_silent_state_loss() {
    let (s, _) = snapshot();
    let bytes = s.encode().unwrap();
    let codec = crate::save_format::GameSaveCodec::new(
        crate::save_format::GameIdentity::new("tests", "session").unwrap(),
    );
    assert!(
        SaveSnapshot::decode_record(&codec, &s.encode_record(&codec, 1, "0.1", 1000).unwrap())
            .is_ok()
    );
    let mismatched = codec
        .encode(
            1,
            "0.1",
            1000,
            s.session().playtime_millis().unwrap() + 1,
            &bytes,
        )
        .unwrap();
    assert!(SaveSnapshot::decode_record(&codec, &mismatched).is_err());
    for edit in ["future", "tick", "pitch", "velocity", "unknown"] {
        let mut v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        match edit {
            "future" => v["version"] = 99.into(),
            "tick" => v["session"]["completed_tick"] = u64::MAX.into(),
            "pitch" => v["session"]["view"]["pitch"] = 2.into(),
            "velocity" => v["session"]["motor"]["vertical_velocity"] = 1001.into(),
            _ => v["transient_input"] = true.into(),
        }
        assert!(
            SaveSnapshot::decode(&serde_json::to_vec(&v).unwrap()).is_err(),
            "{edit}"
        );
    }
    struct Unsaved;
    impl GamePlugin for Unsaved {}
    assert!(matches!(
        SaveSnapshot::capture(&Scene::new(), session(), Some(&Unsaved)),
        Err(SessionError::Game(_))
    ));
    let mut oversized = SaveSnapshot::decode(&bytes).unwrap();
    oversized.game.as_mut().unwrap().bytes = vec![0; MAX_GAME_STATE_BYTES + 1];
    assert!(oversized.encode().is_err());
    let mut invalid = SaveSnapshot::decode(&bytes).unwrap();
    invalid.session.view.sprint_energy = f32::NAN;
    assert!(invalid.encode().is_err());
}

#[test]
fn selected_actor_complete_session_restores_binding_and_rejects_incoherent_candidates() {
    use engine_scene::{ActorDefinition, ActorMotorState, BodyKind, RigidBody};
    let mut scene = Scene::new();
    let mut state = session();
    state.motor.position = [3., 4., -3.];
    state.motor.vertical_velocity = 2.;
    let e = scene.spawn(Transform::default().with_translation(state.motor.position));
    let definition = ActorDefinition::default();
    scene
        .try_set_collider_shape(e, Some(definition.collider(state.motor.stance)))
        .unwrap();
    scene
        .try_set_rigid_body(
            e,
            Some(RigidBody {
                kind: BodyKind::KinematicPosition,
                gravity_scale: 0.,
                ..Default::default()
            }),
        )
        .unwrap();
    scene.try_set_actor(e, Some(definition)).unwrap();
    scene
        .try_set_actor_motor(
            e,
            ActorMotorState {
                stance: state.motor.stance,
                vertical_velocity: 2.,
                grounded: false,
            },
        )
        .unwrap();
    state.player_actor = Some(scene.entity_ref(e).unwrap());
    let saved = SaveSnapshot::capture(&scene, state.clone(), None)
        .unwrap()
        .encode()
        .unwrap();
    let candidate = SaveSnapshot::decode(&saved)
        .unwrap()
        .prepare(
            Arc::new(ComponentRegistry::new()),
            &PrefabLibrary::new(Arc::new(ComponentRegistry::new())),
            None,
        )
        .unwrap();
    assert_eq!(candidate.session().unwrap(), state);
    assert_eq!(
        candidate.physics.player_actor(),
        state.player_actor.as_ref()
    );
    assert_eq!(
        candidate.scene().to_document().unwrap(),
        scene.to_document().unwrap()
    );
    assert_eq!(candidate.physics.character_state(), state.motor);
    let mut bad = state.clone();
    bad.motor.vertical_velocity = 1.;
    assert!(SaveSnapshot::capture(&scene, bad, None).is_err());
    let wire: serde_json::Value = serde_json::from_slice(&saved).unwrap();
    for (field, value) in [
        ("vertical_velocity", serde_json::json!(1.)),
        ("position", serde_json::json!([4., 4., -3.])),
    ] {
        let mut bad = wire.clone();
        bad["session"]["motor"][field] = value;
        assert!(
            SaveSnapshot::decode(&serde_json::to_vec(&bad).unwrap())
                .unwrap()
                .prepare(
                    Arc::new(ComponentRegistry::new()),
                    &PrefabLibrary::new(Arc::new(ComponentRegistry::new())),
                    None
                )
                .is_err()
        );
    }
    let mut bad = wire;
    bad["session"]["player_actor"] = serde_json::json!("99999999");
    assert!(
        SaveSnapshot::decode(&serde_json::to_vec(&bad).unwrap())
            .unwrap()
            .prepare(
                Arc::new(ComponentRegistry::new()),
                &PrefabLibrary::new(Arc::new(ComponentRegistry::new())),
                None
            )
            .is_err()
    );
    assert_eq!(candidate.session().unwrap(), state);
}
