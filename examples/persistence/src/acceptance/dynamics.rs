//! Actual public callback -> fixed solver -> scene/render -> cold scene reload.
use super::*;
use engine::{AssetStats, BodyMotion, EntityRef, GameplayContext, PhysicsQueryFilter, RigidBody};
mod body_commands;
struct FallingGame {
    target: EntityRef,
    observations: Vec<serde_json::Value>,
}
impl GamePlugin for FallingGame {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        let e = self.target.resolved(ctx.scene()).unwrap();
        if ctx.scene().rigid_body(e).is_none() {
            ctx.set_rigid_body(&self.target, Some(RigidBody::default()))
                .unwrap();
            ctx.set_body_motion(&self.target, BodyMotion::default())
                .unwrap();
        }
        let hit = ctx
            .physics()
            .raycast(
                [0., 8., 0.],
                [0., -1., 0.],
                10.,
                PhysicsQueryFilter::default(),
            )
            .unwrap()
            .unwrap();
        assert_eq!(hit.entity, self.target);
        self.observations.push(serde_json::json!({"tick":ctx.clock().tick().number(),"position":ctx.scene().world_matrix(e).unwrap()[3],"motion":ctx.scene().body_motion(e).unwrap(),"query":hit.entity.id()}));
        Some(GameFeedback::default())
    }
    fn playtest_state(&self) -> Option<String> {
        Some(serde_json::to_string(&self.observations).unwrap())
    }
}
fn fixture() -> (Scene, EntityRef) {
    let mut s = Scene::new();
    let floor = s.spawn(
        Transform::default()
            .with_translation([0., -0.1, 0.])
            .with_scale_xyz([20., 0.2, 20.]),
    );
    s.set_model(
        floor,
        Some(ModelReference::new("models/BoxTextured.glb").unwrap()),
    );
    s.set_collider(floor, Some(BoxCollider::new([0.5; 3]).unwrap()));
    let body = s.spawn(Transform::default().with_translation([0., 4., 0.]));
    s.set_model(
        body,
        Some(ModelReference::new("models/BoxTextured.glb").unwrap()),
    );
    s.set_collider(body, Some(BoxCollider::new([0.5; 3]).unwrap()));
    let target = s.entity_ref(body).unwrap();
    (s, target)
}
fn config(root: &AssetRoot, out: &Path, scene: Scene, target: EntityRef) -> AppConfig {
    let data = out.join("dynamics-data");
    fs::create_dir_all(&data).unwrap();
    AppConfig::new("Public dynamics")
        .with_asset_root(root.path())
        .with_scene(scene)
        .with_identity("tests", "public-dynamics")
        .unwrap()
        .with_user_data_base(data)
        .with_game_plugin(FallingGame {
            target,
            observations: vec![],
        })
        .with_camera_mode(CameraMode::ThirdPerson)
        .with_development_cook_cache(None)
        .without_audio()
}
fn zero(stats: AssetStats) {
    assert_eq!(
        (
            stats.live,
            stats.cpu_bytes,
            stats.gpu_bytes,
            stats.outstanding_jobs
        ),
        (0, 0, 0, 0)
    );
}
#[test]
#[ignore = "explicit public fixed-step dynamics, production GPU and cold scene motion restore"]
fn falling_body_changes_real_pixels_and_restores_midflight_motion_through_public_api() {
    let out = output();
    let root = source(&out);
    let (scene, target) = fixture();
    let mut a = GameHost::new(config(&root, &out, scene, target.clone()), [0., 1., 6.]).unwrap();
    a.wait_ready(Duration::from_secs(30)).unwrap();
    let before = frame(&mut a, &out, "body-before");
    for _ in 0..10 {
        a.tick().unwrap();
    }
    let falling = frame(&mut a, &out, "body-falling");
    assert_ne!(before, falling);
    let saved = a.scene().to_document().unwrap();
    let file = out.join("midflight.scene.json");
    engine::save_scene(&file, a.scene()).unwrap();
    let scene = engine::load_scene(&file).unwrap();
    assert_eq!(scene.to_document().unwrap(), saved);
    let mut b = GameHost::new(config(&root, &out, scene, target.clone()), [0., 1., 6.]).unwrap();
    b.wait_ready(Duration::from_secs(30)).unwrap();
    assert_eq!(frame(&mut b, &out, "body-restored"), falling);
    for _ in 0..10 {
        a.tick().unwrap();
        b.tick().unwrap();
        assert_eq!(
            a.scene().to_document().unwrap(),
            b.scene().to_document().unwrap()
        );
    }
    assert_eq!(
        frame(&mut a, &out, "body-continued"),
        frame(&mut b, &out, "body-restored-continued")
    );
    for _ in 0..180 {
        a.tick().unwrap();
    }
    let e = target.resolved(a.scene()).unwrap();
    let y = a.scene().world_matrix(e).unwrap()[3][1];
    assert!((y - 0.5).abs() < 0.02);
    frame(&mut a, &out, "body-resting");
    zero(a.shutdown().unwrap());
    zero(b.shutdown().unwrap());
    fs::write(out.join("body-report.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"public_context_body_creation":true,"fixed_pipeline_moves_rendered_scene":true,"cold_midflight_scene_and_pixels_exact":true,"ten_continuation_ticks_exact":true,"resting_y":y,"shutdown_zero":true,"window_created":false,"game_save_schema_certified":false})).unwrap()).unwrap();
    println!("PUBLIC_DYNAMICS_ACCEPTANCE {}", out.display());
}
#[test]
#[ignore = "explicit public dynamics observations and exact fixed-step GPU replay"]
fn falling_body_records_and_replays_motion_queries_and_pixels() {
    use engine::playtest::{
        ReplayInput,
        headless::{self, HeadlessScript},
        live::LiveSessionConfig,
        screenshots::{ImageTolerance, ScreenshotRequest},
    };
    let out = output();
    let root = source(&out);
    let trace = out.join("dynamics.jsonl");
    let actions = InputSystem::new(InputMap::default()).unwrap().consume();
    let input = ReplayInput::capture(&actions, [0., 0.]).unwrap();
    for replay in [false, true] {
        let label = if replay { "replay" } else { "record" };
        let (scene, target) = fixture();
        let shots = [1, 10, 20, 60]
            .into_iter()
            .map(|tick| {
                let shot =
                    ScreenshotRequest::new(tick, out.join(format!("{label}-{tick}.png")), 256, 192);
                if replay {
                    shot.compare_to(
                        out.join(format!("record-{tick}.png")),
                        ImageTolerance::default(),
                    )
                } else {
                    shot
                }
            })
            .collect();
        let session = if replay {
            LiveSessionConfig::replay(&trace, out.join("replay-report.json"))
        } else {
            LiveSessionConfig::record(&trace, out.join("record-report.json"), 60)
        }
        .with_screenshots(shots);
        let report = headless::run(
            config(&root, &out, scene, target).with_playtest_session(session),
            HeadlessScript::new(
                [0., 1., 6.],
                if replay {
                    vec![]
                } else {
                    vec![input.clone(); 60]
                },
            ),
        )
        .unwrap();
        assert!(report.passed, "{report:?}");
        assert_eq!(report.completed_ticks, 60);
        assert!(report.screenshots.iter().all(|s| s.passed));
        assert!(!report.window_created && !report.physical_device_opened);
    }
    for tick in [1, 10, 20, 60] {
        assert_eq!(
            fs::read(out.join(format!("record-{tick}.png"))).unwrap(),
            fs::read(out.join(format!("replay-{tick}.png"))).unwrap()
        );
    }
    println!("PUBLIC_DYNAMICS_REPLAY_ACCEPTANCE {}", out.display());
}
