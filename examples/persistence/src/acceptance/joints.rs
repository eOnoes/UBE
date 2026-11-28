//! Public mechanical scene, checked edits, complete saved sessions and GPU replay.
use super::*;
use engine::save_runtime::{GameSaveFactory, GameSaveState, SessionState};
use engine::{BodyKind, HingeMotor, JointDefinition, JointKind, JointStatus, RigidBody};
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct State {
    tick: u64,
    rejected_edit: bool,
}
struct Game {
    owner: EntityRef,
    moving: EntityRef,
    state: State,
    observation: serde_json::Value,
}
fn yaw(scene: &Scene, moving: &EntityRef) -> f32 {
    let m = scene.world_matrix(moving.resolved(scene).unwrap()).unwrap();
    m[2][0].atan2(m[0][0])
}
impl GamePlugin for Game {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        let tick = ctx.clock().tick().number();
        self.state.tick = tick;
        assert_eq!(ctx.joint_status(&self.owner), Some(JointStatus::Active));
        assert_eq!(ctx.joint_stats().active, 1);
        assert_eq!(ctx.joint_stats().suspended, 0);
        let owner = self.owner.resolved(ctx.scene()).unwrap();
        let mut definition = ctx.scene().joint(owner).unwrap().clone();
        if tick == 90 {
            let document = ctx.scene().to_document().unwrap();
            let mut invalid = definition.clone();
            invalid.kind = JointKind::Hinge {
                limits: Some([-0.8, 0.8]),
                motor: Some(HingeMotor {
                    target_angle: 1.,
                    ..Default::default()
                }),
            };
            assert!(ctx.set_joint(&self.owner, Some(invalid)).is_err());
            assert_eq!(ctx.scene().to_document().unwrap(), document);
            self.state.rejected_edit = true;
        }
        if tick == 180 {
            definition.kind = JointKind::Fixed;
            ctx.set_joint(&self.owner, Some(definition.clone()))
                .unwrap();
        }
        if tick == 240 {
            definition.kind = hinge(-0.6);
            ctx.set_joint(&self.owner, Some(definition.clone()))
                .unwrap();
        }
        let e = self.moving.resolved(ctx.scene()).unwrap();
        let world = ctx.scene().world_matrix(e).unwrap();
        let hit = ctx
            .physics()
            .raycast(
                [world[3][0], 8., world[3][2]],
                [0., -1., 0.],
                10.,
                Default::default(),
            )
            .unwrap()
            .unwrap();
        assert_eq!(hit.entity, self.moving);
        let angle = yaw(ctx.scene(), &self.moving);
        assert!(angle.abs() < 0.86);
        self.observation = serde_json::json!({"tick":tick,"angle":angle,"world":world,"motion":ctx.scene().body_motion(e),"distance":hit.distance,"joint":definition,"active":ctx.joint_stats().active});
        Some(GameFeedback::default())
    }
    fn save_state(&self) -> Result<GameSaveState, String> {
        Ok(GameSaveState {
            version: 1,
            bytes: serde_json::to_vec(&self.state).map_err(|e| e.to_string())?,
        })
    }
    fn playtest_state(&self) -> Option<String> {
        Some(
            serde_json::json!({"version":1,"state":self.state,"observation":self.observation})
                .to_string(),
        )
    }
}
fn hinge(target: f32) -> JointKind {
    JointKind::Hinge {
        limits: Some([-0.8, 0.8]),
        motor: Some(HingeMotor {
            target_angle: target,
            stiffness: 40.,
            damping: 10.,
            max_torque: 20.,
            ..Default::default()
        }),
    }
}
struct Factory {
    owner: EntityRef,
    moving: EntityRef,
}
impl GameSaveFactory for Factory {
    fn prepare(
        &self,
        saved: &GameSaveState,
        scene: &Scene,
        _: &SessionState,
    ) -> Result<Box<dyn GamePlugin>, String> {
        if saved.version != 1 {
            return Err("unsupported joint game payload".into());
        }
        let state: State = serde_json::from_slice(&saved.bytes).map_err(|e| e.to_string())?;
        let owner = self
            .owner
            .resolved(scene)
            .ok_or("saved joint owner missing")?;
        scene
            .joint(owner)
            .ok_or("saved joint definition missing")?
            .validate_targets(scene)?;
        self.moving
            .resolved(scene)
            .ok_or("saved moving body missing")?;
        Ok(Box::new(Game {
            owner: self.owner.clone(),
            moving: self.moving.clone(),
            state,
            observation: serde_json::Value::Null,
        }))
    }
}
fn fixture() -> (Scene, EntityRef, EntityRef) {
    let mut scene = Scene::new();
    let owner = scene.spawn(Transform::default());
    let frame = scene.spawn(
        Transform::default()
            .with_translation([0., 3., 0.])
            .with_scale(0.2),
    );
    let moving = scene.spawn(Transform::default().with_translation([1., 3., 0.]));
    for (e, kind) in [(frame, BodyKind::Static), (moving, BodyKind::Dynamic)] {
        scene.set_model(
            e,
            Some(ModelReference::new("models/BoxTextured.glb").unwrap()),
        );
        scene
            .try_set_collider(e, Some(BoxCollider::new([0.5; 3]).unwrap()))
            .unwrap();
        scene
            .try_set_rigid_body(
                e,
                Some(RigidBody {
                    kind,
                    gravity_scale: 0.,
                    ..Default::default()
                }),
            )
            .unwrap();
    }
    let floor = scene.spawn(
        Transform::default()
            .with_translation([0., -0.1, 0.])
            .with_scale_xyz([20., 0.2, 20.]),
    );
    scene.set_model(
        floor,
        Some(ModelReference::new("models/BoxTextured.glb").unwrap()),
    );
    scene
        .try_set_collider(floor, Some(BoxCollider::new([0.5; 3]).unwrap()))
        .unwrap();
    let a = scene.entity_ref(frame).unwrap();
    let b = scene.entity_ref(moving).unwrap();
    let mut joint = JointDefinition::fixed(a, b.clone());
    // Frames carry their own orientation, independent of node scale.
    let q = [
        0.,
        0.,
        std::f32::consts::FRAC_1_SQRT_2,
        std::f32::consts::FRAC_1_SQRT_2,
    ];
    joint.frame_a.rotation = q;
    joint.frame_b.rotation = q;
    joint.frame_b.anchor = [-1., 0., 0.];
    joint.kind = hinge(0.6);
    scene.try_set_joint(owner, Some(joint)).unwrap();
    let owner = scene.entity_ref(owner).unwrap();
    (scene, owner, b)
}
fn config(root: &AssetRoot, out: &Path, saves: SaveHandle) -> AppConfig {
    let (scene, owner, moving) = fixture();
    fs::create_dir_all(out.join("userdata")).unwrap();
    AppConfig::new("Public mechanical joint acceptance")
        .with_asset_root(root.path())
        .with_scene(scene)
        .with_identity("tests", "public-joints")
        .unwrap()
        .with_user_data_base(out.join("userdata"))
        .with_workspace_scene_path(out.join("workspace.scene.json"))
        .with_save_control(saves, "1")
        .with_save_factory(Factory {
            owner: owner.clone(),
            moving: moving.clone(),
        })
        .with_game_plugin(Game {
            owner,
            moving,
            state: State::default(),
            observation: serde_json::Value::Null,
        })
        .with_camera_mode(CameraMode::ThirdPerson)
        .without_audio()
}
fn snapshot(host: &GameHost) -> Vec<u8> {
    serde_json::to_vec_pretty(&host.snapshot().unwrap()).unwrap()
}
fn image(host: &mut GameHost, out: &Path, name: &str) -> Vec<u8> {
    let frame = host
        .capture_view([4., 5., 7.], [0., 3., 0.], 384, 256)
        .unwrap();
    // The three cubes share a model and can be submitted in one instanced draw.
    assert!(frame.draw_calls > 0);
    assert_eq!(
        frame.triangles, 36,
        "three cube instances must reach the GPU"
    );
    fs::write(out.join(format!("{name}-geometry.json")),serde_json::to_vec_pretty(&serde_json::json!({"draw_calls":frame.draw_calls,"triangles":frame.triangles,"expected_cube_instances":3})).unwrap()).unwrap();
    image::save_buffer(
        out.join(format!("{name}.png")),
        &frame.rgba8,
        frame.width,
        frame.height,
        image::ColorType::Rgba8,
    )
    .unwrap();
    fs::write(out.join(format!("{name}.rgba")), &frame.rgba8).unwrap();
    frame.rgba8
}
#[test]
#[ignore = "explicit complete motor-joint save/load and cold runtime owner with real GPU"]
fn complete_joint_session_restores_definition_motion_payload_and_pixels_in_a_cold_owner() {
    let out = output();
    let root = source(&out);
    let saves = SaveHandle::new();
    let mut host = GameHost::new(config(&root, &out, saves.clone()), [0., 1., 6.]).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    for _ in 0..120 {
        host.tick().unwrap();
    }
    let id = saves.save("joint").unwrap();
    host.tick().unwrap();
    let result = event(&mut host, &saves);
    assert_eq!(result.request_id, id);
    assert!(matches!(
        result.result,
        Ok(SaveOutcome::Saved { generation: 1, .. })
    ));
    let saved = snapshot(&host);
    fs::write(out.join("joint-saved-snapshot.json"), &saved).unwrap();
    let pixels = image(&mut host, &out, "joint-saved");
    for _ in 0..30 {
        host.tick().unwrap();
    }
    let id = saves.load("joint").unwrap();
    host.tick().unwrap();
    let result = event(&mut host, &saves);
    assert_eq!(result.request_id, id);
    assert!(matches!(
        result.result,
        Ok(SaveOutcome::Loaded { generation: 1, .. })
    ));
    let restored = snapshot(&host);
    fs::write(out.join("joint-restored-snapshot.json"), &restored).unwrap();
    assert_eq!(restored, saved);
    assert_eq!(image(&mut host, &out, "joint-restored"), pixels);
    host.tick().unwrap();
    assert!(host.completed_tick() > 120);
    zero(host.shutdown().unwrap());
    let saves = SaveHandle::new();
    let mut cold = GameHost::new(config(&root, &out, saves.clone()), [0., 1., 6.]).unwrap();
    cold.wait_ready(Duration::from_secs(30)).unwrap();
    let id = saves.load("joint").unwrap();
    cold.tick().unwrap();
    let result = event(&mut cold, &saves);
    assert_eq!(result.request_id, id);
    assert!(matches!(
        result.result,
        Ok(SaveOutcome::Loaded { generation: 1, .. })
    ));
    let restored = snapshot(&cold);
    fs::write(out.join("joint-cold-snapshot.json"), &restored).unwrap();
    assert_eq!(restored, saved);
    assert_eq!(image(&mut cold, &out, "joint-cold"), pixels);
    for _ in 0..150 {
        cold.tick().unwrap();
    }
    zero(cold.shutdown().unwrap());
    fs::write(out.join("joint-save-report.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"complete_saved_snapshot_equal":true,"cold_owner_snapshot_equal":true,"restored_and_cold_pixels_equal":true,"real_joint_active_in_callbacks":true,"continued_native_steps":150,"invalid_edit_rejected_before_save":true,"shutdown_zero":true,"cross_process_certified":false,"exact_contact_warm_start_continuation_certified":false,"window_created":false})).unwrap()).unwrap();
    println!("PUBLIC_JOINT_SAVE_ACCEPTANCE {}", out.display());
}
#[test]
#[ignore = "explicit public hinge/fixed transitions, motor/limit observations and exact GPU replay"]
fn hinge_fixed_motor_transitions_record_real_constraints_and_exact_rendered_replay() {
    use engine::playtest::{
        ReplayInput,
        headless::{self, HeadlessScript},
        live::LiveSessionConfig,
        screenshots::{ImageTolerance, ScreenshotRequest},
    };
    let out = output();
    let root = source(&out);
    let trace = out.join("joints.jsonl");
    let mut input = InputSystem::new(InputMap::default()).unwrap();
    let idle = ReplayInput::capture(&input.consume(), [0., 0.]).unwrap();
    for replay in [false, true] {
        let label = if replay { "replay" } else { "record" };
        let shots = [1, 120, 210, 360]
            .into_iter()
            .map(|tick| {
                let shot =
                    ScreenshotRequest::new(tick, out.join(format!("{label}-{tick}.png")), 384, 256);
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
            LiveSessionConfig::record(&trace, out.join("record-report.json"), 360)
        }
        .with_screenshots(shots);
        let report = headless::run(
            config(&root, &out, SaveHandle::new()).with_playtest_session(session),
            HeadlessScript::new(
                [0., 1., 6.],
                if replay {
                    vec![]
                } else {
                    vec![idle.clone(); 360]
                },
            ),
        )
        .unwrap();
        assert!(report.passed);
        assert_eq!(report.completed_ticks, 360);
        assert!(report.screenshots.iter().all(|s| s.passed));
    }
    assert_ne!(
        image::open(out.join("record-120.png")).unwrap().to_rgba8(),
        image::open(out.join("record-360.png")).unwrap().to_rgba8()
    );
    fs::write(out.join("joint-replay-report.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"ticks":360,"exact_png_pairs":4,"hinge_fixed_hinge_transitions":true,"positive_and_negative_motor_targets":true,"invalid_edit_rejected":true,"real_native_active_counts_and_queries":true,"window_created":false})).unwrap()).unwrap();
    println!("PUBLIC_JOINT_REPLAY_ACCEPTANCE {}", out.display());
}
fn zero(stats: engine::AssetStats) {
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
