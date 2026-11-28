use super::*;
use crate::input::InputSystem;
use crate::*;
use engine_assets::{
    AssetKey, AssetPayload, AssetUploader, ResidentAsset, UploadAllowance, UploadStep,
};
use serde::{Deserialize, Serialize};
use std::fs;

#[derive(Clone, Serialize, Deserialize)]
struct Counter {
    ticks: u64,
    target: EntityRef,
}
impl Component for Counter {
    const TYPE_NAME: &'static str = "live-save.counter.v1";
}
#[derive(Clone)]
struct RuntimeMark;
impl Component for RuntimeMark {
    const TYPE_NAME: &'static str = "live-save.runtime-mark";
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Data {
    owner: EntityRef,
    steps: u64,
    last_seed: u64,
}
struct Game(Data);
impl GamePlugin for Game {
    fn save_state(&self) -> Result<crate::save_runtime::GameSaveState, String> {
        Ok(crate::save_runtime::GameSaveState {
            version: 1,
            bytes: serde_json::to_vec(&self.0).unwrap(),
        })
    }
    fn fixed_update_with_context(
        &mut self,
        scene: &mut Scene,
        _: Duration,
        context: &GameContext<'_>,
    ) -> GameFeedback {
        self.0.steps += 1;
        self.0.last_seed = context.simulation_tick().seed();
        assert_eq!(self.0.steps, context.simulation_tick().number());
        let owner = self.0.owner.resolve(scene).unwrap();
        scene.component_mut::<Counter>(owner).unwrap().ticks += 1;
        GameFeedback::default()
    }
    fn on_scene_replaced(&mut self, scene: &mut Scene) {
        scene
            .insert_runtime_component(self.0.owner.resolve(scene).unwrap(), RuntimeMark)
            .unwrap();
    }
}
struct Factory;
impl crate::save_runtime::GameSaveFactory for Factory {
    fn prepare(
        &self,
        state: &crate::save_runtime::GameSaveState,
        scene: &Scene,
        session: &crate::save_runtime::SessionState,
    ) -> Result<Box<dyn GamePlugin>, String> {
        if state.version != 1 {
            return Err("unsupported live game version".into());
        }
        let mut data: Data = serde_json::from_slice(&state.bytes).map_err(|e| e.to_string())?;
        let owner = data.owner.resolve(scene).ok_or("missing game owner")?;
        let counter = scene.component::<Counter>(owner).ok_or("missing counter")?;
        if counter.target.resolved(scene).is_none()
            || counter.ticks != data.steps
            || data.steps != session.completed_tick
        {
            return Err("incoherent game/scene/clock".into());
        }
        Ok(Box::new(Game(data)))
    }
}
struct Sink;
impl AssetUploader for Sink {
    fn step(
        &mut self,
        _: AssetKey,
        p: &AssetPayload,
        _: UploadAllowance,
    ) -> Result<UploadStep, String> {
        assert_eq!(
            p.upload_bytes, 0,
            "CPU proof cannot substitute for graphics readiness"
        );
        Ok(UploadStep {
            bytes: 0,
            reused_bytes: 0,
            pending_gpu_bytes: 0,
            ready: Some(ResidentAsset {
                token: 0,
                gpu_bytes: 0,
            }),
        })
    }
    fn discard(&mut self, _: AssetKey, _: Option<ResidentAsset>) {}
}
struct Fixture {
    dir: PathBuf,
    app: EngineApplication,
    handle: SaveHandle,
    owner: PersistentId,
    target: PersistentId,
}
impl Fixture {
    fn new(model: Option<Vec<u8>>) -> Self {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../artifacts/phase-4")
            .canonicalize()
            .unwrap();
        let dir = base.join(format!("live-save-{}", AssetId::random().unwrap()));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("source")).unwrap();
        fs::create_dir(dir.join("data")).unwrap();
        let root = AssetRoot::discover(Some(&dir.join("source"))).unwrap();
        if let Some(bytes) = &model {
            fs::write(root.path().join("box.glb"), bytes).unwrap();
        }
        let mut registry = ComponentRegistry::new();
        registry
            .register_serde::<Counter>(Default::default(), |_| Ok(()))
            .unwrap();
        let registry = Arc::new(registry);
        let doc = PrefabDocument {
            version: PREFAB_FORMAT_VERSION,
            id: "00000000000000000000000000000047".parse().unwrap(),
            nodes: vec![PrefabNode {
                key: "door".into(),
                name: "Door".into(),
                parent: None,
                data: PrefabNodeData {
                    model: model.as_ref().map(|_| "box.glb".into()),
                    collider: Some(BoxCollider::new([0.4; 3]).unwrap()),
                    ..Default::default()
                },
            }],
            mounts: vec![],
        };
        fs::write(
            root.path().join("building.prefab.json"),
            serde_json::to_vec(&doc).unwrap(),
        )
        .unwrap();
        fs::write(
            root.path().join("building.prefab.json.meta"),
            serde_json::to_vec(&serde_json::json!({"id":doc.id,"importer":"prefab","settings":{}}))
                .unwrap(),
        )
        .unwrap();
        engine_assets::create_metadata(&root, &[]).unwrap();
        let mut library = PrefabLibrary::new(registry.clone());
        library.insert(&doc).unwrap();
        let blueprint = library.prepare(doc.id).unwrap();
        let mut scene = Scene::with_component_registry(registry.clone());
        let floor = scene.spawn(Transform::default().with_translation([0., -0.1, 0.]));
        scene.set_collider(floor, Some(BoxCollider::new([20., 0.1, 20.]).unwrap()));
        let a = scene
            .instantiate_prefab(
                &blueprint,
                Transform::default().with_translation([-1., 0.5, 0.]),
                None,
            )
            .unwrap();
        let b = scene
            .instantiate_prefab(
                &blueprint,
                Transform::default().with_translation([1., 0.5, 0.]),
                None,
            )
            .unwrap();
        let owner = scene
            .prefab_member(a, "nodes/door")
            .unwrap()
            .resolved(&scene)
            .unwrap();
        let target = scene
            .prefab_member(b, "nodes/door")
            .unwrap()
            .resolved(&scene)
            .unwrap();
        scene
            .insert_component(
                owner,
                Counter {
                    ticks: 0,
                    target: scene.entity_ref(target).unwrap(),
                },
            )
            .unwrap();
        let owner_id = scene.persistent_id(owner).unwrap();
        let target_id = scene.persistent_id(target).unwrap();
        let handle = SaveHandle::new();
        let mut config = AppConfig::new("live saved world proof")
            .without_audio()
            .with_identity("tests", "live-survival")
            .unwrap()
            .with_user_data_base(dir.join("data"))
            .with_asset_root(root.path())
            .with_component_registry(registry)
            .with_simulation_seed(9)
            .with_camera_mode(CameraMode::ThirdPerson)
            .with_save_control(handle.clone(), "0.1")
            .with_save_factory(Factory)
            .with_game_plugin(Game(Data {
                owner: scene.entity_ref(owner).unwrap(),
                steps: 0,
                last_seed: 9,
            }));
        config.prepare_component_registry().unwrap();
        let assets_config = AssetServerConfig {
            cache_bytes: 0,
            cache_entries: 0,
            development_watch: None,
            development_cook_cache: None,
            ..Default::default()
        };
        let mut assets = RuntimeAssets::new(
            root.clone(),
            AssetRegistry::scan(&root).unwrap(),
            assets_config,
        )
        .unwrap();
        assets
            .server
            .register_prefab_loader(config.component_registry().clone());
        crate::asset_runtime::enrich_scene(&mut scene, assets.registry()).unwrap();
        let character = config.character().try_into().unwrap();
        let camera = config.camera_config().try_into().unwrap();
        let input = InputSystem::new(config.take_input_map()).unwrap();
        let mut app =
            EngineApplication::new(config, character, input, camera, root, assets, None).unwrap();
        app.camera_controller.respawn([0., 1., 4.]);
        app.physics = Some(engine_physics::PhysicsWorld::with_settings(
            &scene,
            app.camera_controller.position(),
            character,
        ));
        app.camera_controller
            .apply_physics_correction(app.physics.as_ref().unwrap().position());
        scene.take_physics_changes();
        app.simulation = Some(crate::Simulation::from_scene(scene, None));
        app.assets.live.sync(
            app.simulation.as_ref().unwrap().scene(),
            &mut app.assets.server,
        );
        Self {
            dir,
            app,
            handle,
            owner: owner_id,
            target: target_id,
        }
    }
    fn tick(&mut self) {
        assert_eq!(
            self.app
                .advance_gameplay(crate::simulation::SIMULATION_STEP)
                .unwrap()
                .steps,
            1
        );
    }
    fn snapshot(&self) -> Vec<u8> {
        let simulation = self.app.simulation.as_ref().unwrap();
        SaveSnapshot::capture(
            simulation.scene(),
            self.app
                .camera_controller
                .session_state(
                    self.app.physics.as_ref().unwrap(),
                    self.app.config.simulation_seed(),
                    simulation.completed_tick(),
                )
                .unwrap(),
            self.app.game_plugin.as_deref(),
        )
        .unwrap()
        .encode()
        .unwrap()
    }
    fn pump(&mut self, uploader: &mut impl AssetUploader, bytes: usize) {
        self.app.assets.server.commit(
            engine_assets::CommitBudget {
                bytes,
                time: Duration::from_millis(30),
            },
            uploader,
        );
        self.app.poll_saves();
    }
    fn wait(&mut self, uploader: &mut impl AssetUploader) -> SaveEvent {
        let until = Instant::now() + Duration::from_secs(15);
        loop {
            assert!(Instant::now() < until, "save/load stalled");
            self.pump(uploader, 16 * 1024 * 1024);
            let mut events = self.handle.poll().unwrap();
            if !events.is_empty() {
                assert_eq!(events.len(), 1);
                return events.remove(0);
            }
            thread::sleep(Duration::from_millis(1));
        }
    }
    fn file(&self, name: &str) -> PathBuf {
        self.dir.join("data/tests/live-survival/saves").join(name)
    }
    fn mutate_record(&self, name: &str, edit: impl FnOnce(&mut serde_json::Value)) {
        let codec = GameSaveCodec::new(GameIdentity::new("tests", "live-survival").unwrap());
        let bytes = fs::read(self.file(name)).unwrap();
        let (header, payload) = codec.decode(&bytes).unwrap();
        let mut value: serde_json::Value = serde_json::from_slice(payload).unwrap();
        edit(&mut value);
        let bytes = codec
            .encode(
                header.generation,
                &header.game_version,
                header.unix_millis,
                header.playtime_millis,
                &serde_json::to_vec(&value).unwrap(),
            )
            .unwrap();
        fs::write(self.file(name), bytes).unwrap();
    }
}
#[test]
fn engine_boundary_roundtrip_restores_two_prefabs_links_player_clock_and_latest_valid_generation() {
    let mut f = Fixture::new(None);
    let mut sink = Sink;
    let id = f.handle.save("slot").unwrap();
    f.tick();
    let expected = f.snapshot();
    let event = f.wait(&mut sink);
    assert_eq!(event.request_id, id);
    assert!(matches!(
        event.result,
        Ok(SaveOutcome::Saved {
            generation: 1,
            completed_tick: 1,
            ..
        })
    ));
    f.tick();
    f.tick();
    let id = f.handle.save("slot").unwrap();
    f.tick();
    assert_eq!(f.wait(&mut sink).request_id, id);
    f.mutate_record("slot.save", |v| v["game"]["version"] = 99.into());
    f.app.input.key(input::InputKey::W, true, false);
    f.app.input.key(input::InputKey::Space, true, false);
    let id = f.handle.load("slot").unwrap();
    f.tick();
    let loaded = f.wait(&mut sink);
    assert_eq!(loaded.request_id, id);
    assert!(
        matches!(
            loaded.result,
            Ok(SaveOutcome::Loaded {
                generation: 1,
                source: RecoverySource::Backup1,
                ..
            })
        ),
        "{:?}",
        loaded.result
    );
    assert_eq!(f.snapshot(), expected);
    assert_eq!(f.app.config.simulation_seed(), 9);
    assert!(
        !f.app
            .input
            .held_in(input::contexts::GAMEPLAY, input::actions::FORWARD)
    );
    assert!(
        !f.app
            .input
            .held_in(input::contexts::GAMEPLAY, input::actions::JUMP)
    );
    let edges = f.app.input.consume();
    for action in [input::actions::FORWARD, input::actions::JUMP] {
        assert_eq!(edges.get(action), input::ActionValue::default());
    }
    let scene = f.app.simulation.as_ref().unwrap().scene();
    assert_eq!(scene.prefab_assets().count(), 2);
    let owner = scene.find_persistent(f.owner).unwrap();
    let target = scene.find_persistent(f.target).unwrap();
    assert_eq!(
        scene
            .component::<Counter>(owner)
            .unwrap()
            .target
            .resolved(scene),
        Some(target)
    );
    assert!(scene.component::<RuntimeMark>(owner).is_some());
    assert_eq!(
        f.app.camera_controller.render_camera(0.).position(),
        f.app.camera_controller.render_camera(1.).position()
    );
    assert_eq!(f.app.physics.as_ref().unwrap().static_collider_count(), 3);
    let position = f.app.camera_controller.player_snapshot().position;
    f.tick();
    assert_eq!(
        f.app.camera_controller.player_snapshot().position[2],
        position[2]
    );
    assert!(
        f.app
            .physics
            .as_ref()
            .unwrap()
            .character_state()
            .vertical_velocity
            <= 0.
    );
    assert_eq!(f.app.simulation.as_ref().unwrap().completed_tick(), 2);
    for name in ["slot.save", "slot.bak1", "slot.bak2"] {
        f.mutate_record(name, |v| v["game"]["version"] = 99.into());
    }
    f.handle.load("slot").unwrap();
    f.tick();
    let before = f.snapshot();
    let failed = f.wait(&mut sink);
    assert!(failed.result.is_err());
    assert_eq!(before, f.snapshot());
    f.app.assets.clear(&mut sink);
    println!("LIVE_SAVE_CPU_ACCEPTANCE {}", f.dir.display());
}
#[test]
fn request_capacity_lifecycle_identity_and_unsupported_configurations_are_explicit() {
    let handle = SaveHandle::new();
    assert!(handle.save("slot").is_err());
    handle.attach().unwrap();
    assert!(handle.attach().is_err());
    for _ in 0..MAX_QUEUED {
        handle.save("slot").unwrap();
    }
    assert!(handle.load("slot").is_err());
    for _ in 0..MAX_QUEUED {
        let r = handle.next().unwrap();
        handle.finish(r, Err("injected failure".into()));
    }
    assert_eq!(handle.poll().unwrap().len(), MAX_QUEUED);
    for _ in 0..MAX_OUTSTANDING {
        handle.save("slot").unwrap();
        let r = handle.next().unwrap();
        handle.finish(r, Err("undrained event".into()));
    }
    assert!(handle.load("slot").is_err());
    assert_eq!(handle.poll().unwrap().len(), MAX_OUTSTANDING);
    handle.0.lock().unwrap().next = u64::MAX;
    assert!(handle.save("slot").unwrap_err().contains("exhausted"));
    assert!(
        AppConfig::new("missing identity")
            .with_save_control(SaveHandle::new(), "0.1")
            .validate_settings()
            .is_err()
    );
    assert!(
        AppConfig::new("closure state")
            .with_identity("tests", "test")
            .unwrap()
            .with_save_control(SaveHandle::new(), "0.1")
            .with_scene_update(|_, _| {})
            .validate_settings()
            .is_err()
    );
    let mut f = Fixture::new(None);
    let id = f.handle.save("slot").unwrap();
    f.tick();
    // Shutdown joins a completed immutable writer and reports its real outcome.
    drop(f.app.saves.take());
    let events = f.handle.poll().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].request_id, id);
    assert!(matches!(events[0].result, Ok(SaveOutcome::Saved { .. })));
    assert!(f.handle.load("slot").is_err());
    f.app.assets.clear(&mut Sink);
}
#[test]
fn saved_prefab_watch_handoff_never_reverts_to_a_cached_older_definition() {
    let mut f = Fixture::new(None);
    let mut sink = Sink;
    f.app.assets.enable_saved_watch_for_test();
    let old =
        f.app
            .assets
            .server
            .load::<engine_assets::PrefabAsset>(engine_assets::AssetRequest::Id {
                id: "00000000000000000000000000000047".parse().unwrap(),
                path_hint: "building.prefab.json".into(),
            });
    let until = Instant::now() + Duration::from_secs(5);
    while f.app.assets.server.state(&old) != Some(engine_assets::AssetState::Ready) {
        assert!(Instant::now() < until);
        f.pump(&mut sink, 1024 * 1024);
        thread::sleep(Duration::from_millis(1));
    }
    let old_version = f
        .app
        .assets
        .server
        .with_ready(&old, |p| p.version())
        .unwrap();
    f.handle.save("slot").unwrap();
    f.tick();
    f.wait(&mut sink).result.unwrap();
    let path = f.app.asset_root.path().join("building.prefab.json");
    let mut doc: PrefabDocument = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    doc.nodes[0].data.transform.translation[0] = 0.75;
    fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
    f.handle.load("slot").unwrap();
    f.tick();
    f.wait(&mut sink).result.unwrap();
    for _ in 0..30 {
        f.pump(&mut sink, 1024 * 1024);
        let scene = f.app.simulation.as_ref().unwrap().scene();
        assert_eq!(
            scene
                .local_transform(scene.find_persistent(f.owner).unwrap())
                .unwrap()
                .translation[0],
            0.75
        );
        match f.app.assets.poll_watched(scene) {
            Some(crate::asset_runtime::WatchedOutcome::Ready(scene)) => f
                .app
                .simulation
                .as_mut()
                .unwrap()
                .apply_watched_scene(scene),
            Some(crate::asset_runtime::WatchedOutcome::Rejected(error)) => panic!("{error}"),
            None => {}
        }
        thread::sleep(Duration::from_millis(1));
    }
    assert_ne!(
        f.app
            .assets
            .server
            .with_ready(&old, |p| p.version())
            .unwrap(),
        old_version
    );
    assert_eq!(f.app.simulation.as_ref().unwrap().completed_tick(), 1);
    f.app.assets.clear(&mut sink);
}
#[cfg(feature = "resource-churn")]
mod native_tests;
