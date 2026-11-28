//! Public next-tick solver events, complete saved history and exact rendered replay.
use super::*;
use engine::save_runtime::{GameSaveFactory, GameSaveState, SessionState};
use engine::{BodyCommand, BodyKind, PhysicsEventConfig, PhysicsEventKind, RigidBody};
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct State {
    tick: u64,
    enters: u32,
    exits: u32,
    collisions: u32,
    forces: u32,
}
struct Game {
    moving: EntityRef,
    trigger: EntityRef,
    state: State,
    observation: serde_json::Value,
}
impl GamePlugin for Game {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        let tick = ctx.clock().tick().number();
        self.state.tick = tick;
        if tick == 1 {
            ctx.set_physics_event_config(PhysicsEventConfig {
                contact_force_threshold: Some(0.),
            })
            .unwrap();
        }
        assert_eq!(ctx.physics_event_config().contact_force_threshold, Some(0.));
        if [2, 20, 40, 150].contains(&tick) {
            ctx.request_body_command(
                self.moving.clone(),
                BodyCommand::Teleport {
                    position: [if tick == 2 || tick == 40 { 0. } else { 3. }, 3., 0.],
                    rotation: [0., 0., 0., 1.],
                    reset_velocity: true,
                },
            )
            .unwrap();
        }
        if tick >= 3 {
            assert_eq!(self.state.enters, if tick >= 41 { 2 } else { 1 });
        }
        assert_eq!(
            self.state.exits,
            if tick >= 151 {
                2
            } else if tick >= 21 {
                1
            } else {
                0
            }
        );
        if tick >= 100 {
            assert_eq!(self.state.collisions, 1);
            assert!(self.state.forces > 0);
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
        self.observation = serde_json::json!({"tick":tick,"state":self.state,"world":world,"distance":hit.distance});
        Some(GameFeedback::default())
    }
    fn on_game_event(&mut self, ctx: &mut GameplayContext<'_>, event: &GameEvent) {
        let GameEvent::Physics {
            completed_tick,
            event,
        } = event
        else {
            return;
        };
        assert_eq!(ctx.clock().tick().number(), completed_tick + 1);
        match event.kind {
            PhysicsEventKind::TriggerEntered | PhysicsEventKind::TriggerExited => {
                assert_eq!(event.pair.a, self.trigger);
                assert_eq!(event.pair.b, self.moving);
                if matches!(event.kind, PhysicsEventKind::TriggerEntered) {
                    self.state.enters += 1;
                } else {
                    self.state.exits += 1;
                }
            }
            PhysicsEventKind::CollisionStarted => self.state.collisions += 1,
            PhysicsEventKind::CollisionEnded => panic!("resting body unexpectedly left floor"),
            PhysicsEventKind::ContactForce { magnitude, vector } => {
                assert!(magnitude > 0. && vector.iter().all(|v| v.is_finite()));
                self.state.forces += 1;
            }
        }
    }
    fn save_state(&self) -> Result<GameSaveState, String> {
        Ok(GameSaveState {
            version: 1,
            bytes: serde_json::to_vec(&self.state).map_err(|e| e.to_string())?,
        })
    }
    fn playtest_state(&self) -> Option<String> {
        Some(serde_json::json!({"state":self.state,"observation":self.observation}).to_string())
    }
}
struct Factory {
    moving: EntityRef,
    trigger: EntityRef,
}
impl GameSaveFactory for Factory {
    fn prepare(
        &self,
        saved: &GameSaveState,
        scene: &Scene,
        session: &SessionState,
    ) -> Result<Box<dyn GamePlugin>, String> {
        if saved.version != 1 {
            return Err("unsupported event game state".into());
        }
        let state: State = serde_json::from_slice(&saved.bytes).map_err(|e| e.to_string())?;
        if state.tick != session.completed_tick
            || self.moving.resolved(scene).is_none()
            || self.trigger.resolved(scene).is_none()
        {
            return Err("saved event state/endpoints mismatch".into());
        }
        Ok(Box::new(Game {
            moving: self.moving.clone(),
            trigger: self.trigger.clone(),
            state,
            observation: serde_json::Value::Null,
        }))
    }
}
fn fixture() -> (Scene, EntityRef, EntityRef) {
    let mut s = Scene::new();
    let trigger = s.spawn(Transform::default().with_translation([0., 3., 0.]));
    let moving = s.spawn(Transform::default().with_translation([3., 3., 0.]));
    let falling = s.spawn(Transform::default().with_translation([-2., 4., 0.]));
    let floor = s.spawn(
        Transform::default()
            .with_translation([0., -0.1, 0.])
            .with_scale_xyz([20., 0.2, 20.]),
    );
    for e in [trigger, moving, falling, floor] {
        s.set_model(
            e,
            Some(ModelReference::new("models/BoxTextured.glb").unwrap()),
        );
        s.try_set_collider(e, Some(BoxCollider::new([0.5; 3]).unwrap()))
            .unwrap();
    }
    s.set_collision_profile(
        trigger,
        engine::CollisionProfile {
            sensor: true,
            ..Default::default()
        },
    )
    .unwrap();
    s.try_set_rigid_body(
        moving,
        Some(RigidBody {
            kind: BodyKind::Dynamic,
            gravity_scale: 0.,
            ..Default::default()
        }),
    )
    .unwrap();
    s.try_set_rigid_body(falling, Some(RigidBody::default()))
        .unwrap();
    let a = s.entity_ref(trigger).unwrap();
    let b = s.entity_ref(moving).unwrap();
    (s, a, b)
}
fn config(root: &AssetRoot, out: &Path, saves: SaveHandle) -> AppConfig {
    let (scene, trigger, moving) = fixture();
    fs::create_dir_all(out.join("userdata")).unwrap();
    AppConfig::new("Public physics event acceptance")
        .with_asset_root(root.path())
        .with_scene(scene)
        .with_identity("tests", "public-events")
        .unwrap()
        .with_user_data_base(out.join("userdata"))
        .with_workspace_scene_path(out.join("workspace.scene.json"))
        .with_save_control(saves, "1")
        .with_save_factory(Factory {
            trigger: trigger.clone(),
            moving: moving.clone(),
        })
        .with_game_plugin(Game {
            moving,
            trigger,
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
    // The four cubes share a model and can be submitted in one instanced draw.
    assert!(frame.draw_calls > 0);
    assert_eq!(
        frame.triangles, 48,
        "four cube instances must reach the GPU"
    );
    fs::write(out.join(format!("{name}-geometry.json")),serde_json::to_vec_pretty(&serde_json::json!({"draw_calls":frame.draw_calls,"triangles":frame.triangles,"expected_cube_instances":4})).unwrap()).unwrap();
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
#[ignore = "explicit complete physics-event history save/load and cold runtime owner with real GPU"]
fn complete_event_session_restores_pending_history_payload_and_pixels_in_a_cold_owner() {
    let out = output();
    let root = source(&out);
    let saves = SaveHandle::new();
    let mut host = GameHost::new(config(&root, &out, saves.clone()), [0., 1., 6.]).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    for _ in 0..120 {
        host.tick().unwrap();
    }
    let id = saves.save("event").unwrap();
    host.tick().unwrap();
    let result = event(&mut host, &saves);
    assert_eq!(result.request_id, id);
    assert!(matches!(
        result.result,
        Ok(SaveOutcome::Saved { generation: 1, .. })
    ));
    let saved = snapshot(&host);
    fs::write(out.join("event-saved-snapshot.json"), &saved).unwrap();
    let pixels = image(&mut host, &out, "event-saved");
    for _ in 0..30 {
        host.tick().unwrap();
    }
    let id = saves.load("event").unwrap();
    host.tick().unwrap();
    let result = event(&mut host, &saves);
    assert_eq!(result.request_id, id);
    assert!(matches!(
        result.result,
        Ok(SaveOutcome::Loaded { generation: 1, .. })
    ));
    let restored = snapshot(&host);
    fs::write(out.join("event-restored-snapshot.json"), &restored).unwrap();
    assert_eq!(restored, saved);
    assert_eq!(image(&mut host, &out, "event-restored"), pixels);
    host.tick().unwrap();
    assert!(host.completed_tick() > 120);
    zero(host.shutdown().unwrap());
    let saves = SaveHandle::new();
    let mut cold = GameHost::new(config(&root, &out, saves.clone()), [0., 1., 6.]).unwrap();
    cold.wait_ready(Duration::from_secs(30)).unwrap();
    let id = saves.load("event").unwrap();
    cold.tick().unwrap();
    let result = event(&mut cold, &saves);
    assert_eq!(result.request_id, id);
    assert!(matches!(
        result.result,
        Ok(SaveOutcome::Loaded { generation: 1, .. })
    ));
    let restored = snapshot(&cold);
    fs::write(out.join("event-cold-snapshot.json"), &restored).unwrap();
    assert_eq!(restored, saved);
    assert_eq!(image(&mut cold, &out, "event-cold"), pixels);
    for _ in 0..150 {
        cold.tick().unwrap();
    }
    zero(cold.shutdown().unwrap());
    fs::write(out.join("event-save-report.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"complete_saved_snapshot_equal":true,"cold_owner_snapshot_equal":true,"restored_and_cold_pixels_equal":true,"no_duplicate_trigger_enter_after_load":true,"continued_native_steps":150,"event_history_and_config_restored":true,"shutdown_zero":true,"cross_process_certified":false,"exact_contact_warm_start_continuation_certified":false,"window_created":false})).unwrap()).unwrap();
    println!("PUBLIC_EVENT_SAVE_ACCEPTANCE {}", out.display());
}
#[test]
#[ignore = "explicit public trigger/contact/force callbacks and exact GPU replay"]
fn trigger_crossings_contacts_and_forces_record_and_replay_exactly() {
    use engine::playtest::{
        ReplayInput,
        headless::{self, HeadlessScript},
        live::LiveSessionConfig,
        screenshots::{ImageTolerance, ScreenshotRequest},
    };
    let out = output();
    let root = source(&out);
    let trace = out.join("events.jsonl");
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
    fs::write(out.join("event-replay-report.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"ticks":360,"exact_png_pairs":4,"trigger_enter_exit_exact_counts":true,"collision_started_and_force_observed":true,"real_query_observations":true,"window_created":false})).unwrap()).unwrap();
    println!("PUBLIC_EVENT_REPLAY_ACCEPTANCE {}", out.display());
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
