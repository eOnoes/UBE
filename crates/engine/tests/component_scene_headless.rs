#![cfg(feature = "playtest-headless")]
use engine::playtest::{
    ReplayInput,
    headless::{self, HeadlessScript},
    live::LiveSessionConfig,
};
use engine::{
    AppConfig, Component, ComponentCodec, ComponentError, ComponentInspection, ComponentRegistry,
    ComponentValue, EntityRef, GameFeedback, GamePlugin, PersistentId, PlayerSnapshot, Scene,
    Transform,
};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Clone)]
struct Counter(u64);
impl Component for Counter {
    const TYPE_NAME: &'static str = "test.headless.counter.v1";
}
#[derive(Clone)]
struct Link(EntityRef);
impl Component for Link {
    const TYPE_NAME: &'static str = "test.headless.link.v1";
}
fn register(registry: &mut ComponentRegistry) -> Result<(), ComponentError> {
    registry.register_persistent::<Counter>(
        ComponentInspection::default(),
        ComponentCodec {
            encode: |value| Ok(ComponentValue::from(value.0)),
            decode: |value| {
                value
                    .as_u64()
                    .map(Counter)
                    .ok_or("unsigned counter required".into())
            },
        },
        |value| {
            if value.0 <= 100 {
                Ok(())
            } else {
                Err("counter exceeds100".into())
            }
        },
    )?;
    registry.register_persistent::<Link>(
        ComponentInspection::default(),
        ComponentCodec {
            encode: |value| Ok(ComponentValue::from(value.0.id().to_string())),
            decode: |value| {
                let id = value
                    .as_str()
                    .ok_or("persistent target string required")?
                    .parse::<PersistentId>()
                    .map_err(|error| error.to_string())?;
                Ok(Link(EntityRef::new(id)))
            },
        },
        |_| Ok(()),
    )
}
struct Game {
    observed: Arc<Mutex<Vec<u64>>>,
    last: u64,
    bad: bool,
}
impl GamePlugin for Game {
    fn register_components(
        &mut self,
        registry: &mut ComponentRegistry,
    ) -> Result<(), ComponentError> {
        register(registry)
    }
    fn fixed_update(&mut self, scene: &mut Scene, _: Duration, _: PlayerSnapshot) -> GameFeedback {
        let entity = scene.entities()[0];
        assert_eq!(
            scene.component::<Link>(entity).unwrap().0.resolved(scene),
            Some(entity)
        );
        let counter = scene
            .component_mut::<Counter>(entity)
            .expect("component loaded through configured schema");
        counter.0 = if self.bad { 101 } else { counter.0 + 1 };
        self.last = counter.0;
        self.observed.lock().unwrap().push(counter.0);
        GameFeedback::default()
    }
    fn playtest_state(&self) -> Option<String> {
        Some(format!("counter.v1:{}", self.last))
    }
}

#[test]
#[ignore = "explicit production GPU/headless acceptance; creates no window or output device"]
fn registered_scene_file_loads_in_real_headless_game_and_replays_with_snapshot_failures_rejected() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let output = workspace.join(format!(
        "artifacts/phase-4/scene-codecs-public-{}-{nonce}",
        std::process::id()
    ));
    std::fs::create_dir_all(workspace.join("artifacts/phase-4")).unwrap();
    std::fs::create_dir(&output).unwrap();
    let mut schema = ComponentRegistry::new();
    register(&mut schema).unwrap();
    let mut source = Scene::with_component_registry(Arc::new(schema));
    let entity = source.spawn(Transform::default());
    source.insert_component(entity, Counter(7)).unwrap();
    let reference = source.entity_ref(entity).unwrap();
    source.insert_component(entity, Link(reference)).unwrap();
    let path = output.join("source.scene.json");
    engine::save_scene(&path, &source).unwrap();
    let original = std::fs::read(&path).unwrap();
    run_game_checks(&output, |config| {
        config
            .with_asset_root(workspace.join("assets"))
            .with_scene_path(path.clone())
    });
    assert_eq!(std::fs::read(&path).unwrap(), original);
    println!("PUBLIC_COMPONENT_SCENE_ACCEPTANCE {}", output.display());
}

fn run_game_checks(output: &Path, configure: impl Fn(AppConfig) -> AppConfig) {
    let trace = output.join("record.jsonl");
    let recorded = Arc::new(Mutex::new(Vec::new()));
    let config = |observed: Arc<Mutex<Vec<u64>>>, bad, session| {
        configure(AppConfig::new("Component scene acceptance"))
            .without_audio()
            .with_game_plugin(Game {
                observed,
                last: 0,
                bad,
            })
            .with_playtest_session(session)
    };
    let input = ReplayInput::capture(&engine::input::ActionState::default(), [0., 0.]).unwrap();
    let report = headless::run(
        config(
            recorded.clone(),
            false,
            LiveSessionConfig::record(&trace, output.join("record-report.json"), 3),
        ),
        HeadlessScript::new([0., 1., 0.], vec![input; 3]),
    )
    .unwrap();
    assert!(report.passed, "{report:?}");
    assert!(!report.window_created);
    assert!(!report.physical_device_opened);
    assert_eq!(*recorded.lock().unwrap(), vec![8, 9, 10]);
    let replayed = Arc::new(Mutex::new(Vec::new()));
    let report = headless::run(
        config(
            replayed.clone(),
            false,
            LiveSessionConfig::replay(&trace, output.join("replay-report.json")),
        ),
        HeadlessScript::new([0., 1., 0.], Vec::new()),
    )
    .unwrap();
    assert!(report.passed, "{report:?}");
    assert_eq!(*replayed.lock().unwrap(), vec![8, 9, 10]);
    let failed = Arc::new(Mutex::new(Vec::new()));
    let report = headless::run(
        config(
            failed.clone(),
            true,
            LiveSessionConfig::record(output.join("bad.jsonl"), output.join("bad-report.json"), 1),
        ),
        HeadlessScript::new(
            [0., 1., 0.],
            vec![ReplayInput::capture(&engine::input::ActionState::default(), [0., 0.]).unwrap()],
        ),
    )
    .unwrap();
    assert!(!report.passed);
    assert_eq!(*failed.lock().unwrap(), vec![101]);
    assert!(!report.window_created);
    assert!(!report.physical_device_opened);
}

#[cfg(feature = "asset-tools")]
#[test]
#[ignore = "explicit production GPU/headless acceptance; source-free custom game bundle"]
fn custom_game_schema_checks_packages_and_replays_without_loose_source_assets() {
    use engine::asset_tools::{
        build_pack_with_registry, check_assets_with_registry, check_pack_with_registry,
    };
    use engine::{AssetId, AssetRegistry, AssetRoot};
    use std::{fs, io::Cursor};
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let output = workspace.join(format!(
        "artifacts/phase-4/scene-tools-public-{}",
        AssetId::random().unwrap()
    ));
    fs::create_dir_all(workspace.join("artifacts/phase-4")).unwrap();
    fs::create_dir(&output).unwrap();
    let source = output.join("assets");
    fs::create_dir(&source).unwrap();
    let mut schema = ComponentRegistry::new();
    register(&mut schema).unwrap();
    let schema = Arc::new(schema);
    let mut scene = Scene::with_component_registry(schema.clone());
    let entity = scene.spawn(Transform::default());
    scene.insert_component(entity, Counter(7)).unwrap();
    let reference = scene.entity_ref(entity).unwrap();
    scene.insert_component(entity, Link(reference)).unwrap();
    engine::save_scene(source.join("world.scene.json"), &scene).unwrap();
    let original = fs::read(source.join("world.scene.json")).unwrap();
    fs::write(
        source.join("world.scene.json.meta"),
        format!(
            r#"{{"id":"{}","importer":"scene","settings":{{}}}}"#,
            AssetId::random().unwrap()
        ),
    )
    .unwrap();
    fs::write(
        source.join("budgets.toml"),
        include_bytes!("../../../assets/budgets.toml"),
    )
    .unwrap();
    let loose = AssetRoot::discover(Some(&source)).unwrap();
    let checked = check_assets_with_registry(&loose, &[], "budgets.toml", schema.clone());
    assert!(checked.passed, "{:?}", checked.issues);
    assert!(checked.content_coverage_complete);
    let mut bytes = Cursor::new(Vec::new());
    build_pack_with_registry(
        &loose,
        &AssetRegistry::scan(&loose).unwrap(),
        &output.join("cache"),
        &engine::CookCachePolicy::default(),
        schema.clone(),
        &mut bytes,
    )
    .unwrap();
    let bundle = output.join("assets.pak");
    fs::write(&bundle, bytes.into_inner()).unwrap();
    let offline = output.join("source-offline");
    assert_eq!(source.parent(), Some(output.as_path()));
    assert_eq!(offline.parent(), Some(output.as_path()));
    fs::rename(&source, &offline).unwrap();
    assert!(!source.exists());
    let packed = AssetRoot::discover(Some(&bundle)).unwrap();
    assert!(packed.is_packed());
    assert_eq!(
        check_pack_with_registry(&packed, schema.clone()).unwrap(),
        1
    );
    assert_eq!(
        &*packed
            .read_view("world.scene.json", engine::MAX_SCENE_BYTES as u64)
            .unwrap(),
        original.as_slice()
    );
    let configure = |config: AppConfig| {
        config
            .with_asset_root(&bundle)
            .with_scene_asset("world.scene.json")
    };
    run_game_checks(&output, configure);
    let missing_schema = headless::run(
        configure(AppConfig::new("Missing game schema negative control"))
            .without_audio()
            .with_playtest_session(LiveSessionConfig::record(
                output.join("missing-schema.jsonl"),
                output.join("missing-schema-report.json"),
                1,
            )),
        HeadlessScript::new(
            [0., 1., 0.],
            vec![ReplayInput::capture(&engine::input::ActionState::default(), [0., 0.]).unwrap()],
        ),
    );
    let reason = match missing_schema {
        Err(error) => format!("{error:?}"),
        Ok(report) => {
            assert!(!report.passed);
            assert!(!report.window_created);
            assert!(!report.physical_device_opened);
            format!("{report:?}")
        }
    };
    assert!(reason.contains(Counter::TYPE_NAME), "{reason}");
    fs::write(output.join("missing-schema-reason.txt"), reason).unwrap();
    assert_eq!(
        fs::read(offline.join("world.scene.json")).unwrap(),
        original
    );
    println!("PUBLIC_PACKAGED_COMPONENT_ACCEPTANCE {}", output.display());
}
