#![cfg(all(feature = "asset-tools", feature = "playtest-headless"))]
use engine::asset_tools::{
    build_pack_with_registry, check_assets_with_registry, check_pack_with_registry,
};
use engine::playtest::{
    ReplayInput,
    headless::{self, HeadlessScript},
    live::LiveSessionConfig,
    screenshots::{ImageTolerance, ScreenshotRequest},
};
use engine::{
    AppConfig, AssetId, AssetRegistry, AssetRoot, CameraMode, Component, ComponentCodec,
    ComponentInspection, ComponentRegistry, ComponentValue, EntityRef, GameFeedback, GamePlugin,
    PlayerSnapshot, PrefabAddedNode, PrefabBlueprint, PrefabComponentEdit, PrefabDocument,
    PrefabLibrary, PrefabNode, PrefabNodeData, ResourceReference, Scene, Transform,
};
use std::{
    collections::BTreeMap,
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Clone)]
struct Health {
    current: u32,
    maximum: u32,
}
impl Component for Health {
    const TYPE_NAME: &'static str = "test.packaged.prefab.health.v2";
}
#[derive(Clone, Debug, PartialEq)]
struct RuntimeTicks(u32);
impl Component for RuntimeTicks {
    const TYPE_NAME: &'static str = "test.packaged.prefab.runtime_ticks";
}
fn schema() -> Arc<ComponentRegistry> {
    let mut registry = ComponentRegistry::new();
    registry
        .register_persistent::<Health>(
            ComponentInspection::default(),
            ComponentCodec {
                encode: |value| {
                    Ok(ComponentValue::Object(
                        [
                            ("current".into(), ComponentValue::from(value.current)),
                            ("maximum".into(), ComponentValue::from(value.maximum)),
                        ]
                        .into_iter()
                        .collect(),
                    ))
                },
                decode: |value| {
                    let number = |field: &str| {
                        value
                            .get(field)
                            .and_then(ComponentValue::as_u64)
                            .and_then(|value| u32::try_from(value).ok())
                            .ok_or_else(|| format!("health {field} requires u32"))
                    };
                    Ok(Health {
                        current: number("current")?,
                        maximum: number("maximum")?,
                    })
                },
            },
            |health| {
                if health.current <= health.maximum && health.maximum <= 200 {
                    Ok(())
                } else {
                    Err("health exceeds its maximum or maximum exceeds200".into())
                }
            },
        )
        .unwrap();
    registry
        .register_runtime::<RuntimeTicks>(Default::default(), |_| Ok(()))
        .unwrap();
    Arc::new(registry)
}
fn metadata(path: &Path, id: &str, importer: &str) {
    fs::write(
        path,
        format!(r#"{{"id":"{id}","importer":"{importer}","settings":{{}}}}"#),
    )
    .unwrap();
}
struct Game {
    updated: Arc<PrefabBlueprint>,
    broken: Arc<PrefabBlueprint>,
    output: PathBuf,
    a: EntityRef,
    b: EntityRef,
    tick: u8,
    counts: Arc<Mutex<Vec<usize>>>,
}
impl GamePlugin for Game {
    fn fixed_update(&mut self, scene: &mut Scene, _: Duration, _: PlayerSnapshot) -> GameFeedback {
        self.tick += 1;
        let b = self.b.resolved(scene).unwrap();
        let bchild = scene
            .prefab_member(b, "nodes/door")
            .unwrap()
            .resolved(scene)
            .unwrap();
        assert_eq!(scene.component::<Health>(bchild).unwrap().current, 100);
        assert_eq!(
            scene.component::<Health>(bchild).unwrap().maximum,
            if self.tick == 1 { 150 } else { 180 }
        );
        match self.tick {
            1 => {
                let a = self.a.resolved(scene).unwrap();
                let child = scene
                    .prefab_member(a, "nodes/door")
                    .unwrap()
                    .resolved(scene)
                    .unwrap();
                assert_eq!(scene.component::<Health>(child).unwrap().current, 75);
                assert_eq!(scene.component::<Health>(child).unwrap().maximum, 150);
                scene
                    .insert_component(
                        child,
                        Health {
                            current: 70,
                            maximum: 150,
                        },
                    )
                    .unwrap();
                let added = scene
                    .prefab_member(a, "added/barricade")
                    .unwrap()
                    .resolved(scene)
                    .unwrap();
                assert_eq!(scene.component::<Health>(added).unwrap().current, 60);
                scene
                    .insert_component(
                        added,
                        Health {
                            current: 50,
                            maximum: 100,
                        },
                    )
                    .unwrap();
                scene.insert_component(child, RuntimeTicks(42)).unwrap();
                let report = scene.update_prefab_instances(&self.updated).unwrap();
                assert_eq!(
                    (
                        report.instances,
                        report.retained,
                        report.spawned,
                        report.removed
                    ),
                    (2, 3, 0, 0)
                );
                assert_eq!(
                    scene
                        .prefab_member(a, "nodes/door")
                        .unwrap()
                        .resolved(scene),
                    Some(child)
                );
                assert_eq!(
                    scene.component::<RuntimeTicks>(child),
                    Some(&RuntimeTicks(42))
                );
                assert_eq!(scene.component::<Health>(child).unwrap().current, 70);
                assert_eq!(scene.component::<Health>(child).unwrap().maximum, 180);
                assert_eq!(scene.component::<Health>(bchild).unwrap().maximum, 180);
                assert_eq!(
                    scene.local_transform(child).unwrap().translation,
                    [0., 0., -2.]
                );
                let state = scene.to_document().unwrap();
                assert_eq!(
                    state.prefabs[0].added["barricade"].data.components[0].value["current"]
                        .as_u64(),
                    Some(50)
                );
                assert_eq!(state.entities.len(), 2);
                assert_eq!(state.prefabs.len(), 2);
                let patches = &state.prefabs[0].component_patches["nodes/door"];
                assert_eq!(patches.len(), 1);
                assert_eq!(patches[0].pointer, "/current");
                assert!(
                    matches!(&patches[0].change,PrefabComponentEdit::Set {was_present:true,value} if value.as_u64()==Some(70))
                );
                engine::save_scene(self.output.join("live-updated.scene.json"), scene).unwrap();
                fs::write(self.output.join("live-update-proof.json"),format!(r#"{{"instances":{},"retained":{},"current":{},"maximum":{},"runtime_ticks":{}}}"#,
                    report.instances,report.retained,scene.component::<Health>(child).unwrap().current,
                    scene.component::<Health>(child).unwrap().maximum,scene.component::<RuntimeTicks>(child).unwrap().0)).unwrap();
                assert!(state.prefabs.iter().all(|record| {
                    !record
                        .overrides
                        .get("nodes/door")
                        .is_some_and(|fields| fields.contains_key("model_id"))
                }));
            }
            2 => {
                let before = scene.to_document().unwrap();
                engine::save_scene(self.output.join("before-rejected.scene.json"), scene).unwrap();
                assert!(
                    scene
                        .update_prefab_instances(&self.broken)
                        .unwrap_err()
                        .to_string()
                        .contains("orphaned")
                );
                assert_eq!(scene.to_document().unwrap(), before);
                engine::save_scene(self.output.join("after-rejected.scene.json"), scene).unwrap();
                assert_eq!(scene.despawn_recursive(self.a.resolved(scene).unwrap()), 3);
                assert!(self.a.resolved(scene).is_none());
            }
            3 => {
                scene.set_local_transform(
                    bchild,
                    Transform::default().with_translation([2., 0., -3.]),
                );
                assert!(
                    scene.to_document().unwrap().prefabs[0].overrides["nodes/door"]
                        .contains_key("translation")
                );
            }
            _ => panic!("unexpected tick"),
        }
        self.counts.lock().unwrap().push(scene.entities().len());
        GameFeedback::default()
    }
    fn playtest_state(&self) -> Option<String> {
        Some(format!("packaged-prefab.tick:{}", self.tick))
    }
}

#[test]
#[ignore = "explicit source-free prefab-scene production startup/GPU and exact replay acceptance"]
fn packaged_instances_start_from_assets_apply_game_edits_and_replay_without_sources() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let output = workspace.join(format!(
        "artifacts/phase-4/packaged-prefab-{}",
        AssetId::random().unwrap()
    ));
    fs::create_dir_all(workspace.join("artifacts/phase-4")).unwrap();
    fs::create_dir(&output).unwrap();
    let source = output.join("source");
    fs::create_dir(&source).unwrap();
    fs::copy(
        workspace.join("assets/models/BoxTextured.glb"),
        source.join("Box.glb"),
    )
    .unwrap();
    let prefab = "00000000000000000000000000000017";
    let model = "00000000000000000000000000000019";
    fs::write(source.join("door.prefab.json"),format!(r#"{{"version":1,"id":"{prefab}","nodes":[{{"key":"door","name":"Door","parent":null,"data":{{"transform":{{"translation":[0,0,-3],"rotation":[0,0,0,1],"scale":[1,1,1]}},"model":"Box.glb","collider":{{"half_extents":[0.5,0.5,0.5]}},"components":[{{"type_name":"test.packaged.prefab.health.v2","value":{{"current":100,"maximum":100}}}}]}}}}]}}"#)).unwrap();
    metadata(&source.join("door.prefab.json.meta"), prefab, "prefab");
    metadata(&source.join("Box.glb.meta"), model, "gltf");
    fs::write(
        source.join("budgets.toml"),
        include_bytes!("../../../assets/budgets.toml"),
    )
    .unwrap();
    let registry = schema();
    let loose = AssetRoot::discover(Some(&source)).unwrap();
    let tree = engine::load_prefab_blueprint(
        &loose,
        &ResourceReference {
            path: "door.prefab.json".into(),
            id: None,
        },
        registry.clone(),
    )
    .unwrap();
    let mut scene = Scene::with_component_registry(registry.clone());
    let a = scene
        .instantiate_prefab(
            &tree,
            Transform::default().with_translation([-1., 0., 0.]),
            None,
        )
        .unwrap();
    let b = scene
        .instantiate_prefab(
            &tree,
            Transform::default().with_translation([1., 0., 0.]),
            None,
        )
        .unwrap();
    let child = scene
        .prefab_member(a, "nodes/door")
        .unwrap()
        .resolved(&scene)
        .unwrap();
    scene
        .insert_component(
            child,
            Health {
                current: 75,
                maximum: 100,
            },
        )
        .unwrap();
    let additions = scene
        .add_prefab_children(
            a,
            &BTreeMap::from([(
                "barricade".into(),
                PrefabAddedNode {
                    name: "Added barricade".into(),
                    parent: Some("nodes/door".into()),
                    data: PrefabNodeData {
                        transform: Transform::default().with_translation([0., 1.25, 0.]),
                        model: Some("Box.glb".into()),
                        components: vec![engine::ComponentRecord {
                            type_name: Health::TYPE_NAME.into(),
                            value: ComponentValue::Object(
                                [
                                    ("current".into(), ComponentValue::from(60_u32)),
                                    ("maximum".into(), ComponentValue::from(100_u32)),
                                ]
                                .into_iter()
                                .collect(),
                            ),
                        }],
                        ..Default::default()
                    },
                },
            )]),
        )
        .unwrap();
    let added_ref = additions["barricade"].clone();
    let a = scene.entity_ref(a).unwrap();
    let b = scene.entity_ref(b).unwrap();
    engine::save_scene(source.join("world.scene.json"), &scene).unwrap();
    let old_definition = fs::read_to_string(source.join("door.prefab.json")).unwrap();
    let updated = old_definition.replace("\"maximum\":100", "\"maximum\":150");
    assert_ne!(updated, old_definition);
    fs::write(source.join("door.prefab.json"), updated).unwrap();
    metadata(
        &source.join("world.scene.json.meta"),
        "00000000000000000000000000000018",
        "scene",
    );
    let original = fs::read(source.join("world.scene.json")).unwrap();
    let checked = check_assets_with_registry(&loose, &[], "budgets.toml", registry.clone());
    assert!(
        checked.passed && checked.content_coverage_complete,
        "{:?}",
        checked.issues
    );
    let mut bytes = Cursor::new(Vec::new());
    build_pack_with_registry(
        &loose,
        &AssetRegistry::scan(&loose).unwrap(),
        &output.join("cache"),
        &Default::default(),
        registry.clone(),
        &mut bytes,
    )
    .unwrap();
    let bundle = output.join("assets.pak");
    fs::write(&bundle, bytes.into_inner()).unwrap();
    let offline = output.join("source-offline");
    assert_eq!(
        source.canonicalize().unwrap().parent(),
        Some(output.as_path())
    );
    assert_eq!(offline.parent().unwrap().canonicalize().unwrap(), output);
    assert!(!offline.exists());
    fs::rename(&source, &offline).unwrap();
    assert!(!source.exists());
    let packed = AssetRoot::discover(Some(&bundle)).unwrap();
    assert_eq!(
        check_pack_with_registry(&packed, registry.clone()).unwrap(),
        3
    );
    assert_eq!(
        &*packed
            .read_view("world.scene.json", engine::MAX_SCENE_BYTES as u64)
            .unwrap(),
        original.as_slice()
    );
    let loaded = engine::load_scene_from_asset_root_with_registry(
        &packed,
        "world.scene.json",
        registry.clone(),
    )
    .unwrap();
    assert_eq!(loaded.entities().len(), 5);
    assert_eq!(
        loaded
            .prefab_member(a.resolved(&loaded).unwrap(), "added/barricade")
            .unwrap()
            .id(),
        added_ref.id()
    );
    assert_eq!(loaded.to_document().unwrap(), scene.to_document().unwrap());
    let mut updated_data = tree.node("nodes/door").unwrap().data().clone();
    updated_data.components[0].value["maximum"] = ComponentValue::from(180_u32);
    updated_data.transform.translation = [0., 0., -2.];
    updated_data.collider = Some(engine::BoxCollider::new([0.6; 3]).unwrap());
    let mut updates = PrefabLibrary::new(registry.clone());
    updates
        .insert(&PrefabDocument {
            version: engine::PREFAB_FORMAT_VERSION,
            id: tree.asset(),
            nodes: vec![PrefabNode {
                key: "door".into(),
                name: "Updated door".into(),
                parent: None,
                data: updated_data,
            }],
            mounts: Vec::new(),
        })
        .unwrap();
    let updated = Arc::new(updates.prepare(tree.asset()).unwrap());
    let mut invalid_updates = PrefabLibrary::new(registry.clone());
    invalid_updates
        .insert(&PrefabDocument {
            version: engine::PREFAB_FORMAT_VERSION,
            id: tree.asset(),
            nodes: Vec::new(),
            mounts: Vec::new(),
        })
        .unwrap();
    let broken = Arc::new(invalid_updates.prepare(tree.asset()).unwrap());
    let trace = output.join("record.jsonl");
    let mut frames = Vec::new();
    for replay in [false, true] {
        let label = if replay { "replay" } else { "record" };
        let counts = Arc::new(Mutex::new(Vec::new()));
        let shots = (1..=3)
            .map(|tick| {
                let shot = ScreenshotRequest::new(
                    tick,
                    output.join(format!("{label}-{tick}.png")),
                    320,
                    240,
                );
                if replay {
                    shot.compare_to(
                        output.join(format!("record-{tick}.png")),
                        ImageTolerance::default(),
                    )
                } else {
                    shot
                }
            })
            .collect();
        let session = if replay {
            LiveSessionConfig::replay(&trace, output.join("replay-report.json"))
        } else {
            LiveSessionConfig::record(&trace, output.join("record-report.json"), 3)
        };
        let inputs = if replay {
            Vec::new()
        } else {
            vec![ReplayInput::capture(&engine::input::ActionState::default(), [0., 0.]).unwrap(); 3]
        };
        let report = headless::run(
            AppConfig::new("Packaged prefab acceptance")
                .with_asset_root(&bundle)
                .with_scene_asset("world.scene.json")
                .with_component_registry(registry.clone())
                .with_camera_mode(CameraMode::FirstPerson)
                .without_audio()
                .with_game_plugin(Game {
                    updated: updated.clone(),
                    broken: broken.clone(),
                    output: output.clone(),
                    a: a.clone(),
                    b: b.clone(),
                    tick: 0,
                    counts: counts.clone(),
                })
                .with_playtest_session(session.with_screenshots(shots)),
            HeadlessScript::new([0., 1., 4.], inputs),
        )
        .unwrap();
        assert!(report.passed, "{report:?}");
        assert!(!report.window_created && !report.physical_device_opened);
        assert_eq!(*counts.lock().unwrap(), [5, 2, 2]);
        assert_eq!(report.screenshots.len(), 3);
        assert!(
            report
                .screenshots
                .iter()
                .all(|shot| shot.passed && shot.draw_calls.unwrap() > 0)
        );
        frames.push(
            report
                .screenshots
                .iter()
                .map(|shot| shot.rgba_sha256.clone())
                .collect::<Vec<_>>(),
        );
    }
    assert_eq!(frames[0], frames[1]);
    let rejected = headless::run(
        AppConfig::new("Missing prefab game schema")
            .with_asset_root(&bundle)
            .with_scene_asset("world.scene.json")
            .without_audio()
            .with_playtest_session(LiveSessionConfig::record(
                output.join("missing-schema.jsonl"),
                output.join("missing-schema-report.json"),
                3,
            )),
        HeadlessScript::new(
            [0., 1., 4.],
            vec![
                ReplayInput::capture(&engine::input::ActionState::default(), [0., 0.]).unwrap();
                3
            ],
        ),
    );
    let reason = match rejected {
        Err(error) => format!("{error:?}"),
        Ok(report) => {
            assert!(!report.passed);
            assert_eq!(report.completed_ticks, 0);
            assert!(!report.window_created && !report.physical_device_opened);
            format!("{report:?}")
        }
    };
    assert!(reason.contains(Health::TYPE_NAME), "{reason}");
    fs::write(output.join("missing-schema-reason.txt"), reason).unwrap();
    assert_eq!(
        &*packed
            .read_view("world.scene.json", engine::MAX_SCENE_BYTES as u64)
            .unwrap(),
        original.as_slice()
    );
    println!("PUBLIC_PACKAGED_PREFAB_ACCEPTANCE {}", output.display());
}
