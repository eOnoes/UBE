#![cfg(feature = "playtest-headless")]
use engine::playtest::{
    ReplayInput,
    headless::{self, HeadlessScript},
    live::LiveSessionConfig,
    screenshots::{ImageTolerance, ScreenshotRequest},
};
use engine::{
    AppConfig, AssetId, BoxCollider, CameraMode, Entity, GameFeedback, GamePlugin, KeepTransform,
    ModelReference, PlayerSnapshot, Scene, Transform,
};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

struct Game {
    a: Entity,
    b: Entity,
    child: Entity,
    tick: u8,
    observed: Arc<Mutex<Vec<usize>>>,
}
fn near(a: [[f32; 4]; 4], b: [[f32; 4]; 4]) {
    for (a, b) in a.into_iter().flatten().zip(b.into_iter().flatten()) {
        assert!((a - b).abs() < 1e-5);
    }
}
impl GamePlugin for Game {
    fn fixed_update(&mut self, scene: &mut Scene, _: Duration, _: PlayerSnapshot) -> GameFeedback {
        self.tick += 1;
        match self.tick {
            1 => {
                let before = scene.world_matrix(self.child).unwrap();
                scene.set_local_transform(
                    self.b,
                    Transform::default()
                        .with_scale_xyz([1.6, 0.8, 1.2])
                        .with_translation([-10., 0., 0.]),
                );
                scene
                    .set_parent_with_mode(self.child, Some(self.b), KeepTransform::World)
                    .unwrap();
                near(scene.world_matrix(self.child).unwrap(), before);
                scene.set_local_transform(
                    self.child,
                    scene.local_transform(self.child).unwrap().rotated_y(0.45),
                );
                scene.set_local_transform(
                    self.b,
                    Transform::default()
                        .with_scale_xyz([1.6, 0.8, 1.2])
                        .with_translation([-9., 0., 0.]),
                );
                assert!((scene.world_matrix(self.child).unwrap()[3][0] - 1.).abs() < 1e-5);
            }
            2 => {
                let before = scene.to_document().unwrap();
                assert_eq!(
                    scene.set_parent_with_mode(self.child, Some(self.a), KeepTransform::World),
                    Err(engine::SceneError::UnrepresentableTransform)
                );
                assert_eq!(scene.to_document().unwrap(), before);
                assert_eq!(scene.despawn_recursive(self.b), 2);
                assert!(!scene.contains(self.child));
                assert!(scene.world_matrix(self.child).is_none());
                assert!(scene.children(self.a).unwrap().is_empty());
            }
            3 => {
                let replacement = scene.spawn(
                    Transform::default()
                        .with_scale_xyz([0.8, 1.4, 1.1])
                        .with_rotation_y(-0.25)
                        .with_translation([-1., 0., -3.]),
                );
                assert_eq!(replacement.index(), self.b.index());
                assert_ne!(replacement.generation(), self.b.generation());
                assert!(!scene.contains(self.b));
                scene.set_model(
                    replacement,
                    Some(ModelReference::new("models/BoxTextured.glb").unwrap()),
                );
                scene.set_collider(replacement, Some(BoxCollider::new([0.5; 3]).unwrap()));
                assert_eq!(scene.world_matrix(replacement).unwrap()[3][0], -1.);
            }
            _ => panic!("unexpected fixed tick"),
        }
        self.observed.lock().unwrap().push(scene.entities().len());
        GameFeedback::default()
    }
    fn playtest_state(&self) -> Option<String> {
        Some(format!("hierarchy.tick:{}", self.tick))
    }
}

#[test]
#[ignore = "explicit real game/GPU hierarchy and lease retirement acceptance; no window"]
fn real_game_reparents_removes_and_reuses_a_rendered_collidable_branch_then_replays() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let output = workspace.join(format!(
        "artifacts/phase-4/hierarchy-public-{}",
        AssetId::random().unwrap()
    ));
    std::fs::create_dir_all(workspace.join("artifacts/phase-4")).unwrap();
    std::fs::create_dir(&output).unwrap();
    let mut scene = Scene::new();
    let a = scene.spawn(Transform::default().with_translation([10., 0., 0.]));
    let b = scene.spawn(Transform::default().with_translation([-10., 0., 0.]));
    let child = scene.spawn(Transform::default().with_translation([0., 0., -3.]));
    scene.set_model(
        child,
        Some(ModelReference::new("models/BoxTextured.glb").unwrap()),
    );
    scene.set_collider(child, Some(BoxCollider::new([0.5; 3]).unwrap()));
    scene
        .set_parent_with_mode(child, Some(a), KeepTransform::World)
        .unwrap();
    let initial = scene.to_document().unwrap();
    let trace = output.join("record.jsonl");
    let config = |observed, session| {
        AppConfig::new("Hierarchy acceptance")
            .with_asset_root(workspace.join("assets"))
            .with_scene(scene.clone())
            .with_camera_mode(CameraMode::FirstPerson)
            .without_audio()
            .with_game_plugin(Game {
                a,
                b,
                child,
                tick: 0,
                observed,
            })
            .with_playtest_session(session)
    };
    let mut images = Vec::new();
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
            config(observed.clone(), session.with_screenshots(shots)),
            HeadlessScript::new([0., 1., 4.], inputs),
        )
        .unwrap();
        assert!(report.passed, "{report:?}");
        assert!(!report.window_created);
        assert!(!report.physical_device_opened);
        assert_eq!(*observed.lock().unwrap(), [3, 1, 2]);
        assert_eq!(report.screenshots.len(), 3);
        assert!(report.screenshots.iter().all(|shot| shot.passed));
        assert!(report.screenshots[0].draw_calls.unwrap() > 0);
        assert_eq!(report.screenshots[1].draw_calls, Some(0));
        assert_eq!(report.screenshots[1].triangles, Some(0));
        assert!(report.screenshots[2].draw_calls.unwrap() > 0);
        assert_ne!(
            report.screenshots[0].rgba_sha256,
            report.screenshots[1].rgba_sha256
        );
        assert_ne!(
            report.screenshots[2].rgba_sha256,
            report.screenshots[1].rgba_sha256
        );
        images.push(
            report
                .screenshots
                .iter()
                .map(|shot| shot.rgba_sha256.clone())
                .collect::<Vec<_>>(),
        );
    }
    assert_eq!(images[0], images[1]);
    assert_eq!(scene.to_document().unwrap(), initial);
    println!("PUBLIC_HIERARCHY_ACCEPTANCE {}", output.display());
}
