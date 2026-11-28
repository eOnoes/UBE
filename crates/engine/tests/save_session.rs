use engine::{
    AppConfig, CameraConfig, CameraMode, CharacterConfig, CharacterState, Component,
    ComponentCodec, ComponentRegistry, EntityRef, GamePlugin, PersistentId, PlayerStance,
    PrefabLibrary, Scene, SimulationTick, Transform,
    save_format::GameSaveCodec,
    save_fs::NativeSaveFs,
    save_runtime::{GameSaveFactory, GameSaveState, SaveSnapshot, SessionState, ViewState},
    save_store::{AtomicStore, SlotName},
};
use std::{path::PathBuf, sync::Arc};
#[derive(Clone)]
struct Link(EntityRef);
impl Component for Link {
    const TYPE_NAME: &'static str = "public.save.link.v1";
}
struct Game(u64);
impl GamePlugin for Game {
    fn save_state(&self) -> Result<GameSaveState, String> {
        Ok(GameSaveState {
            version: 1,
            bytes: self.0.to_le_bytes().to_vec(),
        })
    }
    fn playtest_state(&self) -> Option<String> {
        Some(self.0.to_string())
    }
}
struct Factory;
impl GameSaveFactory for Factory {
    fn prepare(
        &self,
        state: &GameSaveState,
        _: &Scene,
        _: &SessionState,
    ) -> Result<Box<dyn GamePlugin>, String> {
        if state.version != 1 {
            return Err("unsupported game version".into());
        }
        let bytes: [u8; 8] = state
            .bytes
            .as_slice()
            .try_into()
            .map_err(|_| "bad game state")?;
        Ok(Box::new(Game(u64::from_le_bytes(bytes))))
    }
}
#[test]
fn public_save_store_and_private_session_preparation_roundtrip_inside_scoped_user_data() {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../artifacts/phase-4");
    std::fs::create_dir_all(&base).unwrap();
    let base = base.canonicalize().unwrap();
    let root = base.join(format!(
        "public-save-session-{}",
        engine::AssetId::random().unwrap()
    ));
    std::fs::create_dir(&root).unwrap();
    let mut config = AppConfig::new("public persistence")
        .with_identity("tests", "public-survival")
        .unwrap()
        .with_user_data_base(&root);
    let paths = config.initialize_user_data().unwrap().unwrap().clone();
    let codec = GameSaveCodec::new(config.game_identity().unwrap().clone());
    let store = AtomicStore::new(NativeSaveFs::new(paths.saves()).unwrap(), codec.clone());
    let mut registry = ComponentRegistry::new();
    registry
        .register_persistent::<Link>(
            Default::default(),
            ComponentCodec {
                encode: |value| Ok(value.0.id().to_string().into()),
                decode: |value| {
                    let id = value
                        .as_str()
                        .ok_or("persistent target string required")?
                        .parse::<PersistentId>()
                        .map_err(|e| e.to_string())?;
                    Ok(Link(EntityRef::new(id)))
                },
            },
            |_| Ok(()),
        )
        .unwrap();
    let registry = Arc::new(registry);
    let mut scene = Scene::with_component_registry(registry.clone());
    let a = scene.spawn(Transform::default());
    let b = scene.spawn(Transform::default());
    scene.set_parent(b, Some(a)).unwrap();
    scene
        .insert_component(a, Link(scene.entity_ref(b).unwrap()))
        .unwrap();
    let motor = CharacterState {
        position: [1., 4., 2.],
        stance: PlayerStance::Crouching,
        vertical_velocity: -2.,
        grounded: false,
    };
    let session = SessionState {
        physics_events: Default::default(),
        player_actor: None,
        seed: 42,
        completed_tick: 123,
        rng_version: SimulationTick::ALGORITHM_VERSION,
        fixed_step_nanos: 16_666_667,
        character: CharacterConfig::default(),
        motor,
        camera: CameraConfig::default(),
        view: ViewState {
            yaw: 0.2,
            pitch: -0.3,
            mode: CameraMode::ThirdPerson,
            sprint_energy: 29.,
            sprinting: false,
        },
    };
    let snapshot = SaveSnapshot::capture(&scene, session.clone(), Some(&Game(37))).unwrap();
    let receipt = store
        .commit(&SlotName::new("slot").unwrap(), |n| {
            snapshot
                .encode_record(&codec, n, "0.1", 1000)
                .map_err(|e| e.to_string())
        })
        .unwrap();
    assert_eq!(receipt.generation, 1);
    let recovered = store.recover(&SlotName::new("slot").unwrap()).unwrap();
    let (_, snapshot) =
        SaveSnapshot::decode_record(&codec, &recovered.candidates[0].bytes).unwrap();
    let loaded = snapshot
        .prepare(
            registry.clone(),
            &PrefabLibrary::new(registry),
            Some(&Factory),
        )
        .unwrap();
    assert_eq!(loaded.session().unwrap(), session);
    assert_eq!(loaded.player().stance, PlayerStance::Crouching);
    assert_eq!(loaded.game().unwrap().playtest_state().unwrap(), "37");
    let loaded_a = loaded
        .scene()
        .find_persistent(scene.persistent_id(a).unwrap())
        .unwrap();
    let loaded_b = loaded
        .scene()
        .find_persistent(scene.persistent_id(b).unwrap())
        .unwrap();
    assert_eq!(
        loaded
            .scene()
            .component::<Link>(loaded_a)
            .unwrap()
            .0
            .resolved(loaded.scene()),
        Some(loaded_b)
    );
    assert_eq!(loaded.scene().parent(loaded_b), Some(loaded_a));
    // Bad storage configuration rejects before any native window is opened.
    let error = engine::run(
        AppConfig::new("invalid storage startup")
            .without_audio()
            .with_user_data_base(&root),
    )
    .unwrap_err();
    assert!(format!("{error:?}").contains("requires a game identity"));
    println!("PUBLIC_SAVE_SESSION_ACCEPTANCE {}", root.display());
}
