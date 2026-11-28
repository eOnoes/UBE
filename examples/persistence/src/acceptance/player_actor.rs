//! Public selected-player input, camera, complete saved binding and rendered replay.
use super::*;
use engine::save_runtime::{GameSaveFactory, GameSaveState, SessionState};
use engine::{
    ActorDefinition, ActorStatus, BodyKind, CollisionProfile, PhysicsEventKind, PlayerStance,
    RigidBody,
};
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct State {
    tick: u64,
    enters: u32,
    exits: u32,
}
struct Game {
    actor: EntityRef,
    visual: EntityRef,
    trigger: EntityRef,
    state: State,
    pending: Option<CommandTicket>,
    observation: serde_json::Value,
}
impl GamePlugin for Game {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        let tick = ctx.clock().tick().number();
        self.state.tick = tick;
        assert_eq!(ctx.actor_status(&self.actor), Some(ActorStatus::Active));
        assert_eq!(ctx.actor_stats().active, 1);
        assert!(self.pending.is_none());
        let e = self.actor.resolved(ctx.scene()).unwrap();
        let world = ctx.scene().world_matrix(e).unwrap();
        let motor = ctx.scene().actor_motor(e).unwrap();
        let definition = *ctx.scene().actor(e).unwrap();
        let half = match definition.collider(motor.stance) {
            engine::ColliderShape::Capsule {
                radius,
                half_height,
            } => radius + half_height,
            _ => unreachable!(),
        };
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
        assert_eq!(hit.entity, self.actor);
        assert!((hit.distance - (8. - world[3][1] - half)).abs() < 0.001);
        if tick == 1 {
            assert!(ctx.player_actor().is_none());
            self.pending = Some(ctx.request_player_actor(Some(self.actor.clone())).unwrap());
        } else {
            assert_eq!(ctx.player_actor(), Some(&self.actor));
            assert_eq!(
                ctx.player().position,
                [world[3][0], world[3][1], world[3][2]]
            );
            assert_eq!(ctx.player().stance, motor.stance);
        }
        assert_eq!(ctx.scene().world_matrix(e).unwrap(), world);
        assert_eq!(ctx.scene().actor_motor(e), Some(motor));
        ctx.set_transform(
            &self.visual,
            Transform::default().with_scale_xyz([0.6, 2. * half, 0.6]),
        )
        .unwrap();
        if tick == 360 {
            assert_eq!((self.state.enters, self.state.exits), (2, 2));
        }
        if tick == 210 {
            assert_eq!(motor.stance, PlayerStance::Crouching);
        }
        if tick == 360 {
            assert_eq!(motor.stance, PlayerStance::Standing);
        }
        self.observation = serde_json::json!({"tick":tick,"world":world,"motor":motor,"distance":hit.distance,"active":ctx.actor_stats().active,"player":{"position":ctx.player().position,"stance":ctx.player().stance,"camera_mode":ctx.player().camera_mode,"sprint_energy":ctx.player().sprint_energy},"binding":ctx.player_actor()});
        Some(GameFeedback::default())
    }
    fn on_game_event(&mut self, ctx: &mut GameplayContext<'_>, event: &GameEvent) {
        match event {
            GameEvent::CommandCompleted {
                ticket,
                completed_tick,
                result,
            } => {
                assert_eq!(ctx.clock().tick().number(), completed_tick + 1);
                assert_eq!(self.pending.take(), Some(*ticket));
                assert!(
                    matches!(result,Ok(CommandOutcome::PlayerSelected {target:Some(target)}) if *target==self.actor)
                );
            }
            GameEvent::Physics {
                completed_tick,
                event,
            } => {
                assert_eq!(ctx.clock().tick().number(), completed_tick + 1);
                if !((event.pair.a == self.actor && event.pair.b == self.trigger)
                    || (event.pair.b == self.actor && event.pair.a == self.trigger))
                {
                    return;
                }
                match event.kind {
                    PhysicsEventKind::TriggerEntered => self.state.enters += 1,
                    PhysicsEventKind::TriggerExited => self.state.exits += 1,
                    _ => {}
                }
            }
            _ => {}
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
    actor: EntityRef,
    visual: EntityRef,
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
            return Err("unsupported player game payload".into());
        }
        let state: State = serde_json::from_slice(&saved.bytes).map_err(|e| e.to_string())?;
        if session.player_actor.as_ref() != Some(&self.actor)
            || state.tick != session.completed_tick
            || self
                .actor
                .resolved(scene)
                .and_then(|e| scene.actor(e))
                .is_none()
            || self.visual.resolved(scene).is_none()
            || self.trigger.resolved(scene).is_none()
        {
            return Err("saved player state/reference mismatch".into());
        }
        Ok(Box::new(Game {
            actor: self.actor.clone(),
            visual: self.visual.clone(),
            trigger: self.trigger.clone(),
            state,
            pending: None,
            observation: serde_json::Value::Null,
        }))
    }
}
fn config(root: &AssetRoot, out: &Path, saves: SaveHandle) -> AppConfig {
    config_with_mesh(root, out, saves, None)
}
fn config_with_mesh(
    root: &AssetRoot,
    out: &Path,
    saves: SaveHandle,
    mesh: Option<engine::MeshColliderReference>,
) -> AppConfig {
    let mut scene = Scene::new();
    let actor = scene.spawn(Transform::default().with_translation([-2., 1., 0.]));
    let definition = ActorDefinition::default();
    scene
        .try_set_collider_shape(actor, Some(definition.collider(PlayerStance::Standing)))
        .unwrap();
    scene
        .try_set_rigid_body(
            actor,
            Some(RigidBody {
                kind: BodyKind::KinematicPosition,
                gravity_scale: 0.,
                ..Default::default()
            }),
        )
        .unwrap();
    scene.try_set_actor(actor, Some(definition)).unwrap();
    scene
        .set_collision_profile(
            actor,
            CollisionProfile {
                layers: engine::CollisionLayers {
                    member: engine::LayerMask::PLAYER,
                    collides_with: engine::LayerMask::ALL,
                },
                ..Default::default()
            },
        )
        .unwrap();
    let visual = scene.spawn(Transform::default().with_scale_xyz([0.6, 1.8, 0.6]));
    scene.set_parent(visual, Some(actor)).unwrap();
    let trigger = scene.spawn(Transform::default().with_translation([0., 2., 0.]));
    scene
        .try_set_collider(trigger, Some(BoxCollider::new([0.5, 2., 1.]).unwrap()))
        .unwrap();
    scene
        .set_collision_profile(
            trigger,
            CollisionProfile {
                sensor: true,
                ..Default::default()
            },
        )
        .unwrap();
    let floor = scene.spawn(
        Transform::default()
            .with_translation([0., -0.1, 0.])
            .with_scale_xyz([20., 0.2, 20.]),
    );
    scene
        .try_set_collider(floor, Some(BoxCollider::new([0.5; 3]).unwrap()))
        .unwrap();
    for e in [visual, trigger, floor] {
        scene.set_model(
            e,
            Some(ModelReference::new("models/BoxTextured.glb").unwrap()),
        );
    }
    if let Some(source) = mesh {
        let extra = scene.spawn(Transform::default().with_translation([8., 0.5, -10.]));
        scene
            .try_set_collider_shape(extra, Some(engine::ColliderShape::CookedMesh { source }))
            .unwrap();
        assert!(scene.model(extra).is_none());
    }
    let actor = scene.entity_ref(actor).unwrap();
    let visual = scene.entity_ref(visual).unwrap();
    let trigger = scene.entity_ref(trigger).unwrap();
    fs::create_dir_all(out.join("userdata")).unwrap();
    AppConfig::new("Public selected player acceptance")
        .with_asset_root(root.path())
        .with_scene(scene)
        .with_identity("tests", "public-player-actor")
        .unwrap()
        .with_user_data_base(out.join("userdata"))
        .with_workspace_scene_path(out.join("workspace.scene.json"))
        .with_save_control(saves, "1")
        .with_save_factory(Factory {
            actor: actor.clone(),
            visual: visual.clone(),
            trigger: trigger.clone(),
        })
        .with_game_plugin(Game {
            actor,
            visual,
            trigger,
            state: State::default(),
            pending: None,
            observation: serde_json::Value::Null,
        })
        .with_camera_mode(CameraMode::ThirdPerson)
        .without_audio()
}
fn keys(tick: u64) -> [(engine::input::InputKey, bool); 6] {
    use engine::input::InputKey::*;
    [
        (D, tick < 91),
        (A, (91..181).contains(&tick)),
        (Space, tick == 60 || tick == 180),
        (ControlLeft, tick == 200 || tick == 240),
        (V, tick == 260 || tick == 300 || tick == 340),
        (ShiftLeft, (20..40).contains(&tick)),
    ]
}
fn host_keys(host: &mut GameHost, tick: u64) {
    for (key, down) in keys(tick) {
        host.key(key, down).unwrap();
    }
}
fn snapshot(host: &GameHost) -> Vec<u8> {
    serde_json::to_vec_pretty(&host.snapshot().unwrap()).unwrap()
}
fn image(host: &mut GameHost, out: &Path, name: &str) -> Vec<u8> {
    let frame = host
        .capture_view([4., 5., 7.], [0., 1., 0.], 384, 256)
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
    let actual = host.capture(384, 256).unwrap();
    assert!(actual.draw_calls > 0);
    image::save_buffer(
        out.join(format!("{name}-camera.png")),
        &actual.rgba8,
        actual.width,
        actual.height,
        image::ColorType::Rgba8,
    )
    .unwrap();
    fs::write(out.join(format!("{name}-camera.rgba")), &actual.rgba8).unwrap();
    [frame.rgba8, actual.rgba8].concat()
}
#[test]
#[ignore = "explicit airborne selected player save/load and cold runtime owner with real GPU"]
fn complete_selected_player_restores_binding_airborne_motor_camera_game_and_pixels_in_a_cold_owner()
{
    let out = output();
    let root = source(&out);
    let saves = SaveHandle::new();
    let mut host = GameHost::new(config(&root, &out, saves.clone()), [0., 1., 6.]).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    for tick in 1..=66 {
        host_keys(&mut host, tick);
        host.tick().unwrap();
    }
    let id = saves.save("player").unwrap();
    host_keys(&mut host, 67);
    host.tick().unwrap();
    let result = event(&mut host, &saves);
    assert_eq!(result.request_id, id);
    assert!(matches!(
        result.result,
        Ok(SaveOutcome::Saved { generation: 1, .. })
    ));
    let saved = snapshot(&host);
    fs::write(out.join("player-saved-snapshot.json"), &saved).unwrap();
    let pixels = image(&mut host, &out, "player-saved");
    for _ in 0..30 {
        host.tick().unwrap();
    }
    let id = saves.load("player").unwrap();
    host.tick().unwrap();
    let result = event(&mut host, &saves);
    assert_eq!(result.request_id, id);
    assert!(matches!(
        result.result,
        Ok(SaveOutcome::Loaded { generation: 1, .. })
    ));
    let restored = snapshot(&host);
    fs::write(out.join("player-restored-snapshot.json"), &restored).unwrap();
    assert_eq!(restored, saved);
    assert_eq!(image(&mut host, &out, "player-restored"), pixels);
    host.tick().unwrap();
    assert!(host.completed_tick() > 66);
    zero(host.shutdown().unwrap());
    let saves = SaveHandle::new();
    let mut cold = GameHost::new(config(&root, &out, saves.clone()), [0., 1., 6.]).unwrap();
    cold.wait_ready(Duration::from_secs(30)).unwrap();
    let id = saves.load("player").unwrap();
    cold.tick().unwrap();
    let result = event(&mut cold, &saves);
    assert_eq!(result.request_id, id);
    assert!(matches!(
        result.result,
        Ok(SaveOutcome::Loaded { generation: 1, .. })
    ));
    let restored = snapshot(&cold);
    fs::write(out.join("player-cold-snapshot.json"), &restored).unwrap();
    assert_eq!(restored, saved);
    assert_eq!(image(&mut cold, &out, "player-cold"), pixels);
    let x = cold.player().position[0];
    cold.tick().unwrap();
    assert_eq!(
        cold.player().position[0],
        x,
        "held input survived cold load"
    );
    for _ in 0..209 {
        let tick = cold.completed_tick() + 1;
        host_keys(&mut cold, tick);
        cold.tick().unwrap();
    }
    zero(cold.shutdown().unwrap());
    fs::write(out.join("player-save-report.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"complete_saved_snapshot_equal":true,"cold_owner_snapshot_equal":true,"restored_and_cold_pixels_equal":true,"no_duplicate_trigger_enter_after_load":true,"continued_native_steps":210,"event_history_and_config_restored":true,"shutdown_zero":true,"cross_process_certified":false,"exact_contact_warm_start_continuation_certified":false,"window_created":false})).unwrap()).unwrap();
    println!("PUBLIC_PLAYER_SAVE_ACCEPTANCE {}", out.display());
}
#[test]
#[ignore = "explicit selected-player input/postures/sensor callbacks and exact GPU replay"]
fn selected_player_input_posture_camera_and_sensor_crossings_replay_exactly() {
    use engine::playtest::{
        ReplayInput,
        headless::{self, HeadlessScript},
        live::LiveSessionConfig,
        screenshots::{ImageTolerance, ScreenshotRequest},
    };
    let out = output();
    let root = source(&out);
    let trace = out.join("player-actors.jsonl");
    let mut input = InputSystem::new(InputMap::default()).unwrap();
    let inputs = (1..=360)
        .map(|tick| {
            for (key, down) in keys(tick) {
                input.key(key, down, false);
            }
            ReplayInput::capture(&input.consume(), [0., 0.]).unwrap()
        })
        .collect::<Vec<_>>();
    for replay in [false, true] {
        let label = if replay { "replay" } else { "record" };
        let shots = [1, 67, 210, 280, 320, 360]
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
            HeadlessScript::new([0., 1., 6.], if replay { vec![] } else { inputs.clone() }),
        )
        .unwrap();
        assert!(report.passed);
        assert_eq!(report.completed_ticks, 360);
        assert!(report.screenshots.iter().all(|s| s.passed));
    }
    assert_ne!(
        image::open(out.join("record-67.png")).unwrap().to_rgba8(),
        image::open(out.join("record-360.png")).unwrap().to_rgba8()
    );
    fs::write(out.join("player-replay-report.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"ticks":360,"exact_png_pairs":6,"trigger_enter_exit_exact_counts":true,"actual_actor_motor_and_selection_receipt":true,"real_query_observations":true,"window_created":false})).unwrap()).unwrap();
    println!("PUBLIC_PLAYER_REPLAY_ACCEPTANCE {}", out.display());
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

#[test]
#[ignore = "explicit selected-player cold load with loose and source-free packed collision-only meshes"]
fn selected_player_binding_survives_real_mesh_preparation_in_loose_and_packed_cold_owners() {
    for packed in [false, true] {
        let out = output();
        let root = if packed {
            super::meshes::packed_fixture(&out)
        } else {
            super::meshes::loose::fixture(&out)
        };
        let path = if packed {
            "models/collision-only.glb"
        } else {
            "models/collision-only.ubem"
        };
        let mesh = super::meshes::mesh_at(path, engine::CookedMeshKind::ConvexHull);
        let saves = SaveHandle::new();
        let mut live = GameHost::new(
            config_with_mesh(&root, &out, saves.clone(), Some(mesh.clone())),
            [0., 1., 6.],
        )
        .unwrap();
        live.wait_ready(Duration::from_secs(30)).unwrap();
        for tick in 1..=9 {
            host_keys(&mut live, tick);
            live.tick().unwrap();
        }
        saves.save("mesh-player").unwrap();
        host_keys(&mut live, 10);
        live.tick().unwrap();
        assert!(matches!(
            event(&mut live, &saves).result,
            Ok(SaveOutcome::Saved { generation: 1, .. })
        ));
        assert!(live.session().unwrap().player_actor.is_some());
        assert!(live.scene().mesh_colliders_resolved());
        let saved = snapshot(&live);
        fs::write(out.join("player-mesh-saved.json"), &saved).unwrap();
        let pixels = image(&mut live, &out, "player-mesh-saved");
        zero(live.shutdown().unwrap());
        let saves = SaveHandle::new();
        let mut cold = GameHost::new(
            config_with_mesh(&root, &out, saves.clone(), Some(mesh)),
            [0., 1., 6.],
        )
        .unwrap();
        cold.wait_ready(Duration::from_secs(30)).unwrap();
        saves.load("mesh-player").unwrap();
        cold.tick().unwrap();
        assert!(matches!(
            event(&mut cold, &saves).result,
            Ok(SaveOutcome::Loaded { generation: 1, .. })
        ));
        assert!(cold.session().unwrap().player_actor.is_some());
        assert!(cold.scene().mesh_colliders_resolved());
        let restored = snapshot(&cold);
        fs::write(out.join("player-mesh-cold.json"), &restored).unwrap();
        assert_eq!(restored, saved);
        assert_eq!(image(&mut cold, &out, "player-mesh-cold"), pixels);
        let x = cold.player().position[0];
        cold.tick().unwrap();
        let idle_x_drift = (cold.player().position[0] - x).abs();
        assert!(
            idle_x_drift < 0.00001,
            "held input or excessive idle contact drift: {idle_x_drift}"
        );
        let meshes = cold
            .scene()
            .entities()
            .into_iter()
            .filter(|e| {
                matches!(
                    cold.scene().collider_shape(*e),
                    Some(engine::ColliderShape::CookedMesh { .. })
                )
            })
            .count();
        assert_eq!(meshes, 1);
        zero(cold.shutdown().unwrap());
        fs::write(out.join("player-mesh-report.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"packed":packed,"selected_binding_and_complete_snapshot_equal":true,"diagnostic_and_actual_camera_pixels_equal":true,"collision_only_meshes":meshes,"cold_owner_continues":true,"held_input_cleared":true,"idle_x_drift":idle_x_drift,"idle_x_tolerance":0.00001,"shutdown_zero":true,"window_created":false,"cross_process_certified":false})).unwrap()).unwrap();
        println!("PUBLIC_PLAYER_MESH_ACCEPTANCE {}", out.display());
    }
}
