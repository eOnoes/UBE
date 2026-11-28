//! Real public-facade callbacks, scene wire reload, GPU rendering and live replay.
use super::*;
use engine::{
    CollisionLayers, CollisionProfile, EntityRef, GameplayContext, LayerMask, PhysicsQueryFilter,
    QueryPose, QueryShape, SensorSelection,
};

struct QueryGame {
    near: EntityRef,
    far: EntityRef,
    tick: u64,
    restored: bool,
    observations: Vec<serde_json::Value>,
}
impl GamePlugin for QueryGame {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        self.tick += 1;
        assert_eq!(
            ctx.collision_layer("Loot"),
            Some(LayerMask::game(15).unwrap())
        );
        assert_eq!(ctx.collision_layer("player"), Some(LayerMask::PLAYER));
        let origin = [0., 1., 5.];
        let direction = [0., 0., -1.];
        let filter = PhysicsQueryFilter {
            mask: LayerMask::PROP,
            ..Default::default()
        };
        let ray = ctx
            .physics()
            .raycast(origin, direction, 12., filter)
            .unwrap();
        let all = ctx
            .physics()
            .raycast_all(origin, direction, 12., filter)
            .unwrap();
        let sensors = ctx
            .physics()
            .overlap(
                QueryShape::Sphere { radius: 0.25 },
                QueryPose::at([0., 1., 0.]),
                PhysicsQueryFilter {
                    sensors: SensorSelection::Only,
                    ..Default::default()
                },
            )
            .unwrap();
        let cast = ctx
            .physics()
            .shape_cast(
                QueryShape::Capsule {
                    radius: 0.25,
                    half_height: 0.25,
                },
                QueryPose::at(origin),
                [0., 1., -5.],
                filter,
            )
            .unwrap();
        let changed = self.restored || self.tick > 1;
        let expected = if changed { &self.far } else { &self.near };
        if self.tick <= 3 || self.restored {
            assert_eq!(ray.as_ref().unwrap().entity, *expected);
            assert_eq!(cast.as_ref().unwrap().entity, *expected);
            assert_eq!(all.len(), if changed { 1 } else { 2 });
        } else {
            assert!(ray.is_none());
            assert!(cast.is_none());
            assert!(all.is_empty());
        }
        assert_eq!(
            sensors,
            if changed {
                vec![self.near.clone()]
            } else {
                vec![]
            }
        );
        self.observations.push(serde_json::json!({"tick":self.tick,"ray":ray.as_ref().map(|h|h.entity.id()),"cast":cast.as_ref().map(|h|h.entity.id()),"all":all.iter().map(|h|h.entity.id()).collect::<Vec<_>>(),"sensors":sensors}));
        if !self.restored && self.tick == 1 {
            ctx.set_collision_profile(
                &self.near,
                CollisionProfile {
                    layers: CollisionLayers {
                        member: ctx.collision_layer("loot").unwrap(),
                        collides_with: LayerMask::NONE,
                    },
                    sensor: true,
                },
            )
            .unwrap();
            // Physics snapshots do not observe mutations halfway through a callback.
            assert_eq!(
                ctx.physics()
                    .raycast(origin, direction, 12., filter)
                    .unwrap()
                    .unwrap()
                    .entity,
                self.near
            );
        }
        if !self.restored && self.tick == 3 {
            ctx.despawn(self.far.clone()).unwrap();
        }
        Some(GameFeedback::default())
    }
    fn playtest_state(&self) -> Option<String> {
        Some(serde_json::to_string(&self.observations).unwrap())
    }
}
fn fixture() -> (Scene, EntityRef, EntityRef) {
    let mut scene = Scene::new();
    let mut refs = Vec::new();
    for z in [0., -3.] {
        let entity = scene.spawn(Transform::default().with_translation([0., 1., z]));
        scene.set_model(
            entity,
            Some(ModelReference::new("models/BoxTextured.glb").unwrap()),
        );
        scene.set_collider(entity, Some(BoxCollider::new([0.5; 3]).unwrap()));
        scene
            .set_collision_profile(
                entity,
                CollisionProfile {
                    layers: CollisionLayers {
                        member: LayerMask::PROP,
                        collides_with: LayerMask::ALL,
                    },
                    sensor: false,
                },
            )
            .unwrap();
        refs.push(scene.entity_ref(entity).unwrap());
    }
    (scene, refs.remove(0), refs.remove(0))
}
fn configuration(
    root: &AssetRoot,
    out: &Path,
    scene: Scene,
    near: EntityRef,
    far: EntityRef,
    restored: bool,
) -> AppConfig {
    let data = out.join("query-data");
    fs::create_dir_all(&data).unwrap();
    AppConfig::new("Public physics queries")
        .with_asset_root(root.path())
        .with_scene(scene)
        .with_identity("tests", "public-queries")
        .unwrap()
        .with_user_data_base(data)
        .with_game_plugin(QueryGame {
            near,
            far,
            tick: 0,
            restored,
            observations: Vec::new(),
        })
        .with_camera_mode(CameraMode::ThirdPerson)
        .with_collision_layer(15, "loot")
        .unwrap()
        .with_development_cook_cache(None)
        .without_audio()
}
#[test]
#[ignore = "explicit public physics callbacks, GPU and cold scene-wire reload"]
fn filtered_queries_drive_actual_commands_and_survive_cold_scene_reload() {
    let out = output();
    let root = source(&out);
    let (scene, near, far) = fixture();
    let mut host = GameHost::new(
        configuration(&root, &out, scene, near.clone(), far.clone(), false),
        [0., 1., 6.],
    )
    .unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    let before = frame(&mut host, &out, "query-before");
    host.tick().unwrap();
    host.tick().unwrap();
    assert_eq!(frame(&mut host, &out, "query-sensor"), before);
    let path = out.join("query.scene.json");
    engine::save_scene(&path, host.scene()).unwrap();
    let document = host.scene().to_document().unwrap();
    host.tick().unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    assert!(far.resolved(host.scene()).is_none());
    assert_ne!(frame(&mut host, &out, "query-removed"), before);
    host.tick().unwrap();
    let stats = host.shutdown().unwrap();
    assert_eq!(
        (
            stats.live,
            stats.cpu_bytes,
            stats.gpu_bytes,
            stats.outstanding_jobs
        ),
        (0, 0, 0, 0)
    );
    let scene = engine::load_scene(&path).unwrap();
    assert_eq!(scene.to_document().unwrap(), document);
    let mut restored = GameHost::new(
        configuration(&root, &out, scene, near, far, true),
        [0., 1., 6.],
    )
    .unwrap();
    restored.wait_ready(Duration::from_secs(30)).unwrap();
    restored.tick().unwrap();
    assert_eq!(frame(&mut restored, &out, "query-restored"), before);
    let stats = restored.shutdown().unwrap();
    assert_eq!(
        (
            stats.live,
            stats.cpu_bytes,
            stats.gpu_bytes,
            stats.outstanding_jobs
        ),
        (0, 0, 0, 0)
    );
    fs::write(out.join("query-report.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"public_callback_queries":true,"snapshot_then_sync":true,"sensor_keeps_pixels":true,"query_selected_deferred_removal_changes_pixels":true,"scene_wire_cold_reload_exact":true,"shutdown_zero":true,"window_created":false,"game_save_certified":false})).unwrap()).unwrap();
    println!("PUBLIC_QUERY_ACCEPTANCE {}", out.display());
}

#[test]
#[ignore = "explicit public physics query observations and exact live GPU replay"]
fn query_observations_and_sensor_mutations_replay_with_identical_pixels() {
    use engine::playtest::{
        ReplayInput,
        headless::{self, HeadlessScript},
        live::LiveSessionConfig,
        screenshots::{ImageTolerance, ScreenshotRequest},
    };
    let out = output();
    let root = source(&out);
    let trace = out.join("queries.jsonl");
    let actions = InputSystem::new(InputMap::default()).unwrap().consume();
    let input = ReplayInput::capture(&actions, [0., 0.]).unwrap();
    for replay in [false, true] {
        let label = if replay { "replay" } else { "record" };
        let (scene, near, far) = fixture();
        let shots = (1..=4)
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
            LiveSessionConfig::record(&trace, out.join("record-report.json"), 4)
        }
        .with_screenshots(shots);
        let report = headless::run(
            configuration(&root, &out, scene, near, far, false).with_playtest_session(session),
            HeadlessScript::new(
                [0., 1., 6.],
                if replay {
                    vec![]
                } else {
                    vec![input.clone(); 4]
                },
            ),
        )
        .unwrap();
        assert!(report.passed, "{report:?}");
        assert_eq!(report.completed_ticks, 4);
        assert!(report.screenshots.iter().all(|s| s.passed));
        assert!(!report.window_created && !report.physical_device_opened);
    }
    for tick in 1..=4 {
        assert_eq!(
            fs::read(out.join(format!("record-{tick}.png"))).unwrap(),
            fs::read(out.join(format!("replay-{tick}.png"))).unwrap()
        );
    }
    println!("PUBLIC_QUERY_REPLAY_ACCEPTANCE {}", out.display());
}
