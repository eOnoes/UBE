//! Separate-process proof of the native session path with real physics and GPU resources.
use crate::{
    asset_runtime::RuntimeAssets,
    audio_runtime::{RuntimeAudio, RuntimeUploader},
    camera_controller::CameraController,
    gameplay_step::{self, World},
    live_runtime,
    movement_audio::FootstepCadence,
    playtest::{RecordedPlayer, live::LiveSessionConfig},
    simulation::{SIMULATION_STEP, Simulation},
    *,
};
use std::{
    cell::Cell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};

struct Game {
    count: Rc<Cell<u64>>,
    sum: u64,
    inventory: u32,
    diverge: bool,
}
impl GamePlugin for Game {
    fn playtest_state(&self) -> Option<String> {
        Some(format!(
            "game-v1:{}:{}:{}",
            self.count.get(),
            self.sum,
            self.inventory
        ))
    }
    fn fixed_update_with_context(
        &mut self,
        scene: &mut Scene,
        _: Duration,
        context: &GameContext<'_>,
    ) -> GameFeedback {
        let tick = context.simulation_tick();
        assert_eq!(tick.seed(), 42);
        assert_eq!(tick.number(), self.count.get() + 1);
        self.count.set(tick.number());
        self.sum = self.sum.wrapping_add(tick.sample(19));
        if tick.number() == 15 {
            let e = scene.spawn(Transform::default().with_translation([-1.2, 0., 0.]));
            scene.set_model(e, Some(ModelReference::new("model.glb").unwrap()));
        }
        if self.diverge && tick.number() == 37 {
            self.inventory += 1;
        }
        GameFeedback {
            respawn: (tick.number() == 30).then_some([1., 2., 1.]),
            ..Default::default()
        }
    }
}

#[test]
#[ignore = "explicit native-session physics/plugin/captured-worker/GPU proof; UBE_LIVE_PROOF_DIR/MODE"]
fn native_live_session_physics_game_gpu_proof() {
    let base = PathBuf::from(std::env::var_os("UBE_LIVE_PROOF_DIR").expect("proof output"));
    let mode = std::env::var("UBE_LIVE_PROOF_MODE").expect("record/replay/repeat/diverge");
    assert!(
        [
            "record",
            "ordinary",
            "replay",
            "repeat",
            "diverge",
            "imagefail"
        ]
        .contains(&mode.as_str())
    );
    let screenshot_mode = std::env::var_os("UBE_SCREENSHOT_PROOF").is_some();
    assert!(mode != "imagefail" || screenshot_mode);
    let ordinary = mode == "ordinary";
    let live_input = mode == "record" || ordinary;
    let out = base.join(&mode);
    fs::create_dir(&out).unwrap();
    let source = out.join("source");
    fs::create_dir(&source).unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models/BoxTextured.glb"),
        source.join("model.glb"),
    )
    .unwrap();
    let material = engine_assets::MaterialDocument {
        base_color_factor: [0.8, 0.2, 0.1, 1.],
        metallic_factor: 0.,
        ..Default::default()
    };
    fs::write(
        source.join("paint.material.json"),
        serde_json::to_vec(&material).unwrap(),
    )
    .unwrap();
    for (name, id, importer) in [
        ("model.glb", 1u128, "gltf"),
        ("paint.material.json", 2u128, "material"),
    ] {
        let meta = engine_assets::AssetMetadata {
            id: format!("{id:032x}").parse().unwrap(),
            importer: importer.into(),
            settings: Default::default(),
        };
        fs::write(
            source.join(format!("{name}.meta")),
            serde_json::to_vec(&meta).unwrap(),
        )
        .unwrap();
    }
    let trace = base.join("live.jsonl");
    let mut session_config = if mode == "record" {
        LiveSessionConfig::record(&trace, out.join("session.json"), 90)
    } else {
        LiveSessionConfig::replay(&trace, out.join("session.json"))
    };
    if screenshot_mode {
        use crate::playtest::screenshots::{ImageTolerance, ScreenshotRequest};
        if mode == "imagefail" {
            image::save_buffer(
                out.join("wrong.png"),
                &[0, 0, 0, 255].repeat(320 * 240),
                320,
                240,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
        let requests = [12, 15, 60, 90]
            .into_iter()
            .map(|tick| {
                let request =
                    ScreenshotRequest::new(tick, out.join(format!("shot-{tick}.png")), 320, 240);
                if mode == "record" {
                    request
                } else {
                    request.compare_to(
                        if mode == "imagefail" && tick == 12 {
                            out.join("wrong.png")
                        } else {
                            base.join("record").join(format!("shot-{tick}.png"))
                        },
                        ImageTolerance::default(),
                    )
                }
            })
            .collect();
        session_config = session_config.with_screenshots(requests);
    }
    let count = Rc::new(Cell::new(0));
    let updates = Rc::new(Cell::new(0));
    let observed_updates = updates.clone();
    let mut config = AppConfig::new("native live session proof")
        .without_audio()
        .with_asset_root(&source)
        .with_simulation_seed(42)
        .with_camera_mode(CameraMode::ThirdPerson)
        .with_game_plugin(Game {
            count: count.clone(),
            sum: 0,
            inventory: 4,
            diverge: mode == "diverge",
        })
        .with_scene_update(move |scene, step| {
            observed_updates.set(observed_updates.get() + 1);
            let e = scene
                .entities()
                .into_iter()
                .find(|e| scene.model(*e).is_some())
                .unwrap();
            scene
                .try_set_local_transform(
                    e,
                    scene
                        .local_transform(e)
                        .unwrap()
                        .rotated_y(step.as_secs_f32() * 0.6),
                )
                .unwrap();
        });
    if !ordinary {
        config = config.with_playtest_session(session_config);
    }
    let mut root = config.resolve_asset_root().unwrap();
    if ordinary {
        let pin = root.pin_for_replay(Default::default()).unwrap();
        root = pin.root().clone();
        config = config.with_captured_assets(pin);
    }
    let mut session = live_runtime::prepare(&mut config, &mut root).unwrap();
    assert_eq!(session.is_none(), ordinary);
    let private = root.path().to_path_buf();
    assert!(root.is_captured());
    fs::write(source.join("model.glb"), b"broken original after capture").unwrap();
    let registry = AssetRegistry::scan(&root).unwrap();
    let mut assets = RuntimeAssets::new(
        root.clone(),
        registry,
        AssetServerConfig {
            cache_bytes: 0,
            ..Default::default()
        },
    )
    .unwrap();
    let mut sounds = RuntimeAudio::new(&config, &mut assets.server).unwrap();
    let mut scene = Scene::new();
    let e = scene.spawn(Transform::default());
    scene.set_model(e, Some(ModelReference::new("model.glb").unwrap()));
    scene
        .try_set_material(
            e,
            Some(MaterialReference::new("paint.material.json").unwrap()),
        )
        .unwrap();
    if screenshot_mode {
        let landmark = scene.spawn(Transform::default().with_translation([1.5, 1.2, -3.]));
        scene.set_model(landmark, Some(ModelReference::new("model.glb").unwrap()));
    }
    let floor = scene.spawn(Transform::default().with_translation([0., -0.1, 0.]));
    scene.set_collider(
        floor,
        Some(engine_scene::BoxCollider::new([20., 0.1, 20.]).unwrap()),
    );
    let settings: engine_physics::ValidatedCharacterConfig = config.character().try_into().unwrap();
    let mut camera = CameraController::with_character(config.camera_mode(), settings);
    camera.set_camera_config(config.camera_config().try_into().unwrap());
    camera.respawn([0., 1., 3.]);
    // The live initial look may be changed while waiting; replay restores the recorded look.
    camera.set_playtest_look(if live_input { 0.25 } else { -0.75 }, 0.1);
    let mut physics =
        engine_physics::PhysicsWorld::with_settings(&scene, camera.position(), settings);
    scene.take_physics_changes();
    camera.apply_physics_correction(physics.position());
    let mut simulation = Simulation::from_scene(scene, config.take_scene_update());
    let mut plugin = config.take_game_plugin();
    let mut input = input::InputSystem::new(config.take_input_map()).unwrap();
    if !live_input {
        input.key(input::InputKey::A, true, false);
    }
    let audio = None;
    let mut footsteps = FootstepCadence::default();
    // Missing leases must pause even a catch-up batch before consuming any game tick.
    if !ordinary {
        let pending = gameplay_step::advance(
            &mut simulation,
            session.as_mut(),
            World {
                viewport_aspect: 1.0,
                layers: config.collision_layers(),
                physics: &mut physics,
                camera: &mut camera,
                input: &mut input,
                plugin: &mut plugin,
                services: &mut gameplay_context::GameplayServices::default(),
                audio: &audio,
                sounds: &mut sounds,
                assets: &mut assets,
                footsteps: &mut footsteps,
                seed: 42,
                scripted: None,
                saves: None,
            },
            SIMULATION_STEP * 5,
        )
        .unwrap();
        assert_eq!(pending.steps, 0);
        assert_eq!(count.get(), 0);
        assert_eq!(updates.get(), 0);
    }
    let mut host = if screenshot_mode {
        engine_render::HeadlessAssetHost::new_for_screenshots()
    } else {
        engine_render::HeadlessAssetHost::new()
    }
    .unwrap();
    let end = Instant::now() + Duration::from_secs(15);
    let mut waits = 1;
    let mut failure = None;
    while if ordinary {
        count.get() < 90
    } else {
        !session.as_ref().unwrap().done()
    } {
        assert!(Instant::now() < end, "session proof timed out");
        assets.live.sync(simulation.scene(), &mut assets.server);
        assets.server.commit(
            Default::default(),
            &mut RuntimeUploader {
                renderer: &mut host,
            },
        );
        assets.refresh_live_poses(simulation.scene());
        assets.refresh_live_materials(simulation.scene());
        assets.refresh_live_meshes(simulation.scene_mut());
        if ordinary
            && count.get() == 0
            && !(AssetView::read(&assets.live, &assets.server))
                .scene_ready(simulation.scene())
                .unwrap()
        {
            waits += 1;
            std::thread::sleep(Duration::from_millis(1));
            continue;
        }

        if live_input {
            for (tick, key, pressed) in [
                (0, input::InputKey::W, true),
                (11, input::InputKey::Space, true),
                (12, input::InputKey::Space, false),
                (19, input::InputKey::V, true),
                (20, input::InputKey::V, false),
                (45, input::InputKey::W, false),
                (59, input::InputKey::ControlLeft, true),
                (60, input::InputKey::ControlLeft, false),
                (69, input::InputKey::ControlLeft, true),
                (70, input::InputKey::ControlLeft, false),
            ] {
                if count.get() == tick {
                    input.key(key, pressed, false);
                }
            }
        } else {
            camera.set_playtest_look(-0.75, 0.1);
        }
        if screenshot_mode && live_input {
            for (tick, pressed) in [(39, true), (40, false), (69, true), (70, false)] {
                if count.get() == tick {
                    input.key(input::InputKey::V, pressed, false);
                }
            }
        }
        let multiplier = if live_input {
            1
        } else if mode == "repeat" {
            3
        } else {
            2
        };
        match gameplay_step::advance(
            &mut simulation,
            session.as_mut(),
            World {
                viewport_aspect: 1.0,
                layers: config.collision_layers(),
                physics: &mut physics,
                camera: &mut camera,
                input: &mut input,
                plugin: &mut plugin,
                services: &mut gameplay_context::GameplayServices::default(),
                audio: &audio,
                sounds: &mut sounds,
                assets: &mut assets,
                footsteps: &mut footsteps,
                seed: 42,
                scripted: None,
                saves: None,
            },
            SIMULATION_STEP * multiplier,
        ) {
            Ok(outcome) => {
                if outcome.steps == 0 {
                    waits += 1;
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
            Err(error) => {
                failure = Some(error.to_string());
                break;
            }
        }
        if let Some(session) = &mut session
            && let Err(error) = crate::screenshot_runtime::process(
                session,
                simulation.scene(),
                crate::camera_mode::subject_owner(simulation.scene(), Some(&physics)),
                &mut assets,
                &mut crate::screenshot_runtime::Offscreen {
                    host: &mut host,
                    clear: config.render_settings().clear_color,
                },
            )
        {
            failure = Some(error.to_string());
            break;
        }
    }
    let expected = if mode == "diverge" {
        37
    } else if mode == "imagefail" {
        12
    } else {
        90
    };
    assert_eq!(count.get(), expected);
    assert_eq!(updates.get(), expected);
    if let Some(session) = &mut session {
        assert_eq!(
            session.finish(failure.clone()).unwrap(),
            mode != "diverge" && mode != "imagefail"
        );
    }
    assert_eq!(failure.is_some(), mode == "diverge" || mode == "imagefail");
    let model = assets.live.entry_handle(e).unwrap();
    assert_ne!(
        assets.server.decode_thread(&model).unwrap(),
        std::thread::current().id()
    );
    drop(model);
    let pixels = {
        let items: Vec<_> = simulation
            .scene()
            .entities()
            .into_iter()
            .filter(|e| simulation.scene().model(*e).is_some())
            .map(|entity| engine_render::RenderItem {
                model_index: assets.live.index(entity, &assets.server, 0),
                material_override: assets
                    .live
                    .material_handle(entity)
                    .and_then(|h| host.material_binding(h.key())),
                pose: assets.live.pose(entity, &assets.server),
                transform: simulation.scene().world_matrix(entity).unwrap(),
            })
            .collect();
        host.capture(&items, &engine_render::Camera::default(), 320, 240, true)
            .unwrap()
    };
    assert!(host.frame_stats().draw_calls > 0);
    image::save_buffer(
        out.join("capture.png"),
        &pixels,
        320,
        240,
        image::ColorType::Rgba8,
    )
    .unwrap();
    let final_player: RecordedPlayer = camera.player_snapshot().into();
    let final_game = plugin.as_ref().unwrap().playtest_state();
    let final_scene = serde_json::to_value(simulation.scene().to_document().unwrap()).unwrap();
    sounds.clear();
    assets.clear(&mut RuntimeUploader {
        renderer: &mut host,
    });
    host.wait().unwrap();
    assert_eq!(assets.server.stats().cpu_bytes, 0);
    drop(assets);
    drop(root);
    drop(config);
    assert!(!private.exists());
    fs::write(out.join("proof.json"), serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"screenshot_mode":screenshot_mode,"mode":mode,"ticks":expected,"scene_updates":updates.get(),"waits":waits,"final_player":final_player,"final_game":final_game,"final_scene":final_scene,"real_physics":true,"native_shared_startup_and_tick_path":true,"real_worker_and_gpu":true,"dynamic_spawn_and_respawn":true,"different_live_replay_input_ignored":!live_input,"ordinary_mode":ordinary,"private_capture_removed":true,"window_created":false,"physical_device_opened":false,"full_g12_complete":false})).unwrap()).unwrap();
    println!(
        "LIVE_SESSION_PROOF_PASS mode={mode} ticks={expected} realPhysics=true realGPU=true window=false"
    );
}
