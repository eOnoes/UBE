//! Public rounded colliders drive real queries, simulation, scene IO and pixels.
//! Existing cube models are deliberate visual proxies for the collision shapes.
use super::*;
use engine::{
    AssetStats, ColliderShape, CollisionLayers, CollisionProfile, EntityRef, GameplayContext,
    LayerMask, PhysicsQueryFilter, RigidBody,
};

struct RoundedGame {
    targets: [EntityRef; 2],
    observations: Vec<serde_json::Value>,
}
fn shapes() -> [ColliderShape; 2] {
    [
        ColliderShape::Sphere { radius: 0.5 },
        ColliderShape::Capsule {
            radius: 0.25,
            half_height: 0.5,
        },
    ]
}
impl GamePlugin for RoundedGame {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        // The trace already records every tick; keep explicit plugin state
        // bounded instead of copying its entire history into each trace row.
        self.observations.clear();
        let filter = PhysicsQueryFilter {
            mask: LayerMask::PROP,
            ..Default::default()
        };
        for (i, (target, shape)) in self.targets.iter().zip(shapes()).enumerate() {
            let e = target.resolved(ctx.scene()).unwrap();
            let initialized = ctx.scene().rigid_body(e).is_some();
            if !initialized {
                ctx.set_collider_shape(target, Some(shape.clone())).unwrap();
                ctx.set_rigid_body(target, Some(RigidBody::default()))
                    .unwrap();
            }
            let p = ctx.scene().world_matrix(e).unwrap()[3];
            let hit = ctx
                .physics()
                .raycast([p[0], 8., 0.], [0., -1., 0.], 10., filter)
                .unwrap()
                .unwrap();
            assert_eq!(hit.entity, *target);
            if initialized {
                let half_height = if i == 0 { 0.5 } else { 0.75 };
                assert!((hit.distance - (8. - p[1] - half_height)).abs() < 0.002);
                let offset = if i == 0 { [0.49, 0.49] } else { [0.24, 0.74] };
                // Both rays cross the corresponding AABB, but miss the round
                // surface. A box substitution would fail this public check.
                assert!(
                    ctx.physics()
                        .raycast(
                            [p[0] + offset[0], p[1] + offset[1], 5.],
                            [0., 0., -1.],
                            10.,
                            filter
                        )
                        .unwrap()
                        .is_none()
                );
            }
            assert_eq!(ctx.scene().collider_shape(e), Some(shape));
            self.observations.push(serde_json::json!({"tick":ctx.clock().tick().number(),"target":target.id(),"position":p,"shape":ctx.scene().collider_shape(e),"motion":ctx.scene().body_motion(e),"hit":hit.entity.id(),"distance":hit.distance}));
        }
        Some(GameFeedback::default())
    }
    fn playtest_state(&self) -> Option<String> {
        Some(serde_json::to_string(&self.observations).unwrap())
    }
}
fn fixture() -> (Scene, [EntityRef; 2]) {
    let mut scene = Scene::new();
    let floor = scene.spawn(
        Transform::default()
            .with_translation([0., -0.1, 0.])
            .with_scale_xyz([20., 0.2, 20.]),
    );
    scene.set_model(
        floor,
        Some(ModelReference::new("models/BoxTextured.glb").unwrap()),
    );
    scene.set_collider(floor, Some(BoxCollider::new([0.5; 3]).unwrap()));
    let targets = [-1., 1.].map(|x| {
        let e = scene.spawn(Transform::default().with_translation([x, 4., 0.]));
        scene.set_model(
            e,
            Some(ModelReference::new("models/BoxTextured.glb").unwrap()),
        );
        scene.set_collider(e, Some(BoxCollider::new([0.5; 3]).unwrap()));
        scene
            .set_collision_profile(
                e,
                CollisionProfile {
                    layers: CollisionLayers {
                        member: LayerMask::PROP,
                        collides_with: LayerMask::ALL,
                    },
                    sensor: false,
                },
            )
            .unwrap();
        scene.entity_ref(e).unwrap()
    });
    (scene, targets)
}
fn config(root: &AssetRoot, out: &Path, scene: Scene, targets: [EntityRef; 2]) -> AppConfig {
    let data = out.join("primitive-data");
    fs::create_dir_all(&data).unwrap();
    AppConfig::new("Public rounded physics")
        .with_asset_root(root.path())
        .with_scene(scene)
        .with_identity("tests", "public-rounded-physics")
        .unwrap()
        .with_user_data_base(data)
        .with_game_plugin(RoundedGame {
            targets,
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
#[ignore = "explicit public rounded physics, production GPU and cold scene restore"]
fn public_rounded_shapes_simulate_query_reload_render_and_release_resources() {
    let out = output();
    let root = source(&out);
    let (scene, targets) = fixture();
    let mut a = GameHost::new(config(&root, &out, scene, targets.clone()), [0., 1., 6.]).unwrap();
    a.wait_ready(Duration::from_secs(30)).unwrap();
    let before = frame(&mut a, &out, "primitive-before");
    for _ in 0..10 {
        a.tick().unwrap();
    }
    let falling = frame(&mut a, &out, "primitive-falling");
    assert_ne!(before, falling);
    let file = out.join("rounded-midflight.scene.json");
    engine::save_scene(&file, a.scene()).unwrap();
    let scene = engine::load_scene(&file).unwrap();
    assert_eq!(
        scene.to_document().unwrap(),
        a.scene().to_document().unwrap()
    );
    let mut b = GameHost::new(config(&root, &out, scene, targets.clone()), [0., 1., 6.]).unwrap();
    b.wait_ready(Duration::from_secs(30)).unwrap();
    assert_eq!(frame(&mut b, &out, "primitive-restored"), falling);
    for _ in 0..10 {
        a.tick().unwrap();
        b.tick().unwrap();
        assert_eq!(
            a.scene().to_document().unwrap(),
            b.scene().to_document().unwrap()
        );
    }
    assert_eq!(
        frame(&mut a, &out, "primitive-continued"),
        frame(&mut b, &out, "primitive-restored-continued")
    );
    for _ in 0..180 {
        a.tick().unwrap();
    }
    let heights = targets
        .iter()
        .map(|target| {
            a.scene()
                .world_matrix(target.resolved(a.scene()).unwrap())
                .unwrap()[3][1]
        })
        .collect::<Vec<_>>();
    assert!((heights[0] - 0.5).abs() < 0.03 && (heights[1] - 0.75).abs() < 0.03);
    frame(&mut a, &out, "primitive-resting");
    zero(a.shutdown().unwrap());
    zero(b.shutdown().unwrap());
    fs::write(out.join("primitive-report.json"), serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"heights":heights,"shapes":shapes(),"visual_models":"cube proxies","window_created":false,"shutdown_zero":true,"game_save_schema_certified":false})).unwrap()).unwrap();
    println!("PUBLIC_PRIMITIVE_ACCEPTANCE {}", out.display());
}
#[test]
#[ignore = "explicit public rounded physics observations and exact GPU replay"]
fn public_rounded_shapes_replay_actual_motion_queries_and_pixels() {
    use engine::playtest::{
        ReplayInput,
        headless::{self, HeadlessScript},
        live::LiveSessionConfig,
        screenshots::{ImageTolerance, ScreenshotRequest},
    };
    let out = output();
    let root = source(&out);
    let trace = out.join("primitives.jsonl");
    let input = ReplayInput::capture(
        &InputSystem::new(InputMap::default()).unwrap().consume(),
        [0., 0.],
    )
    .unwrap();
    for replay in [false, true] {
        let (scene, targets) = fixture();
        let label = if replay { "replay" } else { "record" };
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
            config(&root, &out, scene, targets).with_playtest_session(session),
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
    println!("PUBLIC_PRIMITIVE_REPLAY_ACCEPTANCE {}", out.display());
}
