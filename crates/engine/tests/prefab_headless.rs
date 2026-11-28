#![cfg(feature = "playtest-headless")]
use engine::playtest::{
    ReplayInput,
    headless::{self, HeadlessScript},
    live::LiveSessionConfig,
    screenshots::{ImageTolerance, ScreenshotRequest},
};
use engine::{
    AppConfig, AssetId, BoxCollider, CameraMode, Entity, GameFeedback, GamePlugin,
    PREFAB_FORMAT_VERSION, PersistentId, PlayerSnapshot, PrefabBlueprint, PrefabDocument,
    PrefabLibrary, PrefabNode, PrefabNodeData, Scene, Transform,
};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
struct Game {
    root: Entity,
    tree: Arc<PrefabBlueprint>,
    library: Arc<PrefabLibrary>,
    tick: u8,
    output: PathBuf,
    observed: Arc<Mutex<Vec<usize>>>,
    original_child: PersistentId,
}
impl GamePlugin for Game {
    fn fixed_update(&mut self, scene: &mut Scene, _: Duration, _: PlayerSnapshot) -> GameFeedback {
        self.tick += 1;
        match self.tick {
            1 => {
                let child = scene
                    .prefab_member(self.root, "nodes/door")
                    .unwrap()
                    .resolved(scene)
                    .unwrap();
                scene.set_local_transform(
                    child,
                    Transform::default().with_translation([1., 0., -3.]),
                );
                let document = scene.to_document().unwrap();
                assert_eq!(document.entities.len(), 1);
                assert_eq!(document.prefabs.len(), 1);
                assert!(document.prefabs[0].overrides["nodes/door"].contains_key("translation"));
                engine::save_scene(self.output.join("edited.scene.json"), scene).unwrap();
                let loaded = engine::load_scene_with_prefabs(
                    self.output.join("edited.scene.json"),
                    self.library.component_registry().clone(),
                    &self.library,
                )
                .unwrap();
                let restored = loaded.find_persistent(self.original_child).unwrap();
                assert_eq!(
                    loaded.local_transform(restored).unwrap().translation,
                    [1., 0., -3.]
                );
                assert_eq!(loaded.to_document().unwrap(), document);
            }
            2 => {
                assert_eq!(scene.despawn_recursive(self.root), 2);
                assert!(scene.to_document().unwrap().prefabs.is_empty());
            }
            3 => {
                self.root = scene
                    .instantiate_prefab(&self.tree, Transform::default(), None)
                    .unwrap();
                assert_ne!(
                    scene.prefab_member(self.root, "nodes/door").unwrap().id(),
                    self.original_child
                );
            }
            _ => panic!("unexpected tick"),
        }
        self.observed.lock().unwrap().push(scene.entities().len());
        GameFeedback::default()
    }
    fn playtest_state(&self) -> Option<String> {
        Some(format!("prefab.tick:{}", self.tick))
    }
}
#[test]
#[ignore = "explicit real offscreen prefab save/edit/remove/respawn and exact replay acceptance"]
fn game_renders_edits_saves_removes_and_reinstantiates_owned_prefab_children_then_replays() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let output = workspace.join(format!(
        "artifacts/phase-4/prefab-game-{}",
        AssetId::random().unwrap()
    ));
    std::fs::create_dir_all(workspace.join("artifacts/phase-4")).unwrap();
    std::fs::create_dir(&output).unwrap();
    let asset = "00000000000000000000000000000017".parse().unwrap();
    let mut library = PrefabLibrary::new(Arc::default());
    library
        .insert(&PrefabDocument {
            version: PREFAB_FORMAT_VERSION,
            id: asset,
            nodes: vec![PrefabNode {
                key: "door".into(),
                name: "Door".into(),
                parent: None,
                data: PrefabNodeData {
                    model: Some("models/BoxTextured.glb".into()),
                    collider: Some(BoxCollider::new([0.5; 3]).unwrap()),
                    transform: Transform::default().with_translation([0., 0., -3.]),
                    ..Default::default()
                },
            }],
            mounts: Vec::new(),
        })
        .unwrap();
    let tree = Arc::new(library.prepare(asset).unwrap());
    let library = Arc::new(library);
    let mut scene = Scene::new();
    let root = scene
        .instantiate_prefab(&tree, Transform::default(), None)
        .unwrap();
    let child = scene.prefab_member(root, "nodes/door").unwrap().id();
    let original = scene.to_document().unwrap();
    let trace = output.join("record.jsonl");
    let mut frames = Vec::new();
    for replay in [false, true] {
        let label = if replay { "replay" } else { "record" };
        let observed = Arc::new(Mutex::new(Vec::new()));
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
            AppConfig::new("Prefab acceptance")
                .with_asset_root(workspace.join("assets"))
                .with_scene(scene.clone())
                .with_camera_mode(CameraMode::FirstPerson)
                .without_audio()
                .with_game_plugin(Game {
                    root,
                    tree: tree.clone(),
                    library: library.clone(),
                    tick: 0,
                    output: output.clone(),
                    observed: observed.clone(),
                    original_child: child,
                })
                .with_playtest_session(session.with_screenshots(shots)),
            HeadlessScript::new([0., 1., 4.], inputs),
        )
        .unwrap();
        assert!(report.passed, "{report:?}");
        assert!(!report.window_created && !report.physical_device_opened);
        assert_eq!(*observed.lock().unwrap(), [2, 0, 2]);
        assert_eq!(report.screenshots.len(), 3);
        assert!(report.screenshots.iter().all(|shot| shot.passed));
        assert!(report.screenshots[0].draw_calls.unwrap() > 0);
        assert_eq!(report.screenshots[1].draw_calls, Some(0));
        assert!(report.screenshots[2].draw_calls.unwrap() > 0);
        frames.push(
            report
                .screenshots
                .iter()
                .map(|shot| shot.rgba_sha256.clone())
                .collect::<Vec<_>>(),
        );
    }
    assert_eq!(frames[0], frames[1]);
    assert_eq!(scene.to_document().unwrap(), original);
    println!("PUBLIC_PREFAB_ACCEPTANCE {}", output.display());
}
